# nexus-bot-stress

[![CI](https://github.com/luanluciano93/nexus-bot-stress/actions/workflows/ci.yml/badge.svg)](https://github.com/luanluciano93/nexus-bot-stress/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/luanluciano93/nexus-bot-stress?sort=semver)](https://github.com/luanluciano93/nexus-bot-stress/releases/latest)
[![License: GPL v3](https://img.shields.io/badge/license-GPLv3-blue.svg)](LICENSE)
[![Rust 1.95+](https://img.shields.io/badge/rust-1.95%2B-orange.svg)](https://www.rust-lang.org)
[![Downloads](https://img.shields.io/github/downloads/luanluciano93/nexus-bot-stress/total)](https://github.com/luanluciano93/nexus-bot-stress/releases)
[![Docker](https://img.shields.io/badge/docker-ghcr.io-blue?logo=docker)](https://github.com/luanluciano93/nexus-bot-stress/pkgs/container/nexus-bot-stress)

**Português** | [English](README.en.md)

Stress test de alta performance para servidores [Crystal Server](https://github.com/zimbadev/crystalserver) (protocolo Tibia 15.30). Rust + tokio async — bots leves autenticam via HTTP, conectam via TCP, completam handshake criptografado (RSA + XTEA) e executam behaviors configuráveis no jogo.

Testado no Linux (incluindo WSL2 Ubuntu 24.04) contra servidores locais (loopback 127.0.0.1) ou remotos.

> ⚠️ **Uso responsável:** esta ferramenta gera carga real (milhares de conexões). Use apenas contra servidores que você mesmo opera ou para os quais tem autorização explícita. Rodar contra servidores de terceiros sem permissão pode configurar ataque de negação de serviço.

## Features

- **Protocolo completo** — RSA 1024-bit login, XTEA 32-round, zlib, sequence numbers, ~135 opcodes
- **Behaviors configuráveis** — exploração, combate, spells, heal automático, potions, chat realista, runas, buffs
- **Exploração inteligente** — A* pathfinding, state machine anti-oscilação, stuck recovery, escadas/teleports
- **TileAtlas compartilhado** — bots leem mapa observado por outros bots (Arc<RwLock<HashMap>>)
- **Combate** — creature detection (0x6A/0x6D), chase-to-melee, target stickiness, auto-heal
- **Dashboard TUI** — ratatui em tempo real (conexões, banda, ações/s, combate, CPU/RAM)
- **Conexões resilientes** — auto-reconnect com backoff exponencial, login staggered, burst control, circuit breaker
- **Métricas lock-free** — `AtomicU64` para zero contention entre milhares de tasks
- **Spectator-convergence** — N bots num único tile pra exercitar broadcast O(N²) do server

## Quick start

### Requisitos

- Rust 1.95+ (stable) — instale via [rustup](https://rustup.rs)
- `protoc` (Protocol Buffers compiler) — usado pelo `build.rs` (`sudo apt install protobuf-compiler`)
- `appearances.dat` do Tibia 15.30 — **não é distribuído neste repo** (arquivo proprietário do cliente). Copie `data/items/appearances.dat` da sua pasta do Crystal Server, ou `<cliente>/assets/appearances-*.dat` do cliente 15.30, para `data/appearances.dat`
- Um Crystal Server rodando (protocolo 15.30 — ele recusa qualquer outra versão de cliente) + um endpoint HTTP de login
- Contas bot pré-criadas no DB do datapack (ver [SETUP.md](SETUP.md))

### Download

Baixe o binário pronto na [página de releases](https://github.com/luanluciano93/nexus-bot-stress/releases/latest):

| Sistema | Arquivo |
|---------|---------|
| Linux x86_64 (estático, qualquer distro) | `nexus-bot-stress-<versão>-x86_64-unknown-linux-musl.tar.gz` |
| Linux ARM64 (estático: Raspberry Pi 4/5, Graviton, Ampere) | `nexus-bot-stress-<versão>-aarch64-unknown-linux-musl.tar.gz` |
| Linux x86_64 (glibc) | `nexus-bot-stress-<versão>-x86_64-unknown-linux-gnu.tar.gz` |
| Windows x86_64 | `nexus-bot-stress-<versão>-x86_64-pc-windows-msvc.zip` |
| macOS Apple Silicon | `nexus-bot-stress-<versão>-aarch64-apple-darwin.tar.gz` |
| macOS Intel | `nexus-bot-stress-<versão>-x86_64-apple-darwin.tar.gz` |

Cada pacote traz o executável, os scripts SQL de setup e um arquivo `.sha256` para conferir a integridade. Para usar o binário você só precisa do `appearances.dat` e de um servidor; Rust e `protoc` são necessários apenas para compilar.

### Docker

Imagem multi-arquitetura (amd64 e arm64) publicada a cada release:

```bash
docker run --rm -it --network host   -v "$PWD/data:/data"   ghcr.io/luanluciano93/nexus-bot-stress:latest 200   --host 127.0.0.1 --game-port 7172   --login-url http://127.0.0.1:7777/login   --appearances-dat /data/appearances.dat   --enable-walk --enable-attack --enable-spell
```

- `-v "$PWD/data:/data"` monta a pasta com o seu `appearances.dat`
- `--network host` deixa o container acessar um servidor rodando na própria máquina (no Docker Desktop, use `--host host.docker.internal` no lugar)
- `-it` é necessário para o dashboard; em modo `--no-tui` pode ser omitido
- Tags: `latest`, a versão exata (`1.1.0`) ou a série (`1.1`)

Para compilar a imagem a partir do código: `docker build -t nexus-bot-stress .`

### Docker Compose

O [`docker-compose.yml`](docker-compose.yml) faz o setup inteiro: cria as contas e os personagens, equipa, distribui os bots no mapa, sobe um login HTTP mínimo e roda o teste. Funciona no Windows, Linux e macOS sem instalar Rust, e usa o `appearances.dat` da própria pasta do Crystal Server.

1. Suba o Crystal Server pelo compose dele (na primeira vez ele compila, e demora):

   ```bash
   cd ../crystalserver/docker
   cp .env.dist .env
   docker compose up -d database server
   ```

2. Na pasta deste repo (o setup espera o banco e o servidor ficarem prontos):

   ```bash
   docker compose build
   docker compose run --rm bot
   docker compose down
   ```

O padrão são 5 bots por 2 minutos, no mapa `data-global`, com o Crystal clonado em `../crystalserver`. Para mudar, copie `.env.example` para `.env`:

| Variável | Default | Uso |
|----------|---------|-----|
| `CRYSTAL_DIR` | `../crystalserver` | Pasta do repositório do Crystal Server |
| `BOT_COUNT` / `BOT_DURATION` | `5` / `120` | Quantidade de bots e duração em segundos |
| `BOT_MAP` | `global` | Onde os bots nascem: `global`, `crystal`, `baiak` ou `temple`. Precisa bater com o mapa do servidor |
| `BOT_ARGS` | `--no-tui --enable-walk --enable-attack --enable-spell --login-delay-ms 600 --burst-size 1 --burst-pause-ms 0` | Flags do bot. Tire o `--no-tui` para ver o dashboard. Mantenha mais de 500 ms entre logins: o Crystal bloqueia por 3 s o IP que conecta mais rápido |
| `LOGIN_URL` | login mínimo do compose | Endpoint do seu login server ou AAC, se quiser testá-lo também |
| `CRYSTAL_NETWORK`, `SERVER_HOST`, `DB_HOST` | rede do compose do Crystal | Para servidor fora do Docker; exemplos no `.env.example` |

O setup roda a cada execução e só altera contas `NNNN@stressbot.com` e personagens `StressBot N`: nível, itens e posição voltam ao inicial. Use apenas em servidor de teste.

O Crystal desconecta quem passa de `maxPacketsPerSecond` (padrão 25, no `config.lua`), com `exceeding packet per second limit` no log. Com as flags padrão, cada bot fica abaixo disso: nos testes, o pico foi de 19 pacotes em 1 s. Para gerar mais carga por bot, com `--attack-resend-ms 0` (pico de 28) ou `--stress-spectators-interval-ms` baixo, aumente antes esse limite e reinicie o servidor.

### Build a partir do código

```bash
cargo build --release
```

### Executar

```bash
# Loopback (servidor local + login stub na 7777)
cargo run --release -- 200 \
  --host 127.0.0.1 --game-port 7172 \
  --login-url http://127.0.0.1:7777/login \
  --appearances-dat data/appearances.dat \
  --enable-walk --enable-attack --enable-spell

# Headless (5 minutos)
cargo run --release -- 200 --no-tui --duration 300 \
  --host 127.0.0.1 --game-port 7172 \
  --login-url http://127.0.0.1:7777/login \
  --appearances-dat data/appearances.dat \
  --enable-walk --enable-attack --enable-spell
```

Se você usa um AAC com endpoint de login próprio, aponte `--login-url` para ele (ex.: `http://127.0.0.1:8082/api/login`).

## Arquitetura

```
HTTP POST /login ──► Login backend (AAC ou stub, porta 7777/8082)
       │                 │
       │            session_key + characters
       ▼
TCP connect ──────► Crystal Server (porta 7172)
       │
  1. Server envia Challenge (0x1F: timestamp + random)
  2. Bot envia Login (0x0A: bloco RSA com XTEA key)
  3. Tráfego bidirecional encriptado com XTEA
  4. Bot executa game_loop (heal → attack → spell → explore)
```

Cada bot roda como tokio task leve. HTTP client com connection pooling, métricas atômicas lock-free, TileAtlas opcional Arc<RwLock> compartilhado entre bots.

### Estrutura

```
src/
  main.rs              Entry point + TUI dashboard (ratatui), Arc<TileAtlas>
  config.rs            45+ flags CLI (clap derive)
  metrics.rs           30+ contadores atômicos lock-free
  bot.rs               HTTP → TCP → RSA/XTEA → behaviors
  map.rs               Viewport 18x14, TileInfo, A* pathfinding
  explorer.rs          State machine de exploração (5 estados)
  protocol.rs          Skip table ~135 opcodes
  appearances.rs       Parser appearances.dat (protobuf)
  tile_atlas.rs        Mapa compartilhado entre bots
  circuit_breaker.rs   Falhas em cascata
  crypto/              Adler-32, RSA 1024-bit, XTEA 32 rounds
  network/             OutputMessage/InputMessage (little-endian)
docker-compose.yml     Setup do banco + login mínimo + bot
docker/                setup.sh e login-stub.py usados pelo compose
scripts/
  *.sql                Setup de accounts/equip/distribuição no DB do datapack
  *.sh                 Profiling perf/flamegraph do Crystal Server sob carga
docs/
  CRYSTAL_PERF_ANALYSIS.md  Metodologia perf/flamegraph
data/
  appearances.dat      Tibia 15.30 (não versionado)
```

Detalhes técnicos em [ARCHITECTURE.md](ARCHITECTURE.md). Protocolo, convenções e regras de teste em [DEVELOPMENT.md](DEVELOPMENT.md).

## Configuração

### Servidor

| Flag | Default | Descrição |
|------|---------|-----------|
| `<BOT_COUNT>` | 1000 | Número de bots |
| `--host` | 127.0.0.1 | Host do game server |
| `--game-port` | 7172 | Porta do game server |
| `--login-url` | (obrigatório) | URL HTTP do login (AAC ou stub) |
| `--appearances-dat` | — | Path para `appearances.dat` |

### Contas

| Flag | Default | Descrição |
|------|---------|-----------|
| `--email-domain` | stressbot.com | Domínio das contas (formato: `0001@domain`) |
| `--password` | test1234 | Senha das contas |
| `--account-width` | 4 | Zero-padding do número da conta |

### Behaviors

| Flag | Default | Descrição |
|------|---------|-----------|
| `--enable-walk` | false | Exploração (A*, escadas, teleports) |
| `--enable-attack` | true | Auto-attack em monstros detectados |
| `--enable-spell` | true | Cast de spells (area + single) |
| `--enable-heal` | true | Auto-heal quando HP baixo |
| `--enable-potions` | true | Uso de potions |
| `--enable-chase` | true | Chase (caminhar até o alvo) |
| `--enable-explore` | true | Exploração sistemática |
| `--enable-chat` | false | Mensagens periódicas (ver Chat realista) |
| `--enable-rune-use` | false | Uso de runa em combate (ver Runas) |
| `--enable-buffs` | false | Ciclo de buff spells (ver Buffs) |

### Timing

| Flag | Default | Descrição |
|------|---------|-----------|
| `--login-delay-ms` | 15 | Delay entre logins individuais |
| `--burst-size` | 20 | Bots por burst de login |
| `--burst-pause-ms` | 300 | Pausa entre bursts |
| `--walk-interval-ms` | 2500 | Intervalo de walk (fallback) |
| `--spell-interval-ms` | 8000 | Intervalo de cast de spell |
| `--attack-scan-interval-ms` | 1500 | Intervalo de scan de ataque |
| `--attack-resend-ms` | 1000 | Reenvio do ataque (0xA1) com o alvo inalterado. Alvo novo é atacado na hora. `0` = a cada passada de combate (~100 ms) |
| `--walk-confirm-timeout-ms` | 600 | Tempo sem resposta do servidor até repetir o mesmo passo de perseguição |
| `--heal-interval-ms` | 2000 | Intervalo de check de heal |

### Combate

| Flag | Default | Descrição |
|------|---------|-----------|
| `--heal-spell` | exura ico | Spell de cura |
| `--attack-spell` | exori gran | Spell de combate (single bot ou fallback do pool) |
| `--attack-spell-pool` | "" | CSV de spells de combate; bots fazem round-robin (`bot_index % len`). Vazio = todos usam `--attack-spell` |
| `--spell-text` | exori mas | Spell de área |
| `--heal-threshold` | 80 | HP% para trigger de heal |
| `--mana-threshold` | 40 | Mana% para trigger de mana potion |
| `--fight-mode` | 1 | 1=Offensive, 2=Balanced, 3=Defensive |
| `--safe-fight` | true | Safe fight mode |
| `--chase-range` | 12 | Range máximo de chase (tiles) |

### Chat realista (60/30/10)

Quando `--enable-chat=true` o bot fala periodicamente. Em `--chat-pool realistic` ele puxa de um pool com **60% mensagens não-spell**, **30% strings que começam com letra de spell mas não casam** (miss no scan do bucket), e **10% spells reais espalhadas em 26 buckets de primeiro caractere**. Exercita `Game::playerSaySpell → getInstantSpell` do Crystal Server — útil para medir, por exemplo, um índice de spells por primeiro caractere.

| Flag | Default | Descrição |
|------|---------|-----------|
| `--enable-chat` | false | Habilita o loop de chat |
| `--chat-interval-ms` | 8000 | Intervalo entre mensagens (jitter ±20%) |
| `--chat-pool` | static | `static` = string fixa (A/B). `realistic` = pool 60/30/10 |

Métricas: `chats_nonspell`, `chats_letter_miss`, `chats_real_spell` (somam = `chats`).

### Runas (USE_ON_CREATURE 0x84)

Bots Knight em combate podem usar runas (sd / uh / hmm / gfb) periodicamente no alvo atual. Exercita `Spells::getRuneSpellByName` no servidor. Pré-requisito: rodar [`scripts/setup_runes.sql`](scripts/setup_runes.sql) para colocar 2000 runas no inventário de cada bot.

| Flag | Default | Descrição |
|------|---------|-----------|
| `--enable-rune-use` | false | Habilita uso de runa em combate |
| `--rune-id` | 3155 | Sprite ID. 3155=sd, 3160=uh, 3198=hmm, 3191=gfb, 3161=avalanche |
| `--rune-interval-ms` | 4000 | Cooldown entre runas |

Métrica: `runes_used`.

### Buffs (Knight)

Cycle de spells de buff que populam `Creature::conditions` com tipos diversos (CONDITION_ATTRIBUTES, CONDITION_MAGICSHIELD, CONDITION_REGENERATION). Exercita `Creature::hasCondition`.

| Flag | Default | Descrição |
|------|---------|-----------|
| `--enable-buffs` | false | Habilita o cycle de buffs |
| `--buff-pool` | "utito tempo,utamo vita,utura mas sio" | CSV de spells |
| `--buff-interval-ms` | 60000 | Intervalo entre buffs |

Métrica: `buffs_cast`.

### Potions

| Flag | Default | Descrição |
|------|---------|-----------|
| `--health-potion-id` | 23375 | Client sprite ID (Supreme Health Potion) |
| `--mana-potion-id` | 237 | Client sprite ID (Strong Mana Potion) |
| `--potion-hp-threshold` | 50 | HP% para beber health potion |
| `--potion-mana-threshold` | 40 | Mana% para beber mana potion |
| `--potion-cooldown-ms` | 1000 | Cooldown mínimo entre potions |

### Spectate-convergence (broadcast N²)

Estressa o broadcast do engine parqueando N bots num único tile — cada pacote de combate é multiplexado para todos os spectators. Counters `spectator_*` crescem como `O(spectators × eventos de combate)`.

| Flag | Default | Descrição |
|------|---------|-----------|
| `--spectators` | 0 | Quantos bots (índices 1..=N) entram em modo spectator |
| `--spectate-tile` | "" | Tile alvo formato `"x,y,z"`. Vazio = spawn natural |
| `--spectator-idle-ms` | 30000 | Cadência (ms) do nudge ±1 tile (anti-AFK) |

Exemplo — 50 spectators + 150 combatentes (troque `X,Y,Z` por um tile do seu mapa):

```bash
cargo run --release -- 200 \
  --host 127.0.0.1 --game-port 7172 \
  --login-url http://127.0.0.1:7777/login \
  --appearances-dat data/appearances.dat \
  --spectators 50 --spectate-tile "X,Y,Z" --spectator-idle-ms 30000 \
  --enable-walk --enable-attack --enable-spell \
  --login-delay-ms 500 --burst-size 5 --burst-pause-ms 1000 \
  --no-tui --duration 300
```

### Exploração compartilhada (TileAtlas)

| Flag | Default | Descrição |
|------|---------|-----------|
| `--shared-atlas` | true | Habilita o `TileAtlas` compartilhado entre bots. `--shared-atlas=false` volta ao comportamento per-bot pra A/B |
| `--shared-atlas-stair-radius` | 60 | Raio (tiles) para busca de escada no atlas quando o viewport local não tem nenhuma |

### Outros

| Flag | Default | Descrição |
|------|---------|-----------|
| `--no-tui` | false | Modo headless (sem dashboard) |
| `--duration` | 0 | Duração em segundos (0 = ilimitado) |
| `--reconnect` | true | Auto-reconnect ao desconectar |
| `--dashboard-interval-ms` | 1000 | Refresh do dashboard (ms) |

## Dashboard

TUI (ratatui + crossterm) com métricas em tempo real:

- **Status:** In-World / Logged / Target, Disconnects, Reconnects
- **Network:** Bandwidth (KB/s), Packets In/Out, Actions/s/Bot
- **Vitals:** HP%/Mana% médios
- **Engagement:** % atacando, % recebendo dano
- **Combat:** Attacks, Spells, Heals, Potions, Chase Walks
- **Ping RTT:** Avg, Last, Max (ms)
- **Tracking:** Monsters rastreados, CPU%, RAM
- **Exploration:** Tiles parsed, A* success%, Floor changes, Max distance

Controles: `q` ou `Esc` para sair, `Ctrl+C` para shutdown graceful.

## Scripts auxiliares

Os scripts em `scripts/` (setup de DB, distribuição de bots, profiling) podem ser ajustados por variáveis de ambiente:

| Variável | Default | Uso |
|----------|---------|-----|
| `PROJECTS_ROOT` | `$HOME/projects` | Pasta que contém este repo |
| `SERVER_SRC` | `$HOME/projects/crystalserver` | Código-fonte do Crystal Server (scripts de profiling) |
| `DATAPACK_DIR` | `$HOME/projects/crystalserver` | Pasta que contém os datapacks (`data-crystal` / `data-global`) |
| `DB_USER` / `DB_PASS` / `DB_NAME` | `crystalserver` | Credenciais e banco do MySQL local (os mesmos valores do `docker/.env.dist` do Crystal; o `config.lua.dist` usa `root` / `root`) |
| `DB_HOST` / `DB_PORT` | socket local / `3306` | Banco remoto ou em container (`distribute_bots_random.sh` e `distribute_bots_global.sh`) |
| `LOGIN_PROC` | `login` | Nome do processo do login server (`server_profile.sh`) |

## Roadmap

Ver [PLAN.md](PLAN.md).

## Contribuindo

Contribuições são bem-vindas! Veja o [CONTRIBUTING.md](CONTRIBUTING.md) e o [histórico de mudanças](CHANGELOG.md).

## Licença

Distribuído sob a [GNU General Public License v3.0](LICENSE).

Tibia é marca registrada da CipSoft GmbH. Este projeto não é afiliado à CipSoft e não distribui nenhum arquivo do cliente.
