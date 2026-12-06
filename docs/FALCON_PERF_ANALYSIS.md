# Metodologia de Análise de Performance — Falcon sob carga

Guia genérico de profiling do servidor Falcon (engine Canary) usando este bot como gerador de carga. Documenta o método, comandos, armadilhas comuns e como interpretar o resultado.

---

## Setup mínimo

1. Falcon rodando (preset `linux-release-metrics`, todas as flags `FALCON_OPTIMIZED_*` no estado que se quer medir).
2. Bot disparando carga estável (ex.: `cargo run --release -- 200 --no-tui ...`).
3. Esperar a janela de carga estabilizar — bots in-world, SRT em regime, sem ramp inicial — antes de capturar.

```bash
# perf precisa de paranoid -1 pra capturar tudo (kernel + user).
# 12-profile.sh garante isso, mas se rodar manualmente:
sudo sh -c 'echo -1 > /proc/sys/kernel/perf_event_paranoid'
sudo sh -c 'echo 0  > /proc/sys/kernel/kptr_restrict'
```

## Captura

### `perf record` — flamegraph base

```bash
PID=$(pidof canary)
perf record -F 997 -g --call-graph dwarf -p $PID -o perf.data -- sleep 60
perf script -i perf.data > perf.script
~/FlameGraph/stackcollapse-perf.pl perf.script > perf.folded
~/FlameGraph/flamegraph.pl perf.folded > flamegraph.svg
```

- **`-F 997`** — 997 Hz é o padrão Brendan Gregg (primo, evita aliasing com tickless kernel).
- **`--call-graph dwarf`** — necessário pra desfazer inlines C++. `fp` quebra com `-fomit-frame-pointer`; `lbr` perde profundidade.
- **60 s** é o piso útil. <30 s o flame fica ruidoso; >300 s mascara fases distintas (warmup vs steady).

### `perf stat` — contadores agregados

```bash
perf stat -p $PID -a -- sleep 30
# Métricas chave: context-switches, cpu-migrations, page-faults, cycles, instructions
```

### `perf sched` — análise de scheduling

```bash
perf sched record -p $PID -- sleep 30
perf sched latency        # max/avg latency por thread
perf sched timehist       # timeline de wake-ups e runtime
```

Rodar isso quando o flamegraph mostrar muito tempo em `cv.wait`, `futex_wake`, `try_to_wake_up` — sinal de wake-up storm (ver [Armadilhas](#armadilhas-comuns) abaixo).

### `/proc/$PID/task/*/stat` — snapshot de threads

```bash
for t in /proc/$PID/task/*/stat; do
  awk '{print $1, $2, $3}' "$t"   # tid, comm, state
done | sort | uniq -c
```

Usar pra confirmar se threads estão `R` (running) ou `S` (sleeping). Pool de N workers com a maioria sempre `S` quase sempre indica que `submit_loop` está acordando workers pra trabalho minúsculo.

---

## Como ler o flamegraph

### Eixos

- **X**: amostras (largura = tempo de CPU acumulado nesse stack). **Não** é tempo do programa.
- **Y**: profundidade da chamada. Topo do retângulo = onde a CPU estava na hora do sample.

### Padrões típicos no Falcon sob carga

| Padrão | Onde aparece | Significado |
|--------|--------------|-------------|
| `Game::checkCreatures` largo | Topo da pirâmide do dispatcher | Loop principal do tick — se ele toma >40% é ok; se toma 80% é o tick que está atrasando |
| `BS::thread_pool::worker` largo + `cv::wait` largo | Workers do pool | Workers acordam, fazem pouco e voltam a dormir — wake-up storm |
| `_raw_spin_unlock_irqrestore` aparente como spinlock | Sob `__x64_sys_futex` ou `try_to_wake_up` | **Não é mutex do usuário** — é o spinlock do scheduler do kernel chamado durante futex_wake |
| `__memset_avx2_unaligned` largo | Sob construtor de `OutputMessage` ou `NetworkMessage` | Zero-init de buffer de 64KB. Endereçado por `FALCON_OPTIMIZED_NETWORK_MESSAGE_NO_ZERO_INIT` |
| `std::_Sp_counted_base::_M_release` largo | Sob qualquer hot path | Atomic decrement de `shared_ptr`. Se >5%, vale procurar por path que ainda passa shared_ptr por valor — `FALCON_OPTIMIZED_*_RAW_*` flags atacam isso |
| `Spectators(Spectators const&)` ou `_Rb_tree_increment` largo | Sob combat/movement | Copy ctor escondido (NRVO falhando) ou `std::map` em hot path. Veja `FALCON_OPTIMIZED_SPECTATORS_NO_COPY` e `FALCON_OPTIMIZED_METRICS_ATTRS_INLINE` |
| `injector::create<Game&>` ou `DI::get<Game>` largo | Sob qualquer chamada que use `g_game()` | DI resolution per-call. `FALCON_OPTIMIZED_PROTOCOL_GAME_CACHE` cacheia em hot TUs |
| `weak_ptr::lock` largo | Sob `Zone::find` ou `Monster::addTarget` | `weak::set<T>` que faz `.lock()` em todo hash/compare. Veja `FALCON_OPTIMIZED_ZONE_CACHE_ID_INDEX` e `MONSTER_TARGET_LIST_ID_INDEX` |

### Workflow de análise

1. Abre o `flamegraph.svg` (`explorer.exe $(wslpath -w …/flamegraph.svg)`).
2. Procura pelo retângulo mais largo que **não** seja `Game::checkCreatures` ou `_dl_*`.
3. Drill down clicando — confere se é trabalho útil ou overhead (pool, alloc, atomic).
4. Cruza com painéis Grafana: `method_latency`, `lua_latency`, `query_latency` apontam categoria.
5. Hipótese → branch `perf/<feature>` no fonte do servidor com `#ifdef FALCON_OPTIMIZED_<NEW_FLAG>` → A/B (ON vs OFF).

---

## Armadilhas comuns

### `_raw_spin_unlock_irqrestore` ≠ contenção de mutex

Esse símbolo aparece grande quando o flamegraph tem muito `futex_wake` / `try_to_wake_up`. Não é contenção do **seu** mutex — é o spinlock do **runqueue do scheduler do kernel**, segurado durante todo `try_to_wake_up`. Se ele aparecer com X% e logo abaixo só houver `futex_wake` / `try_to_wake_up`, o gargalo é **wake-up storm** (acordando muitas threads pra pouco trabalho), não contenção de lock no userspace.

### Wake-up storm em `Dispatcher::asyncWait`

Se `asyncWait(N, fn)` é chamado com `N` pequeno e a `generatePartition` cria N partições de 1 task cada, cada uma vira uma submissão pro pool, e cada worker dormente acordado custa ~30–100 µs entre `futex_wake` + `try_to_wake_up` + spinlock do runqueue + context switch. Pra tasks de poucos µs, isso vira speedup negativo. Diagnóstico: `condition_variable::wait` largo no flame + alta taxa de context-switches/s em `perf stat` + thread snapshot mostrando 1–2 R / N–1 S.

Solução genérica: threshold mínimo pra paralelizar (executar serial abaixo do threshold) + block size mínimo por partição. Implementação no Falcon vive sob `FALCON_OPTIMIZED_DISPATCHER_TCPNODELAY` (junto com listen backlog 4096 e TCP_NODELAY no socket aceito, não no acceptor).

### Backlog do socket

Default ASIO `listen()` usa `SOMAXCONN`. Em WSL2 `SOMAXCONN` típico é 4096; em distros mais antigas, 128/256. Bot fazendo burst de centenas de logins pode estourar e o kernel passa a dropar SYNs (visível no bot como `tcp connect: timeout`). Fixar `acceptor->listen(4096)` é safe e barato (<1 MB). Conferir os limites do kernel:

```bash
sysctl net.core.somaxconn          # esperado >= 4096
sysctl net.ipv4.tcp_max_syn_backlog
```

### TCP_NODELAY no acceptor não tem efeito

`acceptor->set_option(no_delay(true))` é silently ignorado. Precisa ser aplicado no **socket aceito**, dentro do `Connection::accept()`. Sintoma: latência de ~40 ms em pacotes pequenos (Nagle).

### `--call-graph fp` mente

Falcon é compilado com otimizações; sem frame pointers, `fp` mostra stacks rasos e atribui tempo a `__libc_start_main` ou ao primeiro símbolo que conseguir resolver. **Sempre `dwarf`** pra esse projeto.

### Profile durante warmup

Os primeiros 30 s de bot são login storm (handshake, RSA, criação de personagens). Se medir aí, vai dominar `argon2id` no backend HTTP e `accept()/handshake` no Falcon. Pra medir hot path do steady state, esperar bots em `in_world` com SRT estabilizado antes de `perf record`.

---

## Validação A/B de uma flag

```bash
# Build A — flag ON
cd "${SERVER_SRC:-$HOME/projects/canary}"
cmake --preset linux-release-metrics
cmake --build --preset linux-release-metrics -j$(nproc)
# rodar bot por 60s steady, capturar perf+flamegraph → flamegraph_A.svg

# Build B — flag OFF
cmake --preset linux-release-metrics -DFALCON_OPTIMIZED_<X>=OFF
cmake --build --preset linux-release-metrics -j$(nproc)
# mesma carga, capturar → flamegraph_B.svg

# Comparar
~/FlameGraph/difffolded.pl flamegraph_A.folded flamegraph_B.folded > diff.folded
~/FlameGraph/flamegraph.pl --negate diff.folded > diff_flame.svg
```

Métricas que costumam mover quando uma sub-feature de hot path cai:

| Métrica | Onde ler |
|---------|----------|
| Context switches/s | `perf stat` |
| % tempo em `Task::execute()` | flamegraph |
| % tempo em `condition_variable::wait` | flamegraph |
| Bots in-world simultâneos | TUI do bot ou `metrics.players_online` no Prometheus |
| SRT avg/max | TUI do bot |
| `method_latency`/`lua_latency` p99 | Grafana (Falcon métricas) |

Sem números antes/depois, não vira PR. Anota no body:

- Hipótese (qual hotspot, vindo de qual flame).
- Mudança (qual flag novo, qual `#ifdef`).
- A/B em formato tabela.
- Risco (paths de código tocados, o que pode quebrar).

---

## Sumário

1. Capturar com `perf record -F 997 -g --call-graph dwarf` por 60 s em steady state.
2. Ler o flame procurando **trabalho útil < overhead de pool/alloc/atomic**.
3. Não confundir `_raw_spin_unlock_irqrestore` com mutex do usuário.
4. Hipótese → branch `perf/<feature>` no fonte do servidor → `#ifdef FALCON_OPTIMIZED_<X>` → build A vs B.
5. Comparar flames + Prometheus + TUI antes de mergear.
