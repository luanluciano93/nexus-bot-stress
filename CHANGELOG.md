# Changelog

Todas as mudanças relevantes deste projeto são documentadas aqui.
O formato segue [Keep a Changelog](https://keepachangelog.com/pt-BR/1.1.0/) e o projeto usa [Versionamento Semântico](https://semver.org/lang/pt-BR/).
As novas versões são geradas automaticamente pelo [release-plz](https://release-plz.dev) a partir das mensagens de commit.## [2.0.0](https://github.com/luanluciano93/nexus-bot-stress/compare/v1.1.0...v2.0.0) - 2026-12-28

### Adicionado

- [**incompatível**] Trocar Canary pelo Crystal Server (protocolo 15.30) ([#21](https://github.com/luanluciano93/nexus-bot-stress/pull/21))
- Docker-compose para preparar o banco e rodar os bots ([#22](https://github.com/luanluciano93/nexus-bot-stress/pull/22))

### Dependências

- *(deps)* Bump the actions group with 4 updates ([#16](https://github.com/luanluciano93/nexus-bot-stress/pull/16))
- *(deps)* Atualizar prost/prost-build 0.14, num-bigint 0.5 e sysinfo 0.38 ([#17](https://github.com/luanluciano93/nexus-bot-stress/pull/17))
- *(deps)* MSRV 1.95, sysinfo 0.40 e reqwest 0.13 ([#18](https://github.com/luanluciano93/nexus-bot-stress/pull/18))

## [1.1.0](https://github.com/luanluciano93/nexus-bot-stress/compare/v1.0.1...v1.1.0) - 2026-12-07

### Adicionado

- Imagem Docker multi-arch e binários para Linux ARM64, Linux estático e macOS Intel ([#10](https://github.com/luanluciano93/nexus-bot-stress/pull/10))

## [1.0.1] - 2026-12-06

### Adicionado

- Flag `--version` (`-V`)

### Alterado

- Dependências atualizadas: `ratatui` 0.30, `crossterm` 0.29, `rand` 0.10 e `console-subscriber` 0.5
- Removidas dependências não usadas (`rsa`, `num-traits`, `serde`); o RSA do login já era implementado com `num-bigint`. Isso elimina o alerta de segurança RUSTSEC-2023-0071 do crate `rsa`
- A versão exibida no banner e no dashboard agora vem do `Cargo.toml`

### Corrigido

- Notas do release agora são extraídas corretamente do CHANGELOG
- CI: job de versão mínima do Rust (MSRV 1.88) não é mais quebrado pelo Dependabot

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

[1.0.1]: https://github.com/luanluciano93/nexus-bot-stress/compare/v1.0.0...v1.0.1
[1.0.0]: https://github.com/luanluciano93/nexus-bot-stress/releases/tag/v1.0.0
