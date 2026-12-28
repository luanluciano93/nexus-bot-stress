use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rand::{rngs::StdRng, Rng, RngExt};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;

use crate::appearances::ItemDatabase;
use crate::config::BotConfig;
use crate::crypto::adler32;
use crate::crypto::rsa::RsaEncryptor;
use crate::crypto::xtea;
use crate::explorer::{self, ExplorationMap, Explorer, ExplorerAction, WorldSnapshot};
use crate::map::{self, LocalMap, Position};
use crate::metrics::{
    classify_game_login_error, classify_login_server_error, BotMetrics, ErrorCategory,
};
use crate::network::message::{InputMessage, OutputMessage};
use crate::protocol;
use crate::tile_atlas::TileAtlas;

/// Shared HTTP client (connection pooling) for login requests.
static HTTP_CLIENT: std::sync::LazyLock<reqwest::Client> = std::sync::LazyLock::new(|| {
    reqwest::Client::builder()
        .pool_max_idle_per_host(50)
        .timeout(Duration::from_secs(10))
        .build()
        .expect("Failed to create HTTP client")
});

type BoxError = Box<dyn std::error::Error + Send + Sync>;
type Writer = Arc<Mutex<tokio::io::WriteHalf<TcpStream>>>;

/// Minimum time between two combat passes of `game_loop`.
const COMBAT_TICK: Duration = Duration::from_millis(100);

/// Filters out combat packets that repeat what the server already knows.
///
/// Crystal disconnects a client above `maxPacketsPerSecond` (default 25). Sending
/// attack + stop + step on every `COMBAT_TICK` alone reaches 30 per second. The
/// server keeps the attack target and the queued step, so neither needs a resend
/// on every pass.
struct CombatPacer {
    attack_resend: Duration,
    step_timeout: Duration,
    last_attack: Option<(u32, Instant)>,
    last_step: Option<(Position, u8, Instant)>,
}

impl CombatPacer {
    fn new(attack_resend: Duration, step_timeout: Duration) -> Self {
        Self {
            attack_resend,
            step_timeout,
            last_attack: None,
            last_step: None,
        }
    }

    /// True when 0xA1 must go out: new target, or `attack_resend` elapsed. The
    /// periodic resend recovers from the server dropping the target on its own.
    fn attack_due(&mut self, target_id: u32, now: Instant) -> bool {
        if let Some((id, sent)) = self.last_attack {
            if id == target_id && now.duration_since(sent) < self.attack_resend {
                return false;
            }
        }
        self.last_attack = Some((target_id, now));
        true
    }

    /// True when a chase step must go out: the bot moved, the direction changed,
    /// or the server did not confirm the previous step within `step_timeout`.
    fn step_due(&mut self, from: Position, opcode: u8, now: Instant) -> bool {
        if let Some((pos, op, sent)) = self.last_step {
            if pos == from && op == opcode && now.duration_since(sent) < self.step_timeout {
                return false;
            }
        }
        self.last_step = Some((from, opcode, now));
        true
    }

    /// Forgets the target, so the next one is attacked right away even if it is the same.
    fn target_lost(&mut self) {
        self.last_attack = None;
    }
}

// =========================================================================
// Realistic chat pools — feed `Game::playerSaySpell → getInstantSpell` with
// the same statistical distribution real player chat has. Three buckets:
//
//  * `CHAT_POOL_NONSPELL` — common short messages whose first character has
//    NO spell at all in the engine. With a first-char spell index on the server
//    these are O(1) bucket-not-found rejects; without it they pay full
//    O(N) strncasecmp scan over every InstantSpell.
//  * `CHAT_POOL_LETTER_MISS` — first character ('e', 'u', 'a') matches a
//    crowded spell bucket but the rest of the string does not. Exercises
//    bucket scan with no hit — best-case savings of the index (only the
//    ~N/26 entries in that bucket are scanned).
//  * `CHAT_POOL_REAL_SPELL` — actual spell incantations across all 26 first
//    characters. Hit case for the index. Distribution is intentionally
//    spread across many spells to avoid every bot landing on the same
//    cache line.
//
// Probability split is 60/30/10 — empirical from real Tibia chat logs.
// =========================================================================
const CHAT_POOL_NONSPELL: &[&str] = &[
    "ok",
    "tks",
    "vamos",
    "lol",
    "hi all",
    "monstro forte",
    "boa",
    "ja vou",
    "tudo bem?",
    "ate logo",
    "ngm aqui",
    "que sorte",
    "pra que",
    "ta loko",
    "morri ngc",
    "nivel?",
    "preciso de ajuda",
    "alguem aqui",
    "fui",
    "good",
    "nice",
    "wp",
    "gz",
    "obg",
    "cuida",
    "boa noite",
    "rsrs",
    "kkk",
    "tlgd",
    "dale",
    "valeu",
    "blz",
    "show",
    "ja era",
    "voltei",
];

const CHAT_POOL_LETTER_MISS: &[&str] = &[
    "exit now",
    "exotic plant",
    "exato!",
    "uta brincando",
    "alavanca quebrada",
    "uta nada",
    "exori vex",
    "exori nada",
    "exura zero",
    "uth daki",
    "altruismo",
    "exalto",
    "experto",
    "uniformes",
    "alimento",
    "exemplo",
    "excessao",
    "extra",
    "utilize",
    "umbral",
    "alarme",
    "executar",
    "ultimato",
    "agradecido",
    "apertado",
    "exibido",
];

const CHAT_POOL_REAL_SPELL: &[&str] = &[
    "exori",
    "exori gran",
    "exori mas",
    "exori min",
    "exori hur",
    "exori ico",
    "exori vis",
    "exori frigo",
    "exori flam",
    "exori tera",
    "exura",
    "exura gran",
    "exura ico",
    "exura san",
    "exura med",
    "exeta res",
    "utito tempo",
    "utamo vita",
    "utura",
    "utura gran",
];

#[derive(Copy, Clone, Debug)]
enum ChatCategory {
    NonSpell,
    LetterMiss,
    RealSpell,
}

/// Sample a chat message from the realistic pools using a 60/30/10 split.
/// Returns the message + the category it came from so the caller can
/// increment the matching metric bucket.
fn pick_realistic_chat<R: Rng>(rng: &mut R) -> (&'static str, ChatCategory) {
    let roll = rng.random_range(0..100);
    if roll < 60 {
        let pool = CHAT_POOL_NONSPELL;
        (
            pool[rng.random_range(0..pool.len())],
            ChatCategory::NonSpell,
        )
    } else if roll < 90 {
        let pool = CHAT_POOL_LETTER_MISS;
        (
            pool[rng.random_range(0..pool.len())],
            ChatCategory::LetterMiss,
        )
    } else {
        let pool = CHAT_POOL_REAL_SPELL;
        (
            pool[rng.random_range(0..pool.len())],
            ChatCategory::RealSpell,
        )
    }
}

/// Per-bot state shared across async tasks.
pub struct BotState {
    pub in_world: AtomicBool,
    pub logged_in: AtomicBool,
    pub player_id: AtomicU32,
    pub health: AtomicU32,
    pub max_health: AtomicU32,
    pub mana: AtomicU32,
    pub max_mana: AtomicU32,
    pub last_attack: Mutex<Instant>,
    pub last_damage: Mutex<Instant>,
    pub fight_modes_sent: AtomicBool,
    pub last_walk_dir: AtomicU8,
    pub walk_steps_in_dir: AtomicU8,
    // Position tracking — packed into single AtomicU64 for atomic read/write
    // Layout: [x:16][y:16][z:8][_reserved:24]
    packed_position: AtomicU64,
    pub position_known: AtomicBool,
    // Exploration
    pub move_confirmed: tokio::sync::Notify,
    pub pending_walk_dir: AtomicU8,
    pub exploration: std::sync::Mutex<ExplorationMap>,
    pub local_map: std::sync::Mutex<LocalMap>,
    // Grace period: timestamp when bot entered world (for 5s action delay)
    pub in_world_since: Mutex<Instant>,
    // Chase coordination: attack_loop sets true while walking to monster
    pub is_chasing: AtomicBool,
    // Spawn position: from the first 0x64 map load (spawn_z=255 = not set)
    pub spawn_x: AtomicU16,
    pub spawn_y: AtomicU16,
    pub spawn_z: AtomicU8,
    // Hunt zone: position where bot first fought monsters. Persists across reconnects.
    // Used by explorer to navigate back after death. hunt_z=255 = not set.
    pub hunt_x: AtomicU16,
    pub hunt_y: AtomicU16,
    pub hunt_z: AtomicU8,
    // Character speed from 0xA0 player stats (used for walk timing)
    pub speed: AtomicU16,
    // Current attack target for stickiness (avoid constant switching)
    pub current_attack_target: AtomicU32,
    // Last follow target (to send cancel 0xA2 with id=0 on target loss)
    pub last_follow_target: AtomicU32,
    // Speed formula coefficients from server login (speedA, speedB, speedC)
    pub speed_coefficients: std::sync::Mutex<(f64, f64, f64)>,
    // Potion cooldown tracking
    pub last_potion_use: Mutex<Instant>,
    // Creature position tracking from 0x6D events: creature_id → (x, y, z)
    pub creature_positions: std::sync::Mutex<std::collections::HashMap<u32, Position>>,
    // Ping RTT: timestamp when last proactive ping (0x1D) was sent
    pub ping_sent_at: std::sync::Mutex<Option<Instant>>,
    // Walk cancel flag: set by 0xB5 handler so game_loop knows notification is a rejection
    pub walk_cancelled: AtomicBool,
    // AlreadyLoggedIn signal: set when loginserver or game server rejects with
    // "already online / character is already logged in" class message. `run()`
    // reads this after catching the next error and switches to a 45s reconnect
    // floor instead of the normal exponential backoff — gives the server time
    // to expire the ghost session before we hammer it again.
    pub pending_already_logged_in: AtomicBool,
    /// Per-bot packet counter for login fallback detection.
    /// Unlike `BotMetrics::packets_in` (global), this tracks only THIS bot's packets.
    local_packets_in: AtomicU64,
    /// Number of creatures currently tracked in creature_positions.
    /// Updated atomically on insert/prune so the dashboard doesn't need to lock the HashMap.
    pub creatures_tracked: AtomicU32,
    /// Spectate-convergence: once the spectator reaches its target tile, this
    /// flag flips true and the game_loop stops pathing. Flipped back to false
    /// on reconnect (BotState is rebuilt) so the next session re-walks. Kept
    /// in BotState because the game_loop needs to know WITHOUT re-checking
    /// config every tick — and because read_loop uses it to decide whether
    /// to increment the spectator_* metrics.
    pub spectator_at_target: AtomicBool,
}

impl BotState {
    /// Pack x, y, z into a single u64 for atomic position updates.
    #[inline]
    fn pack_pos(x: u16, y: u16, z: u8) -> u64 {
        ((x as u64) << 48) | ((y as u64) << 32) | ((z as u64) << 24)
    }

    /// Unpack position from a single u64.
    #[inline]
    fn unpack_pos(v: u64) -> (u16, u16, u8) {
        ((v >> 48) as u16, (v >> 32) as u16, (v >> 24) as u8)
    }

    /// Atomically read position as (x, y, z).
    #[inline]
    pub fn get_position(&self) -> (u16, u16, u8) {
        Self::unpack_pos(self.packed_position.load(Ordering::Relaxed))
    }

    /// Atomically set position.
    #[inline]
    pub fn set_position(&self, x: u16, y: u16, z: u8) {
        self.packed_position
            .store(Self::pack_pos(x, y, z), Ordering::Relaxed);
    }

    /// Atomically update one axis of the position (e.g., y-1 for North).
    /// Reads, modifies, and writes in one atomic swap.
    #[inline]
    pub fn update_position<F: FnOnce(u16, u16, u8) -> (u16, u16, u8)>(&self, f: F) {
        let old = self.packed_position.load(Ordering::Relaxed);
        let (x, y, z) = Self::unpack_pos(old);
        let (nx, ny, nz) = f(x, y, z);
        self.packed_position
            .store(Self::pack_pos(nx, ny, nz), Ordering::Relaxed);
    }

    fn new() -> Self {
        // Windows `Instant::now()` is relative to boot/QPC origin and can be
        // small at early process start — plain subtraction would underflow
        // and panic. `checked_sub` + fallback keeps the "cooldown expired"
        // semantics on Linux and degrades gracefully on Windows (cooldown
        // expires after its own threshold instead of immediately).
        let past = Instant::now()
            .checked_sub(Duration::from_secs(9999))
            .unwrap_or_else(Instant::now);
        Self {
            in_world: AtomicBool::new(false),
            logged_in: AtomicBool::new(false),
            player_id: AtomicU32::new(0),
            health: AtomicU32::new(0),
            max_health: AtomicU32::new(0),
            mana: AtomicU32::new(0),
            max_mana: AtomicU32::new(0),
            last_attack: Mutex::new(past),
            last_damage: Mutex::new(past),
            fight_modes_sent: AtomicBool::new(false),
            last_walk_dir: AtomicU8::new(0x65),
            walk_steps_in_dir: AtomicU8::new(0),
            packed_position: AtomicU64::new(0),
            position_known: AtomicBool::new(false),
            move_confirmed: tokio::sync::Notify::new(),
            pending_walk_dir: AtomicU8::new(0),
            exploration: std::sync::Mutex::new(ExplorationMap::new()),
            local_map: std::sync::Mutex::new(LocalMap::new()),
            in_world_since: Mutex::new(past),
            is_chasing: AtomicBool::new(false),
            spawn_x: AtomicU16::new(0),
            spawn_y: AtomicU16::new(0),
            spawn_z: AtomicU8::new(255),
            hunt_x: AtomicU16::new(0),
            hunt_y: AtomicU16::new(0),
            hunt_z: AtomicU8::new(255),
            speed: AtomicU16::new(0),
            current_attack_target: AtomicU32::new(0),
            last_follow_target: AtomicU32::new(0),
            speed_coefficients: std::sync::Mutex::new((857.36, 261.29, -4795.01)),
            last_potion_use: Mutex::new(past),
            creature_positions: std::sync::Mutex::new(std::collections::HashMap::new()),
            ping_sent_at: std::sync::Mutex::new(None),
            walk_cancelled: AtomicBool::new(false),
            pending_already_logged_in: AtomicBool::new(false),
            local_packets_in: AtomicU64::new(0),
            creatures_tracked: AtomicU32::new(0),
            spectator_at_target: AtomicBool::new(false),
        }
    }
}

pub struct TibiaBot {
    pub name: String,
    password: String,
    pub bot_index: usize,
    config: Arc<BotConfig>,
    metrics: Arc<BotMetrics>,
    rsa: Arc<RsaEncryptor>,
    pub state: Arc<BotState>,
    shutdown: CancellationToken,
    item_db: Option<Arc<ItemDatabase>>,
    /// Shared world knowledge across all bots — see tile_atlas.rs.
    /// When `config.shared_atlas=false` this is still an `Arc` but all
    /// operations are no-ops.
    tile_atlas: Arc<TileAtlas>,
    /// Spectate-convergence role — true when `bot_index <= config.spectators`.
    /// Cached once at construction so the hot path (read_loop / game_loop)
    /// doesn't re-evaluate it every packet. Immutable for the bot's lifetime.
    is_spectator: bool,
    /// Pre-parsed `--spectate-tile`. `None` means "park at natural spawn".
    /// Only consulted when `is_spectator` is true; combat bots ignore it.
    spectator_target: Option<(u16, u16, u8)>,
    /// Fleet-wide circuit breaker. Se o breaker estiver aberto, Bot::run dorme
    /// ate fechar antes de tentar reconectar. Compartilhado entre todos os bots.
    circuit: Arc<crate::circuit_breaker::CircuitBreaker>,
    /// Pre-resolved attack spell for this bot. Round-robin pick from
    /// `--attack-spell-pool` keyed on `bot_index`, fallback to
    /// `--attack-spell` when the pool is empty. Cached at construction so
    /// the combat hot path never re-parses the CSV.
    attack_spell_choice: String,
    /// Pre-parsed buff pool — `None` when `--enable-buffs=false` or the pool
    /// is empty. The combat loop walks this with `next_buff_idx` so each
    /// cast hits a different spell name.
    buff_choices: Option<Vec<String>>,
}

/// Read a custom network double: u8 precision + u32 scaled_value → f64.
/// Value = scaled_value / 10^precision. Used for speed formula coefficients.
fn read_network_double(msg: &mut InputMessage) -> f64 {
    let precision = msg.get_u8();
    let value = msg.get_u32();
    value as f64 / 10f64.powi(precision as i32)
}

impl TibiaBot {
    /// Merge the stable fields of the currently-held LocalMap into the
    /// shared TileAtlas so later bots can discover stairs / walkable
    /// tiles outside their own viewport. Must be called while the
    /// caller already holds the LocalMap lock, right after the map
    /// parser has finished populating the tiles. No-op if the atlas is
    /// disabled. Creatures are NOT mirrored — they're volatile state.
    ///
    /// After a full `parse_map_description`, `local_map.valid` is true
    /// and every one of the 18×14 slots was touched by the parser — so
    /// we mirror all of them unconditionally. WALLS are just as
    /// important as walkable tiles: A* needs to know where to NOT go.
    fn merge_local_map_to_atlas(&self, local_map: &map::LocalMap) {
        if !self.tile_atlas.is_enabled() || !local_map.valid {
            return;
        }
        let left = local_map.center.x.wrapping_sub(8);
        let top = local_map.center.y.wrapping_sub(6);
        let z = local_map.center.z;
        let mut batch = Vec::with_capacity(map::MAP_WIDTH * map::MAP_HEIGHT);
        for gx in 0..map::MAP_WIDTH {
            for gy in 0..map::MAP_HEIGHT {
                let t = &local_map.tiles[gx][gy];
                let wx = left.wrapping_add(gx as u16);
                let wy = top.wrapping_add(gy as u16);
                batch.push((
                    (wx, wy, z),
                    crate::tile_atlas::AtlasTile {
                        walkable: t.walkable,
                        is_stair: t.is_stair,
                    },
                ));
            }
        }
        self.tile_atlas.write_tiles_batch(&batch);
    }

    #[allow(clippy::too_many_arguments)] // Eleven parameters is the cost of zero globals.
    pub fn new(
        name: String,
        password: String,
        bot_index: usize,
        config: Arc<BotConfig>,
        metrics: Arc<BotMetrics>,
        rsa: Arc<RsaEncryptor>,
        shutdown: CancellationToken,
        item_db: Option<Arc<ItemDatabase>>,
        tile_atlas: Arc<TileAtlas>,
        spectator_target: Option<(u16, u16, u8)>,
        circuit: Arc<crate::circuit_breaker::CircuitBreaker>,
    ) -> Self {
        // Bots 1..=config.spectators become spectators — leaves the remaining
        // bots as combatants. `config.spectators == 0` disables the mode.
        let is_spectator = config.spectators > 0 && bot_index <= config.spectators;
        // Resolve the attack-spell choice once. `bot_index` is 1-based but
        // any positive offset works as a deterministic spread.
        let attack_pool = config.parsed_attack_spell_pool();
        let attack_spell_choice =
            attack_pool[bot_index.saturating_sub(1) % attack_pool.len()].clone();
        // Buff pool is only relevant when `--enable-buffs` is set AND the
        // CSV produces at least one entry. Otherwise we keep `None` so the
        // game loop short-circuits without allocating.
        let buff_choices = if config.enable_buffs {
            let parsed = config.parsed_buff_pool();
            if parsed.is_empty() {
                None
            } else {
                Some(parsed)
            }
        } else {
            None
        };
        Self {
            name,
            password,
            bot_index,
            config,
            metrics,
            rsa,
            state: Arc::new(BotState::new()),
            shutdown,
            item_db,
            tile_atlas,
            is_spectator,
            spectator_target,
            circuit,
            attack_spell_choice,
            buff_choices,
        }
    }

    /// Main bot lifecycle with reconnection loop.
    /// Uses exponential backoff: 3s → 6s → 12s → 24s → 30s (cap).
    /// Resets backoff after a successful session lasting > 30s.
    ///
    /// Special case — AlreadyLoggedIn rejection: if the previous attempt was
    /// rejected with "character is already online" (set via
    /// `state.pending_already_logged_in`), use a 45s floor instead of the
    /// exponential backoff. The server needs ~30-60s to expire the ghost
    /// session on its side, and retrying earlier just burns the loginserver
    /// rate limit + guarantees another AlreadyLoggedIn on the next attempt.
    pub async fn run(self: Arc<Self>) {
        const ALREADY_LOGGED_IN_FLOOR_SECS: u64 = 45;
        let mut backoff_secs: u64 = 3;
        let mut consecutive_failures: u32 = 0;

        loop {
            if self.shutdown.is_cancelled() {
                break;
            }

            // Circuit breaker: se muitos bots estao falhando, aguarda o breaker
            // fechar antes de tentar reconectar. No-op quando inativo (frota pequena).
            tokio::select! {
                _ = self.circuit.wait_if_open() => {}
                _ = self.shutdown.cancelled() => break,
            }

            self.state.in_world.store(false, Ordering::Relaxed);
            self.state.logged_in.store(false, Ordering::Relaxed);
            self.state.player_id.store(0, Ordering::Relaxed);
            self.state.fight_modes_sent.store(false, Ordering::Relaxed);
            self.state.position_known.store(false, Ordering::Relaxed);
            self.state.pending_walk_dir.store(0, Ordering::Relaxed);
            self.state.local_packets_in.store(0, Ordering::Relaxed);
            // Spectator state reset — if the previous session had parked at
            // the target, decrement the gauge so it reflects only currently
            // parked bots. The swap-then-dec dance avoids dec'ing when the
            // last run never made it to the tile.
            if self.is_spectator
                && self
                    .state
                    .spectator_at_target
                    .swap(false, Ordering::Relaxed)
            {
                self.metrics.dec_spectator_at_target();
            }

            let session_start = Instant::now();

            match self.clone().connect_and_run().await {
                Ok(()) => {
                    // Clean disconnect — reset backoff if session lasted > 30s
                    if session_start.elapsed() > Duration::from_secs(30) {
                        backoff_secs = 3;
                        consecutive_failures = 0;
                        // Sessao estavel: alimenta o breaker com um sucesso pra dissipar
                        // falhas acumuladas na janela.
                        self.circuit.record_success();
                    }
                }
                Err(e) => {
                    if self.shutdown.is_cancelled() {
                        break;
                    }
                    eprintln!("[Bot {}] Error: {}", self.name, e);
                    self.metrics.inc_disconnects();
                    // Conta pro breaker fleet-wide. Falhas "already logged in" NAO
                    // contam — sao esperadas em reconnects e causariam trips espurios.
                    if !self.state.pending_already_logged_in.load(Ordering::Relaxed) {
                        self.circuit.record_failure();
                    }
                    if !self.config.reconnect {
                        break;
                    }

                    consecutive_failures += 1;

                    // If the rejection was AlreadyLoggedIn, ignore the normal
                    // exponential backoff and wait the hard floor. Clear the
                    // flag so the next attempt starts fresh.
                    let already_logged_in = self
                        .state
                        .pending_already_logged_in
                        .swap(false, Ordering::Relaxed);

                    let wait = if already_logged_in {
                        // Do not grow backoff_secs — we want the fleet to
                        // recover normally once the ghost sessions expire.
                        ALREADY_LOGGED_IN_FLOOR_SECS
                    } else if consecutive_failures >= 5 {
                        // After 5 consecutive failures, long cooldown (60s)
                        consecutive_failures = 0;
                        60
                    } else {
                        let w = backoff_secs;
                        backoff_secs = (backoff_secs * 2).min(30); // exponential, cap 30s
                        w
                    };

                    // Reset backoff if the session was stable (> 30s alive)
                    if session_start.elapsed() > Duration::from_secs(30) {
                        backoff_secs = 3;
                        consecutive_failures = 0;
                    }

                    self.metrics.inc_reconnects();
                    tokio::select! {
                        _ = sleep(Duration::from_secs(wait)) => {}
                        _ = self.shutdown.cancelled() => break,
                    }
                }
            }

            if !self.config.reconnect || self.shutdown.is_cancelled() {
                break;
            }
            tokio::select! {
                _ = sleep(Duration::from_secs(1)) => {}
                _ = self.shutdown.cancelled() => break,
            }
        }
    }

    /// Full connection cycle: login protocol -> game protocol -> behavior loops
    ///
    /// Shutdown handling — fix #7: each phase boundary (HTTP login, TCP
    /// connect, challenge read, RSA send) races against the shutdown token
    /// and returns `Ok(())` on cancel. This prevents the bot from completing
    /// a fresh handshake after shutdown has been signalled — otherwise the
    /// server would commit a ghost player that blocks the next test with
    /// "Already online".
    async fn connect_and_run(self: Arc<Self>) -> Result<(), BoxError> {
        // Short-circuit if the parent already asked us to stop (e.g. --duration
        // fired while this bot was still in the staggered launch queue).
        if self.shutdown.is_cancelled() {
            return Ok(());
        }

        // Phase 1: Login protocol (races against shutdown so a mid-HTTP Ctrl+C
        // does not leave the loginserver holding a half-completed auth).
        let (session_key, character_name, game_host, game_port) = tokio::select! {
            r = self.login_protocol() => r?,
            _ = self.shutdown.cancelled() => return Ok(()),
        };

        if self.shutdown.is_cancelled() {
            return Ok(());
        }

        // Phase 2: Game protocol — measure TCP connect time as network latency.
        // Explicit 15s timeout handles high-latency remote servers; races
        // against shutdown so we do not complete a new TCP connect after the
        // fleet has been told to stop.
        let tcp_start = Instant::now();
        let connect_fut = tokio::time::timeout(
            Duration::from_secs(15),
            TcpStream::connect(format!("{}:{}", game_host, game_port)),
        );
        let connect_res = tokio::select! {
            r = connect_fut => r,
            _ = self.shutdown.cancelled() => return Ok(()),
        };
        let mut stream = match connect_res {
            Err(_) => {
                self.metrics.inc_error(ErrorCategory::TcpConnectTimeout);
                return Err("tcp connect: timeout after 15s".into());
            }
            Ok(Err(e)) => {
                // Distinguish ConnectionRefused (server socket closed) from
                // other network errors (routing, unreachable, DNS).
                let kind = e.kind();
                let cat = if kind == std::io::ErrorKind::ConnectionRefused {
                    ErrorCategory::TcpConnectRefused
                } else if kind == std::io::ErrorKind::TimedOut {
                    ErrorCategory::TcpConnectTimeout
                } else {
                    ErrorCategory::TcpConnectOther
                };
                self.metrics.inc_error(cat);
                return Err(format!("tcp connect: {}", e).into());
            }
            Ok(Ok(s)) => s,
        };
        self.metrics
            .record_net_latency(tcp_start.elapsed().as_micros() as u64);
        // Disable Nagle's algorithm: reduces latency for small packets (important on high-RTT links)
        let _ = stream.set_nodelay(true);

        if self.shutdown.is_cancelled() {
            return Ok(());
        }

        // Server sends first: read challenge (10s timeout for slow servers)
        // Format: [u16 blockCount][u32 adler32_checksum][payload: blockCount*8 bytes]
        // Challenge payload: [u8 0x01][u8 0x1F][u32 timestamp][u8 random][u8 0x71]
        let mut header = [0u8; 2];
        let hdr_fut = tokio::time::timeout(Duration::from_secs(10), stream.read_exact(&mut header));
        let hdr_res = tokio::select! {
            r = hdr_fut => r,
            _ = self.shutdown.cancelled() => return Ok(()),
        };
        match hdr_res {
            Err(_) => {
                self.metrics.inc_error(ErrorCategory::HandshakeTimeout);
                return Err("challenge read: timeout after 10s".into());
            }
            Ok(Err(e)) => {
                // UnexpectedEof = server accepted then closed (rate-limit /
                // ban / overload); other kinds = real network error.
                let cat = if e.kind() == std::io::ErrorKind::UnexpectedEof {
                    ErrorCategory::HandshakeEof
                } else {
                    ErrorCategory::TcpConnectOther
                };
                self.metrics.inc_error(cat);
                return Err(format!("challenge read: {}", e).into());
            }
            Ok(Ok(_)) => {}
        }
        let block_count = u16::from_le_bytes(header) as usize;
        let body_size = block_count * 8 + 4; // 4 bytes checksum + blocks
        let mut challenge_msg = vec![0u8; body_size];
        let body_fut = tokio::time::timeout(
            Duration::from_secs(10),
            stream.read_exact(&mut challenge_msg),
        );
        let body_res = tokio::select! {
            r = body_fut => r,
            _ = self.shutdown.cancelled() => return Ok(()),
        };
        match body_res {
            Err(_) => {
                self.metrics.inc_error(ErrorCategory::HandshakeTimeout);
                return Err("challenge body: timeout after 10s".into());
            }
            Ok(Err(e)) => {
                let cat = if e.kind() == std::io::ErrorKind::UnexpectedEof {
                    ErrorCategory::HandshakeEof
                } else {
                    ErrorCategory::TcpConnectOther
                };
                self.metrics.inc_error(cat);
                return Err(format!("challenge body: {}", e).into());
            }
            Ok(Ok(_)) => {}
        }
        self.metrics.inc_packets_in();
        self.state.local_packets_in.fetch_add(1, Ordering::Relaxed);
        self.metrics.add_bytes_in((2 + body_size) as i64);

        // challenge_msg: [u32 checksum][u8 0x01][u8 0x1F][u32 ts][u8 rand][u8 0x71]
        if challenge_msg.len() < 12 || challenge_msg[4] != 0x01 || challenge_msg[5] != 0x1F {
            self.metrics.inc_error(ErrorCategory::PacketDecrypt);
            return Err(format!(
                "Invalid challenge: len={}, bytes={:02X?}",
                challenge_msg.len(),
                &challenge_msg[..challenge_msg.len().min(12)]
            )
            .into());
        }

        let timestamp = u32::from_le_bytes([
            challenge_msg[6],
            challenge_msg[7],
            challenge_msg[8],
            challenge_msg[9],
        ]);
        let random_byte = challenge_msg[10];

        let mut rng = rand::make_rng::<StdRng>();
        let xtea_key: [u32; 4] = [rng.random(), rng.random(), rng.random(), rng.random()];

        // Last chance to bail before we send the RSA login packet. Once the
        // server has the login packet it will commit a player session that
        // we'd have to clean up otherwise.
        if self.shutdown.is_cancelled() {
            return Ok(());
        }

        self.send_game_login(
            &mut stream,
            &xtea_key,
            &session_key,
            &character_name,
            timestamp,
            random_byte,
        )
        .await?;

        let (read_half, write_half) = tokio::io::split(stream);
        let writer: Writer = Arc::new(Mutex::new(write_half));
        let client_seq = Arc::new(AtomicU32::new(0));
        let cancel = self.shutdown.child_token();

        macro_rules! spawn_task {
            ($method:ident, $read_half:expr) => {{
                let bot = self.clone();
                let key = xtea_key;
                let c = cancel.clone();
                let w = writer.clone();
                let s = client_seq.clone();
                tokio::spawn(async move { bot.$method($read_half, &key, &w, &s, &c).await })
            }};
            ($method:ident) => {{
                let bot = self.clone();
                let key = xtea_key;
                let c = cancel.clone();
                let w = writer.clone();
                let s = client_seq.clone();
                tokio::spawn(async move { bot.$method(&key, &w, &s, &c).await })
            }};
        }

        let read_task = {
            let bot = self.clone();
            let key = xtea_key;
            let c = cancel.clone();
            let w = writer.clone();
            let s = client_seq.clone();
            tokio::spawn(async move {
                let mut rh = read_half;
                let r = bot.read_loop(&mut rh, &key, &w, &s).await;
                c.cancel();
                r
            })
        };

        let game_task = spawn_task!(game_loop); // unified: heal → combat → explore
        let ping_task = spawn_task!(ping_loop);

        tokio::select! {
            r = read_task => { cancel.cancel(); r??; }
            r = game_task => { cancel.cancel(); r??; }
            r = ping_task => { cancel.cancel(); r??; }
        }

        self.state.in_world.store(false, Ordering::Relaxed);
        Ok(())
    }

    // =========================================================================
    // Phase 1: HTTP login (POST JSON to login URL)
    // =========================================================================

    async fn login_protocol(&self) -> Result<(String, String, String, u16), BoxError> {
        let http_client = &*HTTP_CLIENT;

        // Znote AAC login.php format (email-based login)
        let payload = serde_json::json!({
            "type": "login",
            "email": self.name,
            "password": self.password,
            "stayloggedin": true,
        });

        let resp = match http_client
            .post(&self.config.login_url)
            .header("Content-Type", "application/json")
            .header("User-Agent", "Mozilla/5.0")
            .json(&payload)
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                // Transport failure (DNS, connection refused, timeout at
                // reqwest layer, TLS error). Route to LoginHttpOther.
                self.metrics.inc_error(ErrorCategory::LoginHttpOther);
                self.metrics
                    .record_login_failure(&format!("HTTP transport: {}", e));
                return Err(Box::new(e));
            }
        };

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            let cat = if status.as_u16() == 429 {
                ErrorCategory::LoginHttp429
            } else if status.as_u16() == 401 || status.as_u16() == 403 {
                ErrorCategory::LoginHttpAuth
            } else if status.is_server_error() {
                ErrorCategory::LoginHttp5xx
            } else {
                ErrorCategory::LoginHttpOther
            };
            self.metrics.inc_error(cat);
            self.metrics
                .record_login_failure(&format!("HTTP {}", status));
            return Err(format!("HTTP login failed: {} - {}", status, body).into());
        }

        let json: serde_json::Value = resp.json().await?;

        // Check for error in response — classify and route to the right bucket.
        // AlreadyOnline also sets `pending_already_logged_in` so run() picks
        // the 45s floor instead of the 3s exponential backoff.
        if let Some(err) = json.get("errorMessage").and_then(|v| v.as_str()) {
            let cat = classify_login_server_error(err);
            self.metrics.inc_error(cat);
            if matches!(cat, ErrorCategory::LoginAlreadyOnline) {
                self.state
                    .pending_already_logged_in
                    .store(true, Ordering::Relaxed);
            }
            self.metrics
                .record_login_failure(&format!("Server: {}", err));
            return Err(format!("Login error: {}", err).into());
        }
        if let Some(err) = json.get("error").and_then(|v| v.as_str()) {
            let cat = classify_login_server_error(err);
            self.metrics.inc_error(cat);
            if matches!(cat, ErrorCategory::LoginAlreadyOnline) {
                self.state
                    .pending_already_logged_in
                    .store(true, Ordering::Relaxed);
            }
            self.metrics
                .record_login_failure(&format!("Server: {}", err));
            return Err(format!("Login error: {}", err).into());
        }

        // Extract session key
        let session_key = json
            .get("session")
            .and_then(|s| s.get("sessionkey").or_else(|| s.get("key")))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                // Fallback: construct session key as "account\npassword"
                format!("{}\n{}", self.name, self.password)
            });

        // Extract character name (first character)
        let character_name = json
            .get("playdata")
            .and_then(|pd| pd.get("characters"))
            .and_then(|chars| chars.as_array())
            .and_then(|arr| arr.first())
            .and_then(|ch| {
                ch.get("name")
                    .or_else(|| ch.get("worldplayer"))
                    .and_then(|v| v.as_str())
            })
            .map(|s| s.to_string())
            .unwrap_or_default();

        if character_name.is_empty() {
            self.metrics.inc_error(ErrorCategory::LoginServerOther);
            self.metrics.record_login_failure("No characters");
            return Err("No characters found in login response".into());
        }

        // Extract game host/port from worlds
        let game_host = self.config.host.clone();
        let game_port = self.config.game_port;

        if let Some(worlds) = json
            .get("playdata")
            .and_then(|pd| pd.get("worlds"))
            .and_then(|w| w.as_array())
        {
            if let Some(world) = worlds.first() {
                if let Some(_host) = world
                    .get("externaladdress")
                    .or_else(|| world.get("ip"))
                    .or_else(|| world.get("host"))
                    .and_then(|v| v.as_str())
                {}
                if let Some(_port) = world
                    .get("externalport")
                    .or_else(|| world.get("port"))
                    .or_else(|| world.get("gameport"))
                    .and_then(|v| v.as_u64())
                {}
            }
        }

        Ok((session_key, character_name, game_host, game_port))
    }

    // =========================================================================
    // Phase 2: Game login packet
    // =========================================================================

    async fn send_game_login(
        &self,
        stream: &mut TcpStream,
        xtea_key: &[u32; 4],
        session_key: &str,
        character_name: &str,
        timestamp: u32,
        random_byte: u8,
    ) -> Result<(), BoxError> {
        let mut rsa_plain = [0u8; 128];
        let mut pos = 0;

        rsa_plain[pos] = 0x00;
        pos += 1;

        for &k in xtea_key {
            rsa_plain[pos..pos + 4].copy_from_slice(&k.to_le_bytes());
            pos += 4;
        }

        rsa_plain[pos] = 0; // gamemaster flag
        pos += 1;

        // Session key
        let sk = session_key.as_bytes();
        // Bounds check: fixed overhead (18) + sk_len_field(2) + sk + cn_len_field(2) + cn + challenge(5) must fit 128
        let cn = character_name.as_bytes();
        let required = pos + 2 + sk.len() + 2 + cn.len() + 5;
        if required > 128 {
            return Err(format!(
                "RSA block overflow: session_key({}) + char_name({}) need {} bytes, max 128",
                sk.len(),
                cn.len(),
                required
            )
            .into());
        }
        rsa_plain[pos..pos + 2].copy_from_slice(&(sk.len() as u16).to_le_bytes());
        pos += 2;
        rsa_plain[pos..pos + sk.len()].copy_from_slice(sk);
        pos += sk.len();

        // Character name
        rsa_plain[pos..pos + 2].copy_from_slice(&(cn.len() as u16).to_le_bytes());
        pos += 2;
        rsa_plain[pos..pos + cn.len()].copy_from_slice(cn);
        pos += cn.len();

        // Challenge
        rsa_plain[pos..pos + 4].copy_from_slice(&timestamp.to_le_bytes());
        pos += 4;
        rsa_plain[pos] = random_byte;

        let rsa_encrypted = self.rsa.encrypt(&rsa_plain);

        // Build inner payload (what goes inside the block envelope)
        // First byte is opcode 0x0A (CLIENT_PENDING_GAME) - server skips it via skipBytes(2)
        let mut inner = OutputMessage::new();
        inner.add_u8(0x0A); // CLIENT_PENDING_GAME opcode
        inner.add_u16(2); // OS (Windows)
        inner.add_u16(self.config.protocol_version);
        inner.add_u32(self.config.client_version);
        inner.add_string(&self.config.client_version_string);
        inner.add_string(""); // Asset hash
        inner.add_u8(0); // Preview state
        inner.add_bytes(&rsa_encrypted);

        let inner_bytes = inner.into_bytes();

        // Wrap in block format: [u16 blockCount][u32 checksum][u8 paddingSize][payload][padding]
        // Total encrypted area = paddingSize_byte(1) + payload + padding, must be multiple of 8
        let total_with_pad_byte = 1 + inner_bytes.len();
        let padding = (8 - (total_with_pad_byte % 8)) % 8;
        let padded_len = total_with_pad_byte + padding;

        let mut block_data = vec![0u8; padded_len];
        block_data[0] = padding as u8; // paddingSize byte
        block_data[1..1 + inner_bytes.len()].copy_from_slice(&inner_bytes);

        let block_count = (padded_len / 8) as u16;
        let checksum = adler32(&block_data);

        // Wire: [u16 blockCount][u32 checksum][block_data]
        let mut packet = Vec::with_capacity(2 + 4 + padded_len);
        packet.extend_from_slice(&block_count.to_le_bytes());
        packet.extend_from_slice(&checksum.to_le_bytes());
        packet.extend_from_slice(&block_data);

        self.metrics.add_bytes_out(packet.len() as i64);
        self.metrics.inc_sent();

        let start = Instant::now();
        stream.write_all(&packet).await?;
        self.metrics
            .add_drain_us(start.elapsed().as_micros() as u64);

        Ok(())
    }

    // =========================================================================
    // Read loop
    // =========================================================================

    async fn read_loop<R: AsyncReadExt + Unpin>(
        &self,
        reader: &mut R,
        xtea_key: &[u32; 4],
        writer: &Writer,
        client_seq: &Arc<AtomicU32>,
    ) -> Result<(), BoxError> {
        let mut server_seq: u32 = 0;
        let mut first_message = true;

        loop {
            let mut header = [0u8; 2];
            reader.read_exact(&mut header).await.map_err(|e| {
                let phase = if self.state.in_world.load(Ordering::Relaxed) {
                    "in_world"
                } else if self.state.logged_in.load(Ordering::Relaxed) {
                    "post_login"
                } else {
                    "pre_login"
                };
                format!("{} read: {}", phase, e)
            })?;
            let block_count = u16::from_le_bytes(header) as usize;

            let body_size = 4 + block_count * 8;
            let mut body = vec![0u8; body_size];
            reader.read_exact(&mut body).await?;

            self.metrics.inc_packets_in();
            self.state.local_packets_in.fetch_add(1, Ordering::Relaxed);
            self.metrics.add_bytes_in((2 + body_size) as i64);
            // Spectator inbound bookkeeping: count every wire packet this
            // spectator receives. We use the wire size (header + body) so the
            // number is directly comparable to `bytes_in` on the main metric.
            // Cheap Relaxed atomics; no-op for non-spectators.
            if self.is_spectator {
                self.metrics.add_spectator_packet((2 + body_size) as u64);
            }

            let seq_or_checksum = u32::from_le_bytes([body[0], body[1], body[2], body[3]]);

            if first_message {
                first_message = false;
            } else {
                if seq_or_checksum == 0 {
                    continue; // Connection-level keepalive, skip
                }
                server_seq += 1;
                if server_seq >= 0x7FFFFFFF {
                    server_seq = 0;
                }
            }

            let encrypted = &mut body[4..];
            if encrypted.is_empty() || !encrypted.len().is_multiple_of(8) {
                continue;
            }
            xtea::decrypt(encrypted, xtea_key);

            let padding_size = encrypted[0] as usize;
            let inner_end = encrypted.len().saturating_sub(padding_size);

            if inner_end <= 1 {
                continue;
            }

            let payload = &encrypted[1..inner_end];

            let compressed = (seq_or_checksum & 0x80000000) != 0;
            let payload_vec;
            let payload_ref = if compressed {
                payload_vec = match decompress(payload) {
                    Ok(d) => d,
                    Err(_) => {
                        self.metrics
                            .inc_error(crate::metrics::ErrorCategory::ZlibDecompress);
                        continue;
                    }
                };
                &payload_vec[..]
            } else {
                payload
            };

            self.process_payload(payload_ref, writer, xtea_key, client_seq)
                .await;
        }
    }

    async fn process_payload(
        &self,
        payload: &[u8],
        writer: &Writer,
        xtea_key: &[u32; 4],
        client_seq: &Arc<AtomicU32>,
    ) {
        // Ping handling: proactive ping_loop sends 0x1D + 0x1E every 4 seconds.
        // The structured parser below takes the 0x1E echo as the RTT sample.

        // Heuristic 0x64 scanner: runs when position is unknown (initial login).
        // Needed because the first payload contains many opcodes (0xEE, 0xE8, etc.)
        // that the skip table can't always handle, preventing structured parser
        // from reaching 0x64. Floor changes are now handled by the structured 0xBE/0xBF.
        if !self.state.position_known.load(Ordering::Relaxed) && payload.len() > 6 {
            for i in 0..payload.len().saturating_sub(6) {
                if payload[i] != 0x64 {
                    continue;
                }
                let x = u16::from_le_bytes([payload[i + 1], payload[i + 2]]);
                let y = u16::from_le_bytes([payload[i + 3], payload[i + 4]]);
                let z = payload[i + 5];

                // Strict validation: reasonable position AND z >= 1 (z=0 is world top, no spawns)
                if x > 100 && y > 100 && (1..=15).contains(&z) {
                    self.state.position_known.store(true, Ordering::Relaxed);
                    self.state.set_position(x, y, z);
                    self.state.spawn_x.store(x, Ordering::Relaxed);
                    self.state.spawn_y.store(y, Ordering::Relaxed);
                    self.state.spawn_z.store(z, Ordering::Relaxed);
                    if let Ok(mut exp) = self.state.exploration.lock() {
                        exp.reset();
                        exp.mark_visited(x, y, z);
                        self.metrics.inc_exploration_resets();
                    }
                    self.state.move_confirmed.notify_one();

                    if self.bot_index == 1 {
                        eprintln!("[BOT1] heuristic spawn_z={} pos=({},{},{})", z, x, y, z);
                    }

                    // Parse map tiles and populate creature_positions
                    if let Some(ref db) = self.item_db {
                        let center = Position { x, y, z };
                        let mut map_msg = InputMessage::new(payload[i + 6..].to_vec());
                        if let Ok(mut local_map) = self.state.local_map.lock() {
                            let parsed = map::parse_map_description(
                                &mut map_msg,
                                &mut local_map,
                                center,
                                db,
                            );
                            self.metrics.add_tiles_parsed(parsed as u64);
                            // Mirror stable tile facts into the shared atlas.
                            self.merge_local_map_to_atlas(&local_map);

                            if let Ok(mut cmap) = self.state.creature_positions.lock() {
                                cmap.clear();
                                let mut monster_count = 0u32;
                                for gx in 0..map::MAP_WIDTH {
                                    for gy in 0..map::MAP_HEIGHT {
                                        let tile = &local_map.tiles[gx][gy];
                                        if tile.has_creature
                                            && tile.creature_id != 0
                                            && map::is_monster_id(tile.creature_id)
                                        {
                                            monster_count += 1;
                                            cmap.insert(
                                                tile.creature_id,
                                                local_map.grid_to_world(gx, gy),
                                            );
                                            self.metrics.inc_creatures_detected();
                                        }
                                    }
                                }
                                self.state
                                    .creatures_tracked
                                    .store(cmap.len() as u32, Ordering::Relaxed);
                                if self.bot_index == 1 {
                                    eprintln!(
                                        "[BOT1] heuristic 0x64 z={} tiles={} monsters={}",
                                        z, parsed, monster_count
                                    );
                                }
                            }
                        }
                    }
                    break;
                }
            }
        }

        // Heuristic damage scanner (fallback when structured 0xB4 parser isn't reached)
        if payload.len() >= 11 {
            for i in 0..=payload.len() - 11 {
                if payload[i..].starts_with(b"You lose ") {
                    *self.state.last_damage.lock().await = Instant::now();
                    self.metrics.inc_damage_taken();
                }
                // DAMAGE_DEALT: "X loses Y due to your attack" or "due to your critical attack"
                if payload[i..].starts_with(b"due to your ") {
                    *self.state.last_attack.lock().await = Instant::now();
                    self.metrics.inc_damage_dealt();
                }
            }
        }

        // Fallback: if THIS bot received several packets but never saw 0x17,
        // mark as in_world anyway (server accepted the login).
        if !self.state.in_world.load(Ordering::Relaxed)
            && !self.state.logged_in.load(Ordering::Relaxed)
        {
            // Count packets for THIS bot only (not global) — if we got more than 5, we're in.
            let local_pkts = self.state.local_packets_in.load(Ordering::Relaxed);
            if local_pkts > 5 {
                self.state.logged_in.store(true, Ordering::Relaxed);
                self.state.in_world.store(true, Ordering::Relaxed);
                *self.state.in_world_since.lock().await = Instant::now();
                self.metrics.inc_login_successes();
                self.metrics.inc_in_world_events();

                // Send fight modes on fallback detection
                if !self.state.fight_modes_sent.swap(true, Ordering::Relaxed) {
                    let mut m = OutputMessage::new();
                    m.add_u8(0xA0);
                    m.add_u8(self.config.fight_mode);
                    m.add_u8(if self.config.enable_chase { 1 } else { 0 });
                    m.add_u8(if self.config.safe_fight { 1 } else { 0 });
                    let _ = self
                        .send_game_packet(writer, xtea_key, client_seq, m.as_bytes())
                        .await;
                }
            }
        }

        // Parse opcodes from server payload using InputMessage for proper sequential parsing.
        // Server payload can contain multiple concatenated messages.
        // Known-size opcodes use `continue` to parse the next one.
        // Variable/complex opcodes use `break` since we can't determine their length.
        let mut msg = InputMessage::new(payload.to_vec());

        while msg.remaining() > 0 {
            let op = msg.get_u8();
            // Spectate-convergence: count the broadcast opcodes we care about
            // BEFORE dispatch. Some of these (0x83) are otherwise handled by
            // the skip table, so hooking at dispatch is the only place both
            // structured and skipped paths funnel through.
            if self.is_spectator {
                match op {
                    0x6D => self.metrics.inc_spectator_creature_broadcast(),
                    0x83 => self.metrics.inc_spectator_effect(),
                    0xB4 => self.metrics.inc_spectator_text_message(),
                    _ => {}
                }
            }
            match op {
                // PENDING_STATE (0x0A): server acknowledges pending state, no data
                0x0A => {
                    continue;
                }

                // ENTER_GAME (0x0F): server confirms world entry, no data body
                0x0F => {
                    self.state.in_world.store(true, Ordering::Relaxed);
                    *self.state.in_world_since.lock().await = Instant::now();
                    self.metrics.inc_in_world_events();
                    continue;
                }

                // LOGIN_ERROR (0x14): server rejected login, read error string.
                // Crystal closes the connection right after sending 0x14, so
                // the read_loop will hit EOF shortly and propagate an error
                // back up to run(). We set `pending_already_logged_in` here
                // when the rejection text matches the "already online" class
                // so that run() picks the 45s hard floor instead of 3s.
                0x14 => {
                    let error_text = msg.get_string();
                    let cat = classify_game_login_error(&error_text);
                    self.metrics.inc_error(cat);
                    if matches!(cat, ErrorCategory::GameAlreadyLogged) {
                        self.state
                            .pending_already_logged_in
                            .store(true, Ordering::Relaxed);
                    }
                    self.metrics
                        .record_login_failure(&format!("Game: {}", error_text));
                    continue;
                }

                // LOGIN_SUCCESS (0x17): fully parsed so structured parser can continue to 0x64.
                // Crystal Server format: u32 playerId, u16 serverBeat,
                // double speedA(5B), double speedB(5B), double speedC(5B),
                // [u8 bugReport if oldProtocol], u8 canChangePvpFrame,
                // u8 expertModeEnabled, string storeImagesUrl, u16 coinPacketSize,
                // [u8 exivaButtonEnabled if !oldProtocol]
                // Doubles use custom encoding: 1 byte precision + 4 byte scaled u32 = 5 bytes each
                0x17 => {
                    // Need: 4+2+15+2 = 23 bytes minimum before string
                    if msg.remaining() < 23 {
                        break;
                    }
                    let player_id = msg.get_u32();
                    let _beat_duration = msg.get_u16();
                    // Parse speed formula coefficients (3x custom double: u8 precision + u32 scaled)
                    let speed_a = read_network_double(&mut msg);
                    let speed_b = read_network_double(&mut msg);
                    let speed_c = read_network_double(&mut msg);
                    if let Ok(mut coeffs) = self.state.speed_coefficients.lock() {
                        *coeffs = (speed_a, speed_b, speed_c);
                    }
                    // Try both protocol variants: oldProtocol has bugReport byte here
                    // We peek ahead to determine: if remaining data parses correctly
                    // with 3 bytes (pvp+expert+bugReport), use old; else use 2 bytes (pvp+expert)
                    msg.skip(2); // u8 canChangePvpFrame + u8 expertModeEnabled
                    let _store_url = msg.get_string(); // variable-length string
                    if msg.remaining() >= 3 {
                        msg.skip(3); // u16 coinPacketSize + u8 exivaButtonEnabled
                    } else if msg.remaining() >= 2 {
                        msg.skip(2); // u16 coinPacketSize only
                    }

                    self.state.player_id.store(player_id, Ordering::Relaxed);
                    self.state.logged_in.store(true, Ordering::Relaxed);
                    self.state.in_world.store(true, Ordering::Relaxed);
                    *self.state.in_world_since.lock().await = Instant::now();
                    self.metrics.inc_login_successes();
                    self.metrics.inc_in_world_events();

                    // Send fight modes immediately after login success
                    if !self.state.fight_modes_sent.swap(true, Ordering::Relaxed) {
                        let mut m = OutputMessage::new();
                        m.add_u8(0xA0);
                        m.add_u8(self.config.fight_mode);
                        m.add_u8(if self.config.enable_chase { 1 } else { 0 });
                        m.add_u8(if self.config.safe_fight { 1 } else { 0 });
                        let _ = self
                            .send_game_packet(writer, xtea_key, client_seq, m.as_bytes())
                            .await;
                    }

                    continue; // Fully parsed — structured parser continues to 0x64
                }

                // SERVER_PINGBACK (0x1E): the server's echo of our 0x1D, closes the RTT sample.
                // Never answer it: Crystal echoes every 0x1D with another 0x1E, so a reply
                // starts an endless ping-pong (~100 packets/s) that trips maxPacketsPerSecond.
                0x1E => {
                    // Measure RTT if we have a pending ping timestamp
                    if let Ok(mut sent) = self.state.ping_sent_at.lock() {
                        if let Some(t) = sent.take() {
                            let rtt_us = t.elapsed().as_micros() as u64;
                            self.metrics.record_srt(rtt_us);
                        }
                    }
                    continue;
                }

                // SERVER_PING_BACK (0x1D): server acknowledges our ping, no data
                0x1D => {
                    continue;
                }

                // SERVER_PLAYER_STATS (0xA0): HP, Mana, and other stats
                // New protocol layout (55 bytes total):
                // u32 hp, u32 maxHp, u32 freeCap, u64 exp, u16 level,
                // u16 levelPct, u16 baseXp, u16 grindXp, u16 xpBoost,
                // u16 staminaXp, u32 mana, u32 maxMana,            [= 32 bytes]
                // u8 soul, u16 stamina, u16 baseSpeed, u16 food,
                // u16 offlineTraining, u16 xpBoostTime, u8 storeXp,
                // u32 manaShield, u32 maxManaShield                 [= 23 bytes]
                0xA0 => {
                    if msg.remaining() >= 55 {
                        let hp = msg.get_u32();
                        let max_hp = msg.get_u32();
                        let _free_cap = msg.get_u32();
                        let _exp = msg.get_u64();
                        let _level = msg.get_u16();
                        let _level_pct = msg.get_u16();
                        let _base_xp = msg.get_u16();
                        let _grind_xp = msg.get_u16();
                        let _xp_boost = msg.get_u16();
                        let _stamina_xp = msg.get_u16();
                        let mana = msg.get_u32();
                        let max_mana = msg.get_u32();

                        self.state.health.store(hp, Ordering::Relaxed);
                        self.state.max_health.store(max_hp, Ordering::Relaxed);
                        self.state.mana.store(mana, Ordering::Relaxed);
                        self.state.max_mana.store(max_mana, Ordering::Relaxed);

                        // Parse remaining fields: soul(1) + stamina(2) + baseSpeed(2) + rest(18)
                        let _soul = msg.get_u8();
                        let _stamina = msg.get_u16();
                        let base_speed = msg.get_u16();
                        self.state.speed.store(base_speed, Ordering::Relaxed);
                        msg.skip(18); // food + offline + xpBoost + store + shields
                        continue;
                    }
                    break; // Not enough data
                }

                // TEXT_MESSAGE (0xB4): u8 messageType + type-specific data + string
                // Some message types prepend position/damage/channel data before the text.
                0xB4 => {
                    if msg.remaining() < 1 {
                        break;
                    }
                    let msg_type = msg.get_u8();
                    match msg_type {
                        // DAMAGE_DEALT(23), DAMAGE_RECEIVED(24), DAMAGE_OTHERS(27):
                        // position(5) + u32 primary + u8 color + u32 secondary + u8 color
                        23 | 24 | 27 => {
                            msg.skip(5 + 4 + 1 + 4 + 1);
                        }
                        // HEALED(25), HEALED_OTHERS(28):
                        // position(5) + u32 primary + u8 color
                        25 | 28 => {
                            msg.skip(5 + 4 + 1);
                        }
                        // EXPERIENCE(26), EXPERIENCE_OTHERS(29):
                        // position(5) + u64 primary + u8 color (new protocol)
                        26 | 29 => {
                            msg.skip(5 + 8 + 1);
                        }
                        // GUILD(33), PARTY_MANAGEMENT(34), PARTY(35): u16 channelId
                        33..=35 => {
                            msg.skip(2);
                        }
                        _ => {}
                    }
                    let text = msg.get_string();

                    if text.contains("You lose ") {
                        *self.state.last_damage.lock().await = Instant::now();
                        self.metrics.inc_damage_taken();
                    }
                    if text.contains("due to your ") {
                        *self.state.last_attack.lock().await = Instant::now();
                        self.metrics.inc_damage_dealt();
                    }

                    continue;
                }

                // SERVER_MAP_DESCRIPTION (0x64): full map load (after login or teleport)
                // Format: [u16 x][u16 y][u8 z] + variable tile data
                0x64 => {
                    if msg.remaining() < 5 {
                        break;
                    }
                    let x = msg.get_u16();
                    let y = msg.get_u16();
                    let z = msg.get_u8();
                    // Reject invalid z (protocol desync or teleport to void)
                    if z > 15 {
                        eprintln!(
                            "[BOT{:03}] REJECT 0x64 invalid z={} at ({},{})",
                            self.bot_index, z, x, y
                        );
                        break;
                    }
                    let was_known = self.state.position_known.swap(true, Ordering::Relaxed);
                    self.state.set_position(x, y, z);
                    // Record spawn position on first map load
                    if self.state.spawn_z.load(Ordering::Relaxed) == 255 {
                        self.state.spawn_x.store(x, Ordering::Relaxed);
                        self.state.spawn_y.store(y, Ordering::Relaxed);
                        self.state.spawn_z.store(z, Ordering::Relaxed);
                        if self.bot_index == 1 {
                            eprintln!("[BOT1] spawn_z={} pos=({},{},{})", z, x, y, z);
                        }
                    }
                    if let Ok(mut exp) = self.state.exploration.lock() {
                        exp.reset();
                        exp.mark_visited(x, y, z);
                        self.metrics.inc_exploration_resets();
                    }
                    // Parse tile data only if appearances DB is loaded — without it
                    // we cannot know per-item byte counts, so we must stop parsing here.
                    let Some(ref db) = self.item_db else {
                        self.state.move_confirmed.notify_one();
                        if was_known {
                            self.metrics.inc_teleports();
                        }
                        break;
                    };
                    let center = Position { x, y, z };
                    if let Ok(mut local_map) = self.state.local_map.lock() {
                        let parsed =
                            map::parse_map_description(&mut msg, &mut local_map, center, db);
                        self.metrics.add_tiles_parsed(parsed as u64);
                        // Mirror stable tile facts into the shared atlas.
                        self.merge_local_map_to_atlas(&local_map);
                        // Populate creature_positions from freshly parsed map
                        if let Ok(mut cmap) = self.state.creature_positions.lock() {
                            cmap.clear(); // Clear stale positions from previous area
                            let mut creature_count = 0u32;
                            let mut monster_count = 0u32;
                            for gx in 0..map::MAP_WIDTH {
                                for gy in 0..map::MAP_HEIGHT {
                                    let tile = &local_map.tiles[gx][gy];
                                    if tile.has_creature && tile.creature_id != 0 {
                                        creature_count += 1;
                                        let cpos = local_map.grid_to_world(gx, gy);
                                        // Only track monsters (0x50000001+), not players
                                        if map::is_monster_id(tile.creature_id) {
                                            monster_count += 1;
                                            cmap.insert(tile.creature_id, cpos);
                                            self.metrics.inc_creatures_detected();
                                        }
                                    }
                                }
                            }
                            self.state
                                .creatures_tracked
                                .store(cmap.len() as u32, Ordering::Relaxed);
                            if self.bot_index == 1 {
                                eprintln!(
                                    "[BOT1] 0x64 z={} tiles={} creatures={} monsters={}",
                                    z, parsed, creature_count, monster_count
                                );
                            }
                        }
                    }
                    self.state.move_confirmed.notify_one();
                    if was_known {
                        self.metrics.inc_teleports();
                    }
                    // parse_map_description consumed all tile bytes; cursor is at the next opcode.
                    continue;
                }

                // MAP_MOVE (0x65-0x68): position update + parse new edge tiles
                // IMPORTANT: notify AFTER scroll parse so explorer sees updated map
                0x65..=0x68 => {
                    match op {
                        0x65 => self
                            .state
                            .update_position(|x, y, z| (x, y.wrapping_sub(1), z)),
                        0x66 => self
                            .state
                            .update_position(|x, y, z| (x.wrapping_add(1), y, z)),
                        0x67 => self
                            .state
                            .update_position(|x, y, z| (x, y.wrapping_add(1), z)),
                        0x68 => self
                            .state
                            .update_position(|x, y, z| (x.wrapping_sub(1), y, z)),
                        _ => unreachable!(),
                    }
                    // Parse new edge tiles BEFORE notifying explorer
                    if let Some(ref db) = self.item_db {
                        let (px, py, pz) = self.state.get_position();
                        let new_center = map::Position {
                            x: px,
                            y: py,
                            z: pz,
                        };
                        if let Ok(mut local_map) = self.state.local_map.lock() {
                            let parsed =
                                map::parse_map_scroll(&mut msg, &mut local_map, new_center, op, db);
                            self.metrics.add_tiles_parsed(parsed as u64);
                            // Mirror stable tile facts into the shared atlas.
                            // Scrolls shift the grid, so all 18x14 slots
                            // are still valid and worth re-syncing.
                            self.merge_local_map_to_atlas(&local_map);
                        }
                    }
                    // Now notify — explorer will see consistent position + map
                    self.state.move_confirmed.notify_one();
                    break; // Remaining data from other floors
                }

                // MOVE_CREATURE (0x6D): creature moved from src to dst
                // Parse to update creature position tracking and LocalMap for chase-to-melee.
                // Format: src(position 5+1 bytes OR 0xFFFF+creatureId 6 bytes) + dst position(5 bytes)
                0x6D => {
                    if msg.remaining() < 11 {
                        break;
                    }
                    let src_x = msg.get_u16();
                    let (src_y, _src_z, creature_id_hint) = if src_x != 0xFFFF {
                        let sy = msg.get_u16();
                        let sz = msg.get_u8();
                        msg.skip(1); // stackPos
                        (sy, sz, 0u32)
                    } else {
                        (0u16, 0u8, msg.get_u32())
                    };
                    let dst_x = msg.get_u16();
                    let dst_y = msg.get_u16();
                    let dst_z = msg.get_u8();

                    self.metrics.inc_creature_moves();

                    let (_, _, bot_z) = self.state.get_position();

                    // Determine creature ID:
                    // 1. Direct hint (when src is 0xFFFF)
                    // 2. LocalMap tile at src position (reliable)
                    let cid = if creature_id_hint != 0 {
                        creature_id_hint
                    } else if src_x != 0xFFFF {
                        let map_lock = self.state.local_map.lock().unwrap();
                        map_lock.creature_at(src_x, src_y).unwrap_or(0)
                    } else {
                        0
                    };

                    // Update LocalMap: move creature from src tile to dst tile
                    if cid != 0 {
                        let mut map_lock = self.state.local_map.lock().unwrap();
                        if map_lock.valid {
                            // Clear creature from src tile + reset blocked_count
                            // (creature leaving means tile is likely walkable again)
                            if src_x != 0xFFFF {
                                if let Some((gx, gy)) = map_lock.world_to_grid(src_x, src_y) {
                                    if map_lock.tiles[gx][gy].creature_id == cid {
                                        map_lock.tiles[gx][gy].has_creature = false;
                                        map_lock.tiles[gx][gy].creature_id = 0;
                                        map_lock.tiles[gx][gy].blocked_count = 0;
                                    }
                                }
                            }
                            // Set creature on dst tile (same z-level only)
                            if dst_z == map_lock.center.z {
                                if let Some((gx, gy)) = map_lock.world_to_grid(dst_x, dst_y) {
                                    map_lock.tiles[gx][gy].has_creature = true;
                                    map_lock.tiles[gx][gy].creature_id = cid;
                                }
                            }
                        }
                    }

                    // Update creature_positions HashMap (same floor, within viewport)
                    let (bot_x, bot_y, _) = self.state.get_position();
                    let dx_abs = (dst_x as i32 - bot_x as i32).unsigned_abs();
                    let dy_abs = (dst_y as i32 - bot_y as i32).unsigned_abs();
                    let in_viewport = dx_abs <= 15 && dy_abs <= 15;
                    // Track creature if it's a monster (check type from LocalMap, fallback to ID range)
                    let is_attackable_creature = {
                        let map_lock = self.state.local_map.lock().unwrap();
                        let mut ctype = 255u8;
                        if map_lock.valid {
                            // Check old position for creature type
                            for gx in 0..map::MAP_WIDTH {
                                for gy in 0..map::MAP_HEIGHT {
                                    if map_lock.tiles[gx][gy].creature_id == cid {
                                        ctype = map_lock.tiles[gx][gy].creature_type;
                                        break;
                                    }
                                }
                                if ctype != 255 {
                                    break;
                                }
                            }
                        }
                        matches!(ctype, 1 | 3 | 4) || (ctype == 255 && map::is_monster_id(cid))
                    };
                    if cid != 0 && is_attackable_creature && dst_z == bot_z && in_viewport {
                        let dst = Position {
                            x: dst_x,
                            y: dst_y,
                            z: dst_z,
                        };
                        if let Ok(mut cmap) = self.state.creature_positions.lock() {
                            cmap.insert(cid, dst);
                            while cmap.len() > 48 {
                                let first = *cmap.keys().next().unwrap();
                                cmap.remove(&first);
                            }
                            self.state
                                .creatures_tracked
                                .store(cmap.len() as u32, Ordering::Relaxed);
                        }
                    }
                    continue;
                }

                // CANCEL_WALK (0xB5): server rejected walk, u8 direction player now faces
                0xB5 => {
                    self.state.walk_cancelled.store(true, Ordering::Relaxed);
                    self.state.move_confirmed.notify_one();
                    self.metrics.inc_blocked_walks();
                    if msg.remaining() >= 1 {
                        let _dir = msg.get_u8();
                    }
                    break;
                }

                // CREATURE_TYPE (0x95): server updates creature type
                // Format: u32 creatureId + u8 type + optional u32 masterId
                0x95 => {
                    if msg.remaining() < 5 {
                        break;
                    }
                    let cid = msg.get_u32();
                    let ctype = msg.get_u8();
                    if ctype == crate::protocol::CREATURE_TYPE_OWN_SUMMON && msg.remaining() >= 4 {
                        msg.skip(4);
                    }
                    // Update LocalMap tile with the new creature type
                    {
                        let mut map_lock = self.state.local_map.lock().unwrap();
                        if map_lock.valid {
                            for gx in 0..map::MAP_WIDTH {
                                for gy in 0..map::MAP_HEIGHT {
                                    if map_lock.tiles[gx][gy].creature_id == cid {
                                        map_lock.tiles[gx][gy].creature_type = ctype;
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    continue;
                }

                // FLOOR_CHANGE_UP (0xBE): player moved up a floor (z--)
                // Server sends: floor tile data + 0x68(west edge) + 0x65(north edge)
                0xBE => {
                    let (cur_x, cur_y, cur_z) = self.state.get_position();
                    let new_z = if cur_z > 0 { cur_z - 1 } else { cur_z };
                    self.state.set_position(cur_x, cur_y, new_z);

                    // ExplorationMap is now (x,y,z)-keyed — no need to clear
                    // `visited`/`failed_targets` on floor change. Just record
                    // the stair entry so we can backtrack later.
                    if let Ok(mut exp) = self.state.exploration.lock() {
                        exp.push_exit(cur_x, cur_y, cur_z);
                    }

                    // Parse floor tile data that follows 0xBE (same format as 0x64)
                    if let Some(ref db) = self.item_db {
                        let center = Position {
                            x: cur_x,
                            y: cur_y,
                            z: new_z,
                        };
                        if let Ok(mut local_map) = self.state.local_map.lock() {
                            let parsed =
                                map::parse_map_description(&mut msg, &mut local_map, center, db);
                            self.metrics.add_tiles_parsed(parsed as u64);
                            self.merge_local_map_to_atlas(&local_map);
                        }
                    }

                    self.state.move_confirmed.notify_one();
                    self.metrics.inc_floor_changes();
                    break;
                }

                // FLOOR_CHANGE_DOWN (0xBF): player moved down a floor (z++)
                // Server sends: floor tile data + 0x66(east edge) + 0x67(south edge)
                0xBF => {
                    let (cur_x, cur_y, cur_z) = self.state.get_position();
                    let new_z = if cur_z < 15 { cur_z + 1 } else { cur_z };
                    self.state.set_position(cur_x, cur_y, new_z);

                    // ExplorationMap is now (x,y,z)-keyed — no need to clear
                    // `visited`/`failed_targets` on floor change. Just record
                    // the stair entry so we can backtrack later.
                    if let Ok(mut exp) = self.state.exploration.lock() {
                        exp.push_exit(cur_x, cur_y, cur_z);
                    }

                    // Parse floor tile data that follows 0xBF (same format as 0x64)
                    if let Some(ref db) = self.item_db {
                        let center = Position {
                            x: cur_x,
                            y: cur_y,
                            z: new_z,
                        };
                        if let Ok(mut local_map) = self.state.local_map.lock() {
                            let parsed =
                                map::parse_map_description(&mut msg, &mut local_map, center, db);
                            self.metrics.add_tiles_parsed(parsed as u64);
                            self.merge_local_map_to_atlas(&local_map);
                        }
                    }

                    self.state.move_confirmed.notify_one();
                    self.metrics.inc_floor_changes();
                    break;
                }

                // TILE_ADD_THING (0x6A): extract creature info for chase targeting
                // Format: position(5) + stackPos(1) + thing(u16 thingId + data)
                0x6A => {
                    if msg.remaining() < 8 {
                        break;
                    }
                    let tile_x = msg.get_u16();
                    let tile_y = msg.get_u16();
                    let tile_z = msg.get_u8();
                    let _stack_pos = msg.get_u8();
                    let thing_id = msg.get_u16();

                    let mut creature_id = 0u32;
                    let mut creature_type = 255u8;
                    let ok = match thing_id {
                        0x61 => {
                            // Unknown creature: u32 removeId + u32 creatureId + u8 type + rest
                            if msg.remaining() < 9 {
                                false
                            } else {
                                let _remove = msg.get_u32();
                                creature_id = msg.get_u32();
                                creature_type = msg.get_u8();
                                if let Some(ref db) = self.item_db {
                                    protocol::skip_unknown_creature_after_type(
                                        &mut msg,
                                        db,
                                        creature_type,
                                    )
                                } else {
                                    false
                                }
                            }
                        }
                        0x62 => {
                            // Known/outdated creature: u32 creatureId + rest
                            if msg.remaining() < 4 {
                                false
                            } else {
                                creature_id = msg.get_u32();
                                protocol::skip_outdated_creature_after_id(&mut msg)
                            }
                        }
                        0x63 => {
                            // Creature turn in tile: u32 creatureId + u8 dir + u8 walkthrough
                            if msg.remaining() < 6 {
                                false
                            } else {
                                creature_id = msg.get_u32();
                                msg.skip(2);
                                true
                            }
                        }
                        item_id => {
                            if let Some(ref db) = self.item_db {
                                protocol::skip_item_attributes(&mut msg, db, item_id)
                            } else {
                                false
                            }
                        }
                    };
                    if !ok {
                        break;
                    }

                    // Update LocalMap and creature_positions for same-floor creatures
                    let (_, _, bot_z) = self.state.get_position();
                    if creature_id != 0 && tile_z == bot_z {
                        {
                            let mut map_lock = self.state.local_map.lock().unwrap();
                            if map_lock.valid {
                                if let Some((gx, gy)) = map_lock.world_to_grid(tile_x, tile_y) {
                                    map_lock.tiles[gx][gy].has_creature = true;
                                    map_lock.tiles[gx][gy].creature_id = creature_id;
                                    map_lock.tiles[gx][gy].creature_type = creature_type;
                                }
                            }
                        }
                        // Track monsters (type 1) and summons (type 3/4) in creature_positions
                        let player_id = self.state.player_id.load(Ordering::Relaxed);
                        let is_attackable = matches!(creature_type, 1 | 3 | 4)
                            || (creature_type == 255 && map::is_monster_id(creature_id));
                        if creature_id != player_id && is_attackable {
                            if self.bot_index == 1 {
                                eprintln!(
                                    "[BOT1] 0x6A monster 0x{:08X} at ({},{},{})",
                                    creature_id, tile_x, tile_y, tile_z
                                );
                            }
                            if let Ok(mut cmap) = self.state.creature_positions.lock() {
                                cmap.insert(
                                    creature_id,
                                    Position {
                                        x: tile_x,
                                        y: tile_y,
                                        z: tile_z,
                                    },
                                );
                                while cmap.len() > 48 {
                                    let first = *cmap.keys().next().unwrap();
                                    cmap.remove(&first);
                                }
                                self.state
                                    .creatures_tracked
                                    .store(cmap.len() as u32, Ordering::Relaxed);
                            }
                            self.metrics.inc_creatures_detected();
                        }
                    }
                    continue;
                }

                // Try to skip past this opcode using the protocol skip table.
                // If the opcode is known, skip its bytes and continue parsing.
                // If unknown or too complex, break (can't determine length).
                _ => {
                    if let Some(ref db) = self.item_db {
                        if !protocol::skip_server_opcode(op, &mut msg, db) {
                            break;
                        }
                        // Successfully skipped, continue to next opcode
                        continue;
                    } else {
                        break;
                    }
                }
            }
        }

        // Post-parse heuristic: scan remaining bytes for creature moves (0x6D).
        // The structured parser often breaks early on unknown opcodes, missing 0x6D
        // events that are critical for creature tracking. This scans the leftover bytes
        // for the 0x6D pattern to keep creature_positions updated.
        if msg.remaining() > 12 {
            let remaining = msg.remaining_bytes();
            let (bot_x, bot_y, bot_z) = self.state.get_position();
            let player_id = self.state.player_id.load(Ordering::Relaxed);

            for i in 0..remaining.len().saturating_sub(12) {
                if remaining[i] != 0x6D {
                    continue;
                }
                // Try to parse: [u16 src_x][u16 src_y][u8 src_z][u8 stack][u16 dst_x][u16 dst_y][u8 dst_z]
                let src_x = u16::from_le_bytes([remaining[i + 1], remaining[i + 2]]);
                if src_x == 0xFFFF {
                    continue;
                } // Skip variant with creatureId (needs different parse)
                let src_y = u16::from_le_bytes([remaining[i + 3], remaining[i + 4]]);
                let src_z = remaining[i + 5];
                // Validate: reasonable coordinates
                if src_x < 100 || src_y < 100 || src_z > 15 {
                    continue;
                }
                if i + 11 >= remaining.len() {
                    break;
                }
                let dst_x = u16::from_le_bytes([remaining[i + 7], remaining[i + 8]]);
                let dst_y = u16::from_le_bytes([remaining[i + 9], remaining[i + 10]]);
                let dst_z = remaining[i + 11];
                if dst_x < 100 || dst_y < 100 || dst_z > 15 {
                    continue;
                }
                // Distance check: src and dst should be 1 tile apart (creature walked 1 step)
                let dx = (dst_x as i32 - src_x as i32).abs();
                let dy = (dst_y as i32 - src_y as i32).abs();
                if dx > 1 || dy > 1 {
                    continue;
                }

                self.metrics.inc_creature_moves();

                // Get creature ID from LocalMap at src position
                let cid = {
                    let map_lock = self.state.local_map.lock().unwrap();
                    map_lock.creature_at(src_x, src_y).unwrap_or(0)
                };

                if cid != 0 && cid != player_id {
                    // Update LocalMap
                    {
                        let mut map_lock = self.state.local_map.lock().unwrap();
                        if map_lock.valid {
                            if let Some((gx, gy)) = map_lock.world_to_grid(src_x, src_y) {
                                if map_lock.tiles[gx][gy].creature_id == cid {
                                    map_lock.tiles[gx][gy].has_creature = false;
                                    map_lock.tiles[gx][gy].creature_id = 0;
                                }
                            }
                            if dst_z == map_lock.center.z {
                                if let Some((gx, gy)) = map_lock.world_to_grid(dst_x, dst_y) {
                                    map_lock.tiles[gx][gy].has_creature = true;
                                    map_lock.tiles[gx][gy].creature_id = cid;
                                }
                            }
                        }
                    }
                    // Update creature_positions (check creature_type from tile, fallback to ID range)
                    let heur_attackable = {
                        let ml = self.state.local_map.lock().unwrap();
                        let mut ct = 255u8;
                        if ml.valid {
                            if let Some((gx, gy)) = ml.world_to_grid(dst_x, dst_y) {
                                ct = ml.tiles[gx][gy].creature_type;
                            }
                        }
                        matches!(ct, 1 | 3 | 4) || (ct == 255 && map::is_monster_id(cid))
                    };
                    if heur_attackable && dst_z == bot_z {
                        let dx_bot = (dst_x as i32 - bot_x as i32).abs();
                        let dy_bot = (dst_y as i32 - bot_y as i32).abs();
                        if dx_bot <= 15 && dy_bot <= 15 {
                            if let Ok(mut cmap) = self.state.creature_positions.lock() {
                                cmap.insert(
                                    cid,
                                    Position {
                                        x: dst_x,
                                        y: dst_y,
                                        z: dst_z,
                                    },
                                );
                                self.state
                                    .creatures_tracked
                                    .store(cmap.len() as u32, Ordering::Relaxed);
                            }
                        }
                    }
                }
            }
        }

        // NOTE: the old heuristic "post-parse byte scan for 0xBE/0xBF" was
        // REMOVED because it caused a subtle z-desync bug. The scan walked
        // `remaining_bytes` looking for raw 0xBE/0xBF bytes, but those
        // bytes appear routinely inside normal payloads — creature IDs
        // (`0x500000BE`), item IDs (`0x01BE`), damage values, chat text
        // with extended-ASCII bytes, etc. — and every one of them would
        // false-trigger a floor change that moved the bot's mental `z`
        // while the server kept it on the real floor. Symptom: BOT005 and
        // BOT016 spawned in the temple at z=7 but the logs showed `z6`
        // because a random 0xBE byte in an early packet silently walked
        // them up one floor, leaving them permanently desynced until they
        // reconnected. The structured `0xBE`/`0xBF` handlers above are
        // the ONLY trusted source of floor change.
    }

    // =========================================================================
    // Behavior loops
    // =========================================================================

    /// Wait for grace period (5s after entering world) + stagger based on bot index.
    async fn wait_grace_and_stagger(
        &self,
        base_delay_ms: u64,
        rng: &mut StdRng,
        cancel: &CancellationToken,
    ) {
        // Stagger: bot_index * 200ms + random jitter
        let stagger = self.bot_index as u64 * 200 + rng.random_range(0..500);
        let delay = base_delay_ms + stagger;
        tokio::select! {
            _ = sleep(Duration::from_millis(delay)) => {}
            _ = cancel.cancelled() => return,
        }
        // Grace period: wait until 5s after in_world was set
        loop {
            if cancel.is_cancelled() {
                return;
            }
            if !self.state.in_world.load(Ordering::Relaxed) {
                sleep(Duration::from_millis(200)).await;
                continue;
            }
            let since = *self.state.in_world_since.lock().await;
            let elapsed = since.elapsed();
            if elapsed >= Duration::from_secs(5) {
                break;
            }
            tokio::select! {
                _ = sleep(Duration::from_secs(5) - elapsed) => break,
                _ = cancel.cancelled() => return,
            }
        }
    }

    /// Unified game loop: heal → combat → explore, single tick every 100ms.
    /// Replaces separate walk_loop + attack_loop + heal_loop + chat_loop.
    async fn game_loop(
        &self,
        xtea_key: &[u32; 4],
        writer: &Writer,
        client_seq: &Arc<AtomicU32>,
        cancel: &CancellationToken,
    ) -> Result<(), BoxError> {
        let mut rng = rand::make_rng::<StdRng>();
        self.wait_grace_and_stagger(100, &mut rng, cancel).await;

        // Spectate-convergence: spectators never walk/attack/cast — they only
        // path once to their parked tile (or stay put) and then idle, letting
        // the ping_loop keep the connection alive while inbound broadcasts
        // pile up. Delegate to the dedicated loop and return early.
        if self.is_spectator {
            return self
                .spectator_loop(xtea_key, writer, client_seq, cancel, &mut rng)
                .await;
        }

        let use_explore =
            self.config.enable_walk && self.config.enable_explore && self.item_db.is_some();
        let mut explorer = Explorer::new(self.bot_index);
        // Set hunt position from persisted hunt zone (set on first combat)
        let hz = self.state.hunt_z.load(Ordering::Relaxed);
        if hz != 255 {
            let hx = self.state.hunt_x.load(Ordering::Relaxed);
            let hy = self.state.hunt_y.load(Ordering::Relaxed);
            explorer.set_hunt_position(Position {
                x: hx,
                y: hy,
                z: hz,
            });
        }
        let mut last_pos = Position { x: 0, y: 0, z: 0 };
        // Creatures that the bot tried to reach but A* found no path.
        // Each entry: creature_id → (timestamp of blacklist, bot position at blacklist time).
        // Entry expires after 30s OR when bot moves >5 tiles from the blacklist position.
        // This prevents the bot from getting stuck targeting inaccessible creatures (e.g. in temple).
        let mut unreachable_creatures: std::collections::HashMap<u32, (Instant, Position)> =
            std::collections::HashMap::new();
        // `checked_sub` + fallback: on Windows, Instant::now() at process
        // start can be too small for plain subtraction to succeed.
        let long_ago = || {
            Instant::now()
                .checked_sub(Duration::from_secs(999))
                .unwrap_or_else(Instant::now)
        };
        let mut last_heal = long_ago();
        let mut last_potion = long_ago();
        let mut last_attack = long_ago();
        let mut pacer = CombatPacer::new(
            Duration::from_millis(self.config.attack_resend_ms),
            Duration::from_millis(self.config.walk_confirm_timeout_ms),
        );
        let mut last_chat = Instant::now();
        // Strafing — combat-time movement step. `long_ago()` so the first
        // strafe fires as soon as the bot reaches melee range.
        let mut last_strafe = long_ago();
        // Rune use cooldown — independent of attack so a long chase won't
        // delay the next rune. `long_ago()` ensures the first cycle fires
        // immediately when a target is acquired.
        let mut last_rune = long_ago();
        // Buff cooldown + round-robin index across `buff_choices`. The
        // first buff fires after `--buff-interval-ms` from spawn, NOT
        // immediately, so we don't stack 3 buff casts on top of login.
        let mut last_buff = Instant::now();
        let mut next_buff_idx: usize = self.bot_index;
        // Container open/close cycle. `last_container` tracks the last
        // transition (open or close), `container_is_open` tracks current state.
        // Bot alternates: open → close → open → close every container_interval_ms.
        let mut last_container = Instant::now();
        let mut container_is_open = false;
        // Look-at cadence (opcode 0x8C). Independent timer from container so
        // both actions don't collide on the same tick.
        let mut last_look = Instant::now();
        // Stress-spectators SAY cadence — high-frequency 0x96 spam pra forcar
        // Game::internalCreatureSay -> Spectators::find no servidor.
        let mut last_spectator_say = Instant::now();
        // Mensagens curtas distintas pra evitar dedup no servidor (caso
        // exista) e pra exercitar text alloc/parse path.
        let spectator_say_pool = ["hi", "ok", "go", "z", "wb", "yes", "no", "eh"];
        let mut fight_modes_sent = false;
        // Per-bot position log every 30s (used for stuck/repeat-tile analysis)
        let mut last_pos_log = long_ago();
        // Stuck detection: track how long bot has been at the same position
        let mut stuck_since: Option<(Instant, Position)> = None;
        // Track uniq count to detect "no progress" stuck (bot moves but visits same tiles)
        let mut last_uniq_check = Instant::now();
        let mut last_uniq_count: u32 = 0;

        // Event-driven game loop: wakes on move_confirmed OR fallback timer.
        // Fallback timer is 30ms (instead of 100ms tick) — still bounded but more responsive.
        // Most ticks happen via move_confirmed notification (right when server confirms a step).
        let fallback_tick = Duration::from_millis(30);

        loop {
            tokio::select! {
                _ = sleep(fallback_tick) => {}
                _ = self.state.move_confirmed.notified() => {
                    // Server moved us — process immediately, no wait
                }
                _ = cancel.cancelled() => {
                    if use_explore {
                        let (px, py, pz) = self.state.get_position();
                        let pos = Position { x: px, y: py, z: pz };
                        let exp = self.state.exploration.lock().unwrap();
                        explorer.print_summary(pos, &exp);
                    }
                    return Ok(());
                }
            }
            if !self.state.in_world.load(Ordering::Relaxed) {
                continue;
            }

            let (cur_x, cur_y, cur_z) = self.state.get_position();
            let pos = Position {
                x: cur_x,
                y: cur_y,
                z: cur_z,
            };
            let player_id = self.state.player_id.load(Ordering::Relaxed);
            let hp = self.state.health.load(Ordering::Relaxed);
            let max_hp = self.state.max_health.load(Ordering::Relaxed);
            let mana = self.state.mana.load(Ordering::Relaxed);
            let max_mana = self.state.max_mana.load(Ordering::Relaxed);
            let hp_pct = if max_hp > 0 {
                (hp as u64 * 100 / max_hp as u64) as u8
            } else {
                100
            };
            let mana_pct = if max_mana > 0 {
                (mana as u64 * 100 / max_mana as u64) as u8
            } else {
                0
            };

            // Per-bot POS log every 30s (for stuck/repeat-tile analysis after the test)
            if last_pos_log.elapsed() >= Duration::from_secs(30) {
                let uniq = self
                    .state
                    .exploration
                    .lock()
                    .map(|e| e.unique_count())
                    .unwrap_or(0);
                eprintln!(
                    "[BOT{:03}] POS ({},{},z{}) hp={}/{} mana={}/{} uniq={}",
                    self.bot_index, cur_x, cur_y, cur_z, hp, max_hp, mana, max_mana, uniq
                );
                last_pos_log = Instant::now();
            }

            // =================================================================
            // VOID POSITION DETECTION
            // Some servers send bots to invalid positions (e.g. (2,3600)) when
            // the character has no valid spawn point. Detect and force reconnect.
            // =================================================================
            let is_void_pos = cur_x < 100 || !(100..=60000).contains(&cur_y) || cur_x > 60000;
            if is_void_pos {
                eprintln!(
                    "[BOT{:03}] VOID_POS ({},{},z{}) — forcing reconnect",
                    self.bot_index, cur_x, cur_y, cur_z
                );
                self.metrics.inc_error(ErrorCategory::SessionVoidPos);
                return Err("void position detected".into());
            }

            // =================================================================
            // STUCK DETECTION: same position for > 2 minutes → reconnect
            // =================================================================
            match stuck_since {
                Some((since, pinned_pos)) => {
                    if pinned_pos == pos {
                        if since.elapsed() >= Duration::from_secs(120) {
                            eprintln!(
                                "[BOT{:03}] STUCK_RECONNECT at ({},{},z{}) for {}s",
                                self.bot_index,
                                cur_x,
                                cur_y,
                                cur_z,
                                since.elapsed().as_secs()
                            );
                            self.metrics.inc_error(ErrorCategory::SessionStuck);
                            return Err("stuck >2min at same position".into());
                        }
                    } else {
                        // Position changed — reset the timer
                        stuck_since = Some((Instant::now(), pos));
                    }
                }
                None => {
                    stuck_since = Some((Instant::now(), pos));
                }
            }

            // =================================================================
            // NO-PROGRESS DETECTION: uniq count not growing for > 3 minutes → reconnect
            // (Bot moves between a few tiles in circles without exploring new ones)
            // =================================================================
            if last_uniq_check.elapsed() >= Duration::from_secs(180) {
                let current_uniq = self
                    .state
                    .exploration
                    .lock()
                    .map(|e| e.unique_count())
                    .unwrap_or(0);
                if current_uniq <= last_uniq_count + 2 && current_uniq > 0 {
                    // Less than 3 new tiles in 3 minutes = bot is going in circles
                    eprintln!(
                        "[BOT{:03}] NO_PROGRESS_RECONNECT at ({},{},z{}) uniq={} (was {})",
                        self.bot_index, cur_x, cur_y, cur_z, current_uniq, last_uniq_count
                    );
                    self.metrics.inc_error(ErrorCategory::SessionNoProgress);
                    return Err("no exploration progress >3min".into());
                }
                last_uniq_count = current_uniq;
                last_uniq_check = Instant::now();
            }

            // Send fight modes once
            if self.config.enable_attack && !fight_modes_sent {
                fight_modes_sent = true;
                let mut m = OutputMessage::new();
                m.add_u8(0xA0);
                m.add_u8(self.config.fight_mode);
                m.add_u8(if self.config.enable_chase { 1 } else { 0 });
                m.add_u8(if self.config.safe_fight { 1 } else { 0 });
                self.send_game_packet(writer, xtea_key, client_seq, m.as_bytes())
                    .await?;
            }

            // =================================================================
            // PRIORITY 1: HEAL (HP < threshold)
            // =================================================================
            if hp_pct < self.config.heal_threshold && max_hp > 0 && hp > 0 {
                let has_mana = mana >= self.config.heal_spell_mana_cost;
                let potion_ok =
                    last_potion.elapsed() >= Duration::from_millis(self.config.potion_cooldown_ms);

                if self.config.enable_heal
                    && has_mana
                    && last_heal.elapsed() >= Duration::from_millis(800)
                {
                    self.say_spell(&self.config.heal_spell, xtea_key, writer, client_seq)
                        .await?;
                    self.metrics.inc_heals();
                    last_heal = Instant::now();
                    continue;
                }
                if self.config.enable_potions && potion_ok {
                    if self.config.health_potion_id > 0 {
                        self.use_potion_on_self(
                            self.config.health_potion_id,
                            xtea_key,
                            writer,
                            client_seq,
                        )
                        .await?;
                        self.metrics.inc_potions_used();
                        last_potion = Instant::now();
                        continue;
                    }
                    if self.config.mana_potion_id > 0 && !has_mana {
                        self.use_potion_on_self(
                            self.config.mana_potion_id,
                            xtea_key,
                            writer,
                            client_seq,
                        )
                        .await?;
                        self.metrics.inc_potions_used();
                        last_potion = Instant::now();
                        continue;
                    }
                }
                // Last resort: try heal anyway
                if self.config.enable_heal && last_heal.elapsed() >= Duration::from_millis(800) {
                    self.say_spell(&self.config.heal_spell, xtea_key, writer, client_seq)
                        .await?;
                    self.metrics.inc_heals();
                    last_heal = Instant::now();
                }
                continue; // Don't explore/attack while HP is low
            }

            // =================================================================
            // PROACTIVE POTIONS — independent of heal threshold
            // Health potion at potion_hp_threshold (50%), mana potion at mana_threshold (40%)
            // =================================================================
            if self.config.enable_potions && hp > 0 && max_hp > 0 {
                let potion_ok =
                    last_potion.elapsed() >= Duration::from_millis(self.config.potion_cooldown_ms);
                if potion_ok {
                    if self.config.health_potion_id > 0 && hp_pct < self.config.potion_hp_threshold
                    {
                        self.use_potion_on_self(
                            self.config.health_potion_id,
                            xtea_key,
                            writer,
                            client_seq,
                        )
                        .await?;
                        self.metrics.inc_potions_used();
                        last_potion = Instant::now();
                        continue;
                    }
                    if self.config.mana_potion_id > 0
                        && mana_pct < self.config.potion_mana_threshold
                    {
                        self.use_potion_on_self(
                            self.config.mana_potion_id,
                            xtea_key,
                            writer,
                            client_seq,
                        )
                        .await?;
                        self.metrics.inc_potions_used();
                        last_potion = Instant::now();
                        continue;
                    }
                }
            }

            // =================================================================
            // BLACKLIST MAINTENANCE: expire entries older than 30s OR far from blacklist pos
            // =================================================================
            unreachable_creatures.retain(|_, (ts, pos_at_blacklist)| {
                let age_ok = ts.elapsed() < Duration::from_secs(30);
                let dx = (cur_x as i32 - pos_at_blacklist.x as i32).unsigned_abs();
                let dy = (cur_y as i32 - pos_at_blacklist.y as i32).unsigned_abs();
                let dist_ok = dx.max(dy) <= 5; // Far from blacklist pos = retry
                age_ok && dist_ok
            });

            // =================================================================
            // PRIORITY 2: COMBAT (any monster visible — no range filter)
            // Behavior:
            //   1. Find ANY attackable creature in LocalMap or creature_positions
            //   2. Lock target + send follow-attack (server handles the chase)
            //   3. If adjacent: cast spell
            //   4. If A* can't reach: mark as unreachable (temporary) → fall to explore
            // =================================================================
            let mut combat_handled = false;
            if self.config.enable_attack && last_attack.elapsed() >= COMBAT_TICK {
                let bot_pos = pos;

                // SINGLE LOCK: do all local_map work in one critical section.
                // Returns: (target_id, creature_pos, players_nearby, first_chase_step)
                let combat_data: (u32, Option<Position>, bool, Option<u8>) = {
                    let map_lock = self.state.local_map.lock().unwrap();
                    if !map_lock.valid {
                        (0, None, false, None)
                    } else {
                        let cur = self.state.current_attack_target.load(Ordering::Relaxed);
                        let target = map::find_best_creature(&map_lock, bot_pos, player_id, cur)
                            .filter(|(cid, _)| !unreachable_creatures.contains_key(cid));

                        if let Some((cid, cpos)) = target {
                            let dist = (cpos.x as i32 - cur_x as i32)
                                .abs()
                                .max((cpos.y as i32 - cur_y as i32).abs());
                            // Check players nearby (for spell decision)
                            let players_nearby = (0..map::MAP_WIDTH).any(|gx| {
                                (0..map::MAP_HEIGHT).any(|gy| {
                                    let t = &map_lock.tiles[gx][gy];
                                    t.has_creature
                                        && t.creature_id != 0
                                        && t.creature_id != player_id
                                        && t.creature_type == 0
                                })
                            });
                            // If not adjacent, compute chase step inline
                            let first_step = if dist > 1 {
                                map::find_adjacent_walkable(&map_lock, cpos, bot_pos)
                                    .and_then(|adj| map::find_path(&map_lock, bot_pos, adj, 14))
                                    .and_then(|path| path.first().copied())
                            } else {
                                None
                            };
                            (cid, Some(cpos), players_nearby, first_step)
                        } else {
                            (0, None, false, None)
                        }
                    }
                };

                // Fallback: creature_positions from 0x6D (broader — includes off-screen creatures)
                let (target_id, creature_pos, players_nearby, first_chase_step) =
                    if combat_data.0 != 0 {
                        self.metrics.inc_creature_map_hits();
                        combat_data
                    } else if let Ok(cmap) = self.state.creature_positions.lock() {
                        let mut best: Option<(u32, Position, i32)> = None;
                        for (&cid, &p) in cmap.iter() {
                            if cid == player_id || p.z != cur_z {
                                continue;
                            }
                            if unreachable_creatures.contains_key(&cid) {
                                continue;
                            }
                            let d = (p.x as i32 - cur_x as i32)
                                .abs()
                                .max((p.y as i32 - cur_y as i32).abs());
                            if best.is_none() || d < best.unwrap().2 {
                                best = Some((cid, p, d));
                            }
                        }
                        if let Some((cid, p, _)) = best {
                            self.metrics.inc_creature_map_hits();
                            (cid, Some(p), false, None)
                        } else {
                            (0, None, false, None)
                        }
                    } else {
                        (0, None, false, None)
                    };

                if target_id != 0 {
                    // Lock target and send follow-attack (0xA1) — server handles tracking
                    self.state
                        .current_attack_target
                        .store(target_id, Ordering::Relaxed);
                    last_attack = Instant::now();
                    combat_handled = true;

                    if pacer.attack_due(target_id, last_attack) {
                        let mut m = OutputMessage::new();
                        m.add_u8(0xA1);
                        m.add_u32(target_id);
                        self.send_game_packet(writer, xtea_key, client_seq, m.as_bytes())
                            .await?;
                        self.metrics.inc_attacks();
                        self.metrics.inc_monsters_targeted();
                    }

                    // Rune use — independent of distance. Runes work at any
                    // range so the cooldown is the only gate. Exercises
                    // `Spells::getRuneSpellByName` on the server (PR #15
                    // first-char index also covers the runes lookup).
                    if self.config.enable_rune_use
                        && self.config.rune_id > 0
                        && last_rune.elapsed()
                            >= Duration::from_millis(self.config.rune_interval_ms)
                    {
                        self.use_rune_on_creature(
                            self.config.rune_id,
                            target_id,
                            xtea_key,
                            writer,
                            client_seq,
                        )
                        .await?;
                        self.metrics.inc_runes_used();
                        last_rune = Instant::now();
                    }

                    // Record hunt zone on first successful attack (persists across reconnects)
                    if self.state.hunt_z.load(Ordering::Relaxed) == 255 {
                        self.state.hunt_x.store(cur_x, Ordering::Relaxed);
                        self.state.hunt_y.store(cur_y, Ordering::Relaxed);
                        self.state.hunt_z.store(cur_z, Ordering::Relaxed);
                        explorer.set_hunt_position(Position {
                            x: cur_x,
                            y: cur_y,
                            z: cur_z,
                        });
                    }

                    if let Some(cpos) = creature_pos {
                        let dist = (cpos.x as i32 - cur_x as i32)
                            .abs()
                            .max((cpos.y as i32 - cur_y as i32).abs());

                        if dist <= 1 {
                            // Adjacent — also cast spell (mana > 50%, no players nearby)
                            if self.config.enable_spell && mana_pct > 50 && !players_nearby {
                                self.say_spell(
                                    &self.attack_spell_choice,
                                    xtea_key,
                                    writer,
                                    client_seq,
                                )
                                .await?;
                                self.metrics.inc_spells();
                            }
                            // Strafing — random 1-tile step on cooldown. Exercises
                            // walk path concurrent with combat (Game::playerWalk +
                            // creature_move broadcasts under Combat load).
                            if self.config.enable_strafing
                                && last_strafe.elapsed()
                                    >= Duration::from_millis(self.config.strafe_interval_ms)
                            {
                                // 0x65=N, 0x66=E, 0x67=S, 0x68=W (single-step walk opcodes).
                                // Note: the server may reject the step (out of bounds, blocked tile,
                                // monster on the destination). 0xB5 walk_cancelled handler will
                                // bump blocked_walks — that's fine, the goal is to FIRE the path.
                                let dirs = [0x65u8, 0x66u8, 0x67u8, 0x68u8];
                                let opcode = dirs[rng.random_range(0..4)];
                                self.send_game_packet(writer, xtea_key, client_seq, &[opcode])
                                    .await?;
                                self.metrics.inc_strafes();
                                last_strafe = Instant::now();
                            }
                        } else {
                            // Not adjacent — use pre-computed first_chase_step (no second lock)
                            if let Some(dir) = first_chase_step {
                                // Path found — send chase step. No 0x69 (stop) first: the
                                // server replaces the queued step with this one anyway.
                                let opcode = explorer::autowalk_dir_to_opcode(dir);
                                if pacer.step_due(bot_pos, opcode, Instant::now()) {
                                    self.send_game_packet(writer, xtea_key, client_seq, &[opcode])
                                        .await?;
                                    self.metrics.inc_chase_walks();
                                }
                                // Don't block here — let the main loop's move_confirmed
                                // notification handle the wait. This avoids serialized
                                // 300ms sleeps and lets combat re-trigger immediately.
                            } else {
                                // NO PATH — creature is unreachable from current position
                                // Blacklist it with TTL + bot position; explore instead
                                unreachable_creatures.insert(target_id, (Instant::now(), bot_pos));
                                self.state.current_attack_target.store(0, Ordering::Relaxed);
                                combat_handled = false; // Fall through to explore
                            }
                        }
                    }
                    // If no position but have target_id: follow-attack already sent above
                } else {
                    self.state.current_attack_target.store(0, Ordering::Relaxed);
                    pacer.target_lost();
                }
            }

            if combat_handled {
                continue;
            }

            // =================================================================
            // PRIORITY 3: EXPLORE (no creature nearby)
            // =================================================================
            // MANA MANAGEMENT: drink mana potion proactively when mana is low
            // (independent of heal — heal only triggers on HP < threshold)
            // =================================================================
            if self.config.enable_potions
                && mana_pct < self.config.potion_mana_threshold
                && max_mana > 0
                && last_potion.elapsed() >= Duration::from_millis(self.config.potion_cooldown_ms)
                && self.config.mana_potion_id > 0
            {
                self.use_potion_on_self(self.config.mana_potion_id, xtea_key, writer, client_seq)
                    .await?;
                self.metrics.inc_potions_used();
                last_potion = Instant::now();
            }

            // =================================================================
            // PRIORITY 3: EXPLORE (no reachable creature nearby)
            // =================================================================
            if use_explore {
                // Update walk speed
                let cur_speed = self.state.speed.load(Ordering::Relaxed);
                if cur_speed > 0 {
                    let coeffs = self
                        .state
                        .speed_coefficients
                        .lock()
                        .map(|c| *c)
                        .unwrap_or((857.36, 261.29, -4795.01));
                    explorer.set_speed(cur_speed, coeffs);
                }

                // Track unique positions
                if last_pos.x != pos.x || last_pos.y != pos.y || last_pos.z != pos.z {
                    let mut exp = self.state.exploration.lock().unwrap();
                    if exp.mark_visited(pos.x, pos.y, pos.z) {
                        self.metrics.inc_unique_positions();
                    }
                    drop(exp);
                    let sx = self.state.spawn_x.load(Ordering::Relaxed);
                    let sy = self.state.spawn_y.load(Ordering::Relaxed);
                    if sx > 0 && sy > 0 {
                        let dx = (pos.x as i32 - sx as i32).unsigned_abs();
                        let dy = (pos.y as i32 - sy as i32).unsigned_abs();
                        self.metrics.update_max_distance(dx.max(dy));
                    }
                    last_pos = pos;
                }

                let world = WorldSnapshot {
                    pos,
                    pos_known: self.state.position_known.load(Ordering::Relaxed),
                    in_world: true,
                    is_chasing: false, // No separate chase — combat is handled above
                };

                let action = {
                    let map_lock = self.state.local_map.lock().unwrap();
                    let mut exp = self.state.exploration.lock().unwrap();
                    explorer.tick(
                        &world,
                        &map_lock,
                        &mut exp,
                        &mut rng,
                        Some(self.tile_atlas.as_ref()),
                        self.config.shared_atlas_stair_radius,
                    )
                };

                match action {
                    ExplorerAction::SendStep(opcode) | ExplorerAction::SendStopThenStep(opcode) => {
                        if matches!(action, ExplorerAction::SendStopThenStep(_)) {
                            self.send_game_packet(writer, xtea_key, client_seq, &[0x69])
                                .await?;
                        }
                        self.state.last_walk_dir.store(opcode, Ordering::Relaxed);
                        self.send_game_packet(writer, xtea_key, client_seq, &[opcode])
                            .await?;
                        self.metrics.inc_walks();
                    }
                    ExplorerAction::Wait(dur) => {
                        // Only sleep if the requested wait is longer than the main loop
                        // tick (30ms). Otherwise the main loop's tokio::select at the
                        // top already waits at least 30ms, so we'd double-sleep.
                        if dur > Duration::from_millis(35) {
                            tokio::select! {
                                _ = sleep(dur) => {}
                                _ = self.state.move_confirmed.notified() => {
                                    if !self.state.walk_cancelled.swap(false, Ordering::Relaxed) {
                                        let (nx, ny, nz) = self.state.get_position();
                                        let new_pos = Position { x: nx, y: ny, z: nz };
                                        let mut exp = self.state.exploration.lock().unwrap();
                                        if explorer.on_move_confirmed(new_pos, &mut exp) {
                                            self.metrics.inc_unique_positions();
                                        }
                                    }
                                }
                                _ = cancel.cancelled() => return Ok(()),
                            }
                        }
                        // If dur <= 35ms: skip sleep entirely, let loop top handle it
                    }
                    ExplorerAction::MarkBlocked(bx, by) => {
                        let mut ml = self.state.local_map.lock().unwrap();
                        if ml.valid {
                            if let Some((gx, gy)) = ml.world_to_grid(bx, by) {
                                ml.tiles[gx][gy].blocked_count =
                                    ml.tiles[gx][gy].blocked_count.saturating_add(1);
                            }
                        }
                    }
                    ExplorerAction::MarkNonWalkable(bx, by) => {
                        let mut ml = self.state.local_map.lock().unwrap();
                        if ml.valid {
                            if let Some((gx, gy)) = ml.world_to_grid(bx, by) {
                                ml.tiles[gx][gy].walkable = false;
                            }
                        }
                    }
                    ExplorerAction::Noop => {}
                }
            }

            // =================================================================
            // PARALLEL: Mana maintenance + spell training
            // =================================================================
            let potion_ok =
                last_potion.elapsed() >= Duration::from_millis(self.config.potion_cooldown_ms);
            if self.config.enable_potions
                && potion_ok
                && self.config.mana_potion_id > 0
                && mana_pct < 70
            {
                self.use_potion_on_self(self.config.mana_potion_id, xtea_key, writer, client_seq)
                    .await?;
                self.metrics.inc_potions_used();
                last_potion = Instant::now();
            } else if self.config.enable_heal
                && hp_pct >= self.config.heal_threshold
                && mana_pct > 90
                && last_heal.elapsed() >= Duration::from_secs(2)
            {
                self.say_spell(&self.config.heal_spell, xtea_key, writer, client_seq)
                    .await?;
                self.metrics.inc_heals();
                last_heal = Instant::now();
            }

            // Chat (low priority, every ~8s).
            // `static` mode keeps the legacy single-string for A/B comparison;
            // `realistic` mode pulls from the 60/30/10 pool so every bucket of
            // the spell first-char index actually sees traffic.
            if self.config.enable_chat
                && last_chat.elapsed() >= Duration::from_millis(self.config.chat_interval_ms)
            {
                if self.config.chat_pool_realistic() {
                    let (text, cat) = pick_realistic_chat(&mut rng);
                    self.say_spell(text, xtea_key, writer, client_seq).await?;
                    self.metrics.inc_chats();
                    match cat {
                        ChatCategory::NonSpell => self.metrics.inc_chat_nonspell(),
                        ChatCategory::LetterMiss => self.metrics.inc_chat_letter_miss(),
                        ChatCategory::RealSpell => self.metrics.inc_chat_real_spell(),
                    }
                } else {
                    let text = format!("Hello_im_rust_bot_{}", self.name);
                    self.say_spell(&text, xtea_key, writer, client_seq).await?;
                    self.metrics.inc_chats();
                }
                last_chat = Instant::now();
            }

            // Buff cycle (low priority, default 60s). Cycles through
            // `buff_choices` so each interval populates a different
            // condition slot — exercises the
            // `Creature::hasCondition` hot path, which is called from many
            // sites per tick (poison check, magic shield damage absorb,
            // skill bonus calc, etc.). Mana > 50% gate prevents the buff
            // cycle from starving the heal spell budget.
            if let Some(pool) = self.buff_choices.as_ref() {
                if !pool.is_empty()
                    && last_buff.elapsed() >= Duration::from_millis(self.config.buff_interval_ms)
                    && mana_pct > 50
                {
                    let spell = &pool[next_buff_idx % pool.len()];
                    self.say_spell(spell, xtea_key, writer, client_seq).await?;
                    self.metrics.inc_buffs_cast();
                    next_buff_idx = next_buff_idx.wrapping_add(1);
                    last_buff = Instant::now();
                }
            }

            // Container open/close cycle (low priority, default 30s).
            // Exercises Game::playerUseItem (open) and Game::playerCloseContainer
            // (close) — code paths not covered by SAY/spell/heal/attack/rune/buff.
            // Identified as missing coverage in sessao 12 profile analysis.
            if self.config.enable_container
                && last_container.elapsed()
                    >= Duration::from_millis(self.config.container_interval_ms)
            {
                if container_is_open {
                    self.close_container(0, xtea_key, writer, client_seq)
                        .await?;
                    self.metrics.inc_containers_closed();
                } else {
                    self.open_backpack(self.config.container_item_id, xtea_key, writer, client_seq)
                        .await?;
                    self.metrics.inc_containers_opened();
                }
                container_is_open = !container_is_open;
                last_container = Instant::now();
            }

            // Look-at own tile (low priority, default 20s). Exercises
            // Game::playerLookAt + Item::getDescription + Lua onLook hooks.
            // Different code path from SAY/USE_ITEM. Skipped while position
            // is unknown (look_at_self_tile returns early in that case).
            if self.config.enable_look
                && last_look.elapsed() >= Duration::from_millis(self.config.look_interval_ms)
            {
                self.look_at_self_tile(xtea_key, writer, client_seq).await?;
                self.metrics.inc_looks();
                last_look = Instant::now();
            }

            // Stress-spectators: alta frequencia de SAY pra forcar
            // Spectators::find no servidor. Cada SAY -> internalCreatureSay
            // -> spectators.find<Creature>(pos, false, viewport range)
            // -> loop sendCreatureSay + onCreatureSay Lua hook por
            // spectator. Hot path identificado em sessao 12.
            if self.config.stress_spectators
                && last_spectator_say.elapsed()
                    >= Duration::from_millis(self.config.stress_spectators_interval_ms)
            {
                let idx = rng.random_range(0..spectator_say_pool.len());
                let text = spectator_say_pool[idx];
                self.say_spell(text, xtea_key, writer, client_seq).await?;
                self.metrics.inc_spectator_says();
                last_spectator_say = Instant::now();
            }
        }
    }

    /// Spectate-convergence loop — used ONLY when `self.is_spectator` is true.
    ///
    /// Three phases:
    ///   1. Login (already done in `connect_and_run` before we get here).
    ///   2. Path to `spectator_target` via A* if a target was supplied AND
    ///      differs from the bot's current tile. Reuses `map::find_path`
    ///      exactly like the combat bot's chase routine, so no new
    ///      pathfinder and no interaction with the Explorer state machine.
    ///   3. Idle — never sends walk / attack / spell / heal / potion / chat.
    ///      The `ping_loop` task continues to fire 0x1E every 10s which is
    ///      what actually keeps the session alive. Optionally (when
    ///      `--spectator-idle-ms > 0`) nudge ±1 tile on a slow cadence so
    ///      servers that track "last move time" for AFK don't kick us.
    ///
    /// Why a dedicated loop instead of flags in `game_loop`?
    ///   - `game_loop` has 5+ independent behavior paths (heal, combat,
    ///     explore, potion maintenance, spell training, chat). Gating each
    ///     one on `!is_spectator` would bloat the hot path and risk a
    ///     regression where a future behavior forgets to add the gate.
    ///     Spectators get a purpose-built minimal loop.
    async fn spectator_loop(
        &self,
        xtea_key: &[u32; 4],
        writer: &Writer,
        client_seq: &Arc<AtomicU32>,
        cancel: &CancellationToken,
        rng: &mut StdRng,
    ) -> Result<(), BoxError> {
        // --- Phase 2: walk to the parked tile -------------------------------
        // If no target provided, the spectator stays at its natural spawn.
        // Log once so operators can sanity-check the convergence.
        if let Some((tx, ty, tz)) = self.spectator_target {
            let mut pathing_deadline = Instant::now() + Duration::from_secs(120);
            loop {
                if cancel.is_cancelled() {
                    return Ok(());
                }
                if !self.state.in_world.load(Ordering::Relaxed) {
                    // Wait for re-entry after a reconnect mid-path.
                    tokio::select! {
                        _ = sleep(Duration::from_millis(200)) => {}
                        _ = cancel.cancelled() => return Ok(()),
                    }
                    continue;
                }
                let (cx, cy, cz) = self.state.get_position();
                if cz != tz {
                    // Cross-floor convergence is out of scope — the spectator
                    // needs to spawn on the same floor (or reach it via the
                    // normal stair logic, which spectators don't run). Log
                    // once and give up so the bot at least sits idle.
                    eprintln!(
                        "[BOT{:03}] SPECTATOR_WRONG_FLOOR at ({},{},z{}) target z{} — staying put",
                        self.bot_index, cx, cy, cz, tz
                    );
                    break;
                }
                if cx == tx && cy == ty {
                    break; // Arrived
                }
                if Instant::now() > pathing_deadline {
                    eprintln!(
                        "[BOT{:03}] SPECTATOR_PATH_TIMEOUT from ({},{},z{}) to ({},{},z{}) — staying put",
                        self.bot_index, cx, cy, cz, tx, ty, tz
                    );
                    break;
                }

                let from = Position {
                    x: cx,
                    y: cy,
                    z: cz,
                };
                let to = Position {
                    x: tx,
                    y: ty,
                    z: tz,
                };
                let first_step = {
                    let map_lock = self.state.local_map.lock().unwrap();
                    if !map_lock.valid {
                        None
                    } else {
                        map::find_path(&map_lock, from, to, 14).and_then(|p| p.first().copied())
                    }
                };

                match first_step {
                    Some(dir) => {
                        let opcode = explorer::autowalk_dir_to_opcode(dir);
                        self.state.last_walk_dir.store(opcode, Ordering::Relaxed);
                        self.send_game_packet(writer, xtea_key, client_seq, &[opcode])
                            .await?;
                        self.metrics.inc_walks();
                        // Wait for server confirmation (move_confirmed) or
                        // fall through on timeout — exactly the same pattern
                        // the combat bot's chase uses.
                        tokio::select! {
                            _ = sleep(Duration::from_millis(600)) => {}
                            _ = self.state.move_confirmed.notified() => {
                                // If it was a cancel (0xB5), consume the flag so
                                // the next iteration pathfinds again from the
                                // (likely unchanged) position.
                                self.state.walk_cancelled.swap(false, Ordering::Relaxed);
                            }
                            _ = cancel.cancelled() => return Ok(()),
                        }
                    }
                    None => {
                        // No path in the current viewport — scroll the map by
                        // taking a heuristic step toward the target so the
                        // server sends a new viewport. If even the heuristic
                        // step fails (walls everywhere), give up after the
                        // 120s pathing deadline above.
                        let dx = tx as i32 - cx as i32;
                        let dy = ty as i32 - cy as i32;
                        let dir_opcode = if dx.abs() >= dy.abs() {
                            if dx > 0 {
                                0x66
                            } else {
                                0x68
                            } // east / west
                        } else if dy > 0 {
                            0x67 // south
                        } else {
                            0x65 // north
                        };
                        self.state
                            .last_walk_dir
                            .store(dir_opcode, Ordering::Relaxed);
                        let _ = self
                            .send_game_packet(writer, xtea_key, client_seq, &[dir_opcode])
                            .await;
                        self.metrics.inc_walks();
                        tokio::select! {
                            _ = sleep(Duration::from_millis(700)) => {}
                            _ = self.state.move_confirmed.notified() => {
                                self.state.walk_cancelled.swap(false, Ordering::Relaxed);
                            }
                            _ = cancel.cancelled() => return Ok(()),
                        }
                        // Extend the deadline modestly so slow converges
                        // (e.g. 30 tiles from spawn) still complete.
                        pathing_deadline =
                            pathing_deadline.max(Instant::now() + Duration::from_secs(30));
                    }
                }
            }
        }

        // --- Phase 3: idle -------------------------------------------------
        // Mark parked and bump the gauge exactly once per session. Decrement
        // happens in `run()` on the next iteration (reconnect) or on
        // shutdown below.
        let parked = !self.state.spectator_at_target.swap(true, Ordering::Relaxed);
        if parked {
            self.metrics.inc_spectator_at_target();
            let (px, py, pz) = self.state.get_position();
            eprintln!(
                "[BOT{:03}] SPECTATOR_PARKED at ({},{},z{})",
                self.bot_index, px, py, pz
            );
        }

        // Nudge cadence. 0 = disabled; we rely purely on ping_loop's 0x1E.
        // When enabled, alternate opposite directions so the bot ends each
        // cycle on the same tile (parked coordinates are preserved).
        let nudge = self.config.spectator_idle_ms;
        let mut step_counter: u32 = 0;
        let mut last_nudge = Instant::now();
        loop {
            // Long sleep — this loop is deliberately low-traffic.
            let sleep_dur = if nudge > 0 {
                Duration::from_millis(nudge.min(60_000))
            } else {
                Duration::from_secs(60)
            };
            tokio::select! {
                _ = sleep(sleep_dur) => {}
                _ = cancel.cancelled() => return Ok(()),
            }
            if cancel.is_cancelled() {
                return Ok(());
            }
            if !self.state.in_world.load(Ordering::Relaxed) {
                continue;
            }

            if nudge > 0 && last_nudge.elapsed() >= Duration::from_millis(nudge) {
                // Alternate east/west: 0x66, 0x68, 0x66, 0x68, ... Each pair
                // returns the bot to the same tile. If either step gets
                // rejected (0xB5) we just try the other direction next time.
                let dir = if step_counter.is_multiple_of(2) {
                    0x66
                } else {
                    0x68
                };
                step_counter = step_counter.wrapping_add(1);
                // Tiny jitter so 1000 spectators don't nudge in lockstep.
                let jitter_ms = rng.random_range(0..200);
                tokio::select! {
                    _ = sleep(Duration::from_millis(jitter_ms)) => {}
                    _ = cancel.cancelled() => return Ok(()),
                }
                // Best effort — a failed nudge is not fatal, ping still keeps
                // the session alive.
                let _ = self
                    .send_game_packet(writer, xtea_key, client_seq, &[dir])
                    .await;
                self.metrics.inc_walks();
                last_nudge = Instant::now();
            }
        }
    }

    async fn walk_loop(
        &self,
        xtea_key: &[u32; 4],
        writer: &Writer,
        client_seq: &Arc<AtomicU32>,
        cancel: &CancellationToken,
    ) -> Result<(), BoxError> {
        if !self.config.enable_walk {
            cancel.cancelled().await;
            return Ok(());
        }
        let mut rng = rand::make_rng::<StdRng>();
        self.wait_grace_and_stagger(100, &mut rng, cancel).await;

        let use_explore = self.config.enable_explore && self.item_db.is_some();
        let fallback_ms = self.config.walk_interval_ms;
        let tick_ms = if use_explore { 50u64 } else { fallback_ms };

        let mut explorer = Explorer::new(self.bot_index);
        let hz = self.state.hunt_z.load(Ordering::Relaxed);
        if hz != 255 {
            let hx = self.state.hunt_x.load(Ordering::Relaxed);
            let hy = self.state.hunt_y.load(Ordering::Relaxed);
            explorer.set_hunt_position(Position {
                x: hx,
                y: hy,
                z: hz,
            });
        }
        let mut last_pos = Position { x: 0, y: 0, z: 0 };

        // Use MissedTickBehavior::Delay to prevent burst compensation
        let mut interval = tokio::time::interval(Duration::from_millis(tick_ms));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                _ = interval.tick() => {}
                _ = cancel.cancelled() => {
                    // Print per-bot summary on disconnect
                    if use_explore {
                        let (px, py, pz) = self.state.get_position();
                        let pos = Position { x: px, y: py, z: pz };
                        let exp = self.state.exploration.lock().unwrap();
                        explorer.print_summary(pos, &exp);
                    }
                    return Ok(());
                }
            }
            if !self.state.in_world.load(Ordering::Relaxed) {
                continue;
            }

            if !use_explore {
                // === Fallback: simple patrol (no map data) ===
                let walks: [u8; 4] = [0x65, 0x66, 0x67, 0x68];
                let last_dir = self.state.last_walk_dir.load(Ordering::Relaxed);
                let steps = self.state.walk_steps_in_dir.load(Ordering::Relaxed);
                let dir = if steps < rng.random_range(3..=6) {
                    let roll: u8 = rng.random_range(0..10);
                    if roll < 7 {
                        last_dir
                    } else {
                        let idx = walks.iter().position(|&w| w == last_dir).unwrap_or(0);
                        let off = if roll < 9 {
                            if rng.random_bool(0.5) {
                                1
                            } else {
                                3
                            }
                        } else {
                            2
                        };
                        walks[(idx + off) % 4]
                    }
                } else {
                    let idx = walks.iter().position(|&w| w == last_dir).unwrap_or(0);
                    [walks[(idx + 1) % 4], walks[(idx + 3) % 4]][rng.random_range(0..2)]
                };
                self.state.last_walk_dir.store(dir, Ordering::Relaxed);
                self.send_game_packet(writer, xtea_key, client_seq, &[dir])
                    .await?;
                self.metrics.inc_walks();
                continue;
            }

            // === Explorer state machine tick ===
            let (wx, wy, wz) = self.state.get_position();
            let world = WorldSnapshot {
                pos: Position {
                    x: wx,
                    y: wy,
                    z: wz,
                },
                pos_known: self.state.position_known.load(Ordering::Relaxed),
                in_world: true,
                // Pause explorer when attacking (combat has priority over exploration)
                is_chasing: self.state.is_chasing.load(Ordering::Relaxed)
                    || self.state.current_attack_target.load(Ordering::Relaxed) != 0,
            };

            // Track position changes for unique positions metric
            if last_pos.x != world.pos.x || last_pos.y != world.pos.y || last_pos.z != world.pos.z {
                let mut exp = self.state.exploration.lock().unwrap();
                if exp.mark_visited(world.pos.x, world.pos.y, world.pos.z) {
                    self.metrics.inc_unique_positions();
                }
                drop(exp);
                // Update max distance from spawn
                let sx = self.state.spawn_x.load(Ordering::Relaxed);
                let sy = self.state.spawn_y.load(Ordering::Relaxed);
                if sx > 0 && sy > 0 {
                    let dx = (world.pos.x as i32 - sx as i32).unsigned_abs();
                    let dy = (world.pos.y as i32 - sy as i32).unsigned_abs();
                    self.metrics.update_max_distance(dx.max(dy));
                }
                last_pos = world.pos;
            }

            // Update walk speed from character stats (0xA0)
            let cur_speed = self.state.speed.load(Ordering::Relaxed);
            if cur_speed > 0 {
                let coeffs = self
                    .state
                    .speed_coefficients
                    .lock()
                    .map(|c| *c)
                    .unwrap_or((857.36, 261.29, -4795.01));
                explorer.set_speed(cur_speed, coeffs);
            }

            let action = {
                let map_lock = self.state.local_map.lock().unwrap();
                let mut exp = self.state.exploration.lock().unwrap();
                let act = explorer.tick(
                    &world,
                    &map_lock,
                    &mut exp,
                    &mut rng,
                    Some(self.tile_atlas.as_ref()),
                    self.config.shared_atlas_stair_radius,
                );
                if explorer.state == explorer::ExplorerState::Walking {
                    self.metrics.inc_pathfind_success();
                }
                act
            };

            match action {
                ExplorerAction::SendStep(opcode) => {
                    self.state.last_walk_dir.store(opcode, Ordering::Relaxed);
                    self.send_game_packet(writer, xtea_key, client_seq, &[opcode])
                        .await?;
                    self.metrics.inc_walks();
                }
                ExplorerAction::SendStopThenStep(opcode) => {
                    self.send_game_packet(writer, xtea_key, client_seq, &[0x69])
                        .await?;
                    self.state.last_walk_dir.store(opcode, Ordering::Relaxed);
                    self.send_game_packet(writer, xtea_key, client_seq, &[opcode])
                        .await?;
                    self.metrics.inc_walks();
                }
                ExplorerAction::Wait(dur) => {
                    tokio::select! {
                        _ = sleep(dur) => {}
                        _ = self.state.move_confirmed.notified() => {
                            // Skip on_move_confirmed if this was a walk cancel (0xB5)
                            if !self.state.walk_cancelled.swap(false, Ordering::Relaxed) {
                                let (nx, ny, nz) = self.state.get_position();
                                let new_pos = Position { x: nx, y: ny, z: nz };
                                let mut exp = self.state.exploration.lock().unwrap();
                                let was_new = explorer.on_move_confirmed(new_pos, &mut exp);
                                if was_new {
                                    self.metrics.inc_unique_positions();
                                }
                                // Update max Chebyshev distance from spawn
                                let sx = self.state.spawn_x.load(Ordering::Relaxed);
                                let sy = self.state.spawn_y.load(Ordering::Relaxed);
                                if sx > 0 && sy > 0 {
                                    let dx = (new_pos.x as i32 - sx as i32).unsigned_abs();
                                    let dy = (new_pos.y as i32 - sy as i32).unsigned_abs();
                                    let dist = dx.max(dy);
                                    self.metrics.update_max_distance(dist);
                                }
                            }
                        }
                        _ = cancel.cancelled() => return Ok(()),
                    }
                }
                ExplorerAction::MarkBlocked(bx, by) => {
                    // Increment blocked_count — A* avoids tiles with count >= 3
                    let mut ml = self.state.local_map.lock().unwrap();
                    if ml.valid {
                        if let Some((gx, gy)) = ml.world_to_grid(bx, by) {
                            ml.tiles[gx][gy].blocked_count =
                                ml.tiles[gx][gy].blocked_count.saturating_add(1);
                        }
                    }
                }
                ExplorerAction::MarkNonWalkable(bx, by) => {
                    // Server rejected walk 3+ times — permanently non-walkable
                    let mut ml = self.state.local_map.lock().unwrap();
                    if ml.valid {
                        if let Some((gx, gy)) = ml.world_to_grid(bx, by) {
                            ml.tiles[gx][gy].walkable = false;
                        }
                    }
                }
                ExplorerAction::Noop => {}
            }
        }
    }

    async fn chat_loop(
        &self,
        xtea_key: &[u32; 4],
        writer: &Writer,
        client_seq: &Arc<AtomicU32>,
        cancel: &CancellationToken,
    ) -> Result<(), BoxError> {
        if !self.config.enable_chat {
            return Ok(());
        }
        let mut rng = rand::make_rng::<StdRng>();
        sleep(Duration::from_millis(rng.random_range(500..4000))).await;

        loop {
            let jitter = rng.random_range(0..=(self.config.chat_interval_ms / 5));
            let delay = self.config.chat_interval_ms + jitter - self.config.chat_interval_ms / 10;
            tokio::select! {
                _ = sleep(Duration::from_millis(delay)) => {}
                _ = cancel.cancelled() => return Ok(()),
            }
            if !self.state.in_world.load(Ordering::Relaxed) {
                continue;
            }

            let text = format!("Hello_im_rust_bot_{}", self.name);
            let mut msg = OutputMessage::new();
            msg.add_u8(0x96);
            msg.add_u8(1);
            msg.add_string(&text);
            self.send_game_packet(writer, xtea_key, client_seq, msg.as_bytes())
                .await?;
            self.metrics.inc_chats();
        }
    }

    /// Send a spell (0x96 TALKTYPE_SAY).
    async fn say_spell(
        &self,
        spell: &str,
        xtea_key: &[u32; 4],
        writer: &Writer,
        client_seq: &Arc<AtomicU32>,
    ) -> Result<(), BoxError> {
        let mut msg = OutputMessage::new();
        msg.add_u8(0x96);
        msg.add_u8(1); // TALKTYPE_SAY
        msg.add_string(spell);
        self.send_game_packet(writer, xtea_key, client_seq, msg.as_bytes())
            .await
    }

    /// Send USE_ON_CREATURE (opcode 0x84) to use a potion on self.
    /// fromPos = (0xFFFF, 0, 0) tells the server to find the item in inventory.
    async fn use_potion_on_self(
        &self,
        potion_id: u16,
        xtea_key: &[u32; 4],
        writer: &Writer,
        client_seq: &Arc<AtomicU32>,
    ) -> Result<(), BoxError> {
        let player_id = self.state.player_id.load(Ordering::Relaxed);
        if player_id == 0 {
            return Ok(());
        }

        let mut msg = OutputMessage::new();
        msg.add_u8(0x84); // USE_ON_CREATURE opcode
        msg.add_u16(0xFFFF); // fromPos.x = 0xFFFF (search inventory)
        msg.add_u16(0); // fromPos.y = 0
        msg.add_u8(0); // fromPos.z = 0
        msg.add_u16(potion_id); // fromItemId = potion sprite ID
        msg.add_u8(0); // fromStackPos = 0
        msg.add_u32(player_id); // creatureId = self
        self.send_game_packet(writer, xtea_key, client_seq, msg.as_bytes())
            .await
    }

    /// Send USE_ITEM (opcode 0x82) on the equipped backpack to open it as a
    /// container view at server slot 0 (`index = 0` forces reuse of slot 0,
    /// so we always know which cid to close). Wire format from
    /// `ProtocolGame::parseUseItem` in the Crystal source: position(5) + itemId(2)
    /// + stackPos(1) + index(1).
    async fn open_backpack(
        &self,
        item_id: u16,
        xtea_key: &[u32; 4],
        writer: &Writer,
        client_seq: &Arc<AtomicU32>,
    ) -> Result<(), BoxError> {
        let mut msg = OutputMessage::new();
        msg.add_u8(0x82); // USE_ITEM
        msg.add_u16(0xFFFF); // pos.x = inventory marker
        msg.add_u16(3); // pos.y = CONST_SLOT_BACKPACK (3)
        msg.add_u8(0); // pos.z
        msg.add_u16(item_id); // backpack item sprite
        msg.add_u8(0); // stackPos = 0
        msg.add_u8(0); // index = 0 → server reuses container view slot 0
        self.send_game_packet(writer, xtea_key, client_seq, msg.as_bytes())
            .await
    }

    /// Send LOOK_AT (opcode 0x8C) on the bot's current position, stackPos=1
    /// (which is normally where the creature sits on the tile — server will
    /// format and reply with the creature's description). Wire format from
    /// `ProtocolGame::parseLookAt`: position(5) + itemId(2) + stackPos(1).
    /// Exercises `Game::playerLookAt` + `Item::getDescription` + Lua onLook
    /// hook path. itemId is sent as 0 because server resolves the actual
    /// thing via pos+stackpos.
    async fn look_at_self_tile(
        &self,
        xtea_key: &[u32; 4],
        writer: &Writer,
        client_seq: &Arc<AtomicU32>,
    ) -> Result<(), BoxError> {
        let (x, y, z) = self.state.get_position();
        if x == 0 && y == 0 {
            return Ok(());
        } // not yet positioned

        let mut msg = OutputMessage::new();
        msg.add_u8(0x8C); // LOOK_AT
        msg.add_u16(x); // pos.x
        msg.add_u16(y); // pos.y
        msg.add_u8(z); // pos.z
        msg.add_u16(0); // itemId (server resolves via pos+stack)
        msg.add_u8(1); // stackPos = 1 (creature top of stack)
        self.send_game_packet(writer, xtea_key, client_seq, msg.as_bytes())
            .await
    }

    /// Send CLOSE_CONTAINER (opcode 0x87) for a specific container id.
    /// Wire format from `ProtocolGame::parseCloseContainer` in the Crystal source:
    /// just `cid: u8`. Pair with `open_backpack` (which forces cid=0).
    async fn close_container(
        &self,
        cid: u8,
        xtea_key: &[u32; 4],
        writer: &Writer,
        client_seq: &Arc<AtomicU32>,
    ) -> Result<(), BoxError> {
        let mut msg = OutputMessage::new();
        msg.add_u8(0x87);
        msg.add_u8(cid);
        self.send_game_packet(writer, xtea_key, client_seq, msg.as_bytes())
            .await
    }

    /// Send USE_ON_CREATURE (opcode 0x84) to use a rune on a target creature.
    /// Same wire format as `use_potion_on_self` but with the target id instead
    /// of `player_id`. Exercises `Spells::getRuneSpellByName` on the server,
    /// which a first-char spell index would also
    /// cover — the index-only spells path is incomplete coverage if no
    /// runes ever fire.
    async fn use_rune_on_creature(
        &self,
        rune_id: u16,
        target_id: u32,
        xtea_key: &[u32; 4],
        writer: &Writer,
        client_seq: &Arc<AtomicU32>,
    ) -> Result<(), BoxError> {
        if target_id == 0 {
            return Ok(());
        }
        let mut msg = OutputMessage::new();
        msg.add_u8(0x84);
        msg.add_u16(0xFFFF); // fromPos.x = 0xFFFF (search inventory)
        msg.add_u16(0);
        msg.add_u8(0);
        msg.add_u16(rune_id); // rune sprite ID
        msg.add_u8(0); // fromStackPos = 0
        msg.add_u32(target_id);
        self.send_game_packet(writer, xtea_key, client_seq, msg.as_bytes())
            .await
    }

    /// Priority 1: Heal when HP < 80% (spell if mana, potion if not).
    /// Parallel: mana potion maintenance + spell training when idle (mana > 90%, HP > 80%).
    async fn heal_loop(
        &self,
        xtea_key: &[u32; 4],
        writer: &Writer,
        client_seq: &Arc<AtomicU32>,
        cancel: &CancellationToken,
    ) -> Result<(), BoxError> {
        if !self.config.enable_heal && !self.config.enable_potions {
            cancel.cancelled().await;
            return Ok(());
        }
        let mut rng = rand::make_rng::<StdRng>();
        self.wait_grace_and_stagger(500, &mut rng, cancel).await;

        loop {
            let in_combat = self.state.last_damage.lock().await.elapsed() < Duration::from_secs(5);
            let base_delay = if in_combat {
                800
            } else {
                self.config.heal_interval_ms
            };
            let jitter = rng.random_range(0..=(base_delay / 5));
            tokio::select! {
                _ = sleep(Duration::from_millis(base_delay + jitter - base_delay / 10)) => {}
                _ = cancel.cancelled() => return Ok(()),
            }
            if !self.state.in_world.load(Ordering::Relaxed) {
                continue;
            }

            let hp = self.state.health.load(Ordering::Relaxed);
            let max_hp = self.state.max_health.load(Ordering::Relaxed);
            let mana = self.state.mana.load(Ordering::Relaxed);
            let max_mana = self.state.max_mana.load(Ordering::Relaxed);
            if max_hp == 0 || hp == 0 {
                continue;
            }

            let hp_pct = (hp as u64 * 100 / max_hp as u64) as u8;
            let mana_pct = if max_mana > 0 {
                (mana as u64 * 100 / max_mana as u64) as u8
            } else {
                0
            };
            let has_enough_mana = mana >= self.config.heal_spell_mana_cost;
            let potion_cooldown_ok = self.state.last_potion_use.lock().await.elapsed()
                >= Duration::from_millis(self.config.potion_cooldown_ms);

            // === PRIORITY 1: HP below threshold — HEAL ===
            // Spell if mana available, health potion if not, mana potion to recover
            if hp_pct < self.config.heal_threshold {
                if self.config.enable_heal && has_enough_mana {
                    self.say_spell(&self.config.heal_spell, xtea_key, writer, client_seq)
                        .await?;
                    self.metrics.inc_heals();
                    continue;
                }
                if self.config.enable_potions && potion_cooldown_ok {
                    if self.config.health_potion_id > 0 {
                        self.use_potion_on_self(
                            self.config.health_potion_id,
                            xtea_key,
                            writer,
                            client_seq,
                        )
                        .await?;
                        *self.state.last_potion_use.lock().await = Instant::now();
                        self.metrics.inc_potions_used();
                        continue;
                    }
                    if self.config.mana_potion_id > 0 && !has_enough_mana {
                        self.use_potion_on_self(
                            self.config.mana_potion_id,
                            xtea_key,
                            writer,
                            client_seq,
                        )
                        .await?;
                        *self.state.last_potion_use.lock().await = Instant::now();
                        self.metrics.inc_potions_used();
                        continue;
                    }
                }
                // Last resort
                if self.config.enable_heal {
                    self.say_spell(&self.config.heal_spell, xtea_key, writer, client_seq)
                        .await?;
                    self.metrics.inc_heals();
                }
                continue;
            }

            // === MANA MAINTENANCE ===
            if self.config.enable_potions && potion_cooldown_ok && self.config.mana_potion_id > 0 {
                let use_mana_pot = if in_combat {
                    mana_pct < self.config.potion_mana_threshold
                } else {
                    mana_pct < 70
                };
                if use_mana_pot {
                    self.use_potion_on_self(
                        self.config.mana_potion_id,
                        xtea_key,
                        writer,
                        client_seq,
                    )
                    .await?;
                    *self.state.last_potion_use.lock().await = Instant::now();
                    self.metrics.inc_potions_used();
                    continue;
                }
            }

            // === SPELL TRAINING: mana > 90% + HP above threshold ===
            if self.config.enable_heal && hp_pct >= self.config.heal_threshold && mana_pct > 90 {
                self.say_spell(&self.config.heal_spell, xtea_key, writer, client_seq)
                    .await?;
                self.metrics.inc_heals();
            }
        }
    }

    /// Proactive ping: send 0x1D + 0x1E every 4 seconds to measure RTT and keep the connection alive.
    /// Crystal kicks at noPongTime >= 60s. With 200 bots under load the writer
    /// Mutex can contend (game_loop walk/attack/spell packets) and tokio task
    /// scheduling jitters — 10s was too tight (7 missed ticks = kick). 4s gives
    /// 15x margin and is still trivial load (15 pings/min/bot).
    async fn ping_loop(
        &self,
        xtea_key: &[u32; 4],
        writer: &Writer,
        client_seq: &Arc<AtomicU32>,
        cancel: &CancellationToken,
    ) -> Result<(), BoxError> {
        sleep(Duration::from_secs(2)).await; // Wait for login to complete
        loop {
            tokio::select! {
                _ = sleep(Duration::from_secs(4)) => {}
                _ = cancel.cancelled() => return Ok(()),
            }
            if !self.state.in_world.load(Ordering::Relaxed) {
                continue;
            }
            // Record send time for RTT measurement (read_loop measures on 0x1E arrival)
            if let Ok(mut sent) = self.state.ping_sent_at.lock() {
                *sent = Some(Instant::now());
            }
            // 0x1D: the server echoes it back as 0x1E, which gives the RTT sample.
            self.send_game_packet(writer, xtea_key, client_seq, &[0x1D])
                .await?;
            // 0x1E: the only opcode that updates lastPong on Crystal (no reply).
            self.send_game_packet(writer, xtea_key, client_seq, &[0x1E])
                .await?;
            self.metrics.inc_pingbacks();
        }
    }

    async fn attack_loop(
        &self,
        xtea_key: &[u32; 4],
        writer: &Writer,
        client_seq: &Arc<AtomicU32>,
        cancel: &CancellationToken,
    ) -> Result<(), BoxError> {
        if !self.config.enable_attack {
            cancel.cancelled().await;
            return Ok(());
        }
        let mut rng = rand::make_rng::<StdRng>();
        self.wait_grace_and_stagger(1000, &mut rng, cancel).await;

        loop {
            // Tiered scan: 100ms in combat, 200ms with target, default idle
            let in_combat = self.state.last_damage.lock().await.elapsed() < Duration::from_secs(5);
            let has_target = self.state.current_attack_target.load(Ordering::Relaxed) != 0;
            let base_delay = if in_combat {
                100
            } else if has_target {
                200
            } else {
                self.config.attack_scan_interval_ms
            };
            let jitter = rng.random_range(0..=(base_delay / 5));
            let delay = base_delay + jitter - base_delay / 10;
            tokio::select! {
                _ = sleep(Duration::from_millis(delay)) => {}
                _ = cancel.cancelled() => return Ok(()),
            }
            if !self.state.in_world.load(Ordering::Relaxed) {
                continue;
            }

            // Send fight modes once
            if !self.state.fight_modes_sent.swap(true, Ordering::Relaxed) {
                let mut m = OutputMessage::new();
                m.add_u8(0xA0);
                m.add_u8(self.config.fight_mode);
                m.add_u8(if self.config.enable_chase { 1 } else { 0 });
                m.add_u8(if self.config.safe_fight { 1 } else { 0 });
                self.send_game_packet(writer, xtea_key, client_seq, m.as_bytes())
                    .await?;
            }

            let player_id = self.state.player_id.load(Ordering::Relaxed);
            let (cur_x, cur_y, cur_z) = self.state.get_position();
            let bot_pos = Position {
                x: cur_x,
                y: cur_y,
                z: cur_z,
            };

            // Find best creature to attack (uses creature_type from protocol, not ID range)
            let map_creature = {
                let map_lock = self.state.local_map.lock().unwrap();
                if map_lock.valid {
                    let cur_target = self.state.current_attack_target.load(Ordering::Relaxed);
                    if let Some((cid, cpos)) =
                        map::find_best_creature(&map_lock, bot_pos, player_id, cur_target)
                    {
                        let dist = (cpos.x as i32 - cur_x as i32)
                            .abs()
                            .max((cpos.y as i32 - cur_y as i32).abs());
                        if dist <= self.config.chase_range as i32 {
                            Some((cid, cpos))
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                }
            };

            let (target_id, creature_pos) = if let Some((cid, cpos)) = map_creature {
                self.metrics.inc_creature_map_hits();
                if self.bot_index == 1 {
                    eprintln!(
                        "[BOT1] attack: LocalMap hit 0x{:08X} at ({},{},{})",
                        cid, cpos.x, cpos.y, cpos.z
                    );
                }
                (cid, Some(cpos))
            } else {
                // Check creature_positions map from 0x6D tracking
                let from_positions = if let Ok(cmap) = self.state.creature_positions.lock() {
                    let my_z = cur_z;
                    let mut best: Option<(u32, Position, i32)> = None;
                    for (&cid, &pos) in cmap.iter() {
                        if cid == player_id || pos.z != my_z {
                            continue;
                        }
                        let dist = (pos.x as i32 - cur_x as i32)
                            .abs()
                            .max((pos.y as i32 - cur_y as i32).abs());
                        if dist <= self.config.chase_range as i32
                            && (best.is_none() || dist < best.unwrap().2)
                        {
                            best = Some((cid, pos, dist));
                        }
                    }
                    best.map(|(cid, pos, _)| (cid, pos))
                } else {
                    None
                };

                if let Some((cid, cpos)) = from_positions {
                    self.metrics.inc_creature_map_hits();
                    if self.bot_index == 1 {
                        eprintln!(
                            "[BOT1] attack: positions hit 0x{:08X} at ({},{},{})",
                            cid, cpos.x, cpos.y, cpos.z
                        );
                    }
                    (cid, Some(cpos))
                } else {
                    // No creature found — skip attack this tick
                    (0u32, None)
                }
            };

            if target_id == 0 {
                self.state.current_attack_target.store(0, Ordering::Relaxed);
                continue;
            }

            // Send attack (melee + spells require server-side target)
            self.state
                .current_attack_target
                .store(target_id, Ordering::Relaxed);
            {
                let mut m = OutputMessage::new();
                m.add_u8(0xA1);
                m.add_u32(target_id);
                self.send_game_packet(writer, xtea_key, client_seq, m.as_bytes())
                    .await?;
                self.metrics.inc_attacks();
                self.metrics.inc_monsters_targeted();

                // Record hunt zone on first successful attack (persists across reconnects)
                if self.state.hunt_z.load(Ordering::Relaxed) == 255 {
                    self.state.hunt_x.store(cur_x, Ordering::Relaxed);
                    self.state.hunt_y.store(cur_y, Ordering::Relaxed);
                    self.state.hunt_z.store(cur_z, Ordering::Relaxed);
                }
            }
            // NOTE: server-side follow (0xA2) removed — it conflicts with walk_loop
            // by moving the bot via server pathfinding, causing walk desync.

            // Priority 2: Chase to melee + attack spells
            if let Some(cpos) = creature_pos {
                let dist = (cpos.x as i32 - cur_x as i32)
                    .abs()
                    .max((cpos.y as i32 - cur_y as i32).abs());

                if dist > 1 && dist <= self.config.chase_range as i32 {
                    // Not adjacent — chase toward creature
                    let first_step = {
                        let map_lock = self.state.local_map.lock().unwrap();
                        map::find_adjacent_walkable(&map_lock, cpos, bot_pos)
                            .and_then(|adj| map::find_path(&map_lock, bot_pos, adj, 10))
                            .and_then(|path| path.first().copied())
                    };

                    if let Some(autowalk_dir) = first_step {
                        let opcode = explorer::autowalk_dir_to_opcode(autowalk_dir);
                        self.state.is_chasing.store(true, Ordering::Relaxed);
                        self.send_game_packet(writer, xtea_key, client_seq, &[0x69])
                            .await?;
                        self.send_game_packet(writer, xtea_key, client_seq, &[opcode])
                            .await?;
                        self.metrics.inc_chase_walks();

                        tokio::select! {
                            _ = sleep(Duration::from_millis(300)) => {}
                            _ = self.state.move_confirmed.notified() => {}
                            _ = cancel.cancelled() => {
                                self.state.is_chasing.store(false, Ordering::Relaxed);
                                return Ok(());
                            }
                        }
                        self.state.is_chasing.store(false, Ordering::Relaxed);
                    }
                }

                // Attack spell: mana > 50%, adjacent to creature, no players nearby
                if self.config.enable_spell && dist <= 1 {
                    let mana = self.state.mana.load(Ordering::Relaxed);
                    let max_mana = self.state.max_mana.load(Ordering::Relaxed);
                    let mana_pct = if max_mana > 0 {
                        mana * 100 / max_mana
                    } else {
                        0
                    };

                    if mana_pct > 50 {
                        let players_nearby = {
                            let map_lock = self.state.local_map.lock().unwrap();
                            if map_lock.valid {
                                let mut found = false;
                                for gx in 0..map::MAP_WIDTH {
                                    for gy in 0..map::MAP_HEIGHT {
                                        let tile = &map_lock.tiles[gx][gy];
                                        if tile.has_creature
                                            && tile.creature_id != 0
                                            && tile.creature_id != player_id
                                            && (0x10000000..0x50000001).contains(&tile.creature_id)
                                        {
                                            found = true;
                                            break;
                                        }
                                    }
                                    if found {
                                        break;
                                    }
                                }
                                found
                            } else {
                                false
                            }
                        };
                        if !players_nearby {
                            // Use attack spell — pre-resolved per bot (round-robin
                            // across `--attack-spell-pool` so getInstantSpell sees
                            // a spread of incantations across bots).
                            self.say_spell(&self.attack_spell_choice, xtea_key, writer, client_seq)
                                .await?;
                            self.metrics.inc_spells();
                        }
                    }
                }
            }

            // Re-send attack after chase (creature may have moved)
            {
                let mut m = OutputMessage::new();
                m.add_u8(0xA1);
                m.add_u32(target_id);
                self.send_game_packet(writer, xtea_key, client_seq, m.as_bytes())
                    .await?;
            }
        }
    }

    // =========================================================================
    // Send game packet (XTEA + sequence number)
    // =========================================================================

    async fn send_game_packet(
        &self,
        writer: &Writer,
        xtea_key: &[u32; 4],
        client_seq: &Arc<AtomicU32>,
        inner_payload: &[u8],
    ) -> Result<(), BoxError> {
        // [u8 padding_size][payload][padding] -> padded to multiple of 8
        let total = 1 + inner_payload.len();
        let padding = (8 - (total % 8)) % 8;
        let padded_len = total + padding;

        let mut to_encrypt = vec![0u8; padded_len];
        to_encrypt[0] = padding as u8;
        to_encrypt[1..1 + inner_payload.len()].copy_from_slice(inner_payload);

        xtea::encrypt(&mut to_encrypt, xtea_key);

        let block_count = (to_encrypt.len() / 8) as u16;

        // Crystal drops packets whose sequence number doesn't match its expected
        // counter (protocol.cpp:83-85, CHECKSUM_METHOD_SEQUENCE). If two tasks
        // (ping_loop, game_loop, read_task) race between `fetch_add` and
        // `writer.lock()`, packets can arrive out of order and be silently
        // dropped — including 0x1E pings, which caused bots to be kicked at
        // noPongTime=60s. Serialize seq-assignment AND write under the writer
        // lock so the (seq, TCP-write) pair is atomic per connection.
        let start = Instant::now();
        let mut w = writer.lock().await;
        let mut seq = client_seq.fetch_add(1, Ordering::Relaxed) + 1;
        if seq >= 0x7FFFFFFF {
            client_seq.store(0, Ordering::Relaxed);
            seq = 0;
        }

        let mut packet = Vec::with_capacity(2 + 4 + to_encrypt.len());
        packet.extend_from_slice(&block_count.to_le_bytes());
        packet.extend_from_slice(&seq.to_le_bytes());
        packet.extend_from_slice(&to_encrypt);

        w.write_all(&packet).await?;
        drop(w);

        self.metrics.add_bytes_out(packet.len() as i64);
        self.metrics.inc_sent();
        self.metrics
            .add_drain_us(start.elapsed().as_micros() as u64);

        Ok(())
    }
}

// =============================================================================
// Helpers
// =============================================================================

fn decompress(data: &[u8]) -> Result<Vec<u8>, std::io::Error> {
    use flate2::read::DeflateDecoder;
    use std::io::Read;
    let mut decoder = DeflateDecoder::new(data);
    let mut out = Vec::new();
    decoder.read_to_end(&mut out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RESEND: Duration = Duration::from_millis(1000);
    const STEP_TIMEOUT: Duration = Duration::from_millis(600);

    fn pos(x: u16) -> Position {
        Position { x, y: 100, z: 7 }
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn attack_goes_out_on_target_change_or_resend_interval() {
        let mut p = CombatPacer::new(RESEND, STEP_TIMEOUT);
        let t0 = Instant::now();
        assert!(p.attack_due(1, t0));
        assert!(!p.attack_due(1, t0 + ms(999)));
        assert!(p.attack_due(2, t0 + ms(999)));
        assert!(!p.attack_due(2, t0 + ms(1998)));
        assert!(p.attack_due(2, t0 + ms(1999)));
    }

    #[test]
    fn same_target_is_attacked_again_after_being_lost() {
        let mut p = CombatPacer::new(RESEND, STEP_TIMEOUT);
        let t0 = Instant::now();
        assert!(p.attack_due(1, t0));
        p.target_lost();
        assert!(p.attack_due(1, t0 + ms(100)));
    }

    #[test]
    fn zero_resend_attacks_on_every_pass() {
        let mut p = CombatPacer::new(Duration::ZERO, STEP_TIMEOUT);
        let t0 = Instant::now();
        assert!((0..10).all(|i| p.attack_due(1, t0 + COMBAT_TICK * i)));
    }

    #[test]
    fn chase_step_is_not_repeated_while_the_server_has_not_answered() {
        let mut p = CombatPacer::new(RESEND, STEP_TIMEOUT);
        let t0 = Instant::now();
        assert!(p.step_due(pos(10), 0x66, t0));
        assert!(!p.step_due(pos(10), 0x66, t0 + ms(599)));
        assert!(p.step_due(pos(10), 0x66, t0 + ms(600))); // unconfirmed
        assert!(p.step_due(pos(11), 0x66, t0 + ms(700))); // moved
        assert!(p.step_due(pos(11), 0x67, t0 + ms(800))); // new direction
    }
}
