# Arquitetura — Nexus Bot Stress

> **Navegação:** [DEVELOPMENT.md](DEVELOPMENT.md) (guia principal) | [PLAN.md](PLAN.md) (roadmap) | [src/README.md](src/README.md) (módulos) | [src/crypto/README.md](src/crypto/README.md) | [src/network/README.md](src/network/README.md)

Documentação técnica detalhada de cada módulo do projeto. Para uso interno durante desenvolvimento.

### Manutenção deste arquivo
Atualizar sempre que: struct/enum/tipo for alterado, módulo adicionado/removido, fluxo de dados mudar, flag CLI adicionada em `config.rs`, script SQL modificado. Após alterar, verificar se [DEVELOPMENT.md](DEVELOPMENT.md) (estrutura do projeto) e [src/README.md](src/README.md) (grafo de dependências) também precisam de atualização.

---

## Visão Geral do Fluxo

```
main.rs
  ├─ config.rs        (CLI args → BotConfig)
  ├─ appearances.rs   (appearances.dat → ItemDatabase)
  ├─ metrics.rs       (contadores atômicos globais)
  │
  └─ bot.rs (N instâncias em paralelo)
       ├─ HTTP login → session_key + character_name
       ├─ TCP connect → challenge (0x1F)
       ├─ RSA login (0x0A) → XTEA handshake
       ├─ Login success (0x17) → in_world
       │
       ├─ Task: message_parser
       │    ├─ protocol.rs  (skip ~135 opcodes)
       │    ├─ map.rs        (parse 0x64/0x65-0x68, A*)
       │    └─ bot.rs        (process 0xA0, 0xB4, 0xBE/BF)
       │
       ├─ Task: game_loop (unified)
       │    ├─ heal_check    (HP/Mana threshold → spell/potion)
       │    ├─ attack_check  (creature scan → chase → attack)
       │    ├─ spell_check   (area/single spell cast)
       │    └─ explore_check (explorer.rs state machine → walk)
       │
       ├─ Task: ping_loop   (0x1E keepalive, 0x1D para medir RTT)
       └─ Task: chat_loop   (opcional, mensagens periódicas)
```

---

## Módulos

### `main.rs` (~646 linhas)

**Propósito:** Entry point — lança N bots, gerencia TUI dashboard, coordena shutdown, hospeda o `Arc<TileAtlas>` compartilhado.

**Structs/Tipos:** Nenhum próprio — usa `BotConfig`, `BotMetrics`, `TibiaBot`, `BotState`, `TileAtlas`.

**Fluxo:**
1. Parse CLI via `clap` → `BotConfig`
2. Carrega `appearances.dat` → `ItemDatabase` (opcional)
3. Registra Ctrl+C handler → `CancellationToken`
4. Lança bots com stagger: `login_delay_ms` entre cada, `burst_pause_ms` a cada `burst_size`
5. Modo TUI: `run_dashboard()` com ratatui (tabela de métricas, refresh a cada `dashboard_interval_ms`)
6. Modo headless (`--no-tui`): print métricas a cada 30s no stderr
7. Auto-quit após `--duration` segundos (0 = ilimitado)
8. `print_summary()`: relatório final com todas as métricas normalizadas por minuto

**Dashboard exibe:** Status (in-world/logged/target), Network (KB/s, packets), Actions (atk/walk/spell/heal), Vitals (HP%/Mana% médio), Engagement (% attacking/taking damage), Ping RTT (avg/last/max), Tracking (monsters/chase/potions), Exploration (floor/tp/blocked/A*/tiles), Login Failures (top 3 razões).

**Dependências:** `config`, `metrics`, `bot`, `appearances`, `crypto::rsa`.

---

### `config.rs` (~208 linhas)

**Propósito:** Definição de todas as flags CLI via `clap` derive.

**Struct:** `BotConfig` — 45+ campos organizados em grupos:

| Grupo | Campos Principais | Defaults |
|-------|-------------------|----------|
| **Servidor** | `bot_count`, `host`, `game_port`, `login_url`, `email_domain`, `password` | 1000, 127.0.0.1, 7172 |
| **Timing Launch** | `login_delay_ms`, `burst_size`, `burst_pause_ms` | 15, 20, 300 |
| **Timing Actions** | `walk_interval_ms`, `spell_interval_ms`, `attack_scan_interval_ms`, `attack_resend_ms`, `heal_interval_ms` | 2500, 8000, 1500, 1000, 2000 |
| **Behaviors** | `enable_walk/chat/spell/attack/chase/heal/potions/explore` | walk=off, chat=off, resto=on |
| **Combat** | `heal_spell`, `attack_spell`, `spell_text`, `heal_threshold`, `fight_mode`, `chase_range` | exura ico, exori min, exori mas, 80%, 1(offensive), 12 |
| **Potions** | `health_potion_id`, `mana_potion_id`, `potion_hp/mana_threshold`, `potion_cooldown_ms` | 23375, 237, 50%, 40%, 1000 |
| **Exploration** | `explore_walk_interval_ms`, `walk_confirm_timeout_ms` | 500, 600 |
| **Protocol** | `protocol_version`, `client_version`, `client_version_string` | 1530, 1530, "15.30" |
| **Shared atlas** | `shared_atlas`, `shared_atlas_stair_radius` | true, 60 |
| **Outros** | `duration`, `no_tui`, `reconnect`, `dashboard_interval_ms`, `appearances_dat` | 0, false, true, 1000 |

**Formato de contas:** `{N:0>account_width}@{email_domain}` → ex: `0001@stressbot.com`

---

### `metrics.rs` (242 linhas)

**Propósito:** Contadores atômicos lock-free compartilhados entre todos os bots.

**Struct:** `BotMetrics` — 30+ campos `AtomicU64`/`AtomicU32`/`AtomicI64`.

**Categorias de Métricas:**
- **Network:** `sent`, `packets_in`, `bytes_in`, `bytes_out`
- **Connection:** `login_successes`, `login_failures`, `disconnects`, `reconnects`, `in_world_events`
- **Actions:** `walks`, `attacks`, `spells`, `heals`, `chats`, `pingbacks`
- **Combat:** `damage_taken/dealt_events`, `monsters_targeted`, `chase_walks`, `potions_used`
- **Creatures:** `creature_moves_parsed`, `creature_map_hits`, `creatures_detected`
- **Exploration:** `floor_changes`, `teleports`, `blocked_walks`, `tiles_parsed`, `pathfind_attempts/success`, `max_distance_from_spawn`, `unique_positions`, `exploration_resets`
- **Performance:** `drain_ms_sum`/`drain_samples` (latência de envio), `max_send_lag_us`
- **Ping RTT:** `ping_rtt_sum_us`, `ping_rtt_count`, `ping_rtt_max_us`, `ping_rtt_last_us` (microsegundos)
- **Failure Tracking:** `login_failure_reasons` — `Mutex<HashMap<String, u64>>`

**Padrões:**
- Todos os `inc_*()` usam `fetch_add(1, Relaxed)` — zero contention
- Max updates (ping RTT, send lag) usam CAS loop com `compare_exchange_weak`
- `record_ping_rtt(us)`: soma + count + last + CAS max
- `record_login_failure(reason)`: atomic counter + Mutex HashMap para categorização

---

### `bot.rs` (~2735 linhas)

**Propósito:** Ciclo de vida completo de um bot — login, protocolo, behaviors.

**Structs:**

`BotState` — Estado per-bot compartilhado entre tasks async:
- **Vitals:** `health`, `max_health`, `mana`, `max_mana` (AtomicU32)
- **Position:** `packed_position` (AtomicU64) — x/y/z empacotados em single atomic via helpers:
  - `get_position() → (u16, u16, u8)` — desempacota
  - `set_position(x, y, z)` — empacota e armazena
  - `update_position(x, y, z)` — set + marca `position_known`
  - `spawn_x/y/z` (valores de spawn, não-atômicos)
- **Walk cancel:** `walk_cancelled` (AtomicBool) — setado no handler 0xB5, filtrado nos Wait handlers
- **Speed:** `speed` (AtomicU16), `speed_coefficients` (Mutex<(f64,f64,f64)>) — Crystal formula
- **Combat:** `current_attack_target`, `last_follow_target` (AtomicU32), `last_attack/damage` (Mutex<Instant>), `is_chasing`
- **Exploration:** `exploration` (Mutex<ExplorationMap>), `local_map` (Mutex<LocalMap>), `move_confirmed` (Notify), `pending_walk_dir`
- **Creature Tracking:** `creature_positions` (Mutex<HashMap<u32, Position>>)
- **Networking:** `in_world`, `logged_in`, `player_id`, `fight_modes_sent`, `ping_sent_at`

`TibiaBot` — Wrapper imutável:
- `name`, `password`, `bot_index`, `config`, `metrics`, `rsa`, `state`, `shutdown`, `item_db`, `tile_atlas: Arc<TileAtlas>` (shared world knowledge, injetado pelo `main.rs`)
- `attack_spell_choice: String` — pré-resolvido em `new()` via `attack_spell_pool[bot_index % len]`. Combat hot path nunca re-parseia a CSV.
- `buff_choices: Option<Vec<String>>` — pre-parsed pool de buff spells. `None` quando `--enable-buffs=false`. Ciclado round-robin no game_loop com cooldown 60s.

**Fluxo Principal (`run()`):**
1. Loop de reconexão com backoff exponencial (3s → 30s cap)
2. Reset de estado entre tentativas
3. `connect_and_run()`:
   a. `login_protocol()` — HTTP POST JSON → session_key, character list
   b. TCP connect com timeout 8s
   c. Lê challenge (0x1F) — timestamp + random
   d. `send_game_login()` — monta bloco RSA 128 bytes (XTEA key, session, etc.)
   e. Espera LOGIN_SUCCESS (0x17) — extrai player_id
   f. Spawna tasks: message_parser, game_loop, ping_loop, chat_loop

**Message Parser (`process_payload()`):**
- Itera opcodes no payload decriptado
- Opcodes processados diretamente: 0x17 (login), 0x1E (eco do nosso 0x1D → RTT), 0xA0 (stats), 0xB4 (text messages — dano), 0x64 (map full), 0x65-0x68 (map scroll + `move_confirmed.notify_one()` after parse), 0x6A (creature add → tracking), 0x6D (creature move → position update), 0xB5 (walk cancel → sets `walk_cancelled` flag, increments `blocked_walks`), 0xBE/0xBF (floor change)
- Walk cancel filtering: Both Wait handlers (step ACK and general) check `walk_cancelled` flag to avoid treating server-cancelled walks as timeouts
- Demais: delegados a `protocol::skip_opcode()` via skip table

**Game Loop (unified):**
- Grace period: 5s após `in_world` antes de ações
- Prioridade: heal > combat > explore (combat não bloqueia explore se creature inalcançável)
- Combat: adjacent→attack+spell, reachable→follow+attack, unreachable→blacklist+fallthrough
- `CombatPacer`: o combate avalia a cada 100 ms (`COMBAT_TICK`), mas só envia 0xA1 quando o alvo muda ou após `--attack-resend-ms`, e só envia o passo de chase quando o bot andou, a direção mudou ou o servidor não confirmou em `--walk-confirm-timeout-ms`. Mantém o bot abaixo do `maxPacketsPerSecond` (25) do Crystal
- `unreachable_creatures: HashSet<u32>` — creatures sem A* path, limpa quando bot se move
- Walk timing dinâmico baseado em speed (fórmula Crystal)
- Floor change (0xBE/0xBF): parseia map tiles inline (mesmo formato 0x64)

**Explorer:**
- Repath parcial: step fail → repath imediato para mesmo target (não aborta path inteiro)
- Max path steps: 14 (era 8)
- Player-aware A*: tiles com creature_type=0 (bots/players) são soft-block (custo +5)
- **Shared atlas write-through:** `merge_local_map_to_atlas(&local_map)` é chamado após parse de `0x64` e `0x65..0x68` para espelhar walkability/is_stair no `TileAtlas` compartilhado. No-op se `--shared-atlas=false`.

**Helpers:**
- `read_network_double()`: precision (u8) + scaled_value (u32) → f64
- `send_packet()`: build OutputMessage → XTEA encrypt → add sequence header → TCP write
- `send_walk()`, `send_attack()`, `send_spell()`, `send_heal()`, `use_potion()`
- `use_rune_on_creature(rune_id, target_id, ...)`: 0x84 USE_ON_CREATURE com `fromPos=(0xFFFF,0,0)` (search inventory) + `creatureId=target`. Mesma wire format de `use_potion_on_self` mas mira o monstro em vez de self. Exercita `Spells::getRuneSpellByName` no Crystal Server.

**Pools randomizados (top of file):**
- `CHAT_POOL_NONSPELL` (35 strings) — mensagens curtas tipo "ok"/"tks"/"vamos"/"kkk" cujo primeiro caractere não tem spell. Bucket-not-found O(1) no first-char index.
- `CHAT_POOL_LETTER_MISS` (26 strings) — "exit"/"exotic"/"uta brincando"/"alavanca". Primeiro caractere bate em bucket cheio mas miss no scan.
- `CHAT_POOL_REAL_SPELL` (20 strings) — spells reais de várias vocações pra distribuir hit pelos 26 buckets.
- `pick_realistic_chat<R: Rng>(rng) → (&'static str, ChatCategory)` — sample 60/30/10 com `gen_range(0..100)` único.

---

### `map.rs` (~600 linhas)

**Propósito:** Parse do viewport do mapa Tibia e pathfinding A*.

**Constantes:** `MAP_WIDTH=18`, `MAP_HEIGHT=14`, `MAP_MAX_Z=16`

**Structs:**

`TileInfo` — Informação compacta por tile:
- `walkable`, `has_creature`, `creature_id`, `creature_type` (0=player, 1=monster, 2=NPC, 3=player_summon, 4=monster_summon)
- `blocked_count` (penalidade A* para tiles rejeitados pelo server)
- `is_stair` (walkable mas evitado como alvo de exploração)

`Position` — `{x: u16, y: u16, z: u8}` com `PartialEq`, `Eq`, `Hash`

`LocalMap` — Grid 18x14 do viewport atual:
- `tiles: [[TileInfo; 14]; 18]`, `center: Position`, `valid: bool`, `tiles_parsed: u32`

**Funções de Parsing:**
- `parse_map_description(msg, item_db, center)` — Parse completo (opcode 0x64), itera floors: surface z=7→0, underground center_z±2
- `parse_map_scroll(msg, item_db, local_map, direction)` — Parse incremental (0x65-0x68), shift grid + parse nova faixa
- `parse_floor_description(msg, item_db, ...)` — Per-floor: itera tiles 18x14 com skip counter
- `parse_tile_description(msg, item_db, ...)` — Per-tile: lê stack (creatures, items, floor changes), marca walkability

**A* Pathfinding:**
- `find_path(local_map, from, to)` → `Option<Vec<Position>>`
- Heurística: distância Chebyshev (max(|dx|, |dy|))
- Custo: 1 base + `blocked_count` penalidade + `is_stair` penalidade
- Preferência por direções cardinais sobre diagonais (custo diagonal 3x)
- Diagonal corner-cutting bloqueado: rejeita diagonal se um dos dois cardinais adjacentes não é walkable (Tibia server rule)
- Closed set com HashSet, open set com BinaryHeap

**Helpers:** `world_to_grid()`, `grid_to_world()`, `is_walkable()`, `creature_at()`, `has_walkable_neighbor()`

---

### `explorer.rs` (~1430 linhas)

**Propósito:** Máquina de estados para exploração autônoma do mapa.

**Structs:**

`ExplorationMap` — Mapa global de tiles visitados (HashMap, sem limite):
- `visited: HashSet<(u16,u16,u8)>` — tiles já pisados
- `blocked_dirs: HashMap<(u16,u16,u8), HashSet<u8>>` — direções bloqueadas por tile
- `failed_targets: HashMap<(u16,u16,u8), u8>` — contagem de falhas por alvo
- `exit_positions: HashSet<(u16,u16,u8)>` — escadas/teleports conhecidos

`Explorer` — State machine de exploração:
- **Estados:** `Idle`, `SelectingTarget`, `Walking`, `WaitingStepAck`, `Recovering`, `Paused`
- `path_plan: Option<PathPlan>` — alvo atual, steps, progresso
- `stuck_tracker: StuckTracker` — detecção de bot preso

`PathPlan` — Plano de caminhada ativo:
- `target: Position`, `steps: Vec<Position>`, `sent_at: Instant`, `confirmed_steps: usize`, `start_pos: Position`

`StuckTracker` — Detecção e recuperação de stuck:
- `same_pos_count` — ticks na mesma posição
- `temp_blocked: HashMap<(u16,u16,u8), Instant>` — tiles temporariamente bloqueados (TTL)
- `recovery_steps_remaining` — passos de recuperação restantes

`WorldSnapshot` — Snapshot do estado do mundo para decisão:
- Posição atual, local_map reference, exploration_map reference

**Anti-oscillation:**
- Target stickiness: mantém alvo atual por 3 falhas antes de trocar
- Directional bias: `explore_dir` + `dir_successes` — persiste na direção que funciona
- Failed targets: blacklist após 3 falhas (evita loop infinito)
- Temp blocking: tiles marcados como bloqueados temporariamente (TTL 30s)

**Recuperação de stuck:**
- Detecta N ticks na mesma posição
- Tenta recovery walk (direção oposta/aleatória)
- Dead-end: Strategy 1 busca escada no viewport local; Strategy 1.5 consulta `TileAtlas` compartilhado (`find_nearest_stair` num raio de `--shared-atlas-stair-radius` tiles) e caminha para a borda do viewport mais próxima via `pick_edge_toward` — cobre o caso BOT005/BOT016 stuck na temple sem stair visível
- Force edge: tenta caminhar para borda do mapa explorado

**Integração com TileAtlas:** `Explorer::tick` recebe `tile_atlas: Option<&TileAtlas>` e `atlas_stair_radius: u16`. O atlas é opt-out via `--shared-atlas=false`; quando desabilitado as chamadas ficam no-op e o explorer recai no comportamento antigo per-bot.

**Fórmula de velocidade (Crystal Server):**
```
calculatedSpeed = speedA * ln(characterSpeed/2 + speedB) + speedC
stepDuration = ceil(1000 * groundSpeed / calculatedSpeed / 50) * 50
```
Default: speedA=857.36, speedB=261.29, speedC=-4795.01 → ~550ms para speed=117

---

### `protocol.rs` (~250 linhas)

**Propósito:** Skip table para ~135 opcodes do Crystal Server (Tibia 15.30), conforme o `protocolgame.cpp` dele. Os testes do módulo montam os pacotes campo a campo.

**Função principal:** `skip_opcode(opcode, msg, item_db) → Result<()>`

**Categorias de opcodes:**

| Tipo | Exemplos | Estratégia |
|------|----------|-----------|
| **Fixed 0 bytes** | 0x0A, 0x0F, 0x1D, 0x7C, 0x89 | Nada a fazer |
| **Fixed N bytes** | 0x18(5), 0x28(6), 0x8F(10) | `msg.skip(N)` |
| **String** | 0x11, 0x14, 0xAD, 0xAE, 0xB0 | Lê `u16 len` + skip `len` |
| **Creature outfit** | 0x8E | Lê creature_id + outfit complexo (mount, familiar, podium) |
| **Count+loop** | 0x0B(32xu8), 0xAB(channels), 0xBD(cooldowns) | Lê count, itera |
| **Tile data** | 0x69, 0x6A-0x6C | Parse via `ItemDatabase` para walkability |
| **Processados em bot.rs** | 0x17, 0x1E, 0x64-0x68, 0xA0, 0xB4, 0xBE/BF | Não chegam aqui |

**Opcodes complexos notáveis:**
- `0x8E` (creature outfit): creature_id + looktype + head/body/legs/feet/addons + mount + familiar + podium flags
- `0x29` (supply stash): u16 count × (u16 + u32 + u16)
- `0x1C` (NPC): u8 + u8 conversationId; se ≠ 0, u32 npcId + u8 count × (u8 + string)
- `0x5D` (imbuements): u8 count × (slot + item + slots × imbuement opcional)
- `0xCA` (exiva): 6× u8 + 4 listas de nomes. O Crystal pode mandar antes do `0x17`, então precisa ser pulado certo para não perder o `player_id`
- `0xC0` (loot containers): u8 count × (u16 + data)

---

### `appearances.rs` (131 linhas)

**Propósito:** Parser do `appearances.dat` (protobuf) — metadados de items/tiles do Tibia 15.30.

**Struct:** `ItemInfo` — Flags por item:
- **Walkability:** `block_solid` (unpass), `block_path` (avoid)
- **Floor change:** `is_floorchange`
- **Wire format:** `stackable`, `fluid`, `container`, `podium`, `upgrade_class`, `has_timer`, `wear_out`, `deco_kit`

**Struct:** `ItemDatabase` — `HashMap<u16, ItemInfo>`:
- `load(path) → Result<Self>` — lê arquivo, decode protobuf, extrai flags
- `get(id) → Option<&ItemInfo>`, `contains(id)`, `len()`

**Constantes hardcoded:**
- `FLOORCHANGE_DOWN`: 204 item IDs que causam descida (holes, ramps, etc.)
- `FLOORCHANGE_UP`: 298 item IDs que causam subida (escadas, ladders, etc.)
- Extraídos do `data/items/items.xml` do Crystal Server

**Uso:** Chamado durante parsing de tiles em `map.rs` para determinar walkability e floor changes.

---

### `tile_atlas.rs` (~189 linhas)

**Propósito:** Conhecimento compartilhado de mundo entre todos os bots — o servidor só envia viewport 18×14 centrado em cada bot, então sem este módulo um bot parado na temple nunca "sabe" que existe uma escada 15 tiles a leste que outro bot já passou. Desenho Opção C discutido para resolver BOT005/BOT016 stuck in temple.

**Structs:**
- `AtlasTile { walkable: bool, is_stair: bool }` — fatos estáveis do tile, propositalmente pequeno
- `TileAtlas { tiles: RwLock<HashMap<(u16,u16,u8), AtlasTile>>, enabled: bool }` — handle compartilhado

**Métodos principais:**
- `new(enabled)` — constrói vazio; `enabled=false` vira tudo no-op (feature gate via `--shared-atlas=false`)
- `write_tile(x,y,z, AtlasTile)` — insert/overwrite idempotente (single tile)
- `write_tiles_batch(&[(key, AtlasTile)])` — batch insert: adquire write lock UMA vez para todo o viewport (252 tiles). Chamado por `merge_local_map_to_atlas` em `bot.rs`
- `read_tile(x,y,z) → Option<AtlasTile>` — leitura direta
- `find_nearest_stair(center, radius) → Option<Position>` — scan linear do floor `z`, Chebyshev, reject por bounding-box
- `len()`, `is_enabled()` — usados pelo summary printer em `main.rs`

**Concorrência:** Único `RwLock<HashMap>` atrás de `Arc<TileAtlas>`. Reads dominam (A*/find_nearest_stair) e rodam em paralelo; writes usam `write_tiles_batch` com 1 lock acquisition por viewport (252 tiles). Se contenção aparecer em profile, próximo passo é `DashMap` ou shard por z.

**O que NÃO está no atlas:** nada volátil — creatures, `has_creature`, `blocked_count` per-bot, histórico de `visited`/`failed_targets`. Apenas walkability e is_stair, que são fatos permanentes do mapa.

**Uso em `explorer.rs`:** fallback Strategy 1.5 dentro do DEAD_END handling — quando o bot não encontra escada no viewport local mas o atlas tem uma conhecida dentro do `--shared-atlas-stair-radius` (default 60), `pick_edge_toward` calcula a borda do viewport mais próxima e o bot caminha nessa direção até o scroll revelar a escada. Log `[BOT{:03}] ATLAS_STAIR known=...` marca cada trigger.

**Validação:** teste de 20 bots × 300s confirmou que BOT006 triggerou `ATLAS_STAIR` 3× descobrindo escada em (1279,1003,z7) a partir de tiles que outro bot havia mapeado. Atlas coletou 6814 tiles no teste.

---

### `crypto/mod.rs` (14 linhas)

**Propósito:** Re-exporta submódulos + implementa Adler-32.

**Função:** `adler32(data: &[u8]) -> u32` — Checksum idêntico ao zlib/Tibia:
```
a = 1, b = 0
for byte in data: a = (a + byte) % 65521; b = (b + a) % 65521
return (b << 16) | a
```

---

### `crypto/rsa.rs` (79 linhas)

**Propósito:** RSA 1024-bit para login no servidor de jogo.

**Constantes:**
- `CRYSTAL_RSA_P`, `CRYSTAL_RSA_Q` — Primos hardcoded do OpenTibia/Crystal Server
- `RSA_EXPONENT = 65537` (0x10001)

**Struct:** `RsaEncryptor` — `{n: BigUint, e: BigUint}`
- `new()` — Computa `n = P * Q`
- `encrypt(&[u8; 128]) → [u8; 128]` — RSA raw (big-endian, sem padding)

**No handshake:** Bot gera 4 × u32 random (XTEA key), monta bloco 128 bytes com session_key + character_name + XTEA key + timestamp + challenge, encripta com RSA, envia como opcode 0x0A.

---

### `crypto/xtea.rs` (70 linhas)

**Propósito:** XTEA cipher — criptografia simétrica de pacotes de jogo.

**Constantes:** `DELTA = 0x9E3779B9`, `ROUNDS = 32`

**Funções:**
- `encrypt(data: &mut [u8], key: &[u32; 4])` — Processa blocos de 8 bytes, Feistel network 32 rounds
- `decrypt(data: &mut [u8], key: &[u32; 4])` — Reverso com sum negativo

**Wire format encriptado:**
```
[u16 blockCount][u32 seqAndFlags][XTEA_encrypted_data]
Decrypted: [u8 paddingSize][payload][padding]
Payload = data[1..len-paddingSize]
```

---

### `network/mod.rs` (2 linhas)

Re-exporta `pub mod message`.

---

### `network/message.rs` (181 linhas)

**Propósito:** Helpers de leitura/escrita de pacotes little-endian.

**`OutputMessage`** — Buffer de escrita (`Vec<u8>`):
- `add_u8(v)`, `add_u16(v)`, `add_u32(v)`, `add_bytes(&[u8])`
- `add_string(s)` — Formato Tibia: `[u16 len][bytes]`
- `data() → &[u8]`, `len() → usize`

**`InputMessage`** — Buffer de leitura com posição:
- `new(data)` — Recebe `Vec<u8>`, posição começa em 0
- `get_u8()`, `get_u16()`, `get_u32()`, `get_u64()` — Little-endian
- `get_string()` — Lê `u16 len` + `len` bytes → `String`
- `peek_u16()`, `peek_bytes(n)` — Leitura sem avançar posição
- `skip(n)`, `get_bytes(n) → Vec<u8>`
- `remaining()`, `position()`, `buffer()`, `remaining_bytes()`

---

## Scripts SQL (`scripts/`)

### `equip_bots.sql`
Equipa bots com gear de Knight level 1000:
- 7 peças de equipamento (Demon Helmet, Magic Plate Armor, Crystalline Axe, Prismatic Shield, Golden Legs, Boots of Haste, Backpack)
- 2 sub-backpacks (HP potions, Mana potions)
- 2000 Supreme Health Potions (20 stacks × 100)
- 2000 Strong Mana Potions (20 stacks × 100)
- Formato de `player_items` do Crystal Server: `pid` = slot do equipamento, ou o `sid` do container pai; `sid` único por jogador e > 100

### `distribute_bots.sql`
Distribui bots em 5 zonas de caça × 5 spawn points = 25 pontos:
- Easy (Minotaurs Z5-7), Medium (Poison Spider Z7), Hard (Burster Spectre Z7), Challenge (Branchy Crawler Z5), Exclusive (Dragon Lord Z10)
- Round-robin com MOD
- As coordenadas são do mapa custom Holy Baiak e não existem nos mapas do Crystal Server; com eles, use `distribute_bots_random.sh` (`data-crystal`) ou `distribute_bots_global.sh` (`data-global`)

### `setup_potions.sql`
Repõe as potions sem mexer no equipamento (apaga tudo que está dentro de containers, runas inclusive).

### `setup_runes.sql`
Cria sub-backpack adicional (`sid=400`, dentro do main bp) com 20×100 runas (default sd id=3155). Idempotente — apaga a anterior antes de re-inserir. Pré-requisito para usar `--enable-rune-use`. Override `@RUNE_ID` no topo para testar outras runas (uh=3160, hmm=3198, gfb=3191, avalanche=3161).
