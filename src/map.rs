//! Map parsing, walkability grid, and A* pathfinding for bot exploration.

use crate::appearances::ItemDatabase;
use crate::network::message::InputMessage;
use crate::protocol::{CREATURE_ICON_SIZE, CREATURE_TYPE_OWN_SUMMON};
use std::cmp::Ordering;
use std::collections::BinaryHeap;

// Map constants matching the Tibia client viewport
pub const MAP_WIDTH: usize = 18;
pub const MAP_HEIGHT: usize = 14;
#[allow(dead_code)]
pub const MAP_MAX_Z: usize = 16;

/// Compact tile info for walkability decisions.
#[derive(Clone, Copy, Default)]
#[allow(dead_code)]
pub struct TileInfo {
    pub walkable: bool,
    pub has_creature: bool,
    pub creature_id: u32,
    /// Creature type from protocol: 0=player, 1=monster, 2=NPC, 3=player_summon, 4=monster_summon
    pub creature_type: u8,
    /// Number of times a walk to this tile was rejected by the server.
    /// Used by A* as extra cost. Reset when tile is re-parsed from server data.
    pub blocked_count: u8,
    /// Tile is a stair/hole/ramp that causes floor change.
    /// Walkable for pathfinding but avoided as exploration target.
    pub is_stair: bool,
}

/// Position in the game world.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Hash)]
pub struct Position {
    pub x: u16,
    pub y: u16,
    pub z: u8,
}

/// Per-bot local map storing walkability for the viewport around the bot.
pub struct LocalMap {
    /// 18×14 tile grid for the current viewport
    pub tiles: [[TileInfo; MAP_HEIGHT]; MAP_WIDTH],
    /// Center position of the viewport
    pub center: Position,
    /// Whether we have valid map data
    pub valid: bool,
    /// Total tiles parsed (for metrics)
    pub tiles_parsed: u32,
}

#[allow(dead_code)]
impl LocalMap {
    pub fn new() -> Self {
        Self {
            tiles: [[TileInfo::default(); MAP_HEIGHT]; MAP_WIDTH],
            center: Position::default(),
            valid: false,
            tiles_parsed: 0,
        }
    }

    pub fn clear(&mut self) {
        self.tiles = [[TileInfo::default(); MAP_HEIGHT]; MAP_WIDTH];
        self.valid = false;
    }

    /// Convert world position to viewport grid index.
    /// Returns None if position is outside the current viewport.
    pub fn world_to_grid(&self, x: u16, y: u16) -> Option<(usize, usize)> {
        let left = self.center.x.wrapping_sub(8); // MAP_RANGE_LEFT = 8
        let top = self.center.y.wrapping_sub(6); // MAP_RANGE_TOP = 6

        let gx = x.wrapping_sub(left) as usize;
        let gy = y.wrapping_sub(top) as usize;

        if gx < MAP_WIDTH && gy < MAP_HEIGHT {
            Some((gx, gy))
        } else {
            None
        }
    }

    /// Check if a world position is walkable.
    pub fn is_walkable(&self, x: u16, y: u16) -> Option<bool> {
        if !self.valid {
            return None;
        }
        let (gx, gy) = self.world_to_grid(x, y)?;
        Some(self.tiles[gx][gy].walkable)
    }

    /// Get creature at a world position.
    pub fn creature_at(&self, x: u16, y: u16) -> Option<u32> {
        if !self.valid {
            return None;
        }
        let (gx, gy) = self.world_to_grid(x, y)?;
        let tile = &self.tiles[gx][gy];
        if tile.has_creature {
            Some(tile.creature_id)
        } else {
            None
        }
    }

    /// Convert grid index back to world position.
    pub fn grid_to_world(&self, gx: usize, gy: usize) -> Position {
        Position {
            x: self.center.x.wrapping_sub(8).wrapping_add(gx as u16),
            y: self.center.y.wrapping_sub(6).wrapping_add(gy as u16),
            z: self.center.z,
        }
    }

    /// Check if a grid tile has at least one walkable cardinal neighbor.
    pub fn has_walkable_neighbor(&self, gx: usize, gy: usize) -> bool {
        let offsets: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];
        for (dx, dy) in offsets {
            let nx = gx as i32 + dx;
            let ny = gy as i32 + dy;
            if nx >= 0
                && ny >= 0
                && (nx as usize) < MAP_WIDTH
                && (ny as usize) < MAP_HEIGHT
                && self.tiles[nx as usize][ny as usize].walkable
            {
                return true;
            }
        }
        false
    }
}

// =============================================================================
// Tile Parsing from Server Packets
// =============================================================================

/// Parse a full map description (opcode 0x64 payload AFTER the position bytes).
/// Returns the number of tiles successfully parsed.
pub fn parse_map_description(
    msg: &mut InputMessage,
    map: &mut LocalMap,
    center: Position,
    db: &ItemDatabase,
) -> u32 {
    map.clear();
    map.center = center;

    let mut parsed = 0u32;
    let z = center.z;

    // For surface (z <= 7): render floors 7 down to 0
    // For underground (z > 7): render z-2 to z+2
    // We only care about the current floor for walkability
    if z <= 7 {
        // Surface: multiple floors, but we only need current z
        let mut skip = 0i32;
        for floor in (0..=7).rev() {
            let offset = (z as i32) - floor;
            skip = parse_floor_description(
                msg,
                map,
                center,
                floor as u8,
                offset,
                skip,
                db,
                &mut parsed,
            );
        }
    } else {
        // Underground
        let mut skip = 0i32;
        let start_z = z.saturating_sub(2);
        let end_z = (z + 2).min(15);
        for floor in start_z..=end_z {
            let offset = (z as i32) - (floor as i32);
            skip = parse_floor_description(msg, map, center, floor, offset, skip, db, &mut parsed);
        }
    }

    map.valid = parsed > 0;
    map.tiles_parsed = parsed;
    parsed
}

/// Parse a map scroll (opcodes 0x65-0x68). Shifts the viewport and parses the new edge.
/// `direction`: 0x65=North, 0x66=East, 0x67=South, 0x68=West
/// `new_center`: the bot's new position after the scroll.
/// Returns number of tiles parsed on the new edge.
pub fn parse_map_scroll(
    msg: &mut InputMessage,
    map: &mut LocalMap,
    new_center: Position,
    direction: u8,
    db: &ItemDatabase,
) -> u32 {
    if !map.valid {
        return 0;
    }

    // Shift existing tiles in the grid to make room for the new edge
    match direction {
        0x65 => {
            // North: shift everything down, new row at top (y=0)
            for x in 0..MAP_WIDTH {
                for y in (1..MAP_HEIGHT).rev() {
                    map.tiles[x][y] = map.tiles[x][y - 1];
                }
                map.tiles[x][0] = TileInfo::default();
            }
        }
        0x67 => {
            // South: shift everything up, new row at bottom (y=HEIGHT-1)
            for x in 0..MAP_WIDTH {
                for y in 0..MAP_HEIGHT - 1 {
                    map.tiles[x][y] = map.tiles[x][y + 1];
                }
                map.tiles[x][MAP_HEIGHT - 1] = TileInfo::default();
            }
        }
        0x66 => {
            // East: shift everything left, new column at right (x=WIDTH-1)
            for x in 0..MAP_WIDTH - 1 {
                map.tiles[x] = map.tiles[x + 1];
            }
            map.tiles[MAP_WIDTH - 1] = [TileInfo::default(); MAP_HEIGHT];
        }
        0x68 => {
            // West: shift everything right, new column at left (x=0)
            for x in (1..MAP_WIDTH).rev() {
                map.tiles[x] = map.tiles[x - 1];
            }
            map.tiles[0] = [TileInfo::default(); MAP_HEIGHT];
        }
        _ => return 0,
    }

    map.center = new_center;

    // Parse new edge tiles from the message data.
    // The server sends tile data for all visible floors, but we only care about current z.
    let z = new_center.z;
    let mut parsed = 0u32;
    let mut skip = 0i32;

    // Determine floor iteration order (same as parse_map_description)
    let floors: Vec<u8> = if z <= 7 {
        (0..=7).rev().collect()
    } else {
        (z.saturating_sub(2)..=(z + 2).min(15)).collect()
    };

    // For each floor, parse only the new edge
    let (iter_x, iter_y): (Vec<usize>, Vec<usize>) = match direction {
        0x65 => ((0..MAP_WIDTH).collect(), vec![0]), // 1 row at top
        0x67 => ((0..MAP_WIDTH).collect(), vec![MAP_HEIGHT - 1]), // 1 row at bottom
        0x66 => (vec![MAP_WIDTH - 1], (0..MAP_HEIGHT).collect()), // 1 column at right
        0x68 => (vec![0], (0..MAP_HEIGHT).collect()), // 1 column at left
        _ => return 0,
    };

    for &floor in &floors {
        for &x in &iter_x {
            for &y in &iter_y {
                if msg.remaining() < 2 {
                    return parsed;
                }

                if skip > 0 {
                    skip -= 1;
                    if floor == z {
                        map.tiles[x][y].walkable = true;
                        parsed += 1;
                    }
                    continue;
                }

                let result = parse_tile_description(msg, db);
                skip = result.skip as i32;

                if floor == z {
                    map.tiles[x][y] = TileInfo {
                        walkable: !result.has_block_solid,
                        has_creature: result.has_creature,
                        creature_id: result.creature_id,
                        creature_type: result.creature_type,
                        blocked_count: 0,
                        is_stair: result.has_floorchange,
                    };
                    parsed += 1;
                }
            }
        }
    }

    parsed
}

/// Parse a single floor's tiles in the viewport.
/// Returns the skip counter to pass to the next floor.
fn parse_floor_description(
    msg: &mut InputMessage,
    map: &mut LocalMap,
    center: Position,
    floor: u8,
    _offset: i32,
    mut skip: i32,
    db: &ItemDatabase,
    parsed: &mut u32,
) -> i32 {
    let start_x = center.x.wrapping_sub(8); // MAP_RANGE_LEFT
    let start_y = center.y.wrapping_sub(6); // MAP_RANGE_TOP

    for x in 0..MAP_WIDTH {
        for y in 0..MAP_HEIGHT {
            if msg.remaining() < 2 {
                return skip;
            }

            if skip > 0 {
                skip -= 1;
                // Skipped tiles are typically empty/walkable
                if floor == center.z {
                    if let Some((gx, gy)) = map.world_to_grid(
                        start_x.wrapping_add(x as u16),
                        start_y.wrapping_add(y as u16),
                    ) {
                        map.tiles[gx][gy].walkable = true;
                        *parsed += 1;
                    }
                }
                continue;
            }

            let tile_result = parse_tile_description(msg, db);
            skip = tile_result.skip as i32;

            // Only store tiles for the bot's current floor
            if floor == center.z {
                if let Some((gx, gy)) = map.world_to_grid(
                    start_x.wrapping_add(x as u16),
                    start_y.wrapping_add(y as u16),
                ) {
                    map.tiles[gx][gy] = TileInfo {
                        walkable: !tile_result.has_block_solid,
                        has_creature: tile_result.has_creature,
                        creature_id: tile_result.creature_id,
                        creature_type: tile_result.creature_type,
                        blocked_count: 0,
                        is_stair: tile_result.has_floorchange,
                    };
                    *parsed += 1;
                }
            }
        }
    }
    skip
}

struct TileParseResult {
    skip: u8,
    has_block_solid: bool,
    has_creature: bool,
    creature_id: u32,
    creature_type: u8,
    has_floorchange: bool,
}

/// Parse a single tile's things (items + creatures) until the 0xFF00+ end marker.
fn parse_tile_description(msg: &mut InputMessage, db: &ItemDatabase) -> TileParseResult {
    let mut result = TileParseResult {
        skip: 0,
        has_block_solid: false,
        has_creature: false,
        creature_id: 0,
        creature_type: 255, // unknown
        has_floorchange: false,
    };

    for _stack_pos in 0..11 {
        if msg.remaining() < 2 {
            break;
        }

        let peek = msg.peek_u16();
        if peek >= 0xFF00 {
            let marker = msg.get_u16();
            result.skip = (marker & 0xFF) as u8;
            return result;
        }

        // Parse thing (item or creature)
        let thing_id = msg.get_u16();

        match thing_id {
            0x61 => {
                // Unknown creature (with type: 0=player, 1=monster, 2=NPC)
                if let Some((cid, ctype)) = skip_unknown_creature(msg) {
                    result.has_creature = true;
                    result.creature_id = cid;
                    result.creature_type = ctype;
                }
            }
            0x62 => {
                // Known creature (outdated, includes second type byte)
                if let Some((cid, ctype)) = skip_outdated_creature(msg) {
                    result.has_creature = true;
                    result.creature_id = cid;
                    result.creature_type = ctype;
                }
            }
            0x63 => {
                // Creature update (known)
                if msg.remaining() >= 6 {
                    let cid = msg.get_u32();
                    msg.skip(2); // direction + walkthrough
                    result.has_creature = true;
                    result.creature_id = cid;
                }
            }
            item_id => {
                let info = db.get(item_id);
                if info.block_solid {
                    result.has_block_solid = true;
                }
                if info.is_floorchange {
                    result.has_floorchange = true;
                }
                skip_item_attributes(msg, &info);
            }
        }
    }

    // If we reach here without seeing 0xFF00 marker, consume it if present
    if msg.remaining() >= 2 {
        let peek = msg.peek_u16();
        if peek >= 0xFF00 {
            let marker = msg.get_u16();
            result.skip = (marker & 0xFF) as u8;
        }
    }

    result
}

/// Skip item attributes based on item flags from the database.
fn skip_item_attributes(msg: &mut InputMessage, info: &crate::appearances::ItemInfo) {
    if info.stackable && msg.remaining() >= 1 {
        msg.skip(1); // count
    }
    if info.fluid && msg.remaining() >= 1 {
        msg.skip(1); // fluid type
    }
    if info.container && msg.remaining() >= 1 {
        let container_type = msg.get_u8();
        let extra = match container_type {
            1 | 2 | 8 => 4, // u32
            3 | 9 => 8,     // 2× u32
            10 => 8,        // 2× u32
            11 => 12,       // 3× u32
            _ => 0,         // type 0, 4: no extra
        };
        if msg.remaining() >= extra {
            msg.skip(extra);
        }
    }
    if info.podium {
        skip_podium(msg);
    }
    if info.upgrade_class > 0 && msg.remaining() >= 1 {
        msg.skip(1); // tier
    }
    if info.has_timer && msg.remaining() >= 5 {
        msg.skip(5); // u32 duration + u8 brand_new
    }
    if info.wear_out && msg.remaining() >= 5 {
        msg.skip(5); // u32 charges + u8 brand_new
    }
    if info.deco_kit && msg.remaining() >= 2 {
        msg.skip(2); // u16 deco_kit_id
    }
}

/// Skip podium data (outfit + mount + direction + visibility).
fn skip_podium(msg: &mut InputMessage) {
    // Outfit
    if msg.remaining() < 2 {
        return;
    }
    let look_type = msg.get_u16();
    if look_type != 0 {
        msg.skip(5.min(msg.remaining())); // head, body, legs, feet, addons
    } else {
        msg.skip(2.min(msg.remaining())); // lookTypeEx
    }
    // Mount
    if msg.remaining() < 2 {
        return;
    }
    let mount_type = msg.get_u16();
    if mount_type != 0 {
        msg.skip(4.min(msg.remaining())); // head, body, legs, feet
    }
    // Direction + visibility
    msg.skip(2.min(msg.remaining()));
}

/// Skip unknown creature (0x61) data. Returns (creature_id, creature_type) if parsed.
fn skip_unknown_creature(msg: &mut InputMessage) -> Option<(u32, u8)> {
    if msg.remaining() < 10 {
        return None;
    }
    let _remove = msg.get_u32();
    let creature_id = msg.get_u32();
    let creature_type = msg.get_u8();
    let ret = Some((creature_id, creature_type));
    if creature_type == CREATURE_TYPE_OWN_SUMMON {
        if msg.remaining() < 4 {
            return ret;
        }
        msg.skip(4);
    }
    let _name = msg.get_string();
    if msg.remaining() < 2 {
        return ret;
    }
    msg.skip(2);
    skip_outfit(msg);
    skip_mount(msg);
    if msg.remaining() < 4 {
        return ret;
    }
    msg.skip(4);
    skip_creature_icons(msg);
    skip_creature_icons(msg); // second icon list (since 15.25)
    if msg.remaining() < 3 {
        return ret;
    }
    msg.skip(3);
    if msg.remaining() < 1 {
        return ret;
    }
    let ct2 = msg.get_u8();
    if ct2 == 0 && msg.remaining() >= 1 {
        msg.skip(1);
    }
    if ct2 == CREATURE_TYPE_OWN_SUMMON && msg.remaining() >= 4 {
        msg.skip(4);
    }
    if msg.remaining() >= 3 {
        msg.skip(3);
    }
    if msg.remaining() >= 1 {
        msg.skip(1);
    }
    ret
}

/// Skip outdated creature (0x62) data. Returns (creature_id, creature_type).
/// The creature_type comes from the second type byte (after skull/shield).
fn skip_outdated_creature(msg: &mut InputMessage) -> Option<(u32, u8)> {
    if msg.remaining() < 6 {
        return None;
    }
    let creature_id = msg.get_u32();
    msg.skip(2); // health percent + direction

    skip_outfit(msg);
    skip_mount(msg);

    if msg.remaining() < 4 {
        return Some((creature_id, 255));
    }
    msg.skip(4); // light + color + speed

    skip_creature_icons(msg);
    skip_creature_icons(msg); // second icon list (since 15.25)

    if msg.remaining() < 2 {
        return Some((creature_id, 255));
    }
    msg.skip(2); // skull + party shield

    // creatureType (from AddCreature second type byte)
    if msg.remaining() < 1 {
        return Some((creature_id, 255));
    }
    let ct2 = msg.get_u8();
    if ct2 == 0 && msg.remaining() >= 1 {
        msg.skip(1);
    } // vocationId
    if ct2 == CREATURE_TYPE_OWN_SUMMON && msg.remaining() >= 4 {
        msg.skip(4);
    } // masterId

    if msg.remaining() >= 3 {
        msg.skip(3);
    }
    if msg.remaining() >= 1 {
        msg.skip(1);
    }

    Some((creature_id, ct2))
}

fn skip_outfit(msg: &mut InputMessage) {
    if msg.remaining() < 2 {
        return;
    }
    let look_type = msg.get_u16();
    if look_type != 0 {
        msg.skip(5.min(msg.remaining()));
    } else if msg.remaining() >= 2 {
        msg.skip(2);
    }
}

fn skip_mount(msg: &mut InputMessage) {
    if msg.remaining() < 2 {
        return;
    }
    let mount = msg.get_u16();
    if mount != 0 {
        msg.skip(4.min(msg.remaining()));
    }
}

fn skip_creature_icons(msg: &mut InputMessage) {
    if msg.remaining() < 1 {
        return;
    }
    let count = msg.get_u8();
    for _ in 0..count {
        // Each icon: u8 type + u8 category + u16 count + u8
        if msg.remaining() < CREATURE_ICON_SIZE {
            break;
        }
        msg.skip(CREATURE_ICON_SIZE);
    }
}

// =============================================================================
// A* Pathfinding
// =============================================================================

/// Direction constants for auto-walk opcode (CLIENT_AUTO_WALK 0x64).
/// These are DIFFERENT from single-step walk opcodes (0x65-0x68).
pub const DIR_EAST: u8 = 1;
pub const DIR_NE: u8 = 2;
pub const DIR_NORTH: u8 = 3;
pub const DIR_NW: u8 = 4;
pub const DIR_WEST: u8 = 5;
pub const DIR_SW: u8 = 6;
pub const DIR_SOUTH: u8 = 7;
pub const DIR_SE: u8 = 8;

/// Offsets for 8 directions: (dx, dy, direction_code)
const NEIGHBORS: [(i32, i32, u8); 8] = [
    (0, -1, DIR_NORTH),
    (1, -1, DIR_NE),
    (1, 0, DIR_EAST),
    (1, 1, DIR_SE),
    (0, 1, DIR_SOUTH),
    (-1, 1, DIR_SW),
    (-1, 0, DIR_WEST),
    (-1, -1, DIR_NW),
];

#[derive(Clone, Eq, PartialEq)]
struct AStarNode {
    cost: u32,
    x: u16,
    y: u16,
}

impl Ord for AStarNode {
    fn cmp(&self, other: &Self) -> Ordering {
        other.cost.cmp(&self.cost) // Reverse for min-heap
    }
}

impl PartialOrd for AStarNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Find a path from start to goal using A* on the local map.
/// Returns a Vec of auto-walk direction codes, or None if no path found.
/// Max path length is 30 steps (Tibia client limit).
pub fn find_path(
    map: &LocalMap,
    start: Position,
    goal: Position,
    max_steps: usize,
) -> Option<Vec<u8>> {
    if !map.valid {
        return None;
    }
    if start.z != goal.z {
        return None;
    } // Can't pathfind across floors

    // max_steps is in cardinal-equivalent cost (diagonal=3, cardinal=1)
    let max_cost = (max_steps as u32).min(30) * 3;

    // Use grid-local coordinates for the search
    let (sx, sy) = map.world_to_grid(start.x, start.y)?;
    let (gx, gy) = map.world_to_grid(goal.x, goal.y)?;

    // g_cost[x][y] = cost from start to (x,y)
    let mut g_cost = [[u32::MAX; MAP_HEIGHT]; MAP_WIDTH];
    // came_from[x][y] = (prev_x, prev_y, direction)
    let mut came_from = [[(0u8, 0u8, 0u8); MAP_HEIGHT]; MAP_WIDTH];
    let mut visited = [[false; MAP_HEIGHT]; MAP_WIDTH];

    g_cost[sx][sy] = 0;
    let mut open = BinaryHeap::new();
    open.push(AStarNode {
        cost: heuristic(sx, sy, gx, gy),
        x: sx as u16,
        y: sy as u16,
    });

    while let Some(current) = open.pop() {
        let cx = current.x as usize;
        let cy = current.y as usize;

        if cx == gx && cy == gy {
            // Reconstruct path
            return Some(reconstruct_path(&came_from, sx, sy, gx, gy));
        }

        if visited[cx][cy] {
            continue;
        }
        visited[cx][cy] = true;

        let current_g = g_cost[cx][cy];
        if current_g >= max_cost {
            continue;
        }

        for &(dx, dy, dir) in &NEIGHBORS {
            let nx = cx as i32 + dx;
            let ny = cy as i32 + dy;
            if nx < 0 || ny < 0 || nx >= MAP_WIDTH as i32 || ny >= MAP_HEIGHT as i32 {
                continue;
            }
            let nx = nx as usize;
            let ny = ny as usize;

            if !map.tiles[nx][ny].walkable {
                continue;
            }
            // Tiles blocked 3+ times are treated as walls (temporarily impassable)
            if map.tiles[nx][ny].blocked_count >= 3 {
                continue;
            }

            // Diagonal corner-cutting check: Tibia rejects diagonal movement
            // when either adjacent cardinal tile is blocked.
            let is_diagonal = dx != 0 && dy != 0;
            if is_diagonal {
                let card_x = (cx as i32 + dx) as usize;
                let card_y = (cy as i32 + dy) as usize;
                // Check horizontal cardinal (same row, diagonal column)
                if !map.tiles[card_x][cy].walkable || map.tiles[card_x][cy].blocked_count >= 3 {
                    continue;
                }
                // Check vertical cardinal (diagonal row, same column)
                if !map.tiles[cx][card_y].walkable || map.tiles[cx][card_y].blocked_count >= 3 {
                    continue;
                }
            }

            // Tiles with creatures block movement (except the goal tile itself)
            // Players/bots (creature_type=0) are soft-blocked (high cost, not wall)
            if map.tiles[nx][ny].has_creature
                && (nx != gx || ny != gy)
                && map.tiles[nx][ny].creature_type != 0
            {
                continue; // Monsters/NPCs are hard blocks
            }
            // Players/bots: allow path through but add penalty cost
            // (they might move out of the way by the time we get there)
            // Stair tiles: skip unless it's the goal
            if map.tiles[nx][ny].is_stair && (nx != gx || ny != gy) {
                continue;
            }
            if visited[nx][ny] {
                continue;
            }
            let mut step_cost: u32 = if is_diagonal { 3 } else { 1 };
            // Penalize tiles with other players/bots — prefer paths without them
            if map.tiles[nx][ny].has_creature && map.tiles[nx][ny].creature_type == 0 {
                step_cost += 5;
            }
            let new_g = current_g + step_cost;
            if new_g < g_cost[nx][ny] {
                g_cost[nx][ny] = new_g;
                came_from[nx][ny] = (cx as u8, cy as u8, dir);
                let f = new_g + heuristic(nx, ny, gx, gy);
                open.push(AStarNode {
                    cost: f,
                    x: nx as u16,
                    y: ny as u16,
                });
            }
        }
    }

    None // No path found
}

fn heuristic(ax: usize, ay: usize, bx: usize, by: usize) -> u32 {
    let dx = (ax as i32 - bx as i32).unsigned_abs();
    let dy = (ay as i32 - by as i32).unsigned_abs();
    // Diagonal costs 3, cardinal costs 1. Use octile distance:
    // min(dx,dy) diagonals (cost 3 each) + |dx-dy| cardinals (cost 1 each)
    let diag = dx.min(dy);
    let straight = dx.max(dy) - diag;
    diag * 3 + straight
}

fn reconstruct_path(
    came_from: &[[(u8, u8, u8); MAP_HEIGHT]; MAP_WIDTH],
    sx: usize,
    sy: usize,
    gx: usize,
    gy: usize,
) -> Vec<u8> {
    let mut path = Vec::new();
    let (mut cx, mut cy) = (gx, gy);

    while cx != sx || cy != sy {
        let (px, py, dir) = came_from[cx][cy];
        path.push(dir);
        cx = px as usize;
        cy = py as usize;
        if path.len() > 30 {
            break;
        }
    }

    path.reverse();
    path
}

/// Check if a creature ID is in the monster range.
/// OTClient protocolcodes.h: MonsterStartId=0x40000000, NpcStartId=0x80000000.
/// Crystal monsterAutoID starts at 0x50000001 but wider range covers all server variants.
#[inline]
pub fn is_monster_id(id: u32) -> bool {
    (0x40000000..0x80000000).contains(&id)
}

/// Find the best creature to attack on the local map.
/// Uses scoring: distance (closer=better) + adjacent bonus + target stickiness.
/// `current_target`: creature we're currently attacking (gets +3 bonus to avoid switching).
pub fn find_best_creature(
    map: &LocalMap,
    bot_pos: Position,
    player_id: u32,
    current_target: u32,
) -> Option<(u32, Position)> {
    if !map.valid {
        return None;
    }

    let mut best: Option<(u32, Position, i32)> = None;

    for gx in 0..MAP_WIDTH {
        for gy in 0..MAP_HEIGHT {
            let tile = &map.tiles[gx][gy];
            if !tile.has_creature || tile.creature_id == 0 {
                continue;
            }
            if tile.creature_id == player_id {
                continue;
            }
            // Use creature_type from protocol (1=monster, 3/4=summon) instead of ID range.
            // Fallback to is_monster_id for creatures added via 0x6A (no type info).
            let is_attackable = match tile.creature_type {
                1 | 3 | 4 => true,                    // monster or summon
                0 | 2 => false,                       // player or NPC
                _ => is_monster_id(tile.creature_id), // unknown type, use ID range
            };
            if !is_attackable {
                continue;
            }

            let pos = map.grid_to_world(gx, gy);
            let dist = (pos.x as i32 - bot_pos.x as i32)
                .abs()
                .max((pos.y as i32 - bot_pos.y as i32).abs());

            let mut score: i32 = 100 - dist;
            if dist <= 1 {
                score += 10;
            }
            // Adjacent (melee range)
            else if dist <= 3 {
                score += 5;
            } // Close range
            if tile.creature_id == current_target && current_target != 0 {
                score += 3; // Stickiness: prefer current target
            }

            if best.is_none() || score > best.unwrap().2 {
                best = Some((tile.creature_id, pos, score));
            }
        }
    }

    best.map(|(id, pos, _)| (id, pos))
}

/// Find a walkable tile adjacent to the target, closest to the bot.
/// Used for chase-to-melee: bot walks to this tile to attack the target.
pub fn find_adjacent_walkable(
    map: &LocalMap,
    target: Position,
    bot_pos: Position,
) -> Option<Position> {
    if !map.valid {
        return None;
    }

    let mut best: Option<(Position, i32)> = None;

    for &(dx, dy, _) in &NEIGHBORS {
        let nx = target.x as i32 + dx;
        let ny = target.y as i32 + dy;
        if nx < 0 || ny < 0 || nx > u16::MAX as i32 || ny > u16::MAX as i32 {
            continue;
        }

        let wx = nx as u16;
        let wy = ny as u16;

        if let Some((gx, gy)) = map.world_to_grid(wx, wy) {
            let tile = &map.tiles[gx][gy];
            if !tile.walkable || tile.has_creature {
                continue;
            }

            // Diagonal corner-cutting check: skip if either cardinal neighbor is blocked
            let is_diagonal = dx != 0 && dy != 0;
            if is_diagonal {
                let tx = target.x as i32;
                let ty = target.y as i32;
                let check_blocked = |wx: u16, wy: u16| -> bool {
                    if let Some((cgx, cgy)) = map.world_to_grid(wx, wy) {
                        !map.tiles[cgx][cgy].walkable
                    } else {
                        true // out of viewport = treat as blocked
                    }
                };
                if check_blocked((tx + dx) as u16, target.y)
                    || check_blocked(target.x, (ty + dy) as u16)
                {
                    continue;
                }
            }

            let dist = (wx as i32 - bot_pos.x as i32)
                .abs()
                .max((wy as i32 - bot_pos.y as i32).abs());
            if best.is_none() || dist < best.unwrap().1 {
                best = Some((
                    Position {
                        x: wx,
                        y: wy,
                        z: target.z,
                    },
                    dist,
                ));
            }
        }
    }

    best.map(|(pos, _)| pos)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::message::OutputMessage;

    /// Creature as written by Crystal Server's `ProtocolGame::AddCreature` (15.30).
    fn creature(known: bool, ctype: u8, icons: u8) -> Vec<u8> {
        let mut m = OutputMessage::new();
        if !known {
            m.add_u32(0); // removed creature
        }
        m.add_u32(0x5000_0001);
        if !known {
            m.add_u8(ctype);
            if ctype == 3 {
                m.add_u32(0x1000_0001);
            }
            m.add_string("Dragon Lord");
        }
        m.add_bytes(&[100, 2]); // health + direction
        m.add_u16(128); // outfit
        m.add_bytes(&[0; 5]);
        m.add_u16(0); // mount
        m.add_bytes(&[0, 0, 117, 0]); // light + speed
        m.add_u8(icons);
        for _ in 0..icons {
            m.add_bytes(&[1, 0, 3, 0, 0]);
        }
        m.add_u8(0); // second icon list
        m.add_bytes(if known { &[0, 0] } else { &[0, 0, 0] }); // skull + shield [+ emblem]
        m.add_u8(ctype);
        match ctype {
            0 => m.add_u8(4),
            3 => m.add_u32(0x1000_0001),
            _ => {}
        }
        m.add_bytes(&[0, 0xFF, 0, 1]);
        m.into_bytes()
    }

    #[test]
    fn creatures_match_crystal_layout() {
        for ctype in 0..=5u8 {
            for icons in 0..=3u8 {
                for known in [false, true] {
                    let mut data = creature(known, ctype, icons);
                    data.extend_from_slice(&[0xAB; 8]);
                    let mut msg = InputMessage::new(data);
                    let parsed = if known {
                        skip_outdated_creature(&mut msg)
                    } else {
                        skip_unknown_creature(&mut msg)
                    };
                    assert_eq!(parsed, Some((0x5000_0001, ctype)));
                    assert_eq!(msg.remaining(), 8, "type {ctype}, {icons} icons");
                }
            }
        }
    }
}
