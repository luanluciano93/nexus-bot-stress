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
5. Escreva as mensagens de commit no formato abaixo: o [CHANGELOG.md](CHANGELOG.md) é gerado a partir delas.
6. Abra o PR. O CI roda formatação, clippy e testes em Linux, Windows e macOS.

## Ambiente

- Rust 1.88+ e `protoc` (ver [README](README.md#requisitos))
- Um servidor Canary local para testar de ponta a ponta (ver [SETUP.md](SETUP.md))
- Convenções de código, protocolo e regras de teste: [DEVELOPMENT.md](DEVELOPMENT.md)

## Commits e releases

Use [Conventional Commits](https://www.conventionalcommits.org/pt-br/v1.0.0/): mensagens curtas, no imperativo, com prefixo.

| Prefixo | Entra no CHANGELOG como | Dispara release |
|---------|-------------------------|-----------------|
| `feat:` | Adicionado | sim (versão minor) |
| `fix:` | Corrigido | sim (patch) |
| `perf:` | Performance | sim (patch) |
| `refactor:` | Alterado | sim (patch) |
| `chore(deps):` | Dependências | não |
| `docs:` | Documentação | não |
| `ci:`, `test:`, `style:`, `chore:` | (não aparece) | não |

Uma mudança incompatível usa `!` (ex.: `feat!: remove a flag --x`) e gera versão major.

Os releases são automáticos: a cada merge na `main`, o [release-plz](https://release-plz.dev) mantém aberto um PR `chore: release vX.Y.Z` com a versão e o CHANGELOG atualizados. Ao mergear esse PR, a tag, o GitHub Release e os binários são publicados.

## Uso responsável

Não serão aceitas contribuições cujo objetivo seja atacar servidores de terceiros, burlar proteções anti-bot ou evadir detecção. O projeto é uma ferramenta de teste de carga para servidores que você opera.
