//! Explorer state machine for autonomous bot navigation.
//!
//! Architecture inspired by OTClient vBot CaveBot:
//! - Target persistence: don't change target until arrival or N failures
//! - Anti-oscillation: target stickiness + noPath counter before switching
//! - Step timing: respect walk speed, don't flood packets

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use rand::{Rng, RngExt};

use crate::map::{self, LocalMap, Position};
use crate::tile_atlas::TileAtlas;

// =============================================================================
// ExplorationMap — unlimited HashMap-based visited tracking
// =============================================================================

/// Per-bot exploration memory. Uses HashSet/HashMap for unlimited range (no 256-tile wrap).
/// Memory: ~50 bytes per visited tile. At 2000 tiles explored = ~100 KB per bot.
/// For 500 bots = ~50 MB total — acceptable.
///
/// All three maps are keyed by `(x, y, z)` so data from one floor cannot
/// contaminate another. This was root-caused from BOT019 getting stuck in
/// the temple: failed_targets from z2 were carrying over to z1 after a
/// floor change, causing `find_frontier_target` to reject every visible
/// tile as "blacklisted" even on a freshly-loaded floor.
#[allow(dead_code)]
pub struct ExplorationMap {
    /// All visited (x, y, z) positions — no size limit, no coordinate wrapping.
    visited: HashSet<(u16, u16, u8)>,
    /// Blocked directions per tile: (x, y, z) → dir_mask (N=1, E=2, S=4, W=8).
    blocked: HashMap<(u16, u16, u8), u8>,
    /// Failed A* targets: (x, y, z) → fail_count. Blacklisted at >= 3.
    pub failed_targets: HashMap<(u16, u16, u8), u8>,
    /// Exit positions: stairs/teleports the bot has used (world coords).
    pub exit_positions: Vec<(u16, u16, u8)>,
    /// Number of consecutive walk ticks with no movement at all.
    pub total_stuck_ticks: u16,
}

#[allow(dead_code)]
impl ExplorationMap {
    pub fn new() -> Self {
        Self {
            visited: HashSet::with_capacity(256),
            blocked: HashMap::with_capacity(32),
            failed_targets: HashMap::with_capacity(16),
            exit_positions: Vec::new(),
            total_stuck_ticks: 0,
        }
    }

    pub fn push_exit(&mut self, x: u16, y: u16, z: u8) {
        if self.exit_positions.last() == Some(&(x, y, z)) {
            return;
        }
        self.exit_positions.push((x, y, z));
        if self.exit_positions.len() > 32 {
            self.exit_positions.remove(0);
        }
    }

    pub fn last_exit(&self) -> Option<(u16, u16, u8)> {
        self.exit_positions.last().copied()
    }

    /// Mark a tile as visited. Returns `true` if newly visited.
    pub fn mark_visited(&mut self, x: u16, y: u16, z: u8) -> bool {
        self.visited.insert((x, y, z))
    }

    pub fn is_visited(&self, x: u16, y: u16, z: u8) -> bool {
        self.visited.contains(&(x, y, z))
    }

    /// Number of unique tiles visited (across all floors).
    pub fn unique_count(&self) -> u32 {
        self.visited.len() as u32
    }

    fn dir_bit(dir: u8) -> u8 {
        match dir {
            0x65 => 1,
            0x66 => 2,
            0x67 => 4,
            0x68 => 8,
            _ => 0,
        }
    }

    pub fn mark_blocked(&mut self, x: u16, y: u16, z: u8, dir: u8) {
        let db = Self::dir_bit(dir);
        if db == 0 {
            return;
        }
        *self.blocked.entry((x, y, z)).or_insert(0) |= db;
    }

    pub fn is_blocked(&self, x: u16, y: u16, z: u8, dir: u8) -> bool {
        let db = Self::dir_bit(dir);
        self.blocked.get(&(x, y, z)).is_some_and(|m| m & db != 0)
    }

    pub fn clear_visited(&mut self) {
        self.visited.clear();
    }

    pub fn record_target_failure(&mut self, x: u16, y: u16, z: u8) -> bool {
        let count = self.failed_targets.entry((x, y, z)).or_insert(0);
        *count = count.saturating_add(1);
        *count >= 3
    }

    pub fn is_target_blacklisted(&self, x: u16, y: u16, z: u8) -> bool {
        self.failed_targets.get(&(x, y, z)).is_some_and(|&c| c >= 3)
    }

    pub fn clear_failed_targets(&mut self) {
        self.failed_targets.clear();
    }

    pub fn reset(&mut self) {
        self.visited.clear();
        self.blocked.clear();
        self.failed_targets.clear();
        self.total_stuck_ticks = 0;
    }
}

// =============================================================================
// Explorer State Machine
// =============================================================================

/// After this many dead-end resets ON THE SAME FLOOR, stop exploring and stay idle.
/// Reset when the bot changes z-level (indicates progress).
const MAX_DEAD_ENDS: u32 = 5;
/// After this many consecutive rotates without progress, enter idle mode.
const MAX_IDLE_ROTATES: u32 = 12;
/// After this many path completions without visiting a new tile, blacklist the area.
const MAX_UNPRODUCTIVE_PATHS: u8 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExplorerState {
    Idle,
    SelectingTarget,
    /// Walking: send single-step, wait for ACK, repeat.
    Walking,
    /// Waiting for server to confirm the step (position change).
    WaitingStepAck,
    /// Stuck recovery: systematic escape.
    Recovering,
    /// Paused for combat chase.
    Paused,
    /// Long-distance navigation back to hunt zone after death/temple respawn.
    ReturningToHunt,
}

/// Cached path plan.
struct PathPlan {
    target: Position,
    steps: Vec<u8>, // auto-walk direction codes (map.rs: 1=E, 2=NE, 3=N, ...)
    sent_at: Instant,
    /// Number of steps the server has confirmed (based on position changes).
    confirmed_steps: usize,
    /// Position when we sent the auto-walk.
    start_pos: Position,
}

/// Snapshot of world state read from BotState atomics.
pub struct WorldSnapshot {
    pub pos: Position,
    pub pos_known: bool,
    pub in_world: bool,
    pub is_chasing: bool,
}

/// Action the explorer wants the bot to execute.
pub enum ExplorerAction {
    /// Send a single-step walk opcode (0x65-0x68, 0x6A-0x6D).
    SendStep(u8),
    /// Send 0x69 (stop) then a step — used after repath to cancel pending server walk.
    SendStopThenStep(u8),
    /// Wait this duration before calling tick() again.
    Wait(Duration),
    /// Nothing to do this tick — call again on next interval.
    Noop,
    /// Mark a tile as non-walkable in the LocalMap (server rejected walk 3+ times).
    MarkNonWalkable(u16, u16),
    /// Increment blocked_count on a tile (mild fail, A* avoids at count >= 3).
    MarkBlocked(u16, u16),
}

/// Tracks stuck state and temporarily blocked tiles.
pub struct StuckTracker {
    pub same_pos_count: u32,
    pub temp_blocked: HashMap<(u16, u16), Instant>,
    pub temp_block_ttl: Duration,
    pub recovery_steps_remaining: u8,
    /// Last position we checked — used to detect "no movement" after auto-walk.
    last_check_pos: Option<Position>,
}

impl StuckTracker {
    fn new() -> Self {
        Self {
            same_pos_count: 0,
            temp_blocked: HashMap::new(),
            temp_block_ttl: Duration::from_secs(20),
            recovery_steps_remaining: 0,
            last_check_pos: None,
        }
    }

    fn mark_temp_blocked(&mut self, x: u16, y: u16) {
        self.temp_blocked.insert((x, y), Instant::now());
        if self.temp_blocked.len() > 64 {
            self.cleanup_expired();
        }
    }

    fn is_temp_blocked(&self, x: u16, y: u16) -> bool {
        if let Some(when) = self.temp_blocked.get(&(x, y)) {
            when.elapsed() < self.temp_block_ttl
        } else {
            false
        }
    }

    fn cleanup_expired(&mut self) {
        let ttl = self.temp_block_ttl;
        self.temp_blocked.retain(|_, when| when.elapsed() < ttl);
    }

    /// Remove temp-blocked tiles within `range` Chebyshev distance of (cx, cy).
    /// Used when recovery fails and we need to allow retrying nearby tiles.
    fn cleanup_nearby(&mut self, cx: u16, cy: u16, range: u32) {
        self.temp_blocked.retain(|&(tx, ty), _| {
            let dx = (tx as i32 - cx as i32).unsigned_abs();
            let dy = (ty as i32 - cy as i32).unsigned_abs();
            dx.max(dy) > range
        });
    }
}

/// Per-bot stats for log analysis.
#[derive(Default)]
pub struct ExplorerStats {
    pub paths_sent: u32,
    pub paths_completed: u32,
    pub steps_ok: u32,
    pub step_fails: u32,
    pub traps: u32,
    pub rotates: u32,
    pub dead_ends: u32,
}

/// The main explorer state machine.
pub struct Explorer {
    pub state: ExplorerState,
    plan: Option<PathPlan>,
    target: Option<Position>,
    pub stuck: StuckTracker,
    pub stats: ExplorerStats,
    /// Consecutive target selection failures (no path found to any target).
    no_path_count: u8,
    last_z: u8,
    pub bot_index: usize,
    /// When the last auto-walk was sent. Used for walk timing.
    last_walk_sent: Instant,
    /// Minimum time between walk commands (based on character speed ~200ms/tile).
    walk_cooldown: Duration,
    /// Directional bias: (dx, dy) normalized direction the bot "wants" to keep going.
    explore_dir: (i32, i32),
    /// How many successful walks in the current direction.
    dir_successes: u8,
    /// Total recovery cycles without making real progress (moving >3 tiles from recovery start).
    recovery_loops: u8,
    /// Position when we first entered recovery. Used to detect being trapped in a small area.
    recovery_origin: Option<Position>,
    /// Position from which the last step was sent. Used for ACK detection.
    /// Unlike last_check_pos, this is NOT updated by on_move_confirmed.
    step_sent_from: Option<Position>,
    /// Whether the last step sent was diagonal (3x slower).
    last_step_diagonal: bool,
    /// State before combat pause — resume to this state after chase ends.
    paused_from: Option<ExplorerState>,
    /// Position when combat pause started — detect if bot moved during chase.
    pause_pos: Option<Position>,
    /// Last speed value used to compute walk_cooldown — skip recompute if unchanged.
    last_speed: u16,
    /// Send 0x69 (stop) before the next step to cancel any pending server walk.
    needs_stop: bool,
    /// Unique count snapshot when the current path started — detect unproductive paths.
    uniq_count_at_path_start: u32,
    /// Consecutive path completions that didn't visit new tiles (bot walking in circle).
    unproductive_paths: u8,
    /// Most productive position so far (where the bot was when unique count was highest).
    /// Used as fallback when stuck — walk back to this safe position.
    best_exploration_pos: Option<Position>,
    /// Unique count at the best exploration position.
    best_exploration_uniq: u32,
    /// Reusable buffer for find_frontier_target candidates (avoids alloc per call).
    candidates_buf: Vec<(u16, u16, i32)>,
    /// Hunt zone position to return to after death/temple respawn.
    hunt_position: Option<Position>,
}

impl Explorer {
    pub fn new(bot_index: usize) -> Self {
        // `checked_sub` fallback: Windows Instant::now() may underflow at
        // process start (value too small to subtract from).
        let past = Instant::now()
            .checked_sub(Duration::from_secs(999))
            .unwrap_or_else(Instant::now);
        // Initialize with a random-ish direction based on bot_index
        let dirs = [
            (1, 0),
            (0, 1),
            (-1, 0),
            (0, -1),
            (1, 1),
            (-1, -1),
            (1, -1),
            (-1, 1),
        ];
        let initial_dir = dirs[bot_index % dirs.len()];
        Self {
            state: ExplorerState::Idle,
            plan: None,
            target: None,
            stuck: StuckTracker::new(),
            stats: ExplorerStats::default(),
            no_path_count: 0,
            last_z: 255,
            bot_index,
            last_walk_sent: past,
            // Walk step duration formula (from Crystal/TFS creature.cpp):
            //   calculatedSpeed = 857.36 * ln(speed/2 + 261.29) - 4795.01
            //   stepDuration = ceil(1000 * groundSpeed / calculatedSpeed / 50) * 50
            // Level 8 knight (speed=117): calculatedSpeed≈234, on grass(150): 650ms
            // With boots of haste (speed≈350): ~350ms
            // Use 650ms + 50ms margin = 700ms as safe default for low-level bots
            walk_cooldown: Duration::from_millis(700),
            explore_dir: initial_dir,
            dir_successes: 0,
            recovery_loops: 0,
            recovery_origin: None,
            step_sent_from: None,
            last_step_diagonal: false,
            paused_from: None,
            pause_pos: None,
            last_speed: 0,
            needs_stop: false,
            uniq_count_at_path_start: 0,
            unproductive_paths: 0,
            best_exploration_pos: None,
            best_exploration_uniq: 0,
            candidates_buf: Vec::with_capacity(256),
            hunt_position: None,
        }
    }

    /// Set the hunt zone position for return-after-death navigation.
    pub fn set_hunt_position(&mut self, pos: Position) {
        self.hunt_position = Some(pos);
    }

    /// Main tick function. Call this every ~100ms.
    ///
    /// `tile_atlas` is the optional shared knowledge base (Opção C in the
    /// BOT005/BOT016 discussion). When `Some`, the explorer consults it
    /// after the local-viewport searches fail, extending the effective
    /// reach of `find_nearest_stair` and related fallbacks beyond the
    /// 18×14 window. The `atlas_stair_radius` caps how far away a stair
    /// can be and still be considered reachable.
    pub fn tick(
        &mut self,
        world: &WorldSnapshot,
        local_map: &LocalMap,
        exploration: &mut ExplorationMap,
        rng: &mut impl Rng,
        tile_atlas: Option<&TileAtlas>,
        atlas_stair_radius: u16,
    ) -> ExplorerAction {
        if !world.in_world || !world.pos_known {
            return ExplorerAction::Wait(Duration::from_millis(200));
        }

        // Reject invalid positions (desync from floor change or teleport)
        if world.pos.x < 100 || world.pos.y < 100 {
            return ExplorerAction::Wait(Duration::from_millis(500));
        }

        // Handle combat pause — keep the plan so we can resume after chase
        if world.is_chasing {
            if self.state != ExplorerState::Paused {
                self.paused_from = Some(self.state);
                self.pause_pos = Some(world.pos);
                self.state = ExplorerState::Paused;
            }
            return ExplorerAction::Wait(Duration::from_millis(100));
        }
        if self.state == ExplorerState::Paused {
            // Resume: check if position changed during chase
            let pos_changed = self
                .pause_pos
                .map(|p| p.x != world.pos.x || p.y != world.pos.y || p.z != world.pos.z)
                .unwrap_or(true);
            if pos_changed {
                // Position shifted during chase — repath but DON'T count as new path
                self.plan = None;
                self.target = None;
                self.needs_stop = true;
                self.state = ExplorerState::SelectingTarget;
            } else if self.plan.is_some() {
                // Same position — resume existing plan
                self.state = self.paused_from.unwrap_or(ExplorerState::Walking);
            } else {
                self.state = ExplorerState::SelectingTarget;
            }
            self.paused_from = None;
            self.pause_pos = None;
        }

        // Detect floor change — invalidate everything
        if self.last_z != 255 && world.pos.z != self.last_z {
            self.plan = None;
            self.target = None;
            self.needs_stop = true;
            self.state = ExplorerState::SelectingTarget;
            self.no_path_count = 0;
            // Floor changed = bot is making progress, reset dead_end counter
            self.stats.dead_ends = 0;
            self.recovery_loops = 0;
            self.recovery_origin = None;
        }
        self.last_z = world.pos.z;

        match self.state {
            ExplorerState::Idle => {
                if self.stats.dead_ends >= MAX_DEAD_ENDS {
                    // Pick best return target: hunt_position (if valid) or best_exploration_pos
                    let return_target = self
                        .hunt_position
                        .filter(|h| h.x >= 100 && h.y >= 100 && h.x < 60000 && h.y < 60000)
                        .or(self.best_exploration_pos);
                    if let Some(target) = return_target {
                        let dx = (world.pos.x as i32 - target.x as i32).unsigned_abs();
                        let dy = (world.pos.y as i32 - target.y as i32).unsigned_abs();
                        let dist = dx.max(dy);
                        if dist > 30 {
                            self.hunt_position = Some(target);
                            eprintln!(
                                "[BOT{:03}] RETURNING_START dist={} toward ({},{},z{})",
                                self.bot_index, dist, target.x, target.y, target.z
                            );
                            self.state = ExplorerState::ReturningToHunt;
                            return ExplorerAction::Noop;
                        }
                    }
                    return ExplorerAction::Wait(Duration::from_secs(30));
                }
                self.state = ExplorerState::SelectingTarget;
                ExplorerAction::Noop
            }

            ExplorerState::SelectingTarget => {
                let target = find_frontier_target(
                    local_map,
                    world.pos,
                    exploration,
                    &mut self.stuck,
                    self.explore_dir,
                    rng,
                    &mut self.candidates_buf,
                );

                let target = match target {
                    Some(t) => t,
                    None => {
                        self.state = ExplorerState::Recovering;
                        self.stuck.recovery_steps_remaining = 6;
                        if self.recovery_origin.is_none() {
                            self.recovery_origin = Some(world.pos);
                        }
                        return ExplorerAction::Noop;
                    }
                };

                // Longer paths cover more ground; repath handles mid-path failures
                let path = map::find_path(local_map, world.pos, target, 14);

                match path {
                    Some(steps) if !steps.is_empty() => {
                        // Only log long paths to reduce noise
                        if steps.len() >= 5 {
                            eprintln!(
                                "[BOT{:03}] PATH ({},{},z{}) → ({},{}) steps={} dir=({},{})",
                                self.bot_index,
                                world.pos.x,
                                world.pos.y,
                                world.pos.z,
                                target.x,
                                target.y,
                                steps.len(),
                                self.explore_dir.0,
                                self.explore_dir.1
                            );
                        }
                        self.plan = Some(PathPlan {
                            target,
                            steps,
                            sent_at: Instant::now(),
                            confirmed_steps: 0,
                            start_pos: world.pos,
                        });
                        self.target = Some(target);
                        self.no_path_count = 0;
                        self.stats.paths_sent += 1;
                        // Snapshot unique count to detect unproductive paths
                        self.uniq_count_at_path_start = exploration.unique_count();
                        self.state = ExplorerState::Walking;
                        ExplorerAction::Noop // next tick sends first step
                    }
                    _ => {
                        self.no_path_count += 1;
                        exploration.record_target_failure(target.x, target.y, target.z);

                        if self.no_path_count >= 3 {
                            let old = self.explore_dir;
                            self.explore_dir = rotate_dir_cw(self.explore_dir);
                            self.stats.rotates += 1;

                            // Too many rotates without progress → try safe fallback position first
                            if self.stats.rotates >= MAX_IDLE_ROTATES
                                && exploration.unique_count() <= 10
                            {
                                // Try walking back to best exploration position
                                if let Some(safe_pos) = self.best_exploration_pos {
                                    if safe_pos.z == world.pos.z && safe_pos != world.pos {
                                        if let Some(steps) =
                                            map::find_path(local_map, world.pos, safe_pos, 14)
                                        {
                                            if !steps.is_empty() {
                                                eprintln!("[BOT{:03}] SAFE_FALLBACK → ({},{},z{}) uniq={}",
                                                    self.bot_index, safe_pos.x, safe_pos.y, safe_pos.z,
                                                    self.best_exploration_uniq);
                                                self.plan = Some(PathPlan {
                                                    target: safe_pos,
                                                    steps,
                                                    sent_at: Instant::now(),
                                                    confirmed_steps: 0,
                                                    start_pos: world.pos,
                                                });
                                                self.target = Some(safe_pos);
                                                self.stats.rotates = 0;
                                                self.stats.paths_sent += 1;
                                                self.uniq_count_at_path_start =
                                                    exploration.unique_count();
                                                self.state = ExplorerState::Walking;
                                                return ExplorerAction::Noop;
                                            }
                                        }
                                    }
                                }
                                eprintln!("[BOT{:03}] IDLE_COMBAT — {} rotates, {} uniq tiles, stuck at ({},{},z{})",
                                    self.bot_index, self.stats.rotates, exploration.unique_count(),
                                    world.pos.x, world.pos.y, world.pos.z);
                                self.stats.dead_ends = MAX_DEAD_ENDS;
                                self.state = ExplorerState::Idle;
                                return ExplorerAction::Wait(Duration::from_secs(30));
                            }

                            eprintln!(
                                "[BOT{:03}] ROTATE ({},{}) → ({},{}) at ({},{})",
                                self.bot_index,
                                old.0,
                                old.1,
                                self.explore_dir.0,
                                self.explore_dir.1,
                                world.pos.x,
                                world.pos.y
                            );
                            self.dir_successes = 0;
                            self.no_path_count = 0;
                            if self.recovery_origin.is_none() {
                                self.recovery_origin = Some(world.pos);
                            }
                            self.state = ExplorerState::Recovering;
                            self.stuck.recovery_steps_remaining = 6;
                            exploration.clear_failed_targets();
                        }
                        ExplorerAction::Wait(Duration::from_millis(100))
                    }
                }
            }

            ExplorerState::Walking => {
                let plan = match self.plan.as_mut() {
                    Some(p) => p,
                    None => {
                        self.state = ExplorerState::SelectingTarget;
                        return ExplorerAction::Noop;
                    }
                };

                // Path complete: all steps done, close to target, OR target left viewport
                let near_target = self
                    .target
                    .map(|t| chebyshev(world.pos.x, world.pos.y, t.x, t.y) <= 2)
                    .unwrap_or(false);
                let target_out_of_viewport = self
                    .target
                    .map(|t| local_map.world_to_grid(t.x, t.y).is_none())
                    .unwrap_or(false);
                if plan.confirmed_steps >= plan.steps.len()
                    || (near_target && plan.confirmed_steps > 0)
                    || (target_out_of_viewport && plan.confirmed_steps > 0)
                {
                    self.stats.paths_completed += 1;
                    let dx = world.pos.x as i32 - plan.start_pos.x as i32;
                    let dy = world.pos.y as i32 - plan.start_pos.y as i32;
                    if dx != 0 || dy != 0 {
                        self.explore_dir = (dx.signum(), dy.signum());
                        self.dir_successes += 1;
                    }

                    // Productive path detection: did the path visit any NEW tiles?
                    let current_uniq = exploration.unique_count();
                    let new_tiles = current_uniq.saturating_sub(self.uniq_count_at_path_start);
                    if new_tiles == 0 {
                        self.unproductive_paths += 1;
                        // Blacklist the target area — we completed the path but learned nothing
                        if let Some(t) = self.target {
                            exploration.record_target_failure(t.x, t.y, t.z);
                            exploration.record_target_failure(t.x, t.y, t.z);
                            exploration.record_target_failure(t.x, t.y, t.z);
                        }
                        if self.unproductive_paths >= MAX_UNPRODUCTIVE_PATHS {
                            eprintln!("[BOT{:03}] UNPRODUCTIVE_LOOP — {} consecutive paths without new tiles, rotating direction",
                                self.bot_index, self.unproductive_paths);
                            self.explore_dir = rotate_dir_cw(self.explore_dir);
                            self.explore_dir = rotate_dir_cw(self.explore_dir);
                            self.dir_successes = 0;
                            self.unproductive_paths = 0;
                            // Blacklist all recently failed targets in a wider area
                            exploration.clear_failed_targets();
                        }
                    } else {
                        // Productive path — reset counter and update best position
                        self.unproductive_paths = 0;
                        if current_uniq > self.best_exploration_uniq {
                            self.best_exploration_uniq = current_uniq;
                            self.best_exploration_pos = Some(world.pos);
                        }
                    }

                    self.stuck.same_pos_count = 0;
                    self.recovery_loops = 0;
                    self.recovery_origin = None;
                    self.plan = None;
                    self.target = None;
                    // If returning to hunt zone, keep navigating instead of exploring
                    if self.stats.dead_ends >= MAX_DEAD_ENDS && self.hunt_position.is_some() {
                        self.state = ExplorerState::ReturningToHunt;
                    } else {
                        self.state = ExplorerState::SelectingTarget;
                    }
                    return ExplorerAction::Noop;
                }

                // Respect walk cooldown — diagonal steps take 3x longer
                let cooldown = if self.last_step_diagonal {
                    self.walk_cooldown * 3
                } else {
                    self.walk_cooldown
                };
                let elapsed = self.last_walk_sent.elapsed();
                if elapsed < cooldown {
                    // Wait exactly the remaining cooldown time (not a fixed 50ms)
                    let remaining = cooldown - elapsed;
                    return ExplorerAction::Wait(remaining);
                }

                // Plan too old? Repath.
                if plan.sent_at.elapsed() > Duration::from_secs(5) {
                    self.plan = None;
                    self.needs_stop = true;
                    self.state = ExplorerState::SelectingTarget;
                    return ExplorerAction::Noop;
                }

                let step_dir = plan.steps[plan.confirmed_steps];

                // Don't pre-check temp_blocked here — let the server decide.
                // Checking temp_blocked caused path abandonment loops:
                // A* generates path through temp_blocked tile → Walking abandons →
                // A* generates same path → abandoned again (A* doesn't know about temp_blocked).

                let opcode = autowalk_dir_to_opcode(step_dir);
                self.last_walk_sent = Instant::now();
                self.step_sent_from = Some(world.pos);
                self.last_step_diagonal = matches!(step_dir, 2 | 4 | 6 | 8);
                self.stuck.last_check_pos = Some(world.pos);
                self.state = ExplorerState::WaitingStepAck;
                if self.needs_stop {
                    self.needs_stop = false;
                    ExplorerAction::SendStopThenStep(opcode)
                } else {
                    ExplorerAction::SendStep(opcode)
                }
            }

            ExplorerState::WaitingStepAck => {
                let plan = match self.plan.as_ref() {
                    Some(p) => p,
                    None => {
                        self.state = ExplorerState::SelectingTarget;
                        return ExplorerAction::Noop;
                    }
                };

                // Did the bot move from where we sent the step?
                // Use step_sent_from (not last_check_pos) because on_move_confirmed
                // updates last_check_pos and would cause false negatives.
                let moved = self
                    .step_sent_from
                    .map(|from| from.x != world.pos.x || from.y != world.pos.y)
                    .unwrap_or(false);

                if moved {
                    // Step confirmed! (mark_visited is done by on_move_confirmed)
                    self.stats.steps_ok += 1;
                    self.stuck.same_pos_count = 0;
                    exploration.total_stuck_ticks = 0;
                    if let Some(ref mut p) = self.plan {
                        p.confirmed_steps += 1;
                    }
                    self.state = ExplorerState::Walking;
                    return ExplorerAction::Noop; // Immediately send next step
                }

                // Check timeout — diagonal steps take 3x longer on the server
                let elapsed = self.last_walk_sent.elapsed();
                let expected_step_ms = if self.last_step_diagonal {
                    self.walk_cooldown.as_millis() as u64 * 3
                } else {
                    self.walk_cooldown.as_millis() as u64
                };
                // 600ms margin for network latency (reduced from 800ms)
                let ack_timeout_ms = expected_step_ms + 600;
                if elapsed > Duration::from_millis(ack_timeout_ms) {
                    // Step failed — tile is blocked
                    self.stuck.same_pos_count += 1;
                    exploration.total_stuck_ticks += 1;
                    self.stats.step_fails += 1;

                    // Mark the blocked tile so A* avoids it
                    let mut block_pos: Option<(u16, u16)> = None;
                    if plan.confirmed_steps < plan.steps.len() {
                        let dir = plan.steps[plan.confirmed_steps];
                        let blocked = compute_expected_pos(world.pos, dir);
                        self.stuck.mark_temp_blocked(blocked.x, blocked.y);
                        block_pos = Some((blocked.x, blocked.y));
                    }

                    // Strategy: repath remaining steps instead of aborting entire path.
                    // Only enter recovery after 3 consecutive fails at same position.
                    if self.stuck.same_pos_count <= 2 {
                        // Try to repath to the original target (if we have one)
                        if let Some(target) = self.target {
                            let repath = map::find_path(local_map, world.pos, target, 14);
                            if let Some(steps) = repath.filter(|s| !s.is_empty()) {
                                // Repath succeeded — continue with new steps
                                self.plan = Some(PathPlan {
                                    target,
                                    steps,
                                    sent_at: Instant::now(),
                                    confirmed_steps: 0,
                                    start_pos: world.pos,
                                });
                                self.state = ExplorerState::Walking;
                                if let Some((bx, by)) = block_pos {
                                    return ExplorerAction::MarkBlocked(bx, by);
                                }
                                return ExplorerAction::Noop;
                            }
                        }
                        // Repath failed — select new target
                        self.plan = None;
                        self.target = None;
                        self.state = ExplorerState::SelectingTarget;
                        if let Some((bx, by)) = block_pos {
                            return ExplorerAction::MarkBlocked(bx, by);
                        }
                        return ExplorerAction::Wait(Duration::from_millis(200));
                    }

                    // Stuck 3+ times at same position: enter recovery
                    self.plan = None;
                    if self.recovery_origin.is_none() {
                        self.recovery_origin = Some(world.pos);
                    }

                    if self.stuck.same_pos_count >= 5 {
                        self.explore_dir = rotate_dir_cw(self.explore_dir);
                        self.dir_successes = 0;
                        self.stuck.recovery_steps_remaining = 10;
                        self.stuck.same_pos_count = 0;
                    } else {
                        self.stuck.recovery_steps_remaining = 4;
                    }
                    self.state = ExplorerState::Recovering;
                    if let Some((bx, by)) = block_pos {
                        return ExplorerAction::MarkNonWalkable(bx, by);
                    }
                    return ExplorerAction::Noop;
                }

                // Still waiting for server response.
                // Sleep until the expected ACK should arrive (walk_cooldown for cardinal,
                // walk_cooldown*3 for diagonal). The game_loop's move_confirmed.notified()
                // will interrupt this sleep as soon as server confirms the step.
                let remaining = ack_timeout_ms.saturating_sub(elapsed.as_millis() as u64);
                ExplorerAction::Wait(Duration::from_millis(remaining.max(10)))
            }

            ExplorerState::Recovering => {
                self.stuck.cleanup_expired();

                // If creatures are adjacent, slow down recovery to let attack_loop fight
                let has_adjacent_creature = has_creature_adjacent(world.pos, local_map);
                if has_adjacent_creature {
                    // Wait longer between recovery steps — attack_loop needs time
                    return ExplorerAction::Wait(Duration::from_millis(500));
                }

                if self.stuck.recovery_steps_remaining > 0 {
                    self.stuck.recovery_steps_remaining -= 1;

                    if self.last_walk_sent.elapsed() < self.walk_cooldown {
                        return ExplorerAction::Wait(Duration::from_millis(100));
                    }

                    let far_enough = self
                        .recovery_origin
                        .map(|o| chebyshev(world.pos.x, world.pos.y, o.x, o.y) >= 4)
                        .unwrap_or(false);
                    if far_enough {
                        self.stuck.same_pos_count = 0;
                        self.no_path_count = 0;
                        self.recovery_loops = 0;
                        self.recovery_origin = None;
                        self.target = None;
                        self.state = ExplorerState::SelectingTarget;
                        return ExplorerAction::Noop;
                    }

                    let dir = find_escape_direction(world.pos, local_map, &self.stuck, rng);
                    self.last_walk_sent = Instant::now();
                    self.stuck.last_check_pos = Some(world.pos);

                    // ESCAPE logs are too verbose for many bots — skip

                    return ExplorerAction::SendStep(dir);
                }

                // Recovery steps exhausted — check if we made progress
                let escaped = self
                    .recovery_origin
                    .map(|o| chebyshev(world.pos.x, world.pos.y, o.x, o.y) > 3)
                    .unwrap_or(false);

                if escaped {
                    // We escaped the trap zone!
                    self.recovery_loops = 0;
                    self.recovery_origin = None;
                } else {
                    self.recovery_loops += 1;
                    self.stats.traps += 1;
                    eprintln!(
                        "[BOT{:03}] TRAP loop={} at ({},{},z{}) origin=({},{})",
                        self.bot_index,
                        self.recovery_loops,
                        world.pos.x,
                        world.pos.y,
                        world.pos.z,
                        self.recovery_origin.map(|o| o.x).unwrap_or(0),
                        self.recovery_origin.map(|o| o.y).unwrap_or(0)
                    );
                }

                self.stuck.same_pos_count = 0;
                self.no_path_count = 0;
                self.target = None;
                self.stuck.cleanup_nearby(world.pos.x, world.pos.y, 3);

                // If trapped in loop for too long, force walk to furthest edge
                // === DEAD-END DETECTION ===
                // recovery_loops 4-7: try FORCE_EDGE (walk to viewport edge)
                // recovery_loops 8+: DEAD_END — try to walk to last stair/exit
                if self.recovery_loops >= 8 {
                    // Before using stairs, verify the viewport is REALLY exhausted.
                    // This prevents bots from jumping into teleports in the temple
                    // where the area is open and still has unexplored tiles.
                    let left = local_map.center.x.wrapping_sub(8);
                    let top = local_map.center.y.wrapping_sub(6);
                    let unvisited_count = (0..map::MAP_WIDTH)
                        .map(|gx| {
                            (0..map::MAP_HEIGHT)
                                .filter(|&gy| {
                                    let tile = &local_map.tiles[gx][gy];
                                    if !tile.walkable || tile.has_creature || tile.is_stair {
                                        return false;
                                    }
                                    let wx = left.wrapping_add(gx as u16);
                                    let wy = top.wrapping_add(gy as u16);
                                    !exploration.is_visited(wx, wy, world.pos.z)
                                })
                                .count()
                        })
                        .sum::<usize>();

                    if unvisited_count >= 3 {
                        // Still has unexplored tiles — try FORCE_EDGE instead of stair
                        eprintln!(
                            "[BOT{:03}] DEAD_END but {} unvisited tiles → forcing edge walk",
                            self.bot_index, unvisited_count
                        );
                        if let Some(edge_target) = find_furthest_edge_walkable(local_map, world.pos)
                        {
                            let path = map::find_path(local_map, world.pos, edge_target, 25);
                            if let Some(steps) = path.filter(|s| !s.is_empty()) {
                                self.plan = Some(PathPlan {
                                    target: edge_target,
                                    steps,
                                    sent_at: Instant::now(),
                                    confirmed_steps: 0,
                                    start_pos: world.pos,
                                });
                                self.recovery_loops = 2; // Reset partially
                                self.stuck.temp_blocked.clear();
                                exploration.clear_failed_targets();
                                self.state = ExplorerState::Walking;
                                return ExplorerAction::Noop;
                            }
                        }
                    }

                    // Dead end CONFIRMED: truly exhausted, try to find a way out by changing floor

                    // Strategy 1: Walk to a visible stair/hole/ramp in the viewport
                    if let Some(stair_pos) = find_nearest_stair(local_map, world.pos) {
                        let path = map::find_path(local_map, world.pos, stair_pos, 25);
                        if let Some(steps) = path {
                            if !steps.is_empty() {
                                eprintln!(
                                    "[BOT{:03}] DEAD_END → stair ({},{}) path={} from ({},{},z{})",
                                    self.bot_index,
                                    stair_pos.x,
                                    stair_pos.y,
                                    steps.len(),
                                    world.pos.x,
                                    world.pos.y,
                                    world.pos.z
                                );
                                self.plan = Some(PathPlan {
                                    target: stair_pos,
                                    steps,
                                    sent_at: Instant::now(),
                                    confirmed_steps: 0,
                                    start_pos: world.pos,
                                });
                                // Don't reset recovery_loops — if stair walk fails,
                                // escalate to exit_positions next time
                                self.recovery_origin = None;
                                self.stuck.temp_blocked.clear();
                                self.state = ExplorerState::Walking;
                                return ExplorerAction::Noop;
                            }
                        }
                    }

                    // Strategy 1.5: ASK THE SHARED ATLAS for a stair that no
                    // other bot saw from inside OUR viewport. Typical case:
                    // BOT005 stuck in the temple corner, but BOT002 walked
                    // past a staircase 20 tiles east 30 seconds ago. The
                    // atlas remembers. We can't A* there directly because
                    // the target is outside the 18×14 window, but we can
                    // walk to the viewport edge closest to the stair and
                    // let subsequent scrolls reveal it.
                    if let Some(atlas) = tile_atlas {
                        if let Some(atlas_stair) =
                            atlas.find_nearest_stair(world.pos, atlas_stair_radius)
                        {
                            if let Some(edge_target) =
                                pick_edge_toward(local_map, world.pos, atlas_stair)
                            {
                                let path = map::find_path(local_map, world.pos, edge_target, 25);
                                if let Some(steps) = path.filter(|s| !s.is_empty()) {
                                    eprintln!("[BOT{:03}] ATLAS_STAIR known=({},{},z{}) → walking to edge ({},{}) path={} from ({},{},z{})",
                                        self.bot_index, atlas_stair.x, atlas_stair.y, atlas_stair.z,
                                        edge_target.x, edge_target.y, steps.len(),
                                        world.pos.x, world.pos.y, world.pos.z);
                                    self.plan = Some(PathPlan {
                                        target: edge_target,
                                        steps,
                                        sent_at: Instant::now(),
                                        confirmed_steps: 0,
                                        start_pos: world.pos,
                                    });
                                    self.recovery_loops = 2;
                                    self.recovery_origin = None;
                                    self.stuck.temp_blocked.clear();
                                    exploration.clear_failed_targets();
                                    self.state = ExplorerState::Walking;
                                    return ExplorerAction::Noop;
                                }
                            }
                        }
                    }

                    // Strategy 2: Walk back to a previously used exit (stairs we came from)
                    if let Some((ex, ey, _ez)) = exploration.last_exit() {
                        let exit_pos = Position {
                            x: ex,
                            y: ey,
                            z: world.pos.z,
                        };
                        let path = map::find_path(local_map, world.pos, exit_pos, 25);
                        if let Some(steps) = path {
                            if !steps.is_empty() {
                                eprintln!(
                                    "[BOT{:03}] DEAD_END → exit ({},{}) path={} from ({},{},z{})",
                                    self.bot_index,
                                    ex,
                                    ey,
                                    steps.len(),
                                    world.pos.x,
                                    world.pos.y,
                                    world.pos.z
                                );
                                self.plan = Some(PathPlan {
                                    target: exit_pos,
                                    steps,
                                    sent_at: Instant::now(),
                                    confirmed_steps: 0,
                                    start_pos: world.pos,
                                });
                                self.recovery_loops = 0;
                                self.recovery_origin = None;
                                self.stuck.temp_blocked.clear();
                                self.state = ExplorerState::Walking;
                                return ExplorerAction::Noop;
                            }
                        }
                    }
                    // No reachable exit — soft reset (keep visited to avoid re-descending stairs)
                    self.stats.dead_ends += 1;
                    eprintln!(
                        "[BOT{:03}] DEAD_END_RESET at ({},{},z{}) — no exit reachable (total={})",
                        self.bot_index, world.pos.x, world.pos.y, world.pos.z, self.stats.dead_ends
                    );

                    // After 3 dead_end_resets, stop wasting CPU — stay idle (combat only)
                    if self.stats.dead_ends >= MAX_DEAD_ENDS {
                        eprintln!(
                            "[BOT{:03}] IDLE_COMBAT — too many dead ends, staying put",
                            self.bot_index
                        );
                        self.state = ExplorerState::Idle;
                        return ExplorerAction::Wait(Duration::from_secs(30));
                    }

                    self.recovery_loops = 0;
                    self.recovery_origin = None;
                    self.stuck.temp_blocked.clear();
                    exploration.clear_failed_targets();
                    // DON'T clear_visited — keep memory of explored tiles to avoid
                    // re-descending the same stairs (BOT004 z7→z0 loop bug)
                } else if self.recovery_loops >= 4 {
                    // Try FORCE_EDGE first
                    if let Some(edge_target) = find_furthest_edge_walkable(local_map, world.pos) {
                        let path = map::find_path(local_map, world.pos, edge_target, 25);
                        if let Some(steps) = path {
                            if !steps.is_empty() {
                                eprintln!(
                                    "[BOT{:03}] FORCE_EDGE ({},{}) → ({},{}) path={} loop={}",
                                    self.bot_index,
                                    world.pos.x,
                                    world.pos.y,
                                    edge_target.x,
                                    edge_target.y,
                                    steps.len(),
                                    self.recovery_loops
                                );
                                self.plan = Some(PathPlan {
                                    target: edge_target,
                                    steps,
                                    sent_at: Instant::now(),
                                    confirmed_steps: 0,
                                    start_pos: world.pos,
                                });
                                // DON'T reset recovery_loops — if FORCE_EDGE fails, we need
                                // to escalate to DEAD_END (loops >= 8). Only clear origin.
                                self.recovery_origin = None;
                                self.stuck.temp_blocked.clear();
                                self.state = ExplorerState::Walking;
                                return ExplorerAction::Noop;
                            }
                        }
                    }
                    // FORCE_EDGE failed — next loop will try DEAD_END
                }

                self.state = ExplorerState::SelectingTarget;
                ExplorerAction::Wait(Duration::from_millis(200))
            }

            ExplorerState::Paused => ExplorerAction::Wait(Duration::from_millis(100)),

            ExplorerState::ReturningToHunt => {
                let hunt = match self.hunt_position {
                    Some(h) => h,
                    None => {
                        self.state = ExplorerState::Idle;
                        return ExplorerAction::Noop;
                    }
                };
                let dx = (world.pos.x as i32 - hunt.x as i32).unsigned_abs();
                let dy = (world.pos.y as i32 - hunt.y as i32).unsigned_abs();
                let dist = dx.max(dy);

                // Arrived at hunt zone — resume normal exploration
                if dist <= 5 {
                    eprintln!(
                        "[BOT{:03}] RETURNED to hunt zone dist={} at ({},{},z{})",
                        self.bot_index, dist, world.pos.x, world.pos.y, world.pos.z
                    );
                    self.stats.dead_ends = 0;
                    self.recovery_loops = 0;
                    self.recovery_origin = None;
                    self.state = ExplorerState::SelectingTarget;
                    return ExplorerAction::Noop;
                }

                // Walk cooldown check
                if self.last_walk_sent.elapsed() < self.walk_cooldown {
                    return ExplorerAction::Noop;
                }

                // Use pick_edge_toward to navigate toward hunt zone
                if let Some(edge_target) = pick_edge_toward(local_map, world.pos, hunt) {
                    let path = map::find_path(local_map, world.pos, edge_target, 25);
                    if let Some(steps) = path.filter(|s| !s.is_empty()) {
                        if dist.is_multiple_of(50) || dist > 200 {
                            eprintln!(
                                "[BOT{:03}] RETURNING dist={} pos=({},{},z{}) → edge=({},{})",
                                self.bot_index,
                                dist,
                                world.pos.x,
                                world.pos.y,
                                world.pos.z,
                                edge_target.x,
                                edge_target.y
                            );
                        }
                        self.plan = Some(PathPlan {
                            target: edge_target,
                            steps,
                            sent_at: Instant::now(),
                            confirmed_steps: 0,
                            start_pos: world.pos,
                        });
                        self.state = ExplorerState::Walking;
                        return ExplorerAction::Noop;
                    }
                }

                // No path found — wait and retry (viewport may need to scroll)
                ExplorerAction::Wait(Duration::from_secs(2))
            }
        }
    }

    /// Update walk cooldown based on character speed.
    /// Formula from Crystal creature.cpp getStepDuration():
    ///   calculatedStepSpeed = floor(speedA * ln(speed/2 + speedB) + speedC + 0.5)
    ///   stepDuration = ceil(1000 * groundSpeed / calculatedStepSpeed / 50) * 50
    /// speed=117 (level 8): ~550ms, speed=350 (boots of haste): ~300ms
    pub fn set_speed(&mut self, speed: u16, coeffs: (f64, f64, f64)) {
        if speed == 0 || speed == self.last_speed {
            return;
        }
        self.last_speed = speed;
        let speed_f = speed as f64;
        let (a, b, c) = coeffs;
        let calculated = (a * (speed_f / 2.0 + b).ln() + c + 0.5).floor();
        if calculated <= 0.0 {
            return;
        }
        let ground_speed = 150.0; // grass
        let step_ms = ((1000.0 * ground_speed / calculated / 50.0).ceil() * 50.0) as u64;
        // Clamp to sane range: 100ms-2000ms, add 50ms margin for network
        let step_ms = step_ms.clamp(100, 2000) + 50;
        self.walk_cooldown = Duration::from_millis(step_ms);
    }

    /// Print per-bot summary line for log analysis.
    pub fn print_summary(&self, pos: Position, exploration: &ExplorationMap) {
        let s = &self.stats;
        let uniq = exploration.unique_count();
        let completion_pct = if s.paths_sent > 0 {
            s.paths_completed * 100 / s.paths_sent
        } else {
            0
        };
        eprintln!(
            "[BOT{:03}] SUMMARY pos=({},{},z{}) state={:?} uniq={} paths={}/{} ({}%) steps_ok={} fails={} traps={} rotates={} dead_ends={} visited={}",
            self.bot_index, pos.x, pos.y, pos.z, self.state,
            uniq, s.paths_completed, s.paths_sent, completion_pct,
            s.steps_ok, s.step_fails, s.traps, s.rotates, s.dead_ends,
            exploration.visited.len(),
        );
    }

    /// Called when move_confirmed is notified (from read_loop).
    /// Returns `true` if this was a newly visited position.
    pub fn on_move_confirmed(
        &mut self,
        new_pos: Position,
        exploration: &mut ExplorationMap,
    ) -> bool {
        let was_new = exploration.mark_visited(new_pos.x, new_pos.y, new_pos.z);
        self.stuck.last_check_pos = Some(new_pos);
        was_new
    }
}

// =============================================================================
// Frontier Target Selection
// =============================================================================

/// Find a frontier target with directional bias.
///
/// `explore_dir` (dx, dy) is the preferred direction. Targets aligned with it
/// get a score bonus, preventing the bot from oscillating back and forth.
///
/// A "frontier" tile is walkable and adjacent to unseen/unvisited territory.
pub fn find_frontier_target(
    map: &LocalMap,
    current: Position,
    exploration: &ExplorationMap,
    stuck: &mut StuckTracker,
    explore_dir: (i32, i32),
    rng: &mut impl Rng,
    candidates: &mut Vec<(u16, u16, i32)>,
) -> Option<Position> {
    if !map.valid {
        return None;
    }

    // Purge expired temp-blocked tiles so bots don't avoid walkable tiles longer than TTL
    stuck.cleanup_expired();

    let left = map.center.x.wrapping_sub(8);
    let top = map.center.y.wrapping_sub(6);

    candidates.clear();

    // Collect unvisited/frontier candidates FIRST (stairs excluded completely here)
    for gx in 0..map::MAP_WIDTH {
        for gy in 0..map::MAP_HEIGHT {
            let tile = &map.tiles[gx][gy];
            if !tile.walkable || tile.has_creature {
                continue;
            }
            // CRITICAL: stairs/teleports are NEVER regular targets.
            // They are only considered as a last resort when the whole viewport
            // is exhausted (handled at the end of this function).
            if tile.is_stair {
                continue;
            }

            let wx = left.wrapping_add(gx as u16);
            let wy = top.wrapping_add(gy as u16);
            if wx == current.x && wy == current.y {
                continue;
            }
            if stuck.is_temp_blocked(wx, wy) {
                continue;
            }
            if exploration.is_target_blacklisted(wx, wy, current.z) {
                continue;
            }

            let dist = chebyshev(wx, wy, current.x, current.y) as i32;
            let on_edge =
                gx <= 1 || gx >= map::MAP_WIDTH - 2 || gy <= 1 || gy >= map::MAP_HEIGHT - 2;

            // Directional alignment: dot product with explore_dir
            let tx = wx as i32 - current.x as i32;
            let ty = wy as i32 - current.y as i32;
            let dot = tx * explore_dir.0 + ty * explore_dir.1;

            let is_frontier = is_frontier_tile(gx, gy, map, exploration, left, top, current.z);
            let is_unvisited = !exploration.is_visited(wx, wy, current.z);

            let mut score: i32 = 0;
            if is_frontier {
                score += 40;
            }
            if is_unvisited {
                score += 20;
            }
            if on_edge {
                score += 15;
            } // Edge = viewport scroll → new territory
            score += dot.clamp(-3, 15); // Stronger directional bias
            if dist >= 5 {
                score += 5;
            } // Prefer farther targets
            if dist >= 8 {
                score += 5;
            }
            // Extra bonus for distant targets
            else if dist <= 1 && !is_frontier && !is_unvisited {
                continue;
            }
            if !is_unvisited && !is_frontier && !on_edge {
                score -= 20;
            }
            // Penalize tiles near other bots (creature_type=0) to spread exploration
            let has_nearby_bot = (gx > 0
                && map.tiles[gx - 1][gy].has_creature
                && map.tiles[gx - 1][gy].creature_type == 0)
                || (gx + 1 < map::MAP_WIDTH
                    && map.tiles[gx + 1][gy].has_creature
                    && map.tiles[gx + 1][gy].creature_type == 0)
                || (gy > 0
                    && map.tiles[gx][gy - 1].has_creature
                    && map.tiles[gx][gy - 1].creature_type == 0)
                || (gy + 1 < map::MAP_HEIGHT
                    && map.tiles[gx][gy + 1].has_creature
                    && map.tiles[gx][gy + 1].creature_type == 0);
            if has_nearby_bot {
                score -= 10;
            } // Spread out from other bots

            candidates.push((wx, wy, score));
        }
    }

    // If we have ANY candidate, pick from top 3 without sorting.
    // Track the 3 highest-scoring candidates inline — avoids O(n log n) sort.
    if !candidates.is_empty() {
        let mut top: [(i32, u16, u16); 3] = [(i32::MIN, 0, 0); 3];
        for &(wx, wy, score) in candidates.iter() {
            if score > top[2].0 {
                top[2] = (score, wx, wy);
                // Bubble up: keep top[0] >= top[1] >= top[2]
                if top[2].0 > top[1].0 {
                    top.swap(1, 2);
                }
                if top[1].0 > top[0].0 {
                    top.swap(0, 1);
                }
            }
        }
        let valid = if top[2].0 > i32::MIN {
            3
        } else if top[1].0 > i32::MIN {
            2
        } else {
            1
        };
        let idx = rng.random_range(0..valid);
        let (_, x, y) = top[idx];
        return Some(Position { x, y, z: current.z });
    }

    // NO candidates at all — area completely explored. Only now consider stairs.
    // First, check if there are ANY unvisited walkable tiles left in the viewport
    // (might have been excluded for other reasons like blacklist).
    let has_any_unvisited = (0..map::MAP_WIDTH).any(|gx| {
        (0..map::MAP_HEIGHT).any(|gy| {
            let tile = &map.tiles[gx][gy];
            if !tile.walkable || tile.has_creature || tile.is_stair {
                return false;
            }
            let wx = left.wrapping_add(gx as u16);
            let wy = top.wrapping_add(gy as u16);
            !exploration.is_visited(wx, wy, current.z)
        })
    });

    if !has_any_unvisited {
        // Truly exhausted — look for stairs (LAST RESORT)
        if let Some(stair_pos) = find_nearest_stair(map, current) {
            return Some(stair_pos);
        }
        // Try previously used exit (to backtrack through known stairs)
        if let Some((ex, ey, _)) = exploration.last_exit() {
            return Some(Position {
                x: ex,
                y: ey,
                z: current.z,
            });
        }
    }
    // Has unvisited but all blacklisted → no target (explorer will recover)
    None
}

/// A tile is a frontier if at least one cardinal neighbor is:
/// - Outside the viewport (unseen territory), OR
/// - Not yet visited by the bot on the current floor.
fn is_frontier_tile(
    gx: usize,
    gy: usize,
    _map: &LocalMap,
    exploration: &ExplorationMap,
    left: u16,
    top: u16,
    z: u8,
) -> bool {
    for (dx, dy) in [(0i32, -1), (1, 0), (0, 1), (-1, 0)] {
        let nx = gx as i32 + dx;
        let ny = gy as i32 + dy;

        if nx < 0 || ny < 0 || nx >= map::MAP_WIDTH as i32 || ny >= map::MAP_HEIGHT as i32 {
            return true;
        }

        let nwx = left.wrapping_add(nx as u16);
        let nwy = top.wrapping_add(ny as u16);

        if !exploration.is_visited(nwx, nwy, z) {
            return true;
        }
    }
    false
}

/// Find the nearest stair/hole/ramp tile visible in the viewport.
/// Returns the position of the closest reachable stair for floor change.
/// Skips stairs if bot is already 5+ z-levels below surface (z=7) to prevent infinite descent.
fn find_nearest_stair(map: &LocalMap, current: Position) -> Option<Position> {
    // Don't descend further if already very deep (z >= 12)
    // Surface = z 0-7, underground starts at z 8
    if current.z >= 12 {
        return None;
    }
    if !map.valid {
        return None;
    }

    let left = map.center.x.wrapping_sub(8);
    let top = map.center.y.wrapping_sub(6);
    let mut best: Option<(Position, i32)> = None;

    for gx in 0..map::MAP_WIDTH {
        for gy in 0..map::MAP_HEIGHT {
            let tile = &map.tiles[gx][gy];
            if !tile.is_stair {
                continue;
            }

            let wx = left.wrapping_add(gx as u16);
            let wy = top.wrapping_add(gy as u16);
            let dist = chebyshev(wx, wy, current.x, current.y);

            // Must have a walkable neighbor (so we can step onto the stair)
            if !map.has_walkable_neighbor(gx, gy) {
                continue;
            }

            if best.is_none() || (dist as i32) < best.unwrap().1 {
                best = Some((
                    Position {
                        x: wx,
                        y: wy,
                        z: current.z,
                    },
                    dist as i32,
                ));
            }
        }
    }

    best.map(|(pos, _)| pos)
}

/// Pick the walkable viewport-edge tile whose position is closest to
/// `target`. Used when the atlas reports a stair outside the viewport:
/// we can't path directly there, but we can walk to the edge that
/// points at it and let subsequent scrolls bring the stair into range.
///
/// Returns `None` if no walkable edge tile is reachable toward the target
/// — in that case the caller falls through to other recovery strategies.
fn pick_edge_toward(map: &LocalMap, current: Position, target: Position) -> Option<Position> {
    if !map.valid {
        return None;
    }

    let left = map.center.x.wrapping_sub(8);
    let top = map.center.y.wrapping_sub(6);
    let mut best: Option<(Position, i64)> = None;

    for gx in 0..map::MAP_WIDTH {
        for gy in 0..map::MAP_HEIGHT {
            let on_edge =
                gx == 0 || gx == map::MAP_WIDTH - 1 || gy == 0 || gy == map::MAP_HEIGHT - 1;
            if !on_edge {
                continue;
            }

            let tile = &map.tiles[gx][gy];
            if !tile.walkable || tile.has_creature || tile.is_stair {
                continue;
            }

            let wx = left.wrapping_add(gx as u16);
            let wy = top.wrapping_add(gy as u16);
            // Skip the current tile (we need to actually move).
            if wx == current.x && wy == current.y {
                continue;
            }

            // Score by squared distance to the atlas-known target.
            // Using i64 to keep the subtractions safe regardless of map size.
            let dx = wx as i64 - target.x as i64;
            let dy = wy as i64 - target.y as i64;
            let score = dx * dx + dy * dy;

            if best.is_none_or(|(_, s)| score < s) {
                best = Some((
                    Position {
                        x: wx,
                        y: wy,
                        z: current.z,
                    },
                    score,
                ));
            }
        }
    }

    best.map(|(pos, _)| pos)
}

/// Find the furthest walkable tile on the viewport edge from current position.
/// Used as emergency escape when bot is trapped in a loop.
fn find_furthest_edge_walkable(map: &LocalMap, current: Position) -> Option<Position> {
    if !map.valid {
        return None;
    }

    let left = map.center.x.wrapping_sub(8);
    let top = map.center.y.wrapping_sub(6);
    let mut best: Option<(Position, u32)> = None;

    for gx in 0..map::MAP_WIDTH {
        for gy in 0..map::MAP_HEIGHT {
            let on_edge =
                gx == 0 || gx == map::MAP_WIDTH - 1 || gy == 0 || gy == map::MAP_HEIGHT - 1;
            if !on_edge {
                continue;
            }

            let tile = &map.tiles[gx][gy];
            if !tile.walkable || tile.has_creature {
                continue;
            }

            let wx = left.wrapping_add(gx as u16);
            let wy = top.wrapping_add(gy as u16);
            let dist = chebyshev(wx, wy, current.x, current.y);

            if best.is_none() || dist > best.unwrap().1 {
                best = Some((
                    Position {
                        x: wx,
                        y: wy,
                        z: current.z,
                    },
                    dist,
                ));
            }
        }
    }

    best.map(|(pos, _)| pos)
}

/// Rotate direction 90° clockwise.
fn rotate_dir_cw(dir: (i32, i32)) -> (i32, i32) {
    match (dir.0.signum(), dir.1.signum()) {
        (1, 0) => (0, 1),
        (0, 1) => (-1, 0),
        (-1, 0) => (0, -1),
        (0, -1) => (1, 0),
        (1, 1) => (-1, 1),
        (-1, 1) => (-1, -1),
        (-1, -1) => (1, -1),
        (1, -1) => (1, 1),
        _ => (1, 0),
    }
}

// =============================================================================
// Helpers
// =============================================================================

/// Convert autowalk direction code to walk opcode.
/// Auto-walk dir: 1=E, 2=NE, 3=N, 4=NW, 5=W, 6=SW, 7=S, 8=SE
pub fn autowalk_dir_to_opcode(dir: u8) -> u8 {
    // Crystal protocol opcodes (from protocolgame.cpp):
    // 0x65=N, 0x66=E, 0x67=S, 0x68=W, 0x6A=NE, 0x6B=SE, 0x6C=SW, 0x6D=NW
    // (0x69 = StopAutoWalk, NOT a diagonal!)
    match dir {
        1 => 0x66, // East
        2 => 0x6A, // NE
        3 => 0x65, // North
        4 => 0x6D, // NW
        5 => 0x68, // West
        6 => 0x6C, // SW
        7 => 0x67, // South
        8 => 0x6B, // SE
        _ => 0x66,
    }
}

/// Compute expected position after an auto-walk direction step.
fn compute_expected_pos(pos: Position, autowalk_dir: u8) -> Position {
    let (dx, dy): (i32, i32) = match autowalk_dir {
        1 => (1, 0),
        2 => (1, -1),
        3 => (0, -1),
        4 => (-1, -1),
        5 => (-1, 0),
        6 => (-1, 1),
        7 => (0, 1),
        8 => (1, 1),
        _ => (0, 0),
    };
    Position {
        x: (pos.x as i32 + dx) as u16,
        y: (pos.y as i32 + dy) as u16,
        z: pos.z,
    }
}

/// Systematically find an escape direction when stuck.
///
/// Checks all 8 directions (4 cardinal + 4 diagonal) in priority order:
/// 1. Free tiles: walkable in LocalMap AND not temp-blocked AND no creature
/// 2. Maybe-free tiles: walkable in LocalMap but temp-blocked (might have cleared)
/// 3. Unknown tiles: outside viewport or no map data (worth trying)
/// 4. Last resort: any cardinal direction (creature may have moved)
///
/// For diagonal directions, sends the cardinal component that moves most
/// toward the diagonal (server only accepts 0x65-0x68 for single steps).
fn find_escape_direction(
    pos: Position,
    map: &LocalMap,
    stuck: &StuckTracker,
    rng: &mut impl Rng,
) -> u8 {
    // All 8 directions: (opcode_to_send, dx, dy, priority_name)
    // For diagonals we send the cardinal that's most useful
    // NE → try N then E, SE → try S then E, etc.
    struct EscapeDir {
        opcode: u8,
        nx: u16,
        ny: u16,
    }

    let dirs: [EscapeDir; 8] = [
        // Cardinals first (higher priority)
        EscapeDir {
            opcode: 0x65,
            nx: pos.x,
            ny: pos.y.wrapping_sub(1),
        }, // N
        EscapeDir {
            opcode: 0x67,
            nx: pos.x,
            ny: pos.y.wrapping_add(1),
        }, // S
        EscapeDir {
            opcode: 0x66,
            nx: pos.x.wrapping_add(1),
            ny: pos.y,
        }, // E
        EscapeDir {
            opcode: 0x68,
            nx: pos.x.wrapping_sub(1),
            ny: pos.y,
        }, // W
        // Diagonals (using proper diagonal opcodes)
        EscapeDir {
            opcode: 0x6A,
            nx: pos.x.wrapping_add(1),
            ny: pos.y.wrapping_sub(1),
        }, // NE
        EscapeDir {
            opcode: 0x6B,
            nx: pos.x.wrapping_add(1),
            ny: pos.y.wrapping_add(1),
        }, // SE
        EscapeDir {
            opcode: 0x6C,
            nx: pos.x.wrapping_sub(1),
            ny: pos.y.wrapping_add(1),
        }, // SW
        EscapeDir {
            opcode: 0x6D,
            nx: pos.x.wrapping_sub(1),
            ny: pos.y.wrapping_sub(1),
        }, // NW
    ];

    let mut free: Vec<u8> = Vec::new(); // Best: walkable + not blocked
    let mut maybe_free: Vec<u8> = Vec::new(); // OK: walkable but was temp-blocked
    let mut unknown: Vec<u8> = Vec::new(); // Unknown: outside viewport

    for d in &dirs {
        let is_blocked = stuck.is_temp_blocked(d.nx, d.ny);

        if !map.valid {
            // No map data at all — try everything
            if !is_blocked {
                free.push(d.opcode);
            } else {
                maybe_free.push(d.opcode);
            }
            continue;
        }

        match map.world_to_grid(d.nx, d.ny) {
            Some((gx, gy)) => {
                let tile = &map.tiles[gx][gy];
                if !tile.walkable {
                    continue;
                } // Wall — skip entirely

                if tile.has_creature {
                    // Creature blocking — might move, low priority
                    maybe_free.push(d.opcode);
                } else if is_blocked {
                    // Was temp-blocked but tile is walkable — creature may have left
                    maybe_free.push(d.opcode);
                } else {
                    // Free! Best option
                    free.push(d.opcode);
                }
            }
            None => {
                // Outside viewport — unknown territory, worth trying
                if !is_blocked {
                    unknown.push(d.opcode);
                } else {
                    maybe_free.push(d.opcode);
                }
            }
        }
    }

    // Pick from best available category
    if !free.is_empty() {
        return free[rng.random_range(0..free.len())];
    }
    if !unknown.is_empty() {
        return unknown[rng.random_range(0..unknown.len())];
    }
    if !maybe_free.is_empty() {
        return maybe_free[rng.random_range(0..maybe_free.len())];
    }

    // Absolute last resort: try any cardinal
    [0x65, 0x66, 0x67, 0x68][rng.random_range(0..4)]
}

/// Check if there's at least one creature on an adjacent tile (cardinal + diagonal).
fn has_creature_adjacent(pos: Position, map: &LocalMap) -> bool {
    if !map.valid {
        return false;
    }
    for (dx, dy) in [
        (-1i32, -1),
        (0, -1),
        (1, -1),
        (-1, 0),
        (1, 0),
        (-1, 1),
        (0, 1),
        (1, 1),
    ] {
        let nx = pos.x.wrapping_add(dx as u16);
        let ny = pos.y.wrapping_add(dy as u16);
        if let Some((gx, gy)) = map.world_to_grid(nx, ny) {
            if map.tiles[gx][gy].has_creature {
                return true;
            }
        }
    }
    false
}

fn chebyshev(x1: u16, y1: u16, x2: u16, y2: u16) -> u32 {
    let dx = (x1 as i32 - x2 as i32).unsigned_abs();
    let dy = (y1 as i32 - y2 as i32).unsigned_abs();
    dx.max(dy)
}
