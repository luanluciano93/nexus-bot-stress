use clap::Parser;

#[derive(Parser, Clone)]
#[command(
    name = "nexus-bot-stress",
    version,
    about = concat!(
        "Nexus Bot Stress v",
        env!("CARGO_PKG_VERSION"),
        " — Stress test for Crystal Server (Tibia 15.30)"
    )
)]
pub struct BotConfig {
    /// Number of bots to launch
    #[arg(default_value = "1000")]
    pub bot_count: usize,

    /// Game server host
    #[arg(long, default_value = "127.0.0.1")]
    pub host: String,

    /// Game server port
    #[arg(long, default_value_t = 7172)]
    pub game_port: u16,

    /// HTTP login URL (Znote AAC login.php endpoint)
    #[arg(long, default_value = "http://127.0.0.1/znote-luan/login.php")]
    pub login_url: String,

    /// Email domain for bot accounts (format: 001@domain, 002@domain, ...)
    #[arg(long, default_value = "stressbot.com")]
    pub email_domain: String,

    /// Account password
    #[arg(long, default_value = "test1234")]
    pub password: String,

    /// Account number zero-pad width
    #[arg(long, default_value_t = 4)]
    pub account_width: usize,

    /// Test duration in seconds (0 = unlimited, press 'q' to quit)
    #[arg(long, default_value_t = 0)]
    pub duration: u64,

    /// Disable TUI dashboard, print periodic text metrics to stdout
    #[arg(long, default_value_t = false)]
    pub no_tui: bool,

    /// Delay between each bot login (ms)
    #[arg(long, default_value_t = 15)]
    pub login_delay_ms: u64,

    /// How many bots to launch per burst
    #[arg(long, default_value_t = 20)]
    pub burst_size: usize,

    /// Pause between bursts (ms)
    #[arg(long, default_value_t = 300)]
    pub burst_pause_ms: u64,

    /// Walk interval (ms) — single-step fallback
    #[arg(long, default_value_t = 2500)]
    pub walk_interval_ms: u64,

    /// Chat interval (ms)
    #[arg(long, default_value_t = 8000)]
    pub chat_interval_ms: u64,

    /// Spell interval (ms) — higher = less broadcast load on server
    #[arg(long, default_value_t = 8000)]
    pub spell_interval_ms: u64,

    /// Attack scan interval (ms) — includes chase walk time
    #[arg(long, default_value_t = 1500)]
    pub attack_scan_interval_ms: u64,

    /// Resend the attack packet (0xA1) for an unchanged target every N ms. A new
    /// target is always attacked right away. 0 = resend on every combat pass
    /// (~100ms), for heavier load; raise the server's `maxPacketsPerSecond` first.
    #[arg(long, default_value_t = 1000)]
    pub attack_resend_ms: u64,

    /// Spell text to cast (default: exori mas — Knight groundshaker, area attack)
    #[arg(long, default_value = "exori mas")]
    pub spell_text: String,

    /// Enable random walking
    #[arg(long, default_value_t = false)]
    pub enable_walk: bool,

    /// Enable chat
    #[arg(long, default_value_t = false)]
    pub enable_chat: bool,

    /// Enable spell casting
    #[arg(long, default_value_t = true)]
    pub enable_spell: bool,

    /// Enable attacking
    #[arg(long, default_value_t = true)]
    pub enable_attack: bool,

    /// Enable chase mode (server-side auto-follow)
    #[arg(long, default_value_t = true)]
    pub enable_chase: bool,

    /// Max chase range in tiles (Chebyshev distance) for walking to monsters
    #[arg(long, default_value_t = 12)]
    pub chase_range: u8,

    /// Enable auto-healing (cast heal spell when HP is low)
    #[arg(long, default_value_t = true)]
    pub enable_heal: bool,

    /// Heal check interval (ms)
    #[arg(long, default_value_t = 2000)]
    pub heal_interval_ms: u64,

    /// HP threshold to trigger heal (percentage 0-100)
    #[arg(long, default_value_t = 80)]
    pub heal_threshold: u8,

    /// Mana threshold to trigger mana spell (percentage 0-100)
    #[arg(long, default_value_t = 40)]
    pub mana_threshold: u8,

    /// Heal spell text (default: exura ico — Knight wound cleansing)
    #[arg(long, default_value = "exura ico")]
    pub heal_spell: String,

    /// Mana cost of heal spell (used to decide spell vs potion)
    #[arg(long, default_value_t = 40)]
    pub heal_spell_mana_cost: u32,

    /// Attack spell text (default: exori gran — Knight Berserk AoE).
    /// Cast only when adjacent to a monster target AND no players on screen
    /// (safety gate enforced in bot.rs combat loop).
    #[arg(long, default_value = "exori gran")]
    pub attack_spell: String,

    /// Enable potion usage (requires potions in inventory via DB setup)
    #[arg(long, default_value_t = true)]
    pub enable_potions: bool,

    /// Health potion client sprite ID (23375 = Supreme Health Potion)
    #[arg(long, default_value_t = 23375)]
    pub health_potion_id: u16,

    /// Mana potion client sprite ID (237 = Strong Mana Potion)
    #[arg(long, default_value_t = 237)]
    pub mana_potion_id: u16,

    /// HP% threshold to drink health potion (below this = drink)
    #[arg(long, default_value_t = 50)]
    pub potion_hp_threshold: u8,

    /// Mana% threshold to drink mana potion (below this = drink)
    #[arg(long, default_value_t = 40)]
    pub potion_mana_threshold: u8,

    /// Minimum cooldown between potion uses (ms)
    #[arg(long, default_value_t = 1000)]
    pub potion_cooldown_ms: u64,

    /// Fight mode (1 = Offensive, 2 = Balanced, 3 = Defensive)
    #[arg(long, default_value_t = 1)]
    pub fight_mode: u8,

    /// Safe fight mode (prevents AoE spells from hitting other players)
    #[arg(long, default_value_t = true)]
    pub safe_fight: bool,

    /// Enable exploration mode (systematic map discovery)
    #[arg(long, default_value_t = true)]
    pub enable_explore: bool,

    /// Walk interval during exploration (ms). Only used as fallback between paths.
    /// With auto-walk paths, bot sends next path immediately after completing previous.
    #[arg(long, default_value_t = 500)]
    pub explore_walk_interval_ms: u64,

    /// How long (ms) a chase step may stay unconfirmed before the bot sends it again.
    #[arg(long, default_value_t = 600)]
    pub walk_confirm_timeout_ms: u64,

    /// Path to appearances.dat (protobuf) for map parsing. If not provided, map parsing is disabled.
    #[arg(long)]
    pub appearances_dat: Option<String>,

    /// Dashboard refresh interval (ms)
    #[arg(long, default_value_t = 1000)]
    pub dashboard_interval_ms: u64,

    /// Enable automatic reconnection
    #[arg(long, default_value_t = true)]
    pub reconnect: bool,

    /// Protocol version
    #[arg(long, default_value_t = 1530)]
    pub protocol_version: u16,

    /// Client version number
    #[arg(long, default_value_t = 1530)]
    pub client_version: u32,

    /// Client version string
    #[arg(long, default_value = "15.30")]
    pub client_version_string: String,

    /// Enable the shared TileAtlas (bots pool discovered tiles so a bot
    /// stuck in a viewport with no visible stair can still find one via
    /// what the rest of the fleet has already seen). Disable for A/B
    /// comparison against the old per-bot-only behaviour.
    #[arg(long, default_value_t = true)]
    pub shared_atlas: bool,

    /// Search radius (tiles) for `find_nearest_stair` when querying the
    /// shared TileAtlas. Larger = more likely to find a stair in open
    /// areas like the temple, but slightly more CPU per lookup. The
    /// local viewport search is 18×14 regardless of this value.
    #[arg(long, default_value_t = 60)]
    pub shared_atlas_stair_radius: u16,

    // =========================================================================
    // Spectate convergence — stresses the engine's broadcast N² by parking the
    // first `spectators` bots on a single tile so they passively consume every
    // creature move / effect / chat packet the combatants generate. Spectators
    // do NOT walk, attack, cast, heal, or use potions once parked; they only
    // reply to pings and optionally nudge ±1 tile to avoid the AFK kick.
    // =========================================================================
    /// Number of bots (indices 1..=N) that should run in spectator mode.
    /// Default 0 = feature disabled, all bots behave normally.
    #[arg(long, default_value_t = 0)]
    pub spectators: usize,

    /// Target tile for spectators, formatted "x,y,z" (e.g. "2110,49,5").
    /// If empty, spectators stay at their natural spawn tile after login
    /// — useful when the DB distribution already places them where combat
    /// happens.
    #[arg(long, default_value = "")]
    pub spectate_tile: String,

    /// How often (ms) a parked spectator may nudge ±1 tile to avoid the
    /// server's AFK kick. 0 disables the nudge entirely and relies on the
    /// ping_loop (0x1E every 10s) to keep the session alive.
    #[arg(long, default_value_t = 30000)]
    pub spectator_idle_ms: u64,

    // =========================================================================
    // Chat realism — exercises Crystal's `Game::playerSaySpell → getInstantSpell`
    // hot path. The legacy "static" mode sends the same fixed string from every
    // bot every cycle, which always takes the same path through the spell
    // lookup and hides the benefit of a first-char spell index on servers
    // patched with one. "realistic" mode emits a
    // 60/30/10 mix of non-spell / spell-letter-miss / real-spell text, which
    // is what such an index is actually designed to accelerate.
    // =========================================================================
    /// Chat pool mode. `static` keeps the legacy single-string behaviour for
    /// A/B comparisons. `realistic` rotates a randomized pool (60% non-spell,
    /// 30% spell-letter-miss, 10% real spells across all 26 first-char buckets).
    #[arg(long, default_value = "static")]
    pub chat_pool: String,

    // =========================================================================
    // Attack spell rotation — variety across bots so `getInstantSpell` is
    // exercised with multiple distinct strings (each landing in different
    // bucket scans) instead of every bot hitting the same hash entry.
    // =========================================================================
    /// Comma-separated pool of attack spells to rotate across bots
    /// (round-robin by `bot_index % pool.len()`). When empty, all bots use
    /// `--attack-spell` (legacy single-spell behaviour).
    #[arg(long, default_value = "")]
    pub attack_spell_pool: String,

    // =========================================================================
    // Rune use — exercises `Spells::getRuneSpellByName` (sister hot path of
    // `getInstantSpell`) which a first-char
    // spell index would also accelerate. Without this flag the rune lookup
    // is never exercised, since bots only use `say` packets for spells.
    // =========================================================================
    /// Enable bots to USE_ON_CREATURE (opcode 0x84) a rune item against the
    /// current attack target periodically. Requires the rune to be in
    /// inventory (see `scripts/setup_runes.sql`).
    #[arg(long, default_value_t = false)]
    pub enable_rune_use: bool,

    /// Rune item sprite ID. Defaults to 3155 (sudden death rune).
    /// Other useful IDs: 3160 (UH), 3198 (HMM), 3191 (GFB), 3161 (avalanche).
    #[arg(long, default_value_t = 3155)]
    pub rune_id: u16,

    /// Interval (ms) between rune casts. Anti-spam — runes are slower than
    /// spells in real play.
    #[arg(long, default_value_t = 4000)]
    pub rune_interval_ms: u64,

    // =========================================================================
    // Buff cycle — periodic self-buff casts to populate `Creature::conditions`
    // with diverse types (CONDITION_ATTRIBUTES, CONDITION_MAGICSHIELD,
    // CONDITION_REGENERATION). Exercises `Creature::hasCondition`, which scans
    // the active conditions list (or checks a bitmask, on patched servers).
    // =========================================================================
    /// Enable periodic buff spell casts (Knight defaults: utito tempo / utamo
    /// vita / utura mas sio). Bots cycle through `--buff-pool` round-robin.
    #[arg(long, default_value_t = false)]
    pub enable_buffs: bool,

    /// Comma-separated buff spell pool. Default covers Knight buffs.
    #[arg(long, default_value = "utito tempo,utamo vita,utura mas sio")]
    pub buff_pool: String,

    /// Interval (ms) between buff casts. Real Tibia buffs last 600s+ so 60s
    /// keeps them refreshed without spamming.
    #[arg(long, default_value_t = 60000)]
    pub buff_interval_ms: u64,

    // =========================================================================
    // Strafing — combat movement. When melee-adjacent to a target, occasionally
    // walk one tile in a random direction. Real Tibia knights strafe to dodge
    // wave/beam spells and to stretch monster pathfinding. For stress testing
    // it exercises the walk path WHILE combat events fire — exercises:
    //   - Game::playerWalk concurrent with Combat::doCombat
    //   - Spectator broadcast of creature_move (0x6D) under combat load
    //   - LocalMap re-parse + creature tracking churn
    //   - SRT impact of mixing high-frequency walk + attack on same socket
    // =========================================================================
    /// Enable random 1-tile strafing while adjacent to a target (between
    /// attack ticks). Exercises walk path concurrently with combat.
    #[arg(long, default_value_t = false)]
    pub enable_strafing: bool,

    /// Interval (ms) between strafe steps. Higher = less walk pressure.
    #[arg(long, default_value_t = 1500)]
    pub strafe_interval_ms: u64,

    // =========================================================================
    // Container open/close — exercises Game::playerUseItem on inventory
    // backpack (opcode 0x82) and Game::playerCloseContainer (opcode 0x87).
    //
    // Real clients open a backpack at login and keep it open. We emulate a
    // periodic open/close cycle so each interval hits BOTH protocol paths
    // (open: Player::sendContainer + Container::sendItems; close: container
    // map cleanup). With `index=0` on the open packet, server always uses
    // view slot cid=0 — guarantees the close target.
    //
    // This action was identified in sessao 12 as a missing coverage area:
    // bots already exercise SAY/spell/heal/attack/rune/buff but never
    // touch the container code path which is heavily used by real players.
    // =========================================================================
    /// Enable periodic container open/close cycle.
    #[arg(long, default_value_t = false)]
    pub enable_container: bool,

    /// Backpack item sprite ID. Defaults to 2854 (regular Backpack) — the
    /// ID equipped on StressBots in `equip_3k_no_pos.sql`. Override if your
    /// bots wear a different container.
    #[arg(long, default_value_t = 2854)]
    pub container_item_id: u16,

    /// Interval (ms) between open/close transitions. Bot alternates: open at
    /// T+0, close at T+interval, open at T+2*interval, etc. Default 30s.
    #[arg(long, default_value_t = 30000)]
    pub container_interval_ms: u64,

    // =========================================================================
    // Look at thing — exercises Game::playerLookAt + Item::getDescription path
    // (incl. Lua onLook hooks). Bot looks at its own tile periodically; the
    // server walks the stack at that position, formats a description, and
    // sends it back via TALKTYPE_LOOK message. Different code path from
    // SAY/USE_ITEM/USE_ON_CREATURE — covers a gap identified in sessao 13.
    // =========================================================================
    /// Enable periodic look-at action (opcode 0x8C).
    #[arg(long, default_value_t = false)]
    pub enable_look: bool,

    /// Interval (ms) between look events. Default 20s — slightly off the
    /// container cadence (30s) so the two don't fire on the same tick.
    #[arg(long, default_value_t = 20000)]
    pub look_interval_ms: u64,

    // =========================================================================
    // Stress Spectators — fires SAY (opcode 0x96) at high rate to force
    // server-side `Spectators::find` calls. Each SAY triggers
    // `Game::internalCreatureSay` which:
    //   1. Calls `Spectators::find<Creature>` over hearing range (~7 tiles
    //      each side = up to ~200 creatures candidate per call)
    //   2. Loops over spectators twice: sendCreatureSay + onCreatureSay
    //      Lua hook
    // Independente de --enable-chat (que tem cooldown maior pra simular
    // chat realistico). Esse modo eh puro stress test do hot path
    // de spectator gather.
    //
    // Em sessao 12 perf, Spectators::filter foi 11.28% sob carga normal.
    // Com 3000 bots @ 2 say/sec = 6000 spectator gathers/sec, esperado
    // amplificar em pelo menos 5x.
    // =========================================================================
    /// Enable high-frequency SAY spam para forcar Spectators::find no servidor.
    #[arg(long, default_value_t = false)]
    pub stress_spectators: bool,

    /// Interval (ms) entre SAYs em modo stress-spectators. Default 500ms
    /// (2/sec/bot). Com 3000 bots eh ~6000 SAYs/sec global — cada um
    /// dispara Spectators::find + loop sobre N spectators.
    #[arg(long, default_value_t = 500)]
    pub stress_spectators_interval_ms: u64,
}

impl BotConfig {
    /// Parse `--spectate-tile "x,y,z"` into `(x, y, z)`.
    /// Returns `None` if the flag was left empty.
    /// Returns `Err` if the flag is non-empty but malformed — so the launcher
    /// fails fast instead of silently falling back to spawn.
    pub fn parsed_spectate_tile(&self) -> Result<Option<(u16, u16, u8)>, String> {
        let raw = self.spectate_tile.trim();
        if raw.is_empty() {
            return Ok(None);
        }
        let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
        if parts.len() != 3 {
            return Err(format!("--spectate-tile expects \"x,y,z\", got {:?}", raw));
        }
        let x: u16 = parts[0]
            .parse()
            .map_err(|e| format!("--spectate-tile: invalid x {:?}: {}", parts[0], e))?;
        let y: u16 = parts[1]
            .parse()
            .map_err(|e| format!("--spectate-tile: invalid y {:?}: {}", parts[1], e))?;
        let z: u8 = parts[2]
            .parse()
            .map_err(|e| format!("--spectate-tile: invalid z {:?}: {}", parts[2], e))?;
        if z > 15 {
            return Err(format!("--spectate-tile: z={} out of range (0..=15)", z));
        }
        Ok(Some((x, y, z)))
    }

    /// Parse `--attack-spell-pool` CSV into a vector of trimmed spells.
    /// Falls back to `[--attack-spell]` when the pool is empty so callers
    /// always get a non-empty list (round-robin index never panics).
    pub fn parsed_attack_spell_pool(&self) -> Vec<String> {
        let parsed: Vec<String> = self
            .attack_spell_pool
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if parsed.is_empty() {
            vec![self.attack_spell.clone()]
        } else {
            parsed
        }
    }

    /// Parse `--buff-pool` CSV into a vector of trimmed buff spells.
    /// Returns an empty vec when the pool is empty — caller MUST check before
    /// indexing.
    pub fn parsed_buff_pool(&self) -> Vec<String> {
        self.buff_pool
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    }

    /// True when chat realism is enabled (`--chat-pool realistic`). Anything
    /// else (including the default `static`) keeps the legacy fixed-string
    /// behaviour for backwards-compatible A/B runs.
    #[inline]
    pub fn chat_pool_realistic(&self) -> bool {
        self.chat_pool.eq_ignore_ascii_case("realistic")
    }
}
