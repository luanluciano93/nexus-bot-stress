# nexus-bot-stress — Guia de desenvolvimento

Bot de stress test em Rust + tokio async, até 3000 bots simultâneos contra um servidor [Crystal Server](https://github.com/zimbadev/crystalserver) (protocolo Tibia 15.30). Bots autônomos: HTTP login → TCP → handshake RSA/XTEA → behaviors configuráveis (combat, exploração, heal, spells, potions, chat realista, runas, buffs, spectator-convergence).

## Onde este repo vive

```
~/projects/nexus-bot-stress/   (sugestão; qualquer caminho em FS Linux nativo serve)
```

WSL2 Ubuntu 24.04. **Compila em Linux nativo** (`cargo build --release` no FS WSL) — não em `/mnt/c/`, porque DrvFs é ~10× mais lento. Editar via VS Code Remote-WSL ou caminho UNC.

## Documentação interna

| Documento | Quando consultar |
|-----------|------------------|
| **Este arquivo** | Antes de contribuir — protocolo, regras, convenções |
| [README.md](README.md) | Quick start, tabela de flags CLI, exemplos de execução |
| [ARCHITECTURE.md](ARCHITECTURE.md) | Modificar lógica interna de um módulo, structs, fluxo de dados |
| [PLAN.md](PLAN.md) | Features prontas, métricas atuais, roadmap |
| [SETUP.md](SETUP.md) | Setup de DB (accounts, equipamento, potions, distribuição) |
| [src/README.md](src/README.md) | Visão geral dos módulos, grafo de dependências |
| [src/crypto/README.md](src/crypto/README.md) | Handshake RSA/XTEA/Adler-32 |
| [src/network/README.md](src/network/README.md) | Wire format, InputMessage/OutputMessage |
| [docs/CRYSTAL_PERF_ANALYSIS.md](docs/CRYSTAL_PERF_ANALYSIS.md) | Metodologia de análise de CPU do Crystal Server (perf/flamegraph) |

## Login HTTP

Os bots autenticam via HTTP antes de conectar no game server. Use o endpoint de login do seu AAC ou um stub local que responda no formato do cliente Tibia (`session_key` + lista de personagens).

## Estrutura

```
src/
  main.rs              Entry point + TUI dashboard (ratatui), launch staggered, Arc<TileAtlas> compartilhado
  config.rs            45+ flags CLI (clap derive)
  metrics.rs           30+ contadores atômicos lock-free
  bot.rs               Ciclo completo: HTTP login → TCP → RSA/XTEA → behaviors
  map.rs               Viewport 18x14, TileInfo, A* pathfinding
  explorer.rs          State machine de exploração (5 estados) + atlas stair fallback
  protocol.rs          Skip table ~135 opcodes do servidor
  appearances.rs       Parser de appearances.dat (protobuf → ItemDatabase)
  tile_atlas.rs        Conhecimento compartilhado do mapa (RwLock<HashMap>)
  circuit_breaker.rs   Circuit breaker pra falhas em cascata
  proto/               Geração protobuf (build.rs)
  crypto/
    mod.rs             Adler-32 checksum
    rsa.rs             RSA 1024-bit (chaves OpenTibia hardcoded)
    xtea.rs            XTEA 32 rounds (criptografia simétrica)
  network/
    mod.rs             Re-export
    message.rs         OutputMessage/InputMessage (little-endian)
docker-compose.yml     Setup do banco + login mínimo + bot (Dockerfile = só o bot)
docker/                setup.sh e login-stub.py usados pelo compose
scripts/
  *.sql                Setup de accounts/equip/distribuição no DB do datapack
  *.sh                 Profiling perf/flamegraph (quando rodando bot + Crystal Server no WSL)
data/
  appearances.dat      Tibia 15.30 item metadata (protobuf, 5MB) — NÃO versionado, copiar do Crystal (data/items/) ou do cliente
```

## Protocolo — referência rápida

### Constantes

- **Creature IDs (monstros):** `0x50000001..0x80000000`
- **Creature types:** 0=player, 1=monster, 2=NPC, 3=player_summon, 4=monster_summon
- **Creature icons (desde 15.25):** 5 bytes cada, e duas listas seguidas em `0x61`/`0x62`; `masterId` só acompanha o tipo 3
- **Dano recebido:** scan `"You lose "` no messageType 24
- **Dano dado:** scan `"due to your "` no messageType 23
- **Sequence numbers:** bits 0-30 = seq, bit 31 = zlib flag
- **Pacote wire:** `[u16 blockCount][u32 seqAndFlags][encrypted_data]`
- **Decrypted:** `[u8 paddingSize][payload][padding]` — payload = `data[1..len-paddingSize]`

### Opcodes principais

| Opcode | Dir | Uso |
|--------|-----|-----|
| 0x0A | C→S | Login (bloco RSA 128 bytes) |
| 0x17 | S→C | Login success (player_id) |
| 0x1D | C→S | Ping; o server responde com 0x1E |
| 0x1E | S→C | Pingback. Não responder: o server ecoa todo 0x1D e vira laço |
| 0x1E | C→S | Pong, zera o timeout de 60 s do server |
| 0x1F | S→C | Challenge (timestamp u32 + random u8) |
| 0x64 | S→C | Map description completo (18x14 viewport) |
| 0x65-0x68 | S→C | Map scroll N/E/S/W |
| 0x6A | S→C | Tile add (creature detection) |
| 0x6D | S→C | Creature move (position tracking) |
| 0x84 | C→S | Use rune on creature |
| 0x96 | C→S | Talk (spells, chat) |
| 0xA0 | S→C | Player stats (HP, Mana, Level, Speed) |
| 0xA1 | C→S | Attack creature |
| 0xB4 | S→C | Text message (dano, sistema) |
| 0xB5 | S→C | Walk cancelado pelo servidor |
| 0xBE/0xBF | S→C | Floor change up/down |

## Build & execução


```bash
# Build (Linux nativo no WSL — nunca em /mnt/c/)
cargo build --release

# 200 bots contra Crystal Server local (loopback)
cargo run --release -- 200 \
  --host 127.0.0.1 --game-port 7172 \
  --login-url http://127.0.0.1:7777/login \
  --appearances-dat data/appearances.dat \
  --enable-walk --enable-attack --enable-spell

# Headless (5 minutos, sem TUI)
cargo run --release -- 200 --no-tui --duration 300 \
  --host 127.0.0.1 --game-port 7172 \
  --login-url http://127.0.0.1:7777/login \
  --appearances-dat data/appearances.dat \
  --enable-walk --enable-attack --enable-spell
```

A `--login-url` aponta pro endpoint HTTP que valida accounts. Padrão: 7777 (login server stub). Com um AAC, use a rota de login dele (ex.: `http://127.0.0.1:8082/api/login`).

## Convenções de código

- **Rust idiomático:** snake_case, `Result`/`Option`, propagação com `?`
- **Async:** tokio tasks + `CancellationToken` para shutdown coordenado
- **Métricas:** `AtomicU64` com `Relaxed` ordering (zero contention)
- **Protocolo:** Little-endian, strings `[u16 len][bytes]`
- **Grace period:** 5s após `in_world` antes de qualquer ação
- **Stagger:** `bot_index * login_delay_ms` + burst pattern
- **Backoff:** Exponencial 3s → 30s cap, reset após sessão estável (>30s). Override: `AlreadyLoggedIn` → floor 45s pro server expirar a ghost session
- **RSA:** chaves OpenTibia (P/Q hardcoded em `rsa.rs`), E=65537, bloco 128 bytes
- **XTEA:** delta `0x9E3779B9`, 32 rounds, blocos de 8 bytes
- **Speed formula:** `speedA * ln(speed/2 + speedB) + speedC`

## Regras

### 0. Doc sincronizada com o código

Após qualquer alteração relevante, revisar:

| O que mudou | Documentos a revisar |
|-------------|---------------------|
| Novo módulo ou arquivo `.rs` | [ARCHITECTURE.md](ARCHITECTURE.md), [src/README.md](src/README.md), este arquivo (estrutura) |
| Struct, enum ou tipo alterado | [ARCHITECTURE.md](ARCHITECTURE.md) (seção do módulo) |
| Novo opcode | Este arquivo (tabela de opcodes), [ARCHITECTURE.md](ARCHITECTURE.md) (`protocol.rs`) |
| Nova feature concluída | [PLAN.md](PLAN.md) |
| Flag CLI adicionada/removida | [README.md](README.md), [ARCHITECTURE.md](ARCHITECTURE.md) (`config.rs`) |
| Mudança em crypto (RSA/XTEA) | [src/crypto/README.md](src/crypto/README.md), [ARCHITECTURE.md](ARCHITECTURE.md) |
| Mudança em network/message | [src/network/README.md](src/network/README.md), [ARCHITECTURE.md](ARCHITECTURE.md) |
| Resultado de teste | [PLAN.md](PLAN.md), [README.md](README.md) (resultados) |
| Script SQL | [SETUP.md](SETUP.md), [ARCHITECTURE.md](ARCHITECTURE.md) |
| Mudança no fluxo de dependências | [src/README.md](src/README.md) (grafo) |

### 1. Sempre matar processos antes de novo teste

Bot abre conexões TCP que ficam em TIME_WAIT por minutos após fechar. Múltiplos zumbis saturam o loopback e geram falsos negativos.

```bash
# Listar
ps aux | grep -i nexus-bot-stress

# Matar
pkill -9 -f nexus-bot-stress

# Conexões TCP pendentes pro Crystal Server
ss -tn dst :7172 | wc -l   # esperar cair pra ~0 antes de novo teste
```

### 2. Nunca rodar testes em paralelo

Apenas **UM** teste por vez. Múltiplos saturam loopback e geram falsos positivos de "servidor crashou".

### 3. Diagnóstico de erros: rede vs servidor

| Erro | Causa provável |
|------|---------------|
| `tcp connect: timeout` | Conexões zumbis ou Crystal Server offline |
| `challenge read: early eof` | Crystal Server aceitou TCP mas fechou no handshake (overload do dispatcher) |
| `502 Bad Gateway` | AAC/login backend sem upstream (server crashou) |
| `connection reset` | Server kickou (rate limit / crash) |

**Regra:** se um humano não consegue logar manualmente, é rede local ou rota — não bug do bot.

## Métricas — SRT vs Network Latency

O bot mede dois tempos distintos — **não confundir**:

| Métrica | O que mede | Local | Remoto |
|---------|-----------|-------|--------|
| **SRT** (Server Response Time) | Tempo entre enviar 0x1D e receber 0x1E. Inclui processamento do server. | <50ms | <500ms |
| **Network Latency** | TCP connect time (SYN→SYN-ACK→ACK). Latência pura de rede. | <1ms | 20-100ms |

**SRT alto + Net Latency baixa = server overloaded** (CPU saturada). **Ambos altos = rede.**
