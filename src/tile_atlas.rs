//! Shared world knowledge across all bots — Opção C of the viewport-memory
//! design (see discussion around BOT005/BOT016 stuck in the temple).
//!
//! # Why it exists
//!
//! The server only sends an 18×14 viewport centered on each bot. Whatever is
//! outside that window simply does not exist from the bot's perspective.
//! Before this module, each bot was alone with its `LocalMap` and forgot
//! everything the moment the viewport scrolled — so a bot spawned in the
//! temple could never "know" there's a staircase 15 tiles east if that
//! staircase was never inside its own viewport.
//!
//! `TileAtlas` fixes that by keeping a SHARED `HashMap<(x,y,z), AtlasTile>`
//! that every bot writes into as it parses map data and reads from when
//! looking for exits. Writes are idempotent (the same tile observed twice
//! just overwrites). The atlas only stores **stable** world facts —
//! walkability and whether the tile is a floor-change tile (stair / hole /
//! ramp / teleport). Volatile state (creatures, other players) is **never**
//! written, because it would poison the atlas with stale data.
//!
//! # What is NOT in the atlas
//!
//! - `has_creature` / `creature_id` / `creature_type` — creatures die,
//!   players log out, monsters respawn. Stays on each bot's private
//!   `LocalMap` and `creature_positions`.
//! - `blocked_count` — per-bot counter of "how many times **my** walk
//!   command was rejected here". Useful as a hint for A*, but another bot
//!   might succeed in the same tile, so it must not be global.
//! - `ExplorationMap.visited` / `failed_targets` — personal history, drives
//!   stuck-detection per bot.
//!
//! Basically: the atlas answers "is this tile a wall?" and "does this tile
//! take me to another floor?". Everything else is each bot's own problem.
//!
//! # Concurrency model
//!
//! Single `RwLock<HashMap>` behind `Arc<TileAtlas>`. All bots hold an
//! `Arc<TileAtlas>`. Reads (A*, find_nearest_stair) are 99% of the traffic
//! and RwLock lets them run in parallel. Writes happen during `0x64`
//! (full map) and `0x65..0x68` (scroll) parsing, which are relatively rare
//! compared to the read-heavy game loop. If contention shows up in a
//! profile, the right next step is to swap the single RwLock for a
//! DashMap or shard by floor (z) — but measuring first.

use std::collections::HashMap;
use std::sync::RwLock;

use crate::map::Position;

/// A single tile remembered in the shared atlas.
///
/// Stays small on purpose — the atlas at peak may hold ~100k tiles across
/// floors and we don't want to bloat per-bot memory.
#[derive(Clone, Copy, Debug, Default)]
pub struct AtlasTile {
    /// `true` if the tile has no block-solid item. Walls, trees, closed
    /// doors, etc. are `false`. This is the primary answer A* needs.
    pub walkable: bool,
    /// `true` if the tile is a stair / hole / ramp / teleport — stepping
    /// onto it changes the floor. Used by `find_nearest_stair`-style
    /// searches as exit points.
    pub is_stair: bool,
}

/// Shared knowledge of the world — populated by every bot, read by every bot.
///
/// Construct once in `main.rs` and wrap in `Arc` so every `TibiaBot` clones a
/// handle. Cloning the `Arc` is free; the underlying data is not copied.
pub struct TileAtlas {
    /// `(x, y, z)` → tile facts. Single RwLock because reads dominate.
    tiles: RwLock<HashMap<(u16, u16, u8), AtlasTile>>,
    /// Feature gate: if `false`, `write_*` and `read_*` methods all
    /// short-circuit. Lets `--shared-atlas=false` turn the entire feature
    /// off for A/B comparison without sprinkling `if enabled` at every
    /// call site.
    enabled: bool,
}

impl TileAtlas {
    /// Build an empty atlas. `enabled=false` turns every read/write into a
    /// no-op, reverting the bot fleet to the old per-bot-only behaviour.
    pub fn new(enabled: bool) -> Self {
        Self {
            tiles: RwLock::new(HashMap::with_capacity(if enabled { 4096 } else { 0 })),
            enabled,
        }
    }

    /// Whether the atlas is live. Useful for loggers and summary printers.
    #[inline]
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Current number of tiles in the atlas. Used by the summary printer.
    pub fn len(&self) -> usize {
        if !self.enabled {
            return 0;
        }
        self.tiles.read().map(|m| m.len()).unwrap_or(0)
    }

    /// Insert or overwrite a single tile. No-op when disabled.
    ///
    /// Idempotent: observing the same `(x,y,z)` tile twice is cheap.
    /// Lock is acquired for the smallest possible scope.
    pub fn write_tile(&self, x: u16, y: u16, z: u8, tile: AtlasTile) {
        if !self.enabled {
            return;
        }
        if let Ok(mut map) = self.tiles.write() {
            map.insert((x, y, z), tile);
        }
    }

    /// Batch-insert tiles from a viewport. Acquires the write lock ONCE
    /// instead of 252 times (18×14 viewport).
    pub fn write_tiles_batch(&self, tiles: &[((u16, u16, u8), AtlasTile)]) {
        if !self.enabled || tiles.is_empty() {
            return;
        }
        if let Ok(mut map) = self.tiles.write() {
            for &(key, tile) in tiles {
                map.insert(key, tile);
            }
        }
    }

    /// Read a single tile. Returns `None` when disabled, when the tile has
    /// never been observed, or when the lock is poisoned.
    pub fn read_tile(&self, x: u16, y: u16, z: u8) -> Option<AtlasTile> {
        if !self.enabled {
            return None;
        }
        self.tiles.read().ok()?.get(&(x, y, z)).copied()
    }

    /// Find the nearest `is_stair` tile on `z` within `radius` tiles of
    /// `center`, by Chebyshev distance. Returns `None` if the atlas is
    /// disabled, empty, or no stair is within range on that floor.
    ///
    /// This is the payoff function of the whole module: a bot whose local
    /// viewport (18×14) has no stair can still find one via the atlas as
    /// long as SOME earlier bot saw it. That one read saves a bot from a
    /// permanent stuck state in open areas like the temple.
    pub fn find_nearest_stair(&self, center: Position, radius: u16) -> Option<Position> {
        if !self.enabled {
            return None;
        }
        let map = self.tiles.read().ok()?;
        if map.is_empty() {
            return None;
        }
        let mut best: Option<(Position, u32)> = None;
        // Linear scan of the atlas. The bounding-box filter below prunes
        // most candidates — at 10k tiles this is still sub-millisecond on
        // release builds, which is orders of magnitude faster than the
        // network round-trip the stair walk costs anyway.
        for (&(tx, ty, tz), tile) in map.iter() {
            if tz != center.z {
                continue;
            }
            if !tile.is_stair || !tile.walkable {
                continue;
            }
            // Cheap bounding-box reject before computing distance.
            let dx = (tx as i32 - center.x as i32).unsigned_abs();
            let dy = (ty as i32 - center.y as i32).unsigned_abs();
            if dx > radius as u32 || dy > radius as u32 {
                continue;
            }
            let dist = dx.max(dy);
            if best.is_none_or(|(_, d)| dist < d) {
                best = Some((
                    Position {
                        x: tx,
                        y: ty,
                        z: tz,
                    },
                    dist,
                ));
            }
        }
        best.map(|(p, _)| p)
    }
}

impl Default for TileAtlas {
    fn default() -> Self {
        Self::new(true)
    }
}
