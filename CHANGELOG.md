# Changelog

Todas as mudanças relevantes deste projeto são documentadas aqui.
O formato segue [Keep a Changelog](https://keepachangelog.com/pt-BR/1.1.0/) e o projeto usa [Versionamento Semântico](https://semver.org/lang/pt-BR/).

## [Não lançado]

## [1.0.0] - 2026-12-06

Primeiro release público.

### Funcionalidades

- Protocolo Tibia 15.23 completo: login HTTP, handshake RSA 1024-bit, XTEA 32 rounds, zlib, sequence numbers, ~135 opcodes
- Behaviors configuráveis: exploração (A*, escadas, teleports), combate com chase, spells, auto-heal, potions, runas, buffs
- Chat realista (pool 60/30/10) para exercitar o parser de spells do servidor
- Modo spectator-convergence: N bots num único tile para estressar broadcast O(N²)
- TileAtlas compartilhado entre bots
- Dashboard TUI em tempo real (ratatui) e modo headless
- Conexões resilientes: reconnect com backoff exponencial, login em bursts, circuit breaker
- Métricas lock-free com contadores atômicos
- Scripts SQL de setup de contas, equipamento, potions e runas
- Binários pré-compilados para Linux x86_64, Windows x86_64 e macOS (Apple Silicon)

[Não lançado]: https://github.com/luanluciano93/nexus-bot-stress/compare/v1.0.0...HEAD
[1.0.0]: https://github.com/luanluciano93/nexus-bot-stress/releases/tag/v1.0.0
