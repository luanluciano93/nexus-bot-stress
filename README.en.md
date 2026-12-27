# nexus-bot-stress

[![CI](https://github.com/luanluciano93/nexus-bot-stress/actions/workflows/ci.yml/badge.svg)](https://github.com/luanluciano93/nexus-bot-stress/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/luanluciano93/nexus-bot-stress?sort=semver)](https://github.com/luanluciano93/nexus-bot-stress/releases/latest)
[![License: GPL v3](https://img.shields.io/badge/license-GPLv3-blue.svg)](LICENSE)
[![Rust 1.95+](https://img.shields.io/badge/rust-1.95%2B-orange.svg)](https://www.rust-lang.org)
[![Downloads](https://img.shields.io/github/downloads/luanluciano93/nexus-bot-stress/total)](https://github.com/luanluciano93/nexus-bot-stress/releases)
[![Docker](https://img.shields.io/badge/docker-ghcr.io-blue?logo=docker)](https://github.com/luanluciano93/nexus-bot-stress/pkgs/container/nexus-bot-stress)

[Português](README.md) | **English**

High-performance load tester for [Crystal Server](https://github.com/zimbadev/crystalserver) (Tibia protocol 15.30), written in Rust + tokio. Thousands of lightweight bots authenticate over HTTP, connect over TCP, complete the encrypted handshake (RSA + XTEA) and play the game with configurable behaviors, so you can find out how your server behaves under real player load before your players do.

> ⚠️ **Responsible use:** this tool generates real load (thousands of connections). Only run it against servers you operate or have explicit permission to test. Running it against third-party servers without permission may constitute a denial-of-service attack.

## Features

- **Full protocol** — RSA 1024-bit login, 32-round XTEA, zlib, sequence numbers, ~135 opcodes
- **Configurable behaviors** — exploration, combat, spells, auto-heal, potions, realistic chat, runes, buffs
- **Smart exploration** — A* pathfinding, anti-oscillation state machine, stuck recovery, stairs/teleports
- **Shared TileAtlas** — bots reuse map knowledge observed by other bots
- **Combat** — creature detection, chase-to-melee, target stickiness, auto-heal
- **Live TUI dashboard** — connections, bandwidth, actions/s, combat, ping, CPU/RAM (ratatui)
- **Resilient connections** — exponential-backoff reconnect, staggered/burst logins, circuit breaker
- **Lock-free metrics** — `AtomicU64` counters, zero contention across thousands of tasks
- **Spectator convergence** — park N bots on one tile to stress the server's O(N²) broadcast path

## Quick start

### Download

Grab a prebuilt binary from the [releases page](https://github.com/luanluciano93/nexus-bot-stress/releases/latest): Linux x86_64 and ARM64 (static musl builds that run on any distro, plus a glibc build), Windows x86_64, and macOS (Apple Silicon and Intel). Each package ships the executable, the SQL setup scripts and a `.sha256` checksum.

### Docker

Multi-arch image (amd64/arm64) published on every release:

```bash
docker run --rm -it --network host   -v "$PWD/data:/data"   ghcr.io/luanluciano93/nexus-bot-stress:latest 200   --host 127.0.0.1 --game-port 7172   --login-url http://127.0.0.1:7777/login   --appearances-dat /data/appearances.dat   --enable-walk --enable-attack --enable-spell
```

Mount the folder holding your `appearances.dat` at `/data`. `-it` is needed for the dashboard (drop it with `--no-tui`). On Docker Desktop, use `--host host.docker.internal` instead of `--network host`. Tags: `latest`, an exact version (`1.1.0`) or a series (`1.1`). To build from source: `docker build -t nexus-bot-stress .`

### Docker Compose

[`docker-compose.yml`](docker-compose.yml) does the whole setup: it creates the accounts and characters, equips them, spreads them over the map, starts a minimal HTTP login and runs the bots. Start Crystal Server with its own compose first (`docker compose up -d database server` in its `docker/` folder, after copying `.env.dist` to `.env`). Then, from this repository:

```bash
docker compose build
docker compose run --rm bot
docker compose down
```

Defaults: 5 bots for 2 minutes on the `data-global` map, with Crystal Server cloned at `../crystalserver`. Copy `.env.example` to `.env` to change them, or to target a server running outside Docker. Use it on test servers only: every run resets the `StressBot N` characters.

Crystal disconnects clients above `maxPacketsPerSecond` (25 by default, in `config.lua`). With default flags each bot stays below it (peak of 19 packets in 1 s in our tests). Raise the limit before using `--attack-resend-ms 0`, which peaked at 28.

### Requirements

- `appearances.dat` for Tibia 15.30 — **not distributed here** (proprietary client file). Copy `data/items/appearances.dat` from your Crystal Server folder, or `<client>/assets/appearances-*.dat` from a 15.30 client, to `data/appearances.dat`
- A running Crystal Server (protocol 15.30 — it rejects any other client version) and an HTTP login endpoint (your AAC or a local stub)
- Bot accounts created in the server database (see [SETUP.md](SETUP.md), in Portuguese, and the SQL files in `scripts/`)
- To build from source: Rust 1.95+ ([rustup](https://rustup.rs)) and `protoc` (`sudo apt install protobuf-compiler`)

### Build from source

```bash
cargo build --release
```

### Run

```bash
# 200 bots against a local server, with the live dashboard
nexus-bot-stress 200 \
  --host 127.0.0.1 --game-port 7172 \
  --login-url http://127.0.0.1:7777/login \
  --appearances-dat data/appearances.dat \
  --enable-walk --enable-attack --enable-spell

# Headless, 5 minutes
nexus-bot-stress 200 --no-tui --duration 300 \
  --host 127.0.0.1 --game-port 7172 \
  --login-url http://127.0.0.1:7777/login \
  --appearances-dat data/appearances.dat \
  --enable-walk --enable-attack --enable-spell
```

(From source, replace `nexus-bot-stress` with `cargo run --release --`.)

Run `nexus-bot-stress --help` for all 45+ flags. The full flag reference (accounts, timing, combat, chat, runes, buffs, potions, spectators, atlas) is in the [Portuguese README](README.md#configuração).

### Most used flags

| Flag | Default | Description |
|------|---------|-------------|
| `<BOT_COUNT>` | 1000 | Number of bots |
| `--host` / `--game-port` | 127.0.0.1 / 7172 | Game server address |
| `--login-url` | (required) | HTTP login endpoint |
| `--email-domain` / `--password` | stressbot.com / test1234 | Bot accounts (`0001@domain`, `0002@domain`, …) |
| `--login-delay-ms` / `--burst-size` / `--burst-pause-ms` | 15 / 20 / 300 | Login ramp-up |
| `--enable-walk` / `--enable-attack` / `--enable-spell` | false / true / true | Main behaviors |
| `--enable-chat` / `--enable-rune-use` / `--enable-buffs` | false | Extra behaviors |
| `--attack-resend-ms` | 1000 | How often the attack packet is resent for an unchanged target (`0` = every combat pass, ~100 ms) |
| `--spectators` / `--spectate-tile` | 0 / "" | Spectator-convergence mode |
| `--no-tui` / `--duration` | false / 0 | Headless mode / run time in seconds |

## How it works

```
HTTP POST /login ──► Login backend (AAC or stub)
       │                 │
       │            session_key + characters
       ▼
TCP connect ──────► Game server (port 7172)
       │
  1. Server sends challenge (0x1F: timestamp + random)
  2. Bot sends login (0x0A: RSA block carrying the XTEA key)
  3. All traffic encrypted with XTEA
  4. Bot runs its game loop (heal → attack → spell → explore)
```

Each bot is a lightweight tokio task. Technical details (in Portuguese): [ARCHITECTURE.md](ARCHITECTURE.md), [DEVELOPMENT.md](DEVELOPMENT.md).

## Contributing

Contributions are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md) and the [changelog](CHANGELOG.md). Issues and PRs in English or Portuguese are fine.

## License

[GNU General Public License v3.0](LICENSE).

Tibia is a registered trademark of CipSoft GmbH. This project is not affiliated with CipSoft and does not distribute any client files.
