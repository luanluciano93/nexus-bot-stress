# Plano de Projeto — Nexus Bot Stress

> **Navegação:** [DEVELOPMENT.md](DEVELOPMENT.md) (guia principal) | [ARCHITECTURE.md](ARCHITECTURE.md) (detalhes técnicos) | [README.md](README.md) (quick start) | [SETUP.md](SETUP.md) (setup DB)

### Manutenção deste arquivo
Atualizar sempre que: feature for concluída (marcar checkbox), resultado de teste novo (atualizar métricas), objetivo futuro mudar de prioridade ou ser adicionado, marco importante atingido (adicionar ao histórico). Após alterar métricas aqui, verificar se [DEVELOPMENT.md](DEVELOPMENT.md) (estado atual) e [README.md](README.md) (resultados de teste) também precisam de atualização.

---

## O que está pronto

### Protocolo Completo (Tibia 15.30)
- [x] RSA 1024-bit login (chaves OpenTibia/Crystal Server hardcoded)
- [x] XTEA 32-round criptografia simétrica de pacotes
- [x] Adler-32 checksum
- [x] Sequence numbers com flag zlib (bit 31)
- [x] Skip table para ~135 opcodes do servidor
- [x] Wire format: `[u16 blockCount][u32 seqAndFlags][encrypted_data]`

### Login & Conexão
- [x] HTTP POST login (compatível com login-server Go na porta 7777)
- [x] TCP handshake: challenge (0x1F) → RSA login (0x0A) → success (0x17)
- [x] Reconnect automático com backoff exponencial (3s → 30s cap)
- [x] Cooldown de 60s após 5 falhas consecutivas
- [x] Grace period de 5s antes de ações após entrar no mundo
- [x] Stagger de login: burst_size + burst_pause_ms

### Combat
- [x] Creature detection via 0x6A (tile add) e 0x6D (creature move)
- [x] Creature tracking: HashMap per-bot (creature_id → Position)
- [x] Target stickiness: mantém alvo atual se ainda em range
- [x] Chase-to-melee: pathfind A* até adjacente, depois attack (0xA1)
- [x] Auto-heal: spell quando HP < threshold (default 80%)
- [x] Auto-potion: Supreme Health (23375) e Strong Mana (237) com cooldown
- [x] Fight modes: offensive/balanced/defensive, safe fight
- [x] Creature type filtering: creature_type 1 = monster (ignora players/NPCs)

### Exploração
- [x] State machine: Idle → SelectingTarget → Walking → WaitingStepAck → Recovering
- [x] A* pathfinding com heurística Chebyshev e penalidade de blocked tiles
- [x] Anti-oscillation: target stickiness (3 falhas), directional bias, temp blocking
- [x] Stuck detection e recovery (walk oposto, random, force edge)
- [x] Diagonal walk (opcodes 0x6A-0x6D)
- [x] Walk speed dinâmico (fórmula Crystal: speedA * ln(speed/2 + speedB) + speedC)
- [x] ExplorationMap ilimitado (HashMap, sem wrap 256x256)
- [x] Escadas/teleports: exit_positions tracking, floor change detection (0xBE/0xBF)
- [x] Multi-floor: parse de floors surface (z=7→0) e underground (center±2)
- [x] **Shared TileAtlas** (2026-04-11): `Arc<TileAtlas>` compartilhado, write-through em `0x64`/`0x65..0x68`, fallback `find_nearest_stair` em Strategy 1.5 do explorer. Resolve BOT005/BOT016 stuck na temple sem stair visível no viewport. Validado: 20 bots × 300s, 6,814 tiles agregados, BOT006 triggerou `ATLAS_STAIR` 3× descobrindo stair em (1279,1003,z7). Feature gate via `--shared-atlas` (default on) e `--shared-atlas-stair-radius` (default 60)
- [x] **Auditoria de performance e lógica** (2026-04-12): 13 fixes — login fallback per-bot (P0), diagonal corner-cutting no A* (P1), speed formula `/2` (P2), RSA bounds check (P1), batch atlas write 252→1 lock (perf), frontier selection top-3 sem sort (perf), `creatures_tracked` atomic (perf), sysinfo throttle 5x (perf), creature pruning zero-alloc (perf), zlib decompress metric (logic), temp_blocked cleanup agressivo (logic), chat_loop return imediato (cleanup), login_failure_reasons cap 200 (resource)
- [x] **Potion proativa** (2026-04-12): Health potion quando HP < `potion_hp_threshold` (50%), mana potion quando mana < `potion_mana_threshold` (40%), independente do heal spell. Bloco separado após heal na game_loop. Resultado: +594% potions usadas (16→111 no teste intermediário; 0 no teste final porque Minotaurs não dão dano suficiente para baixar HP a 50%)
- [x] **ReturningToHunt navigator** (2026-04-12): Novo estado `ReturningToHunt` no explorer — após 5 dead-ends, bot usa `pick_edge_toward` em loop para navegar de volta à hunt zone. Hunt position registrada em `BotState.hunt_x/y/z` no primeiro ataque com sucesso (persiste entre reconexões). Fallback para `best_exploration_pos`. IDLE_COMBAT -44% (18→10 eventos)
- [x] **Fix spawns SQL** (2026-04-12): `fix_bots_complete.sql` reescrito — apenas Easy z5 (2110,49) e Challenge z5 validados empiricamente. Medium/Hard/Exclusive com OTBM desatualizado (Falcon teleporta para void). Distribuição via MOD 10
- [x] **Spectate-convergence** (2026-04-17): novo modo que estressa o broadcast N² do engine parqueando os primeiros `--spectators N` bots num tile único (configurável via `--spectate-tile "x,y,z"`, ou spawn natural se omitido). Spectators não andam/atacam/lançam spell/heal/usam potion após login — apenas respondem a 0x1E pingback e, opcionalmente, dão um step ±1 a cada `--spectator-idle-ms` para evitar AFK kick. Contadores dedicados em `metrics.rs`: `spectator_bots_at_target`, `spectator_packets_rx_total`, `spectator_bytes_rx_total`, `spectator_creature_broadcasts_seen` (0x6D), `spectator_effects_seen` (0x83), `spectator_text_messages_seen` (0xB4). Mede o custo real de multiplexar cada pacote de combate para N clientes idle — útil para validar patches no dispatcher e no send-path do Falcon

### Spells (Knight)
- [x] Heal: exura ico (default), exura gran ico, exura med ico
- [x] Area: exori mas (default), exori gran, exori hur
- [x] Single: exori min (default), exori
- [x] Taunt: exeta res
- [x] **Attack-spell pool** (2026-04-26): `--attack-spell-pool` CSV com round-robin por `bot_index`. Cada bot resolve sua spell uma vez em `TibiaBot::new` (cache em `attack_spell_choice`) — combat hot path nunca re-parseia. Espalha o lookup `getInstantSpell` por múltiplos buckets do índice por primeiro caractere
- [x] **Runas via 0x84 USE_ON_CREATURE** (2026-04-26): `--enable-rune-use --rune-id 3155 --rune-interval-ms 4000`. Exercita `Spells::getRuneSpellByName` (sister hot path de `getInstantSpell`). Pré-req: `scripts/setup_runes.sql` cria sub-bp em pid=32 com 2000 runas. Métrica: `runes_used`
- [x] **Buff cycle** (2026-04-26): `--enable-buffs` com pool default `"utito tempo,utamo vita,utura mas sio"` (CONDITION_ATTRIBUTES + CONDITION_MAGICSHIELD + CONDITION_REGENERATION). Round-robin no game_loop com cooldown 60s. Popula `Creature::conditions` com tipos diversos pra exercitar `FALCON_OPTIMIZED_CONDITION_BITSET`. Métrica: `buffs_cast`
- [x] **Chat realista 60/30/10** (2026-04-26): `--enable-chat --chat-pool realistic` puxa de 3 pools (35 non-spell, 26 letter-miss, 20 real spells) randomizados. Exercita `getInstantSpell` com distribuição que reflete chat real — todos os 26 buckets do first-char index recebem tráfego. Métricas: `chats_nonspell`, `chats_letter_miss`, `chats_real_spell`. Modo `static` (default) mantém a string fixa para A/B baseline

### Dashboard & Métricas
- [x] TUI dashboard (ratatui) com refresh configurável
- [x] Modo headless (--no-tui) com output periódico no stderr
- [x] Métricas lock-free (AtomicU64, zero contention)
- [x] SRT (Server Response Time) + Network Latency tracking separados
- [x] Relatório final normalizado por minuto
- [x] Top failure reasons categorizados
- [x] CPU/RAM do processo via sysinfo

### SQL Setup
- [x] equip_bots.sql — gear de Knight level 1000 + 4000 potions
- [x] distribute_bots.sql — 5 zonas × 5 spawns = 25 pontos round-robin
- [x] setup_potions.sql — setup complementar de potions
- [x] **setup_runes.sql** (2026-04-26): cria sub-bp em pid=32 (slot 2 do main bp) com 20×100 runas (default sd id=3155). Idempotente — apaga pid=32 antes de re-inserir. Override `@RUNE_ID` no topo pra outras runas (uh/hmm/gfb)

### Build
- [x] Release profile otimizado: opt-level=3, lto=true, codegen-units=1
- [x] Protobuf code generation via build.rs
- [x] appearances.dat parser (protobuf → ItemDatabase)

---

## Métricas Atuais

### 2026-04-11 — Baseline 1000 bots WSL (pós `fix_bots_complete.sql` + TileAtlas)

| Métrica | Valor | Meta |
|---------|-------|------|
| **Duração** | 12m38s | — |
| **Login OK** | 29 (2,9%) | 800+ (meta 80%) |
| **Disc/Reconn** | 21.137 cada | <5% |
| **handshake_eof** | 21.132 | <100 |
| **Walks** | 2.068 (164/min) | — |
| **Attacks** | 0 | >0 |
| **Damage Dealt** | 0 | — |
| **Unique Positions** | 172 | >10k |
| **TileAtlas tiles** | 1.893 | — |
| **SRT avg / max** | 2.933ms / 5.864ms | <500ms |
| **Network Latency** | 1,1ms | OK |

**Conclusão:** WSL local sem patches Falcon não sustenta 1000 bots — gargalo é `accept()`/handshake do dispatcher. Com `FALCON_OPTIMIZED_DISPATCHER_TCPNODELAY` ON o teto sobe pra ~710 bots simultâneos.

### 2026-04-12 — 50 bots WSL local pós-fixes (potion proativa + ReturningToHunt)

| Métrica | Valor | vs Baseline 100 bots |
|---------|-------|---------------------|
| **Duração** | 5m35s | ~igual |
| **InWorld peak** | 124 | +36% (vs 91) |
| **Attacks** | 17,621 (3,156/min) | +16%/min |
| **Spells** | 6,384 (1,143/min) | +37%/min |
| **Damage Dealt** | 5,078 (909/min) | **+836%/min** |
| **Damage Taken** | 681 (122/min) | -91%/min |
| **Heals** | 691 | — |
| **Chase Walks** | 4,406 (789/min) | +113%/min |
| **Disc/min** | 18.6 | — |
| **SRT avg** | 3,018ms | +41% (mais bots in-world) |
| **IDLE_COMBAT** | 10 | -44% (vs 18 sem fixes) |
| **RETURNING** | 1 | Feature funcional |

### 2026-04-09 — 100 bots WSL local, 5min41s

| Métrica | Valor | Meta |
|---------|-------|------|
| **Attacks** | 15,440 (2,717/min) | OK |
| **Spells** | 4,744 (835/min) | OK |
| **Heals** | 6,164 | OK |
| **Potions Used** | 4,293 (755/min) | OK |
| **Damage Dealt** | 549 (97/min) | 500+/min |
| **Damage Taken** | 7,358 (1,295/min) | Realista |
| **Walks (explore)** | 5,384 (947/min) | OK |
| **Chase Walks** | 2,108 (371/min) | OK |
| **Floor Changes** | 663 | OK |
| **Max distance** | 4,328 tiles (multi-zona) | OK |
| **Best unique tiles** | 118 (BOT047) | 200+ |
| **STEP_FAIL** | 0 | OK |
| **Bots in-world (peak)** | 91/100 | 100/100 estável |
| **SRT (server response)** | 2,144ms avg | <500ms |
| **Network Latency** | 1.3ms | OK |

---

## Objetivos Futuros

### Prioridade Alta
- [x] **Step success rate 72% → 90%+** — Packed AtomicU64, walk_cancelled, notify-after-parse (atingido 97.1%)
- [x] **Floor change map parsing** — 0xBE/0xBF agora parseiam tiles inline, desbloqueou exploração completa
- [x] **Combat não bloqueia explore** — Creatures inalcançáveis → blacklist → fallthrough para explore
- [x] **Repath parcial + player-aware A*** — STEP_FAIL eliminado (0), path completion 12%→25%, repath imediato
- [x] **Target selection + bot spread + mana proativo** — Spells 995→3757/min (268x), damage 78→299/min, path 25%→38%, best 85%
- [x] **Error bucketing fino** (fix #4) — 20 `ErrorCategory` buckets em `metrics.rs` (`login_http_5xx`, `login_already_online`, `handshake_eof`, `session_stuck`, etc.). Summary mostra breakdown por categoria separado do top-5 textual. Instrumentado em HTTP login, TCP connect, challenge read, 0x14 LOGIN_ERROR, stuck/void/no-progress detectors
- [x] **AlreadyLoggedIn backoff dedicado** (fix #1) — Novo `BotState.pending_already_logged_in: AtomicBool` setado no parser de 0x14 (via `classify_game_login_error`) e no HTTP login response error (via `classify_login_server_error`). `run()` checa a flag após erro e usa floor 45s em vez do backoff exponencial normal. Dá tempo do server expirar a ghost session antes do próximo attempt
- [x] **Shutdown clean (fix #7)** — `connect_and_run` agora checa `shutdown.is_cancelled()` antes de HTTP login, TCP connect, challenge header, challenge body e envio de RSA login. Cada fase I/O usa `tokio::select!` contra `shutdown.cancelled()` e retorna `Ok(())` limpo em vez de completar um handshake fresco após Ctrl+C / `--duration`. Elimina "Already connected" no início do próximo run causado por sessões ghost deixadas pelo run anterior
- [ ] **Pacing backpressure-aware** (fix #3) — Substituir `--login-delay-ms`/`--burst-size` fixos por `--max-inflight-logins` (semáforo tokio) + auto-slowdown baseado em latency dos últimos N HTTP logins
- [ ] **Adaptive ping timeout** (fix #2) — Kick threshold = max(5s, 3× SRT rolling avg 30s). Hoje SRT alto gera kick → reconnect → Already online → loop
- [ ] **Fase timings no connect** (fix #6) — Separar `http_login_ms` / `tcp_connect_ms` / `challenge_wait_ms` / `rsa_send_ms` / `login_success_ms` / `first_map_ms` em AtomicU64 próprios
- [ ] **Bot self-profile @1000 bots** (fix #5) — Rodar `scripts/run_perf_bot.sh` durante próximo teste de 1000 bots para descartar hipóteses de gargalo no cliente
- [ ] **Path completion 38% → 50%+** — Ainda 62% dos paths abandonados. Investigar: targets fora de alcance A*, map stale, colisões
- [ ] **Equipar arma via DB** — Atualmente hardcoded no SQL; criar sistema que lê equipment do char e usa corretamente
- [ ] **Teste 500+ bots** — Otimizar uso de memória per-bot, profiling com 500 bots, identificar bottlenecks
- [ ] **Estabilidade de conexão** — Reduzir disconnect rate (Falcon CPU satura com ~90 bots → SRT 1.7s), otimizar Falcon

### Prioridade Média
- [ ] **Multi-floor exploration contínua** — Bots devem descer/subir escadas automaticamente e explorar múltiplos andares
- [ ] **Loot/container management** — Abrir containers, coletar loot, gerenciar inventário
- [ ] **Mana management inteligente** — Balancear uso de mana entre heal, attack spells, e potions
- [ ] **Creature respawn awareness** — Detectar quando monstros respawnam e retornar à área

### Prioridade Baixa
- [ ] **Dashboard web** — Substituir TUI por dashboard HTTP para monitoramento remoto
- [ ] **Party system** — Bots formarem party para shared XP
- [ ] **Replay/gravação de sessão** — Gravar posições e ações para análise posterior
- [ ] **Múltiplas vocações** — Suporte a Paladin, Sorcerer, Druid além de Knight
- [ ] **Configuração por zona** — Diferentes configs de spell/heal por zona de caça

---

## Histórico de Marcos

| Data | Marco |
|------|-------|
| 2026-03 | Protocolo base (RSA, XTEA, login, opcodes) |
| 2026-03 | TUI dashboard, métricas lock-free |
| 2026-04-01 | A* pathfinding, creature tracking |
| 2026-04-03 | Chase-to-melee, health potions |
| 2026-04-04 | 300 bots teste (104 in-world, 80% A*) |
| 2026-04-05 | Diagonal walk, speed dinâmico |
| 2026-04-06 | Position desync fix, combat priority, A* blocked tiles |
| 2026-04-07 | Unified game_loop, 200 bots remoto (18.4% path, 72% steps) |
| 2026-04-09 | Documentação completa, reorganização do projeto |
| 2026-04-09 | Packed AtomicU64 position, walk cancel fix, step success 72%→97.1% |
| 2026-04-09 | Floor change map parsing (0xBE/0xBF), combat/explore desacoplados |
| 2026-04-09 | 100 bots: 34K attacks, 5K spells, 6.9K chases, 2567 unique pos, 30 tiles max dist |
| 2026-04-09 | Repath parcial (0 STEP_FAIL), player-aware A*, paths 14 steps |
| 2026-04-09 | 100 bots: 48K attacks, 8K chase, 3816 unique pos, 36 tiles, 445 dmg dealt, best 118 tiles |
| 2026-04-09 | Target selection + bot spread + mana proativo: 21K spells, 1696 dmg, path 38%, best 146 tiles |
| 2026-04-09 | Skills fix (axe=120) + 5 zonas custom: 6164 heals, 4293 potions, 7358 dmg taken (combate real) |
| 2026-04-10 | Profiling 1000 bots após patches Falcon: 710 peak ESTAB (era 35), root cause backend HTTP = Argon2id 64MB page faults + Falcon = KVStore queries sync no login path |
| 2026-04-10 | Fixes #1/#4/#7: 20 `ErrorCategory` buckets finos (login/tcp/handshake/session), `AlreadyLoggedIn` detection com floor 45s no backoff, shutdown clean em todas as fases de `connect_and_run` (elimina ghost sessions causadoras de "Already connected" no próximo run) |
| 2026-04-26 | **Cobertura completa das otimizações Falcon**: chat 60/30/10 pool (`--chat-pool realistic`), attack-spell round-robin (`--attack-spell-pool`), rune use (`--enable-rune-use` + `setup_runes.sql`), buff cycle (`--enable-buffs`). Métricas dedicadas (`chats_nonspell`/`chats_letter_miss`/`chats_real_spell`/`runes_used`/`buffs_cast`). Bot agora exercita `getInstantSpell`, `getRuneSpellByName` e `Creature::hasCondition` (bitset) sob distribuição realista. Build limpo (10 warnings pré-existentes, 0 novas). |
