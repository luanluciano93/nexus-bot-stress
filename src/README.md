# src/ — Código Fonte

> **Navegação:** [DEVELOPMENT.md](../DEVELOPMENT.md) (guia principal) | [ARCHITECTURE.md](../ARCHITECTURE.md) (detalhes técnicos) | [PLAN.md](../PLAN.md) (roadmap) | [crypto/README.md](crypto/README.md) | [network/README.md](network/README.md)

### Manutenção deste arquivo
Atualizar sempre que: módulo adicionado/removido, dependência entre módulos mudar, contagem de linhas mudar significativamente, novo fluxo de dados criado. Após alterar, verificar se [ARCHITECTURE.md](../ARCHITECTURE.md) (seção do módulo) e [DEVELOPMENT.md](../DEVELOPMENT.md) (estrutura do projeto) também precisam de atualização.

## Módulos e Dependências

```
main.rs ─────────┬─ config.rs          (CLI → BotConfig)
                 ├─ appearances.rs     (appearances.dat → ItemDatabase)
                 ├─ metrics.rs         (contadores atômicos globais)
                 ├─ tile_atlas.rs      (shared world knowledge, Arc<TileAtlas>)
                 └─ bot.rs             (ciclo de vida do bot)
                      ├─ protocol.rs   (skip table ~135 opcodes)
                      ├─ map.rs        (viewport parse + A*)
                      ├─ explorer.rs   (state machine exploração)
                      │     └─ tile_atlas  (find_nearest_stair fallback)
                      ├─ tile_atlas.rs (merge_local_map_to_atlas writes)
                      ├─ crypto/       (adler32, rsa, xtea)
                      └─ network/      (message read/write)
```

## Responsabilidade de Cada Arquivo

| Arquivo | Linhas | Função |
|---------|--------|--------|
| `main.rs` | ~644 | Entry point, TUI dashboard (ratatui), launch staggered, shutdown graceful, `Arc<TileAtlas>` |
| `config.rs` | ~208 | 45+ flags CLI via clap derive, inclui `--shared-atlas` / `--shared-atlas-stair-radius` |
| `metrics.rs` | ~456 | 30+ contadores AtomicU64 lock-free, SRT, ping RTT, `ErrorCategory` (21 buckets finos) + classificadores de texto |
| `bot.rs` | ~2820 | Login HTTP+TCP, handshake RSA/XTEA com cancellation checkpoints + bounds check, message parser, game_loop unified com potion proativa + hunt zone tracking (`hunt_x/y/z`), `AlreadyLoggedIn` detection, `merge_local_map_to_atlas` (batch), per-bot `local_packets_in` fallback |
| `map.rs` | ~833 | Parse viewport 18x14, TileInfo, A* pathfinding (Chebyshev) com diagonal corner-cutting check, floor iteration |
| `explorer.rs` | ~1520 | State machine (7 estados incl. ReturningToHunt), anti-oscillation, stuck recovery, speed formula (`speed/2`), atlas stair fallback, `find_frontier_target` com buffer reutilizado + top-3 selection, hunt zone navigator via `pick_edge_toward` |
| `protocol.rs` | ~1147 | Skip table para opcodes não-processados (~135 opcodes catalogados) |
| `appearances.rs` | ~130 | Protobuf parser → ItemDatabase, floor change IDs hardcoded |
| `tile_atlas.rs` | ~189 | `TileAtlas` compartilhado (`RwLock<HashMap<(x,y,z), AtlasTile>>`), `write_tiles_batch`, `find_nearest_stair`, feature-gate via flag |

## Fluxo de Dados Principal

1. `main.rs` cria N `TibiaBot` e spawna cada um como tokio task
2. Cada bot executa `run()` → loop de reconexão com backoff
3. `connect_and_run()`: HTTP login → TCP → challenge → RSA → XTEA → in_world
4. Spawna tasks paralelas: message_parser + game_loop + ping_loop + chat_loop
5. `message_parser` lê pacotes TCP, decripta XTEA, itera opcodes:
   - Opcodes conhecidos (0x17, 0xA0, 0xB4, 0x64-0x68, etc.) → processados em bot.rs
   - Demais → delegados a `protocol::skip_opcode()`
6. `game_loop` (unified) roda a cada tick com prioridade: heal > attack > spell > explore
7. Todos os contadores são incrementados via `metrics.rs` (lock-free)

## Convenções

- **Encoding:** Little-endian para todos os valores numéricos
- **Strings:** `[u16 length][bytes]` — formato Tibia
- **Ordering:** `Relaxed` para todos os atomics (throughput sobre consistência)
- **Position packing:** `BotState` usa `AtomicU64` para posição (x/y/z packed), acessado via `get_position()`/`set_position()`/`update_position()`
- **Errors:** `Box<dyn Error + Send + Sync>` — propagação com `?`
- **Async:** tokio tasks com CancellationToken para shutdown coordenado
