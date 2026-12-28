use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;

/// Fine-grained error categories for per-class bucket counters.
/// Drives the "Error Breakdown" section of the final summary so
/// a saturated server can be told apart from a broken bot in one glance.
#[derive(Copy, Clone, Debug)]
pub enum ErrorCategory {
    // --- HTTP login (phase 1) ---
    /// HTTP 5xx from loginserver (overload, 502 Bad Gateway, etc.)
    LoginHttp5xx,
    /// HTTP 429 Too Many Requests (rate limited at HTTP layer)
    LoginHttp429,
    /// HTTP 401/403 (bad credentials, unauthorized)
    LoginHttpAuth,
    /// Other HTTP failure (network, 4xx, parsing)
    LoginHttpOther,
    // --- Loginserver response body (phase 1) ---
    /// Loginserver rejected the account — "already online" / "character is online".
    LoginAlreadyOnline,
    /// Loginserver rejected — "rate limit" / "too many attempts".
    LoginRateLimited,
    /// Loginserver rejected — "invalid account" / "wrong password".
    LoginAccountInvalid,
    /// Loginserver returned an error string we don't recognize yet.
    LoginServerOther,
    // --- TCP connect + handshake (phase 2) ---
    /// TCP connect timed out (SYN got no reply within 15s).
    TcpConnectTimeout,
    /// TCP connect refused (server socket down or listen queue dropped).
    TcpConnectRefused,
    /// Any other TCP connect error (network down, routing, etc.).
    TcpConnectOther,
    /// Challenge read returned EOF — server accepted TCP but closed immediately.
    HandshakeEof,
    /// Challenge read timed out — server accepted but never wrote.
    HandshakeTimeout,
    /// Game server 0x14 LOGIN_ERROR — "already logged in" class (character is online).
    GameAlreadyLogged,
    /// Game server 0x14 LOGIN_ERROR — any other rejection text.
    GameLoginOther,
    // --- In-session (phase 3) ---
    /// TCP reset / EOF while in-world (server kicked us).
    ResetInWorld,
    /// Decrypt / XTEA failure on an incoming packet.
    PacketDecrypt,
    /// Stuck detector fired — bot hadn't moved in >2min, forced reconnect.
    SessionStuck,
    /// Void position detected (invalid spawn), forced reconnect.
    SessionVoidPos,
    /// No exploration progress in >3min, forced reconnect.
    SessionNoProgress,
    /// Zlib decompression failed on an incoming compressed packet.
    ZlibDecompress,
}

impl ErrorCategory {
    /// Short label for the summary printer.
    pub fn label(self) -> &'static str {
        match self {
            ErrorCategory::LoginHttp5xx => "login_http_5xx",
            ErrorCategory::LoginHttp429 => "login_http_429",
            ErrorCategory::LoginHttpAuth => "login_http_auth",
            ErrorCategory::LoginHttpOther => "login_http_other",
            ErrorCategory::LoginAlreadyOnline => "login_already_online",
            ErrorCategory::LoginRateLimited => "login_rate_limited",
            ErrorCategory::LoginAccountInvalid => "login_account_invalid",
            ErrorCategory::LoginServerOther => "login_server_other",
            ErrorCategory::TcpConnectTimeout => "tcp_connect_timeout",
            ErrorCategory::TcpConnectRefused => "tcp_connect_refused",
            ErrorCategory::TcpConnectOther => "tcp_connect_other",
            ErrorCategory::HandshakeEof => "handshake_eof",
            ErrorCategory::HandshakeTimeout => "handshake_timeout",
            ErrorCategory::GameAlreadyLogged => "game_already_logged",
            ErrorCategory::GameLoginOther => "game_login_other",
            ErrorCategory::ResetInWorld => "reset_in_world",
            ErrorCategory::PacketDecrypt => "packet_decrypt",
            ErrorCategory::SessionStuck => "session_stuck",
            ErrorCategory::SessionVoidPos => "session_void_pos",
            ErrorCategory::SessionNoProgress => "session_no_progress",
            ErrorCategory::ZlibDecompress => "zlib_decompress",
        }
    }
}

/// Classify a loginserver error string into a category.
/// Case-insensitive substring matching. Unknown strings map to `LoginServerOther`.
pub fn classify_login_server_error(reason: &str) -> ErrorCategory {
    let lower = reason.to_ascii_lowercase();
    if lower.contains("already")
        && (lower.contains("logged") || lower.contains("online") || lower.contains("connected"))
    {
        ErrorCategory::LoginAlreadyOnline
    } else if lower.contains("rate") || lower.contains("too many") || lower.contains("throttl") {
        ErrorCategory::LoginRateLimited
    } else if lower.contains("invalid")
        || lower.contains("incorrect")
        || lower.contains("wrong")
        || lower.contains("password")
    {
        ErrorCategory::LoginAccountInvalid
    } else {
        ErrorCategory::LoginServerOther
    }
}

/// Classify an in-game 0x14 LOGIN_ERROR string.
/// "already logged in" / "character is online" → GameAlreadyLogged, else GameLoginOther.
pub fn classify_game_login_error(text: &str) -> ErrorCategory {
    let lower = text.to_ascii_lowercase();
    if lower.contains("already") || lower.contains("online") || lower.contains("logged") {
        ErrorCategory::GameAlreadyLogged
    } else {
        ErrorCategory::GameLoginOther
    }
}

/// Shared atomic counters for all bots.
/// All operations use Relaxed ordering for maximum throughput.
pub struct BotMetrics {
    pub sent: AtomicU64,
    pub pingbacks: AtomicU64,
    pub walks: AtomicU64,
    pub chats: AtomicU64,
    pub spells: AtomicU64,
    pub attacks: AtomicU64,
    pub heals: AtomicU64,
    pub reconnects: AtomicU64,
    pub disconnects: AtomicU64,
    pub packets_in: AtomicU64,
    pub bytes_in: AtomicI64,
    pub bytes_out: AtomicI64,
    pub drain_ms_sum: AtomicU64, // stored as micros for precision
    pub drain_samples: AtomicU64,
    pub max_send_lag_us: AtomicU64,
    pub login_failures: AtomicU64,
    pub login_successes: AtomicU64,
    pub in_world_events: AtomicU64,
    pub floor_changes: AtomicU64,
    pub teleports: AtomicU64,
    pub blocked_walks: AtomicU64,
    pub tiles_parsed: AtomicU64,
    pub pathfind_attempts: AtomicU64,
    pub pathfind_success: AtomicU64,
    // Combat metrics
    pub damage_taken_events: AtomicU64,
    pub damage_dealt_events: AtomicU64,
    pub monsters_targeted: AtomicU64,
    pub chase_walks: AtomicU64,
    pub potions_used: AtomicU64,
    pub creature_moves_parsed: AtomicU64,
    pub creature_map_hits: AtomicU64,
    pub creatures_detected: AtomicU64, // creatures found on map tiles or via 0x6A
    // Exploration distance metrics
    pub max_distance_from_spawn: AtomicU32,
    pub unique_positions: AtomicU32,
    pub exploration_resets: AtomicU64,
    // Server Response Time (SRT) — time between sending 0x1D and receiving 0x1E back (microseconds)
    // Includes server processing time. High values = server overloaded, NOT network issues.
    pub srt_sum_us: AtomicU64,
    pub srt_count: AtomicU64,
    pub srt_max_us: AtomicU64,
    pub srt_last_us: AtomicU64,
    // Network Latency — TCP connect time: SYN→SYN-ACK→ACK (microseconds)
    // Pure network round-trip, measured once per session. Baseline for comparison with SRT.
    pub net_latency_sum_us: AtomicU64,
    pub net_latency_count: AtomicU64,
    pub net_latency_max_us: AtomicU64,
    pub net_latency_last_us: AtomicU64,
    pub login_failure_reasons: Mutex<HashMap<String, u64>>,
    // Fine-grained error buckets (see ErrorCategory). Indexed by discriminant order.
    // Allows the summary to show exactly WHERE errors happen without string parsing.
    pub error_buckets: [AtomicU64; 21],
    // =========================================================================
    // Spectate-convergence counters — only populated by bots running in
    // spectator mode (indices 1..=config.spectators). Used to measure the
    // broadcast N² load caused by parking many idle clients on the same
    // tile: each combatant's creature move / effect / text packet gets
    // multiplexed to every spectator, so these numbers grow as
    // O(spectators × combat events).
    // =========================================================================
    pub spectator_bots_at_target: AtomicU64,
    pub spectator_packets_rx_total: AtomicU64,
    pub spectator_bytes_rx_total: AtomicU64,
    pub spectator_creature_broadcasts_seen: AtomicU64, // opcode 0x6D
    pub spectator_effects_seen: AtomicU64,             // opcode 0x83
    pub spectator_text_messages_seen: AtomicU64,       // opcode 0xB4
    // =========================================================================
    // Realistic chat — populated only when `--chat-pool realistic`. Splits
    // the chat counter into the three categories the spell index sees:
    // non-spell (0x bucket reject), letter-miss (bucket scan miss), real
    // spell (bucket scan hit). Used to validate the FIRST_CHAR_INDEX win
    // against a known input distribution.
    // =========================================================================
    pub chats_nonspell: AtomicU64,
    pub chats_letter_miss: AtomicU64,
    pub chats_real_spell: AtomicU64,
    // =========================================================================
    // Rune & buff counters — exercise getRuneSpellByName and the Condition
    // bitset respectively. Kept separate from `spells` so a chat-pool A/B
    // doesn't get muddled by buff/rune output.
    // =========================================================================
    pub runes_used: AtomicU64,
    pub buffs_cast: AtomicU64,
    /// Container open packets sent (opcode 0x82 USE_ITEM on backpack).
    pub containers_opened: AtomicU64,
    /// Container close packets sent (opcode 0x87 CLOSE_CONTAINER cid=0).
    pub containers_closed: AtomicU64,
    /// Look-at packets sent (opcode 0x8C — exercises Game::playerLookAt).
    pub looks: AtomicU64,
    /// Spectator-stress SAY packets sent (forca Spectators::find server-side).
    pub spectator_says: AtomicU64,
    /// Strafe steps fired in combat — counted separately from `walks` so the
    /// summary shows how much combat-time movement load was applied.
    pub strafes: AtomicU64,
}

impl BotMetrics {
    pub fn new() -> Self {
        Self {
            sent: AtomicU64::new(0),
            pingbacks: AtomicU64::new(0),
            walks: AtomicU64::new(0),
            chats: AtomicU64::new(0),
            spells: AtomicU64::new(0),
            attacks: AtomicU64::new(0),
            heals: AtomicU64::new(0),
            reconnects: AtomicU64::new(0),
            disconnects: AtomicU64::new(0),
            packets_in: AtomicU64::new(0),
            bytes_in: AtomicI64::new(0),
            bytes_out: AtomicI64::new(0),
            drain_ms_sum: AtomicU64::new(0),
            drain_samples: AtomicU64::new(0),
            max_send_lag_us: AtomicU64::new(0),
            login_failures: AtomicU64::new(0),
            login_successes: AtomicU64::new(0),
            in_world_events: AtomicU64::new(0),
            floor_changes: AtomicU64::new(0),
            teleports: AtomicU64::new(0),
            blocked_walks: AtomicU64::new(0),
            tiles_parsed: AtomicU64::new(0),
            pathfind_attempts: AtomicU64::new(0),
            pathfind_success: AtomicU64::new(0),
            damage_taken_events: AtomicU64::new(0),
            damage_dealt_events: AtomicU64::new(0),
            monsters_targeted: AtomicU64::new(0),
            chase_walks: AtomicU64::new(0),
            potions_used: AtomicU64::new(0),
            creature_moves_parsed: AtomicU64::new(0),
            creature_map_hits: AtomicU64::new(0),
            creatures_detected: AtomicU64::new(0),
            max_distance_from_spawn: AtomicU32::new(0),
            unique_positions: AtomicU32::new(0),
            exploration_resets: AtomicU64::new(0),
            srt_sum_us: AtomicU64::new(0),
            srt_count: AtomicU64::new(0),
            srt_max_us: AtomicU64::new(0),
            srt_last_us: AtomicU64::new(0),
            net_latency_sum_us: AtomicU64::new(0),
            net_latency_count: AtomicU64::new(0),
            net_latency_max_us: AtomicU64::new(0),
            net_latency_last_us: AtomicU64::new(0),
            login_failure_reasons: Mutex::new(HashMap::new()),
            error_buckets: [
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
            ],
            spectator_bots_at_target: AtomicU64::new(0),
            spectator_packets_rx_total: AtomicU64::new(0),
            spectator_bytes_rx_total: AtomicU64::new(0),
            spectator_creature_broadcasts_seen: AtomicU64::new(0),
            spectator_effects_seen: AtomicU64::new(0),
            spectator_text_messages_seen: AtomicU64::new(0),
            chats_nonspell: AtomicU64::new(0),
            chats_letter_miss: AtomicU64::new(0),
            chats_real_spell: AtomicU64::new(0),
            runes_used: AtomicU64::new(0),
            buffs_cast: AtomicU64::new(0),
            containers_opened: AtomicU64::new(0),
            containers_closed: AtomicU64::new(0),
            looks: AtomicU64::new(0),
            spectator_says: AtomicU64::new(0),
            strafes: AtomicU64::new(0),
        }
    }

    #[inline]
    pub fn inc_spectator_at_target(&self) {
        self.spectator_bots_at_target
            .fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn dec_spectator_at_target(&self) {
        // Spectators leaving their parked tile (reconnect, forced recovery, etc.)
        // decrement the gauge so the summary never overcounts "bots currently parked".
        self.spectator_bots_at_target
            .fetch_sub(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn add_spectator_packet(&self, bytes: u64) {
        self.spectator_packets_rx_total
            .fetch_add(1, Ordering::Relaxed);
        self.spectator_bytes_rx_total
            .fetch_add(bytes, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_spectator_creature_broadcast(&self) {
        self.spectator_creature_broadcasts_seen
            .fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_spectator_effect(&self) {
        self.spectator_effects_seen.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_spectator_text_message(&self) {
        self.spectator_text_messages_seen
            .fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_chat_nonspell(&self) {
        self.chats_nonspell.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_chat_letter_miss(&self) {
        self.chats_letter_miss.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_chat_real_spell(&self) {
        self.chats_real_spell.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_runes_used(&self) {
        self.runes_used.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_buffs_cast(&self) {
        self.buffs_cast.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_strafes(&self) {
        self.strafes.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_containers_opened(&self) {
        self.containers_opened.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_containers_closed(&self) {
        self.containers_closed.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_looks(&self) {
        self.looks.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_spectator_says(&self) {
        self.spectator_says.fetch_add(1, Ordering::Relaxed);
    }

    /// Increment the bucket for a specific error category.
    #[inline]
    pub fn inc_error(&self, cat: ErrorCategory) {
        self.error_buckets[cat as usize].fetch_add(1, Ordering::Relaxed);
    }

    /// Read the count of a specific error category.
    pub fn get_error_count(&self, cat: ErrorCategory) -> u64 {
        self.error_buckets[cat as usize].load(Ordering::Relaxed)
    }

    /// Return all non-zero error buckets sorted by count desc.
    /// Used by the final summary printer.
    pub fn get_error_breakdown(&self) -> Vec<(ErrorCategory, u64)> {
        const ALL: [ErrorCategory; 21] = [
            ErrorCategory::LoginHttp5xx,
            ErrorCategory::LoginHttp429,
            ErrorCategory::LoginHttpAuth,
            ErrorCategory::LoginHttpOther,
            ErrorCategory::LoginAlreadyOnline,
            ErrorCategory::LoginRateLimited,
            ErrorCategory::LoginAccountInvalid,
            ErrorCategory::LoginServerOther,
            ErrorCategory::TcpConnectTimeout,
            ErrorCategory::TcpConnectRefused,
            ErrorCategory::TcpConnectOther,
            ErrorCategory::HandshakeEof,
            ErrorCategory::HandshakeTimeout,
            ErrorCategory::GameAlreadyLogged,
            ErrorCategory::GameLoginOther,
            ErrorCategory::ResetInWorld,
            ErrorCategory::PacketDecrypt,
            ErrorCategory::SessionStuck,
            ErrorCategory::SessionVoidPos,
            ErrorCategory::SessionNoProgress,
            ErrorCategory::ZlibDecompress,
        ];
        let mut out: Vec<(ErrorCategory, u64)> = ALL
            .iter()
            .map(|c| (*c, self.get_error_count(*c)))
            .filter(|(_, n)| *n > 0)
            .collect();
        out.sort_by(|a, b| b.1.cmp(&a.1));
        out
    }

    #[inline]
    pub fn inc_sent(&self) {
        self.sent.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_pingbacks(&self) {
        self.pingbacks.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_walks(&self) {
        self.walks.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_chats(&self) {
        self.chats.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_spells(&self) {
        self.spells.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_attacks(&self) {
        self.attacks.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_heals(&self) {
        self.heals.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_reconnects(&self) {
        self.reconnects.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_disconnects(&self) {
        self.disconnects.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_packets_in(&self) {
        self.packets_in.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn add_bytes_in(&self, n: i64) {
        self.bytes_in.fetch_add(n, Ordering::Relaxed);
    }
    #[inline]
    pub fn add_bytes_out(&self, n: i64) {
        self.bytes_out.fetch_add(n, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_login_successes(&self) {
        self.login_successes.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_in_world_events(&self) {
        self.in_world_events.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_floor_changes(&self) {
        self.floor_changes.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_teleports(&self) {
        self.teleports.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn add_tiles_parsed(&self, n: u64) {
        self.tiles_parsed.fetch_add(n, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_pathfind_attempts(&self) {
        self.pathfind_attempts.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_pathfind_success(&self) {
        self.pathfind_success.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_damage_taken(&self) {
        self.damage_taken_events.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_damage_dealt(&self) {
        self.damage_dealt_events.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_monsters_targeted(&self) {
        self.monsters_targeted.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_chase_walks(&self) {
        self.chase_walks.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_potions_used(&self) {
        self.potions_used.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_creature_moves(&self) {
        self.creature_moves_parsed.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_creature_map_hits(&self) {
        self.creature_map_hits.fetch_add(1, Ordering::Relaxed);
    }
    pub fn inc_creatures_detected(&self) {
        self.creatures_detected.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_blocked_walks(&self) {
        self.blocked_walks.fetch_add(1, Ordering::Relaxed);
    }
    pub fn update_max_distance(&self, dist: u32) {
        self.max_distance_from_spawn
            .fetch_max(dist, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_unique_positions(&self) {
        self.unique_positions.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn inc_exploration_resets(&self) {
        self.exploration_resets.fetch_add(1, Ordering::Relaxed);
    }

    /// Record Server Response Time (time between sending 0x1D and receiving 0x1E).
    pub fn record_srt(&self, us: u64) {
        self.srt_sum_us.fetch_add(us, Ordering::Relaxed);
        self.srt_count.fetch_add(1, Ordering::Relaxed);
        self.srt_last_us.store(us, Ordering::Relaxed);
        let mut current = self.srt_max_us.load(Ordering::Relaxed);
        while us > current {
            match self.srt_max_us.compare_exchange_weak(
                current,
                us,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(v) => current = v,
            }
        }
    }

    pub fn avg_srt_ms(&self) -> f64 {
        let count = self.srt_count.load(Ordering::Relaxed);
        if count == 0 {
            return 0.0;
        }
        self.srt_sum_us.load(Ordering::Relaxed) as f64 / count as f64 / 1000.0
    }

    pub fn max_srt_ms(&self) -> f64 {
        self.srt_max_us.load(Ordering::Relaxed) as f64 / 1000.0
    }

    pub fn last_srt_ms(&self) -> f64 {
        self.srt_last_us.load(Ordering::Relaxed) as f64 / 1000.0
    }

    /// Record Network Latency (TCP connect time: SYN→SYN-ACK→ACK).
    pub fn record_net_latency(&self, us: u64) {
        self.net_latency_sum_us.fetch_add(us, Ordering::Relaxed);
        self.net_latency_count.fetch_add(1, Ordering::Relaxed);
        self.net_latency_last_us.store(us, Ordering::Relaxed);
        let mut current = self.net_latency_max_us.load(Ordering::Relaxed);
        while us > current {
            match self.net_latency_max_us.compare_exchange_weak(
                current,
                us,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(v) => current = v,
            }
        }
    }

    pub fn avg_net_latency_ms(&self) -> f64 {
        let count = self.net_latency_count.load(Ordering::Relaxed);
        if count == 0 {
            return 0.0;
        }
        self.net_latency_sum_us.load(Ordering::Relaxed) as f64 / count as f64 / 1000.0
    }

    pub fn max_net_latency_ms(&self) -> f64 {
        self.net_latency_max_us.load(Ordering::Relaxed) as f64 / 1000.0
    }

    pub fn last_net_latency_ms(&self) -> f64 {
        self.net_latency_last_us.load(Ordering::Relaxed) as f64 / 1000.0
    }

    /// Record a login failure with a specific reason string.
    pub fn record_login_failure(&self, reason: &str) {
        self.login_failures.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut map) = self.login_failure_reasons.lock() {
            // Truncate reason to avoid unbounded growth from variable error messages
            let key: String = if reason.len() > 100 {
                reason[..100].to_string()
            } else {
                reason.to_string()
            };
            if map.contains_key(&key) {
                *map.get_mut(&key).unwrap() += 1;
            } else if map.len() < 200 {
                map.insert(key, 1);
            }
            // If map is full (200 entries) and key doesn't exist, skip insert
        }
    }

    /// Get the top N failure reasons sorted by count descending.
    pub fn get_top_failure_reasons(&self, n: usize) -> Vec<(String, u64)> {
        if let Ok(map) = self.login_failure_reasons.lock() {
            let mut sorted: Vec<_> = map.iter().map(|(k, v)| (k.clone(), *v)).collect();
            sorted.sort_by(|a, b| b.1.cmp(&a.1));
            sorted.truncate(n);
            sorted
        } else {
            vec![]
        }
    }

    pub fn add_drain_us(&self, us: u64) {
        self.drain_ms_sum.fetch_add(us, Ordering::Relaxed);
        self.drain_samples.fetch_add(1, Ordering::Relaxed);
        // CAS loop for max
        let mut current = self.max_send_lag_us.load(Ordering::Relaxed);
        while us > current {
            match self.max_send_lag_us.compare_exchange_weak(
                current,
                us,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(v) => current = v,
            }
        }
    }

    pub fn avg_drain_ms(&self) -> f64 {
        let samples = self.drain_samples.load(Ordering::Relaxed);
        if samples == 0 {
            return 0.0;
        }
        let sum = self.drain_ms_sum.load(Ordering::Relaxed);
        (sum as f64 / samples as f64) / 1000.0
    }

    pub fn max_send_lag_ms(&self) -> f64 {
        self.max_send_lag_us.load(Ordering::Relaxed) as f64 / 1000.0
    }
}

impl Default for BotMetrics {
    fn default() -> Self {
        Self::new()
    }
}
