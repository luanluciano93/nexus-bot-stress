mod appearances;
mod bot;
mod circuit_breaker;
mod config;
mod crypto;
mod explorer;
mod map;
mod metrics;
mod network;
mod protocol;
mod tile_atlas;

use std::io;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use clap::Parser;
use crossterm::{
    event::{self, Event, KeyCode, KeyModifiers},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Constraint, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Cell, Paragraph, Row, Table},
    Terminal,
};
use sysinfo::System;
use tokio_util::sync::CancellationToken;

use bot::TibiaBot;
use circuit_breaker::CircuitBreaker;
use config::BotConfig;
use crypto::rsa::RsaEncryptor;
use metrics::BotMetrics;
use tile_atlas::TileAtlas;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Initialize tokio-console subscriber if feature enabled.
    // Run with: RUSTFLAGS="--cfg tokio_unstable" cargo run --features tokio-console
    // Then connect: tokio-console http://127.0.0.1:6669
    #[cfg(feature = "tokio-console")]
    {
        console_subscriber::init();
        eprintln!("[PROFILING] tokio-console subscriber started on 127.0.0.1:6669");
    }

    let config = Arc::new(BotConfig::parse());
    // Validate `--spectate-tile` once, up-front. Fail fast on malformed input
    // so a typo doesn't silently disable the spectator stress scenario after
    // the fleet is already halfway logged in.
    let spectator_target: Option<(u16, u16, u8)> = match config.parsed_spectate_tile() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("Config error: {}", e);
            return Err(e.into());
        }
    };
    if config.spectators > 0 {
        if config.spectators > config.bot_count {
            eprintln!(
                "Warning: --spectators={} > bot_count={}; clamping to bot_count",
                config.spectators, config.bot_count
            );
        }
        match spectator_target {
            Some((x, y, z)) => println!(
                "Spectate mode: first {} bot(s) will park at ({},{},z{}) [idle-ms={}]",
                config.spectators.min(config.bot_count),
                x,
                y,
                z,
                config.spectator_idle_ms
            ),
            None => println!(
                "Spectate mode: first {} bot(s) will stay at their natural spawn [idle-ms={}]",
                config.spectators.min(config.bot_count),
                config.spectator_idle_ms
            ),
        }
    }
    let metrics = Arc::new(BotMetrics::new());
    let rsa = Arc::new(RsaEncryptor::new());
    // Shared TileAtlas: every bot writes into it as it parses viewports,
    // and every bot reads from it when looking for stairs outside its own
    // 18×14 viewport. See tile_atlas.rs for the design rationale.
    let tile_atlas = Arc::new(TileAtlas::new(config.shared_atlas));
    let shutdown = CancellationToken::new();
    let global_start = std::time::Instant::now();

    // Load item database from appearances.dat if provided
    let item_db: Option<Arc<appearances::ItemDatabase>> =
        if let Some(path) = &config.appearances_dat {
            match appearances::ItemDatabase::load(std::path::Path::new(path)) {
                Ok(db) => {
                    println!("Loaded {} items from appearances.dat", db.len());
                    Some(Arc::new(db))
                }
                Err(e) => {
                    eprintln!(
                        "Warning: Failed to load appearances.dat: {}. Map parsing disabled.",
                        e
                    );
                    None
                }
            }
        } else {
            None
        };

    println!("========================================");
    println!("  Nexus Bot Stress v{}", env!("CARGO_PKG_VERSION"));
    println!("  Protocol: Tibia {}", config.client_version_string);
    println!("========================================");
    println!(
        "Launching {} bots to {}:{} (login: {})...",
        config.bot_count, config.host, config.game_port, config.login_url
    );

    // Signal handler for graceful shutdown
    let shutdown_signal = shutdown.clone();
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        shutdown_signal.cancel();
    });

    // Auto-quit after --duration seconds. Fires from program start, so a
    // long bot launch (e.g. 200 bots * burst pacing > 600s) does not push
    // the deadline back. The cancel reaches both the launcher (line 151)
    // and the dashboard/no-tui loops, which then run the existing shutdown
    // path and emit the Final Summary.
    if config.duration > 0 {
        let dur_shutdown = shutdown.clone();
        let dur = config.duration;
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(dur)).await;
            dur_shutdown.cancel();
        });
    }

    // Circuit breaker compartilhado: se muitos bots falharem no login dentro da janela,
    // todos pausam juntos ate o breaker fechar. Evita retry storm quando o loginserver
    // sinaliza saturacao. Inativo pra frotas < 50 bots (per-bot backoff ja cobre).
    let circuit = Arc::new(CircuitBreaker::for_fleet_size(config.bot_count));

    // Launch bots
    let config_clone = config.clone();
    let metrics_clone = metrics.clone();
    let rsa_clone = rsa.clone();
    let shutdown_clone = shutdown.clone();
    let tile_atlas_clone = tile_atlas.clone();
    let circuit_clone = circuit.clone();

    let launch_handle = tokio::spawn({
        let config = config_clone;
        let metrics = metrics_clone;
        let rsa = rsa_clone;
        let shutdown = shutdown_clone;
        let item_db = item_db.clone();
        let tile_atlas = tile_atlas_clone;
        let circuit = circuit_clone;
        let mut states = Vec::with_capacity(config.bot_count);

        async move {
            let mut burst_count = 0;
            for i in 1..=config.bot_count {
                if shutdown.is_cancelled() {
                    break;
                }

                let name = format!(
                    "{:0>width$}@{}",
                    i,
                    config.email_domain,
                    width = config.account_width
                );
                let bot = Arc::new(TibiaBot::new(
                    name,
                    config.password.clone(),
                    i,
                    config.clone(),
                    metrics.clone(),
                    rsa.clone(),
                    shutdown.clone(),
                    item_db.clone(),
                    tile_atlas.clone(),
                    spectator_target,
                    circuit.clone(),
                ));
                states.push(bot.state.clone());
                tokio::spawn(bot.run());

                if config.login_delay_ms > 0 {
                    tokio::time::sleep(Duration::from_millis(config.login_delay_ms)).await;
                }

                burst_count += 1;
                if burst_count >= config.burst_size {
                    burst_count = 0;
                    if config.burst_pause_ms > 0 {
                        tokio::time::sleep(Duration::from_millis(config.burst_pause_ms)).await;
                    }
                }
            }
            states
        }
    });

    // Give bots a moment to start, then collect states
    tokio::time::sleep(Duration::from_millis(100)).await;

    // Run dashboard
    let dashboard_metrics = metrics.clone();
    let dashboard_config = config.clone();
    let dashboard_shutdown = shutdown.clone();

    if config.no_tui {
        // No-TUI mode: print metrics every 30s, auto-quit on duration
        let no_tui_metrics = metrics.clone();
        let no_tui_shutdown = shutdown.clone();
        let dur = config.duration;
        tokio::spawn(async move {
            let _ = launch_handle.await;
            let start = std::time::Instant::now();
            loop {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(30)) => {}
                    _ = no_tui_shutdown.cancelled() => break,
                }
                if no_tui_shutdown.is_cancelled() { break; }
                if dur > 0 && start.elapsed().as_secs() >= dur {
                    no_tui_shutdown.cancel();
                    break;
                }
                let m = &no_tui_metrics;
                let el = start.elapsed().as_secs();
                eprintln!("[{:02}:{:02}] InWorld={} Disc={} Walks={} Atk={} Spells={} Chase={} A*={}/{} DmgIn={} DmgOut={} SRT={:.0}/{:.0}/{:.0}ms Net={:.0}ms CreMov={} MapHit={} CreDet={}",
                    el / 60, el % 60,
                    m.in_world_events.load(Ordering::Relaxed),
                    m.disconnects.load(Ordering::Relaxed),
                    m.walks.load(Ordering::Relaxed),
                    m.attacks.load(Ordering::Relaxed),
                    m.spells.load(Ordering::Relaxed),
                    m.chase_walks.load(Ordering::Relaxed),
                    m.pathfind_success.load(Ordering::Relaxed),
                    m.pathfind_attempts.load(Ordering::Relaxed),
                    m.damage_taken_events.load(Ordering::Relaxed),
                    m.damage_dealt_events.load(Ordering::Relaxed),
                    m.avg_srt_ms(), m.last_srt_ms(), m.max_srt_ms(),
                    m.avg_net_latency_ms(),
                    m.creature_moves_parsed.load(Ordering::Relaxed),
                    m.creature_map_hits.load(Ordering::Relaxed),
                    m.creatures_detected.load(Ordering::Relaxed),
                );
            }
        }).await?;
    } else {
        let dashboard_handle = tokio::spawn(async move {
            let states = launch_handle.await.unwrap();
            run_dashboard(
                dashboard_config,
                dashboard_metrics,
                states,
                dashboard_shutdown,
            )
            .await
        });
        dashboard_handle.await??;
    }

    // Wait for bot tasks to print their SUMMARYs after shutdown signal
    tokio::time::sleep(Duration::from_millis(500)).await;

    // Print final summary
    print_summary(&metrics, global_start.elapsed());
    if tile_atlas.is_enabled() {
        println!("  --- TileAtlas ---");
        println!("  Shared tiles:      {}", tile_atlas.len());
        println!(
            "  Stair radius:      {} tiles",
            config.shared_atlas_stair_radius
        );
    } else {
        println!("  --- TileAtlas: disabled ---");
    }

    Ok(())
}

fn print_summary(metrics: &BotMetrics, elapsed: Duration) {
    let secs = elapsed.as_secs().max(1);
    let mins = secs as f64 / 60.0;
    println!("\n========================================");
    println!(
        "  Final Summary  ({}h{:02}m{:02}s)",
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    );
    println!("========================================");

    let sent = metrics.sent.load(Ordering::Relaxed);
    let recv = metrics.packets_in.load(Ordering::Relaxed);
    let logins = metrics.login_successes.load(Ordering::Relaxed);
    let fails = metrics.login_failures.load(Ordering::Relaxed);
    let disconnects = metrics.disconnects.load(Ordering::Relaxed);
    let reconnects = metrics.reconnects.load(Ordering::Relaxed);
    let attacks = metrics.attacks.load(Ordering::Relaxed);
    let walks = metrics.walks.load(Ordering::Relaxed);
    let spells = metrics.spells.load(Ordering::Relaxed);
    let heals = metrics.heals.load(Ordering::Relaxed);
    let pingbacks = metrics.pingbacks.load(Ordering::Relaxed);
    let floor_chg = metrics.floor_changes.load(Ordering::Relaxed);
    let teleports = metrics.teleports.load(Ordering::Relaxed);
    let blocked = metrics.blocked_walks.load(Ordering::Relaxed);
    let tiles = metrics.tiles_parsed.load(Ordering::Relaxed);
    let a_try = metrics.pathfind_attempts.load(Ordering::Relaxed);
    let a_ok = metrics.pathfind_success.load(Ordering::Relaxed);

    println!("  --- Network ---");
    println!(
        "  Packets Sent:      {} ({:.0}/min)",
        sent,
        sent as f64 / mins
    );
    println!(
        "  Packets Received:  {} ({:.0}/min)",
        recv,
        recv as f64 / mins
    );
    println!(
        "  Bytes In:          {:.1} MB",
        metrics.bytes_in.load(Ordering::Relaxed) as f64 / 1048576.0
    );
    println!(
        "  Bytes Out:         {:.1} MB",
        metrics.bytes_out.load(Ordering::Relaxed) as f64 / 1048576.0
    );
    println!("  --- Connection ---");
    println!(
        "  Login OK:          {} | Fail: {} | Disc: {} | Reconn: {}",
        logins, fails, disconnects, reconnects
    );
    println!("  Disc/min:          {:.2}", disconnects as f64 / mins);
    println!(
        "  Pingbacks:         {} ({:.0}/min)",
        pingbacks,
        pingbacks as f64 / mins
    );
    let dmg_taken = metrics.damage_taken_events.load(Ordering::Relaxed);
    let dmg_dealt = metrics.damage_dealt_events.load(Ordering::Relaxed);
    let monsters_tgt = metrics.monsters_targeted.load(Ordering::Relaxed);

    let chase = metrics.chase_walks.load(Ordering::Relaxed);
    let potions = metrics.potions_used.load(Ordering::Relaxed);

    let chats = metrics.chats.load(Ordering::Relaxed);
    let runes = metrics.runes_used.load(Ordering::Relaxed);
    let buffs = metrics.buffs_cast.load(Ordering::Relaxed);
    let strafes = metrics.strafes.load(Ordering::Relaxed);
    let containers_opened = metrics.containers_opened.load(Ordering::Relaxed);
    let containers_closed = metrics.containers_closed.load(Ordering::Relaxed);
    let looks = metrics.looks.load(Ordering::Relaxed);
    let spectator_says = metrics.spectator_says.load(Ordering::Relaxed);

    println!("  --- Actions ---");
    println!(
        "  Walks:             {} ({:.0}/min)",
        walks,
        walks as f64 / mins
    );
    println!(
        "  Attacks:           {} ({:.0}/min)",
        attacks,
        attacks as f64 / mins
    );
    println!(
        "  Spells:            {} ({:.0}/min)",
        spells,
        spells as f64 / mins
    );
    println!(
        "  Chats:             {} ({:.0}/min)",
        chats,
        chats as f64 / mins
    );
    println!(
        "  Runes:             {} ({:.0}/min)",
        runes,
        runes as f64 / mins
    );
    println!(
        "  Buffs:             {} ({:.0}/min)",
        buffs,
        buffs as f64 / mins
    );
    println!(
        "  Strafes:           {} ({:.0}/min)",
        strafes,
        strafes as f64 / mins
    );
    println!(
        "  Cont open:         {} ({:.0}/min)",
        containers_opened,
        containers_opened as f64 / mins
    );
    println!(
        "  Cont close:        {} ({:.0}/min)",
        containers_closed,
        containers_closed as f64 / mins
    );
    println!(
        "  Looks:             {} ({:.0}/min)",
        looks,
        looks as f64 / mins
    );
    println!(
        "  SpectatorSays:     {} ({:.0}/min)",
        spectator_says,
        spectator_says as f64 / mins
    );
    println!("  Heals:             {}", heals);
    println!(
        "  Potions Used:      {} ({:.0}/min)",
        potions,
        potions as f64 / mins
    );
    println!(
        "  Chase Walks:       {} ({:.0}/min)",
        chase,
        chase as f64 / mins
    );
    println!("  --- Combat ---");
    println!(
        "  Monsters Targeted: {} ({:.0}/min)",
        monsters_tgt,
        monsters_tgt as f64 / mins
    );
    println!(
        "  Damage Dealt:      {} hits ({:.0}/min)",
        dmg_dealt,
        dmg_dealt as f64 / mins
    );
    println!(
        "  Damage Taken:      {} hits ({:.0}/min)",
        dmg_taken,
        dmg_taken as f64 / mins
    );
    println!("  --- Exploration ---");
    println!("  Tiles Parsed:      {}", tiles);
    println!(
        "  A* Attempts:       {} | Success: {} ({:.0}%)",
        a_try,
        a_ok,
        if a_try > 0 {
            a_ok as f64 * 100.0 / a_try as f64
        } else {
            0.0
        }
    );
    println!("  Floor Changes:     {}", floor_chg);
    println!("  Teleports:         {}", teleports);
    println!("  Blocked Walks:     {}", blocked);
    println!(
        "  Max Distance:      {} tiles",
        metrics.max_distance_from_spawn.load(Ordering::Relaxed)
    );
    println!(
        "  Unique Positions:  {}",
        metrics.unique_positions.load(Ordering::Relaxed)
    );
    println!(
        "  Explore Resets:    {}",
        metrics.exploration_resets.load(Ordering::Relaxed)
    );
    println!("  --- Server Response Time (SRT) ---");
    println!("  Avg SRT:           {:.0}ms", metrics.avg_srt_ms());
    println!("  Last SRT:          {:.0}ms", metrics.last_srt_ms());
    println!("  Max SRT:           {:.0}ms", metrics.max_srt_ms());
    println!(
        "  Samples:           {}",
        metrics.srt_count.load(Ordering::Relaxed)
    );
    println!("  --- Network Latency (TCP connect) ---");
    println!("  Avg Latency:       {:.1}ms", metrics.avg_net_latency_ms());
    println!("  Max Latency:       {:.1}ms", metrics.max_net_latency_ms());
    println!(
        "  Samples:           {}",
        metrics.net_latency_count.load(Ordering::Relaxed)
    );
    println!("  --- Performance ---");
    println!("  Avg Drain:         {:.2}ms", metrics.avg_drain_ms());
    println!("  Max Lag:           {:.2}ms", metrics.max_send_lag_ms());

    // Spectate-convergence summary — only print the block when the feature
    // was actually exercised. Keeps the default summary compact.
    let spec_packets = metrics.spectator_packets_rx_total.load(Ordering::Relaxed);
    let spec_parked = metrics.spectator_bots_at_target.load(Ordering::Relaxed);
    if spec_packets > 0 || spec_parked > 0 {
        let spec_bytes = metrics.spectator_bytes_rx_total.load(Ordering::Relaxed);
        let spec_creature = metrics
            .spectator_creature_broadcasts_seen
            .load(Ordering::Relaxed);
        let spec_effects = metrics.spectator_effects_seen.load(Ordering::Relaxed);
        let spec_text = metrics.spectator_text_messages_seen.load(Ordering::Relaxed);
        println!("  --- Spectate Convergence ---");
        println!("  Spectators parked: {}", spec_parked);
        println!(
            "  Packets Rx:        {} ({:.0}/min)",
            spec_packets,
            spec_packets as f64 / mins
        );
        println!(
            "  Bytes Rx:          {:.2} MB",
            spec_bytes as f64 / 1048576.0
        );
        println!(
            "  Creature 0x6D:     {} ({:.0}/min)",
            spec_creature,
            spec_creature as f64 / mins
        );
        println!(
            "  Effects 0x83:      {} ({:.0}/min)",
            spec_effects,
            spec_effects as f64 / mins
        );
        println!(
            "  Text 0xB4:         {} ({:.0}/min)",
            spec_text,
            spec_text as f64 / mins
        );
    }

    // Spell-index coverage — only print when realistic chat actually fired.
    // Validates that the 60/30/10 distribution landed where expected so an
    // A/B against FALCON_OPTIMIZED_SPELLS_FIRST_CHAR_INDEX is interpretable.
    let chats_ns = metrics.chats_nonspell.load(Ordering::Relaxed);
    let chats_lm = metrics.chats_letter_miss.load(Ordering::Relaxed);
    let chats_rs = metrics.chats_real_spell.load(Ordering::Relaxed);
    let chats_total = chats_ns + chats_lm + chats_rs;
    if chats_total > 0 {
        let pct = |n: u64| {
            if chats_total > 0 {
                n as f64 * 100.0 / chats_total as f64
            } else {
                0.0
            }
        };
        println!("  --- Chat Pool Distribution (realistic) ---");
        println!("  Non-spell:         {} ({:.1}%)", chats_ns, pct(chats_ns));
        println!("  Letter-miss:       {} ({:.1}%)", chats_lm, pct(chats_lm));
        println!("  Real-spell:        {} ({:.1}%)", chats_rs, pct(chats_rs));
    }

    let reasons = metrics.get_top_failure_reasons(5);
    if !reasons.is_empty() {
        println!("\n  Top Failure Reasons (by text):");
        for (reason, count) in &reasons {
            println!("    {} ({}x)", reason, count);
        }
    }

    // Error breakdown by phase — driven by ErrorCategory buckets. Tells
    // apart "server saturated" from "client broken" without string parsing.
    // See docs/VPS2_PROFILING_RESULTS.md for why this matters.
    let breakdown = metrics.get_error_breakdown();
    if !breakdown.is_empty() {
        println!("\n  Error Breakdown (by category):");
        for (cat, count) in &breakdown {
            println!("    {:<22} {}", cat.label(), count);
        }
    }
    println!("========================================\n");
}

async fn run_dashboard(
    config: Arc<BotConfig>,
    metrics: Arc<BotMetrics>,
    bot_states: Vec<Arc<bot::BotState>>,
    shutdown: CancellationToken,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Setup terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut last_bytes_in: i64 = 0;
    let mut last_bytes_out: i64 = 0;
    let mut last_packets_in: u64 = 0;
    // sysinfo 0.40+: System::new() pode falhar; sem ele o painel mostra CPU/RAM zerados
    let mut sys = System::new().ok();
    let start_time = std::time::Instant::now();
    let mut frame_count: u64 = 0;

    let pid = sysinfo::get_current_pid().ok();

    loop {
        // Check for quit or shutdown signal
        if shutdown.is_cancelled() {
            break;
        }

        // Auto-quit after --duration seconds
        if config.duration > 0 && start_time.elapsed().as_secs() >= config.duration {
            shutdown.cancel();
            break;
        }

        if event::poll(Duration::from_millis(config.dashboard_interval_ms))? {
            if let Event::Key(key) = event::read()? {
                if key.code == KeyCode::Char('q')
                    || key.code == KeyCode::Esc
                    || (key.code == KeyCode::Char('c')
                        && key.modifiers.contains(KeyModifiers::CONTROL))
                {
                    shutdown.cancel();
                    break;
                }
            }
        }

        // Gather metrics
        let bytes_in = metrics.bytes_in.load(Ordering::Relaxed);
        let bytes_out = metrics.bytes_out.load(Ordering::Relaxed);
        let packets_in = metrics.packets_in.load(Ordering::Relaxed);

        let bytes_in_sec = bytes_in - last_bytes_in;
        let bytes_out_sec = bytes_out - last_bytes_out;
        let packets_in_sec = packets_in - last_packets_in;

        last_bytes_in = bytes_in;
        last_bytes_out = bytes_out;
        last_packets_in = packets_in;

        let in_world_count = bot_states
            .iter()
            .filter(|s| s.in_world.load(Ordering::Relaxed))
            .count();
        let logged_in_count = bot_states
            .iter()
            .filter(|s| s.logged_in.load(Ordering::Relaxed))
            .count();
        let target = config.bot_count;

        let tracked_monsters: usize = bot_states
            .iter()
            .map(|s| s.creatures_tracked.load(Ordering::Relaxed) as usize)
            .sum();

        // Compute average HP% and Mana% across in-world bots
        let (avg_hp_pct, avg_mana_pct) = {
            let mut hp_sum: u64 = 0;
            let mut mana_sum: u64 = 0;
            let mut count: u64 = 0;
            for s in &bot_states {
                if !s.in_world.load(Ordering::Relaxed) {
                    continue;
                }
                let max_hp = s.max_health.load(Ordering::Relaxed);
                let max_mana = s.max_mana.load(Ordering::Relaxed);
                if max_hp > 0 {
                    hp_sum += s.health.load(Ordering::Relaxed) as u64 * 100 / max_hp as u64;
                    mana_sum += if max_mana > 0 {
                        s.mana.load(Ordering::Relaxed) as u64 * 100 / max_mana as u64
                    } else {
                        0
                    };
                    count += 1;
                }
            }
            if count > 0 {
                (hp_sum as f64 / count as f64, mana_sum as f64 / count as f64)
            } else {
                (0.0, 0.0)
            }
        };

        // Sample position from first in-world bot
        let (sample_x, sample_y, sample_z) = bot_states
            .iter()
            .find(|s| {
                s.in_world.load(Ordering::Relaxed) && s.position_known.load(Ordering::Relaxed)
            })
            .map(|s| s.get_position())
            .unwrap_or((0, 0, 0));

        let actions_per_bot = if in_world_count > 0 {
            packets_in_sec as f64 / in_world_count as f64
        } else {
            0.0
        };

        let threshold = Duration::from_secs(2);

        let mut active_attackers = 0usize;
        let mut taking_damage = 0usize;
        for s in &bot_states {
            if let Ok(t) = s.last_attack.try_lock() {
                if t.elapsed() < threshold {
                    active_attackers += 1;
                }
            }
            if let Ok(t) = s.last_damage.try_lock() {
                if t.elapsed() < threshold {
                    taking_damage += 1;
                }
            }
        }

        let pct_attacking = if in_world_count > 0 {
            active_attackers as f64 * 100.0 / in_world_count as f64
        } else {
            0.0
        };
        let pct_damage = if in_world_count > 0 {
            taking_damage as f64 * 100.0 / in_world_count as f64
        } else {
            0.0
        };

        // System metrics — throttle sysinfo to every 5th frame (expensive on Windows)
        frame_count += 1;
        if frame_count % 5 == 1 {
            if let Some(sys) = sys.as_mut() {
                sys.refresh_all();
            }
        }
        let (cpu_usage, ram_mb) = if let Some(pid) = pid {
            if let Some(process) = sys.as_ref().and_then(|sys| sys.process(pid)) {
                (
                    process.cpu_usage() as f64,
                    process.memory() as f64 / 1024.0 / 1024.0,
                )
            } else {
                (0.0, 0.0)
            }
        } else {
            (0.0, 0.0)
        };

        let status_color = if in_world_count >= target {
            Color::Green
        } else if in_world_count > 0 {
            Color::Yellow
        } else {
            Color::Red
        };

        let _avg_drain = metrics.avg_drain_ms();
        let _max_lag = metrics.max_send_lag_ms();
        let login_successes = metrics.login_successes.load(Ordering::Relaxed);
        let login_failures = metrics.login_failures.load(Ordering::Relaxed);
        let failure_reasons = metrics.get_top_failure_reasons(3);
        let elapsed = start_time.elapsed();
        let uptime_str = format!(
            "{:02}:{:02}:{:02}",
            elapsed.as_secs() / 3600,
            (elapsed.as_secs() % 3600) / 60,
            elapsed.as_secs() % 60,
        );

        terminal.draw(|f| {
            let area = f.area();

            let chunks = Layout::default()
                .constraints([
                    Constraint::Length(3), // title
                    Constraint::Min(10),   // metrics table
                    Constraint::Length(5), // failure reasons
                ])
                .split(area);

            // Title
            let title = Paragraph::new(Line::from(vec![
                Span::styled(
                    format!(
                        " Nexus Bot Stress v{} — Tibia {} ",
                        env!("CARGO_PKG_VERSION"),
                        config.client_version_string
                    ),
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("  Uptime: {}  ", uptime_str),
                    Style::default().fg(Color::Cyan),
                ),
                Span::styled("Press 'q' to quit", Style::default().fg(Color::DarkGray)),
            ]))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::Yellow)),
            );
            f.render_widget(title, chunks[0]);

            // Metrics table
            let header = Row::new(vec![
                Cell::from("Metric").style(
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Cell::from("Value").style(
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Cell::from("Global Totals").style(
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
            ]);

            let rows = vec![
                Row::new(vec![
                    Cell::from("Status"),
                    Cell::from(format!(
                        "In-World: {} | Logged: {} / {}",
                        in_world_count, logged_in_count, target
                    ))
                    .style(Style::default().fg(status_color)),
                    Cell::from(format!(
                        "Disc: {} | Reconn: {} | OK: {} | Fail: {}",
                        metrics.disconnects.load(Ordering::Relaxed),
                        metrics.reconnects.load(Ordering::Relaxed),
                        login_successes,
                        login_failures,
                    ))
                    .style(Style::default().fg(status_color)),
                ]),
                Row::new(vec![
                    Cell::from("Network"),
                    Cell::from(format!(
                        "In: {:.1} KB/s | Out: {:.1} KB/s",
                        bytes_in_sec as f64 / 1024.0,
                        bytes_out_sec as f64 / 1024.0,
                    )),
                    Cell::from(format!(
                        "Pkt In: {} | Sent: {}",
                        metrics.packets_in.load(Ordering::Relaxed),
                        metrics.sent.load(Ordering::Relaxed),
                    )),
                ]),
                Row::new(vec![
                    Cell::from("Actions"),
                    Cell::from(format!("Actions/s/Bot: {:.2}", actions_per_bot))
                        .style(Style::default().fg(Color::Yellow)),
                    Cell::from(format!(
                        "Atk: {} | Wlk: {} | Mgc: {} | Heal: {} | Chat: {}",
                        metrics.attacks.load(Ordering::Relaxed),
                        metrics.walks.load(Ordering::Relaxed),
                        metrics.spells.load(Ordering::Relaxed),
                        metrics.heals.load(Ordering::Relaxed),
                        metrics.chats.load(Ordering::Relaxed),
                    )),
                ]),
                Row::new(vec![
                    Cell::from("Vitals"),
                    Cell::from(format!(
                        "Avg HP: {:.1}% | Avg Mana: {:.1}%",
                        avg_hp_pct, avg_mana_pct
                    ))
                    .style(Style::default().fg(if avg_hp_pct > 60.0 {
                        Color::Green
                    } else if avg_hp_pct > 30.0 {
                        Color::Yellow
                    } else {
                        Color::Red
                    })),
                    Cell::from(format!(
                        "Heals: {} | Threshold: {}% HP",
                        metrics.heals.load(Ordering::Relaxed),
                        config.heal_threshold,
                    )),
                ]),
                Row::new(vec![
                    Cell::from("Engagement"),
                    Cell::from(format!(
                        "Attacking: {:.1}% ({})",
                        pct_attacking, active_attackers
                    ))
                    .style(Style::default().fg(Color::Magenta)),
                    Cell::from(format!(
                        "Taking Dmg: {:.1}% ({})",
                        pct_damage, taking_damage
                    ))
                    .style(Style::default().fg(Color::Red)),
                ]),
                Row::new(vec![
                    Cell::from("Timing"),
                    Cell::from(format!(
                        "SRT: {:.0}/{:.0}/{:.0}ms | Net: {:.1}ms",
                        metrics.avg_srt_ms(),
                        metrics.last_srt_ms(),
                        metrics.max_srt_ms(),
                        metrics.avg_net_latency_ms()
                    ))
                    .style(Style::default().fg(Color::Cyan)),
                    Cell::from(format!("CPU: {:.1}% | RAM: {:.1} MB", cpu_usage, ram_mb)),
                ]),
                Row::new(vec![
                    Cell::from("Tracking"),
                    Cell::from(format!(
                        "Monsters: {} | Chase: {} | Potions: {}",
                        tracked_monsters,
                        metrics.chase_walks.load(Ordering::Relaxed),
                        metrics.potions_used.load(Ordering::Relaxed),
                    ))
                    .style(Style::default().fg(Color::Green)),
                    Cell::from(format!(
                        "Pingbacks: {}",
                        metrics.pingbacks.load(Ordering::Relaxed)
                    )),
                ]),
                Row::new(vec![
                    Cell::from("Exploration"),
                    Cell::from(format!(
                        "Floor: {} | TP: {} | Blocked: {} | Pos: ({},{},{})",
                        metrics.floor_changes.load(Ordering::Relaxed),
                        metrics.teleports.load(Ordering::Relaxed),
                        metrics.blocked_walks.load(Ordering::Relaxed),
                        sample_x,
                        sample_y,
                        sample_z,
                    ))
                    .style(Style::default().fg(Color::Cyan)),
                    Cell::from(format!(
                        "Tiles: {} | A* {}/{} | MaxDist: {} | Uniq: {} | Resets: {}",
                        metrics.tiles_parsed.load(Ordering::Relaxed),
                        metrics.pathfind_success.load(Ordering::Relaxed),
                        metrics.pathfind_attempts.load(Ordering::Relaxed),
                        metrics.max_distance_from_spawn.load(Ordering::Relaxed),
                        metrics.unique_positions.load(Ordering::Relaxed),
                        metrics.exploration_resets.load(Ordering::Relaxed),
                    )),
                ]),
            ];

            // Spectate-convergence row — only rendered when `--spectators > 0`
            // so existing runs keep their familiar dashboard layout.
            let mut rows = rows;
            if config.spectators > 0 {
                let parked = metrics.spectator_bots_at_target.load(Ordering::Relaxed);
                let spec_pkts = metrics.spectator_packets_rx_total.load(Ordering::Relaxed);
                let spec_bytes = metrics.spectator_bytes_rx_total.load(Ordering::Relaxed);
                let spec_creature = metrics
                    .spectator_creature_broadcasts_seen
                    .load(Ordering::Relaxed);
                let spec_effects = metrics.spectator_effects_seen.load(Ordering::Relaxed);
                let spec_text = metrics.spectator_text_messages_seen.load(Ordering::Relaxed);
                rows.push(Row::new(vec![
                    Cell::from("Spectate"),
                    Cell::from(format!(
                        "Parked: {}/{} | Pkts: {} | Bytes: {:.2} MB",
                        parked,
                        config.spectators,
                        spec_pkts,
                        spec_bytes as f64 / 1048576.0,
                    ))
                    .style(Style::default().fg(Color::Magenta)),
                    Cell::from(format!(
                        "0x6D: {} | 0x83: {} | 0xB4: {}",
                        spec_creature, spec_effects, spec_text,
                    )),
                ]));
            }

            let table = Table::new(
                rows,
                [
                    Constraint::Percentage(15),
                    Constraint::Percentage(40),
                    Constraint::Percentage(45),
                ],
            )
            .header(header)
            .block(Block::default().borders(Borders::ALL).title(" Metrics "));

            f.render_widget(table, chunks[1]);

            // Failure reasons section
            let failure_text = if failure_reasons.is_empty() {
                if login_failures == 0 {
                    " No login failures".to_string()
                } else {
                    format!(" {} failures (no details)", login_failures)
                }
            } else {
                failure_reasons
                    .iter()
                    .map(|(reason, count)| format!("  {} ({}x)", reason, count))
                    .collect::<Vec<_>>()
                    .join("  |  ")
            };

            let failures = Paragraph::new(Line::from(vec![Span::styled(
                failure_text,
                Style::default().fg(if login_failures > 0 {
                    Color::Red
                } else {
                    Color::Green
                }),
            )]))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Login Failures ")
                    .border_style(Style::default().fg(if login_failures > 0 {
                        Color::Red
                    } else {
                        Color::DarkGray
                    })),
            );
            f.render_widget(failures, chunks[2]);
        })?;
    }

    // Restore terminal
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    Ok(())
}
