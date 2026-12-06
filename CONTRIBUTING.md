# Contribuindo

Contribuições são bem-vindas: correções, novos behaviors, opcodes, métricas e documentação.

## Fluxo

1. Abra uma issue descrevendo o bug ou a ideia (para mudanças pequenas, pode ir direto ao PR).
2. Faça um fork e crie uma branch: `git checkout -b feat/minha-feature`.
3. Rode as verificações locais:
   ```bash
   cargo fmt --all
   cargo clippy --all-targets
   cargo test
   ```
4. Atualize a documentação se mudou flag CLI ou comportamento (README, [DEVELOPMENT.md](DEVELOPMENT.md), [ARCHITECTURE.md](ARCHITECTURE.md)).
5. Adicione uma linha em `## [Não lançado]` no [CHANGELOG.md](CHANGELOG.md).
6. Abra o PR. O CI roda formatação, clippy e testes em Linux, Windows e macOS.

## Ambiente

- Rust 1.88+ e `protoc` (ver [README](README.md#requisitos))
- Um servidor Canary local para testar de ponta a ponta (ver [SETUP.md](SETUP.md))
- Convenções de código, protocolo e regras de teste: [DEVELOPMENT.md](DEVELOPMENT.md)

## Commits

Mensagens curtas e no imperativo, com prefixo quando fizer sentido: `feat:`, `fix:`, `perf:`, `docs:`, `refactor:`, `test:`, `ci:`.

## Uso responsável

Não serão aceitas contribuições cujo objetivo seja atacar servidores de terceiros, burlar proteções anti-bot ou evadir detecção. O projeto é uma ferramenta de teste de carga para servidores que você opera.
