//! Complete server opcode skip table for the Tibia 15.23 protocol.
//! Based on TibiaTrace ServerPackets.hpp — enables the parser to advance past
//! any opcode to reach the ones we care about (map, position, stats, ping).

use crate::appearances::ItemDatabase;
use crate::network::message::InputMessage;

/// Try to skip past a server opcode we don't need to extract data from.
/// Returns true if the opcode was successfully skipped (parser can continue).
/// Returns false if the opcode is unknown or too complex to skip (parser must break).
pub fn skip_server_opcode(op: u8, msg: &mut InputMessage, db: &ItemDatabase) -> bool {
    match op {
        // =====================================================================
        // Fixed-size opcodes (0 bytes payload)
        // =====================================================================
        0x0A | // PENDING_STATE
        0x0F | // ENTER_GAME
        0x1D | // PING_BACK
        0x1E | // PING
        0x7C | // CLOSE_NPC_TRADE
        0x7F | // CLOSE_TRADE
        0x89 | // CLOSE_FORGE_WINDOW
        0xEC | // CLOSE_IMBUEMENT_WINDOW
        0xF7   // MARKET_LEAVE
        => true,

        // =====================================================================
        // Fixed-size opcodes (known byte count)
        // =====================================================================
        0x18 => skip(msg, 1),  // SESSION_END: u8 reason
        0x19 => skip(msg, 2),  // STORE_BUTTON_INDICATORS: 2× u8
        0x1A => skip(msg, 1),  // BUG_REPORT: u8
        0x1F => skip(msg, 5),  // LOGIN_CHALLENGE: u32 timestamp + u8 random
        0x2A => skip(msg, 2),  // SPECIAL_CONTAINER: 2× u8
        0x33 => skip(msg, 2),  // CHANGE_MAP_AWARE_RANGE: 2× u8
        0x34 => skip(msg, 6),  // ATTACHED_EFFECT: u32 + u16
        0x35 => skip(msg, 6),  // DETACH_EFFECT: u32 + u16
        0x38 => skip(msg, 5),  // CREATURE_TYPING: u32 + u8
        0x5C => skip(msg, 9),  // WEAPON_PROFICIENCY_EXP: u8 + u64
        0x5E => skip(msg, 8),  // PASSIVE_COOLDOWN: u32 + u32
        0x63 => skip(msg, 5),  // SEND_CLIENT_CHECK: u32 + u8
        0x6F => skip(msg, 1),  // CLOSE_CONTAINER: u8
        0x72 => skip(msg, 2),  // DELETE_IN_CONTAINER: u8 + u8
        0x79 => skip(msg, 1),  // DELETE_INVENTORY: u8
        0x82 => skip(msg, 2),  // WORLD_LIGHT: u8 + u8
        0x85 => skip(msg, 3),  // START_STOP_MUSIC: u8 + u16
        0x8D => skip(msg, 6),  // CREATURE_LIGHT: u32 + u8 + u8
        0x8F => skip(msg, 8),  // CREATURE_SPEED: u32 + u16 + u16
        0x90 => skip(msg, 5),  // CREATURE_SKULL: u32 + u8
        0x91 => skip(msg, 5),  // CREATURE_SHIELD: u32 + u8
        0x92 => skip(msg, 5),  // CREATURE_WALKTHROUGH: u32 + u8
        0x93 => skip(msg, 6),  // CREATURE_SQUARE: u32 + u8 + u8
        0x94 => skip(msg, 6),  // PLAYER_HELPERS: u32 + u16
        0x98 => skip(msg, 5),  // GAME_NEWS: u32 + u8
        0x9C => skip(msg, 3),  // BLESSINGS: u16 + u8
        0x9D => skip(msg, 4),  // PRESET: u32
        0xA2 => skip(msg, 9),  // PLAYER_FLAGS: u64 + u8
        0xA3 => skip(msg, 4),  // CANCEL_ATTACK: u32
        0xA4 => skip(msg, 6),  // SPELL_DELAY: u16 + u32
        0xA5 => skip(msg, 5),  // SPELL_GROUP_DELAY: u8 + u32
        0xA6 => skip(msg, 4),  // MULTI_USE_DELAY: u32
        0xA7 => skip(msg, 4),  // FIGHT_MODES: 4× u8
        0xA8 => skip(msg, 1),  // STORE_DEEP_LINK: u8
        0xAE => skip(msg, 2),  // RULE_VIOLATION_CHANNEL: u16
        0xAF => skip(msg, 16), // EXPERIENCE_TRACKER: u64 + u64
        0xB3 => skip(msg, 2),  // CLOSE_PRIVATE: u16
        0xB5 => skip(msg, 1),  // CANCEL_WALK: u8
        0xB6 => skip(msg, 2),  // WALK_WAIT: u16
        0xB7 => skip(msg, 7),  // UNJUSTIFIED_STATS: 7× u8
        0xB8 => skip(msg, 1),  // PVP_SITUATIONS: u8
        0xBA => skip(msg, 2),  // SOUL_SEALS_WINDOW: u16
        0xC1 => skip(msg, 2),  // MONK_STATUS: u8 + u8
        0xCE => skip(msg, 2),  // UPDATE_SUPPLY_TRACKER: u16
        0xD3 => skip(msg, 5),  // VIP_STATE: u32 + u8
        0xD9 => skip(msg, 2),  // BESTIARY_ENTRY_CHANGED: u16
        0xDC => skip(msg, 1),  // TUTORIAL: u8
        0xDE => skip(msg, 1),  // DAILY_REWARD_COLLECTION_STATE: u8
        0xE1 => skip(msg, 4),  // REQUEST_PURCHASE_DATA: u32
        // RESOURCE_BALANCE: u8 resourceType + u32 or u64 depending on type
        // Charm-related types (>= 10) use u32, coin/bank types use u64
        0xEE => {
            if msg.remaining() < 1 { return false; }
            let resource_type = msg.get_u8();
            match resource_type {
                // Charm types: u32 value
                10..=19 => skip(msg, 4),
                // Coin/bank/other types: u64 value
                _ => skip(msg, 8),
            }
        }
        0xEF => skip(msg, 2),  // TIBIA_TIME: u8 hour + u8 minute
        0xF2 => skip(msg, 1),  // COIN_BALANCE_UPDATING: u8
        0xF3 => skip(msg, 3),  // CHANNEL_EVENT: u16 + u8

        // =====================================================================
        // String-only opcodes
        // =====================================================================
        0x11 | // UPDATE_NEEDED: string
        0x14 | // LOGIN_ERROR: string
        0x15 | // LOGIN_ADVICE: string
        0xAD | // OPEN_PRIVATE_CHANNEL: string
        0xB0 | // RULE_VIOLATION_CANCEL: string
        0xED   // SEND_ERROR: string
        => skip_string(msg),

        // =====================================================================
        // Simple variable opcodes
        // =====================================================================

        // LOGIN_WAIT: string + u8
        0x16 => { skip_string(msg); skip(msg, 1) }

        // EXTENDED_OPCODE: u8 + string
        0x32 => { skip(msg, 1); skip_string(msg) }

        // CREATURE_SHADER: u16 + string
        0x36 | 0x37 => { skip(msg, 2); skip_string(msg) }

        // ANIMATED_TEXT: position + u8 + string
        0x84 => { skip(msg, 5 + 1); skip_string(msg) }

        // RESTING_AREA_STATE: u8 + u8 + string
        0xA9 => { skip(msg, 2); skip_string(msg) }

        // UPDATE_LOOT_TRACKER: u16 + string
        0xCF => { skip(msg, 2); skip_string(msg) }

        // STORE_ERROR: u8 + string
        0xE0 => { skip(msg, 1); skip_string(msg) }

        // SHOW_DESCRIPTION: u32 + string
        0xEA => { skip(msg, 4); skip_string(msg) }

        // EDIT_LIST: u8 + u32 + string
        0x97 => { skip(msg, 5); skip_string(msg) }

        // COIN_BALANCE: u8 + 3× u32
        0xDF => skip(msg, 13),

        // =====================================================================
        // Creature opcodes (need outfit/mount parsing)
        // =====================================================================

        // CREATURE_OUTFIT: u32 + outfit + mount
        0x8E => {
            skip(msg, 4); // creatureId
            skip_outfit(msg);
            skip_mount(msg);
            true
        }

        // CREATURE_TYPE: u32 + u8 + optional u32
        0x95 => {
            skip(msg, 4);
            let ct = msg.get_u8();
            if ct == 3 || ct == 4 { skip(msg, 4); }
            true
        }

        // =====================================================================
        // Count + loop opcodes
        // =====================================================================

        // GM_ACTIONS: 32× u8 (protocol 15.23)
        0x0B => skip(msg, 32),

        // NPC_DIALOG_OPTIONS: u8 count × (u8 + string)
        0x1C => {
            let count = msg.get_u8() as usize;
            for _ in 0..count {
                skip(msg, 1);
                skip_string(msg);
            }
            true
        }

        // SUPPLY_STASH: u16 count × (u16 + u32)
        0x29 => {
            let count = msg.get_u16() as usize;
            skip(msg, count * 6)
        }

        // PREMIUM_TRIGGER: u8 count × u8
        0x9E => {
            let count = msg.get_u8() as usize;
            skip(msg, count)
        }

        // CHANNELS_DIALOG: u8 count × (u16 + string)
        0xAB => {
            let count = msg.get_u8() as usize;
            for _ in 0..count {
                skip(msg, 2);
                skip_string(msg);
            }
            true
        }

        // IMBUEMENT_DURATIONS: u8 count × (u8 + u32)
        0x5D => {
            let count = msg.get_u8() as usize;
            skip(msg, count * 5)
        }

        // BOSSTIARY_COOLDOWN_TIMER: u16 count × (u32 + u64)
        0xBD => {
            let count = msg.get_u16() as usize;
            skip(msg, count * 12)
        }

        // LOOT_CONTAINERS: u8 + u8 count × (u8 + u16 + u16)
        0xC0 => {
            skip(msg, 1); // quickLootFallback
            let count = msg.get_u8() as usize;
            skip(msg, count * 5)
        }

        // =====================================================================
        // Complex opcodes we extract data from (handled in process_payload)
        // Return false to let process_payload handle them via break
        // =====================================================================

        // These opcodes are parsed directly in process_payload (not skipped):
        // 0x17 (LOGIN_SUCCESS) - player ID extraction
        // 0x64 (MAP_DESCRIPTION) - map parsing
        // 0x65-0x68 (MAP_MOVE) - position tracking
        // 0xA0 (PLAYER_STATS) - HP/Mana (fully parsed + continue in process_payload)
        // 0xB4 (TEXT_MESSAGE) - damage detection (fully parsed + continue)
        // 0xBE/0xBF (FLOOR_CHANGE) - floor tracking
        // 0xA0 and 0xB4 are now fully parsed in process_payload with continue,
        // so the skip table should never reach them. Keep as false for safety.
        0xA0 | 0xB4 => false,

        // Map opcodes: these contain variable-length tile data.
        // We handle 0x64 in the heuristic scanner.
        // 0x65-0x68 and 0xBE/0xBF are position updates + variable map data.
        0x64 | 0x65 | 0x66 | 0x67 | 0x68 | 0xBE | 0xBF => false,

        // =====================================================================
        // Tile/item opcodes (need ItemDatabase for variable item sizes)
        // =====================================================================

        // UPDATE_TILE: position + tile description
        0x69 => {
            skip(msg, 5); // position
            skip_tile_description(msg, db);
            true
        }

        // TILE_ADD_THING: position + u8 stackPos + thing
        0x6A => {
            skip(msg, 5 + 1); // position + stackPos
            skip_thing(msg, db);
            true
        }

        // TILE_UPDATE_THING: conditional position or creatureId + thing
        0x6B => {
            let x = msg.get_u16();
            if x != 0xFFFF {
                skip(msg, 2 + 1 + 1); // y + z + stackPos
            } else {
                skip(msg, 4); // creatureId
            }
            skip_thing(msg, db);
            true
        }

        // TILE_REMOVE_THING: conditional position or creatureId
        0x6C => {
            let x = msg.get_u16();
            if x != 0xFFFF {
                skip(msg, 2 + 1 + 1); // y + z + stackPos
            } else {
                skip(msg, 4); // creatureId
            }
            true
        }

        // MOVE_CREATURE: src(position or creatureId) + dst position
        0x6D => {
            let x = msg.get_u16();
            if x != 0xFFFF {
                skip(msg, 2 + 1 + 1); // y + z + stackPos
            } else {
                skip(msg, 4); // creatureId
            }
            skip(msg, 5) // destination position
        }

        // SET_INVENTORY: u8 slot + thing
        0x78 => {
            skip(msg, 1);
            skip_thing(msg, db);
            true
        }

        // CHANGE_IN_CONTAINER: u8 + u8 + thing
        0x71 => {
            skip(msg, 2);
            skip_thing(msg, db);
            true
        }

        // =====================================================================
        // Complex variable opcodes (handle what we can, break on rest)
        // =====================================================================

        // PLAYER_DATA_BASIC: bool + u32 + u8 + bool + u16 spellCount × u16 + u8
        0x9F => {
            skip(msg, 1 + 4 + 1 + 1); // premium + expiry + vocation + preyEnabled
            let spell_count = msg.get_u16() as usize;
            skip(msg, spell_count * 2); // spell IDs
            skip(msg, 1); // magic shield
            true
        }

        // PLAYER_SKILLS: complex but mostly fixed
        // magic level(u16+u16+u16) + 13 skills × (u16+u16) + u16 capacity + ...
        0xA1 => false, // Too complex, break

        // TALK (0xAA): u32 statementId + string name + u8 traded + u16 level + u8 mode
        //   + mode-specific: position(5)+string | u16 channelId+string | string
        0xAA => {
            if msg.remaining() < 4 { return false; }
            let statement = msg.get_u32();
            if !skip_string(msg) { return false; } // speaker name
            if statement > 0 && !skip(msg, 1) { return false; } // isTraded
            if !skip(msg, 2) { return false; } // level
            if msg.remaining() < 1 { return false; }
            let mode = msg.get_u8();
            match mode {
                // Position types: SAY(1), WHISPER(2), YELL(3), SPELL_USE(9),
                // NPC(11), MONSTER_SAY(36), MONSTER_YELL(37)
                1 | 2 | 3 | 9 | 11 | 36 | 37 => {
                    if !skip(msg, 5) { return false; } // position
                    skip_string(msg) // text
                }
                // Channel types: CHANNEL_MANAGER(6), CHANNEL_Y(7), CHANNEL_O(8),
                // CHANNEL_R1(14)
                6 | 7 | 8 | 14 => {
                    if !skip(msg, 2) { return false; } // channelId
                    skip_string(msg) // text
                }
                // Private/broadcast types: PRIVATE_FROM(4), PRIVATE_TO(5),
                // PRIVATE_NP(10), PRIVATE_PN(12), BROADCAST(13),
                // PRIVATE_RED_FROM(15), PRIVATE_RED_TO(16)
                4 | 5 | 10 | 12 | 13 | 15 | 16 => {
                    skip_string(msg) // text
                }
                _ => false // unknown mode
            }
        }

        // TEXT_MESSAGE with mode-specific: handled above as false
        // DEATH: u8 + conditional
        0x28 => {
            let death_type = msg.get_u8();
            if death_type == 0 { skip(msg, 1); } // penalty
            skip(msg, 1) // redemption
        }

        // MAGIC_EFFECT (0x83): position(5) + command loop until 0x00 end marker
        // Commands: 0x03=effect(u16+u8), 0x04=distance(u16+u8+u8+u8), 0x05=dist_reversed(same)
        0x83 => {
            skip(msg, 5); // position
            loop {
                if msg.remaining() < 1 { return false; }
                let cmd = msg.get_u8();
                match cmd {
                    0x00 => break, // MAGIC_EFFECTS_END_LOOP
                    0x03 => { if !skip(msg, 3) { return false; } } // effect: u16 type + u8 source
                    0x04 | 0x05 => { if !skip(msg, 5) { return false; } } // distance: u16 type + u8 dx + u8 dy + u8 source
                    _ => return false, // unknown command
                }
            }
            true
        }

        // OPEN_CONTAINER (0x6E): u8 cid + item + string name + u8 capacity +
        //   u8 hasParent + u8 depotSearch + u8 unlocked + u8 pagination +
        //   u16 totalSize + u16 firstIndex + u8 itemCount + items...
        0x6E => {
            if !skip(msg, 1) { return false; } // container id
            if !skip_thing(msg, db) { return false; } // container item appearance
            if !skip_string(msg) { return false; } // container name
            if !skip(msg, 1) { return false; } // capacity
            if !skip(msg, 1) { return false; } // hasParent
            if !skip(msg, 1) { return false; } // depotSearch (new protocol)
            if !skip(msg, 1) { return false; } // unlocked
            if !skip(msg, 1) { return false; } // pagination
            if !skip(msg, 4) { return false; } // u16 totalSize + u16 firstIndex
            if msg.remaining() < 1 { return false; }
            let item_count = msg.get_u8() as usize;
            for _ in 0..item_count {
                if !skip_thing(msg, db) { return false; }
            }
            true
        }

        // CREATURE_UPDATE (0x8B): u32 creatureId + u8 updateType + creature data
        // updateType 0 = full creature (like tile data), starts with 0x61/0x62/0x63
        0x8B => {
            if msg.remaining() < 5 { return false; }
            skip(msg, 4); // creatureId
            let _update_type = msg.get_u8();
            // The creature data starts with a thing_id (u16) like in tile parsing
            skip_thing(msg, db)
        }

        // CREATURE_HEALTH (0x8C): u32 creatureId + u8 healthPercent
        0x8C => skip(msg, 5),

        // EDIT_TEXT (0x96): u32 windowId + u16 itemId + u16 maxLen +
        //   string text + string author + string date
        0x96 => {
            if !skip(msg, 4 + 2 + 2) { return false; } // windowId + itemId + maxLen
            if !skip_string(msg) { return false; } // text
            if !skip_string(msg) { return false; } // author
            skip_string(msg) // date
        }

        // OPEN_CHANNEL (0xAC): u16 channelId + string name +
        //   u16 invitedCount × string + u16 excludedCount × string
        0xAC => {
            if !skip(msg, 2) { return false; } // channelId
            if !skip_string(msg) { return false; } // channel name
            // Invited users
            if msg.remaining() < 2 { return false; }
            let invited = msg.get_u16() as usize;
            for _ in 0..invited {
                if !skip_string(msg) { return false; }
            }
            // Excluded users
            if msg.remaining() < 2 { return false; }
            let excluded = msg.get_u16() as usize;
            for _ in 0..excluded {
                if !skip_string(msg) { return false; }
            }
            true
        }

        // CREATE_PRIVATE_CHANNEL (0xB2): u16 channelId + string name
        0xB2 => {
            if !skip(msg, 2) { return false; }
            skip_string(msg)
        }

        // VIP_ADD (0xD2): u32 guid + string name + string desc +
        //   u32 icon + u8 notify + u8 status + u8 groupCount × u8
        0xD2 => {
            if !skip(msg, 4) { return false; } // guid
            if !skip_string(msg) { return false; } // name
            if !skip_string(msg) { return false; } // description
            if !skip(msg, 4 + 1 + 1) { return false; } // icon + notify + status
            if msg.remaining() < 1 { return false; }
            let groups = msg.get_u8() as usize;
            skip(msg, groups) // group IDs
        }

        // ADD_MAP_MARKER (0xDD): position(5) + u8 type + string description
        0xDD => {
            if !skip(msg, 6) { return false; } // position + type
            skip_string(msg) // description
        }

        // ADD_IN_CONTAINER (0x70): u8 containerId + u16 slot + thing
        0x70 => {
            if !skip(msg, 3) { return false; } // containerId + slot
            skip_thing(msg, db)
        }

        // =====================================================================
        // Newly cataloged opcodes (from winter-update-2025 server analysis)
        // =====================================================================

        // BOSSTIARY_DATA (0x61): 18× u16 = 36 bytes fixed
        0x61 => skip(msg, 36),

        // BOSSTIARY_ENTRY_CHANGED (0xE6): u32 bossId
        0xE6 => skip(msg, 4),

        // PREY_TIME_LEFT (0xE7): u8 slotId + u16 timeLeft
        0xE7 => skip(msg, 3),

        // PREY_PRICES (0xE9): u32 rerollPrice + u8 bonusReroll + u8 listPrice
        0xE9 => skip(msg, 6),

        // UPDATE_IMPACT_TRACKER (0xCC): u8 type + u32 amount + optional u8 element
        0xCC => {
            if msg.remaining() < 1 { return false; }
            let tracker_type = msg.get_u8();
            if tracker_type == 0 { // ANALYZER_HEAL
                skip(msg, 4) // amount only
            } else {
                skip(msg, 5) // amount + element
            }
        }

        // HOUSE_AUCTION_MESSAGE (0xC3): u32 houseId + u8 typeValue + conditional u8 + u8 index
        0xC3 => {
            if msg.remaining() < 6 { return false; }
            skip(msg, 4); // houseId
            let type_val = msg.get_u8();
            if type_val == 1 { skip(msg, 1); } // bidSuccess byte
            skip(msg, 1) // index
        }

        // FEATURES (0x43): u16 count × (u8 featureId + u8 enabled)
        0x43 => {
            if msg.remaining() < 2 { return false; }
            let count = msg.get_u16() as usize;
            skip(msg, count * 2)
        }

        // VIP_GROUPS (0xD4): u8 count × (u8 id + string name + u8 customizable) + u8 maxRemaining
        0xD4 => {
            if msg.remaining() < 1 { return false; }
            let count = msg.get_u8() as usize;
            for _ in 0..count {
                if !skip(msg, 1) { return false; } // id
                if !skip_string(msg) { return false; } // name
                if !skip(msg, 1) { return false; } // customizable
            }
            skip(msg, 1) // maxRemaining
        }

        // FORGE_HISTORY (0x88): u16 currentPage + u16 lastPage + u8 count × (u32 + u8 + string + u8)
        0x88 => {
            if !skip(msg, 4) { return false; } // pages
            if msg.remaining() < 1 { return false; }
            let count = msg.get_u8() as usize;
            for _ in 0..count {
                if !skip(msg, 4 + 1) { return false; } // timestamp + action
                if !skip_string(msg) { return false; } // description
                if !skip(msg, 1) { return false; } // bonus
            }
            true
        }

        // BESTIARY_RACES (0xD5): u16 raceCount × (string className + u16 monsterCount + u16 unlocked)
        0xD5 => {
            if msg.remaining() < 2 { return false; }
            let count = msg.get_u16() as usize;
            for _ in 0..count {
                if !skip_string(msg) { return false; } // class name
                if !skip(msg, 4) { return false; } // monsterCount + unlocked
            }
            true
        }

        // BESTIARY_SEARCH (0xD6): string text + u16 count × (u16 raceId + u8 + u8 + u16) + u16
        0xD6 => {
            if !skip_string(msg) { return false; } // search text
            if msg.remaining() < 2 { return false; }
            let count = msg.get_u16() as usize;
            if !skip(msg, count * 6) { return false; } // raceId(2) + progress(1) + occurrence(1) + animusBonus(2)
            skip(msg, 2) // animusMasteryPoints
        }

        // MODAL_WINDOW (0xFA): u32 id + string title + string msg + u8 buttonCount × (string + u8) +
        //   u8 choiceCount × (string + u8) + u8 escapeBtn + u8 enterBtn + u8 priority
        0xFA => {
            if !skip(msg, 4) { return false; } // window id
            if !skip_string(msg) { return false; } // title
            if !skip_string(msg) { return false; } // message
            if msg.remaining() < 1 { return false; }
            let buttons = msg.get_u8() as usize;
            for _ in 0..buttons {
                if !skip_string(msg) { return false; } // button text
                if !skip(msg, 1) { return false; } // button id
            }
            if msg.remaining() < 1 { return false; }
            let choices = msg.get_u8() as usize;
            for _ in 0..choices {
                if !skip_string(msg) { return false; } // choice text
                if !skip(msg, 1) { return false; } // choice id
            }
            skip(msg, 3) // escapeBtn + enterBtn + priority
        }

        // KILL_TRACKER_UPDATE (0xD1): string name + u16 lookType + 5× u8 + u8 count × item
        0xD1 => {
            if !skip_string(msg) { return false; } // monster name
            if !skip(msg, 2 + 5) { return false; } // lookType + head/body/legs/feet/addons
            if msg.remaining() < 1 { return false; }
            let corpse_count = msg.get_u8() as usize;
            for _ in 0..corpse_count {
                if !skip_thing(msg, db) { return false; }
            }
            true
        }

        // OWN_TRADE (0x7D) / COUNTER_TRADE (0x7E): string traderName + u8 count × item
        0x7D | 0x7E => {
            if !skip_string(msg) { return false; } // trader name
            if msg.remaining() < 1 { return false; }
            let count = msg.get_u8() as usize;
            for _ in 0..count {
                if !skip_thing(msg, db) { return false; }
            }
            true
        }

        // PLAYER_GOODS (0x7B): u8 count × (u16 itemId + u16 count) [new protocol]
        0x7B => {
            if msg.remaining() < 1 { return false; }
            let count = msg.get_u8() as usize;
            skip(msg, count * 4) // itemId(2) + count(2)
        }

        // WEAPON_PROFICIENCY_INFO (0xC4): u16 itemId + u32 exp + u8 count × (u8 + u8)
        0xC4 => {
            if !skip(msg, 6) { return false; } // itemId + experience
            if msg.remaining() < 1 { return false; }
            let count = msg.get_u8() as usize;
            skip(msg, count * 2) // level + position per perk
        }

        // PARTY_ANALYZER (0x2B): u32 time + u32 leaderId + u8 priceType +
        //   u8 count × (u32+u8+u64+u64+u64+u64) + u8 hasNames + optional names
        0x2B => {
            if !skip(msg, 4 + 4 + 1) { return false; } // time + leader + priceType
            if msg.remaining() < 1 { return false; }
            let count = msg.get_u8() as usize;
            // Each member: u32 id + u8 online + u64×4 (loot, supply, damage, healing) = 37 bytes
            if !skip(msg, count * 37) { return false; }
            if msg.remaining() < 1 { return false; }
            let has_names = msg.get_u8();
            if has_names == 1 {
                if msg.remaining() < 1 { return false; }
                let name_count = msg.get_u8() as usize;
                for _ in 0..name_count {
                    if !skip(msg, 4) { return false; } // memberId
                    if !skip_string(msg) { return false; } // name
                }
            }
            true
        }

        // CHANNEL_EVENT (0xF3) already handled above as fixed-size
        // These opcodes should never be sent to bots or are client-to-server only:
        // 0xCA (client parseUpdateContainer), 0xD0 (unused), 0xE2/0xE4/0xE5 (client requests),
        // 0xF0/0xF1/0xF4 (client requests), 0xFB-0xFE (store, not implemented)
        0xCA | 0xD0 | 0xE2 | 0xE4 | 0xE5 | 0xF0 | 0xF1 | 0xF4 |
        0xFB | 0xFC | 0xFD | 0xFE => true, // Should never arrive; skip gracefully

        // SCREENSHOT_BANNER (0x75): u8 subType + type-specific data
        0x75 => {
            if msg.remaining() < 1 { return false; }
            let sub_type = msg.get_u8();
            match sub_type {
                0 => skip(msg, 1),                                  // BANNER_INFO: u8
                1 => skip_string(msg),                              // ACHIEVEMENT: string
                2 => skip_string(msg),                              // TITLE: string
                3 => { skip(msg, 2); skip_string(msg); skip(msg, 1) } // COSMETIC: u16+string+u8
                4 => skip(msg, 2),                                  // LEVEL: u16
                5 => skip(msg, 3),                                  // SKILL: u8+u16
                6 | 7 => skip(msg, 3),                              // BESTIARY/BOSSTIARY_PROGRESS: u16+u8
                8 => { skip_string(msg); skip(msg, 1) }             // QUEST: string+u8
                9 => { skip(msg, 2); skip_string(msg) }             // PROFICIENCY: u16+string
                _ => false
            }
        }

        // FORGE_RESULT (0x8A): u8 action + u8 convergence + u8 success +
        //   u16 leftId + u8 leftTier + u16 rightId + u8 rightTier + bonus data
        0x8A => {
            if msg.remaining() < 9 { return false; }
            let action = msg.get_u8(); // 0=fusion, 1=transfer
            skip(msg, 1); // convergence
            skip(msg, 1); // success
            skip(msg, 3); // leftItemId + leftTier
            skip(msg, 3); // rightItemId + rightTier
            if action == 1 {
                skip(msg, 1) // transfer: always 0x00
            } else {
                if msg.remaining() < 1 { return false; }
                let bonus = msg.get_u8();
                if bonus == 2 { skip(msg, 1) }           // coreCount
                else if (4..=8).contains(&bonus) { skip(msg, 3) } // u16 itemId + u8 tier
                else { true }
            }
        }

        // BOSSTIARY_INFO (0x73): u16 count × (u32 bossId + u8 race + u32 kills + u8 + u8)
        0x73 => {
            if msg.remaining() < 2 { return false; }
            let count = msg.get_u16() as usize;
            skip(msg, count * 11) // 4+1+4+1+1 per boss
        }

        // MONSTER_TRACKER (0xB9): u8 isBoss + u8 count × (u16 raceId + u32 kills + 3×u16 + u8)
        0xB9 => {
            if msg.remaining() < 2 { return false; }
            let _is_boss = msg.get_u8();
            let count = msg.get_u8() as usize;
            // Both boss and non-boss entries are same size: u16+u32+u16+u16+u16+u8 = 13 bytes
            skip(msg, count * 13)
        }

        // BLESSING_WINDOW (0x9B): u8 blessCount + blessCount × (u16+u8+u8) + 10 fixed bytes
        0x9B => {
            if msg.remaining() < 1 { return false; }
            let bless_count = msg.get_u8() as usize; // 7 or 8
            if !skip(msg, bless_count * 4) { return false; } // u16 id + u8 count + u8 countStore
            skip(msg, 10) // promoted + reduction + min + max + min + equip1 + equip2 + skull + aol + 0x00
        }

        // TEAM_FINDER_LEADER (0x2C): u8 reset + conditional data
        0x2C => {
            if msg.remaining() < 1 { return false; }
            let reset = msg.get_u8();
            if reset != 0 { return true; } // reset=true, no more data
            if !skip(msg, 2+2+1+2+2+4) { return false; } // levels+voc+slots+timestamp
            if msg.remaining() < 1 { return false; }
            let team_type = msg.get_u8();
            match team_type {
                1 if !skip(msg, 2) => { return false; } // bossId
                2 if !skip(msg, 4) => { return false; } // hunt_type + hunt_area
                3 if !skip(msg, 2) => { return false; } // questId
                _ => {}
            }
            if msg.remaining() < 2 { return false; }
            let members = msg.get_u16() as usize;
            for _ in 0..members {
                if !skip(msg, 4) { return false; } // guid
                if !skip_string(msg) { return false; } // name
                if !skip(msg, 4) { return false; } // level(u16) + vocation(u8) + status(u8)
            }
            true
        }

        // TEAM_FINDER_LIST (0x2D): u8 throttle + u16 count × team entries
        0x2D => {
            if !skip(msg, 1) { return false; } // throttle
            if msg.remaining() < 2 { return false; }
            let count = msg.get_u16() as usize;
            for _ in 0..count {
                if !skip(msg, 4) { return false; } // leaderGUID
                if !skip_string(msg) { return false; } // leaderName
                if !skip(msg, 2+2+1+2+2+4) { return false; } // levels+voc+slots+timestamp
                if msg.remaining() < 1 { return false; }
                let team_type = msg.get_u8();
                match team_type {
                    1 if !skip(msg, 2) => { return false; }
                    2 if !skip(msg, 4) => { return false; }
                    3 if !skip(msg, 2) => { return false; }
                    _ => {}
                }
                if !skip(msg, 1) { return false; } // playerStatus
            }
            true
        }

        // NPC_TRADE (0x7A): string npcName + u16 currency + string currencyName +
        //   u16 itemCount × (u16 itemId + u8 subtype + string name + u32 weight + u32 buy + u32 sell)
        0x7A => {
            if !skip_string(msg) { return false; } // npc name
            if !skip(msg, 2) { return false; } // currency u16
            if !skip_string(msg) { return false; } // currency name
            if msg.remaining() < 2 { return false; }
            let count = msg.get_u16() as usize;
            for _ in 0..count {
                if !skip(msg, 3) { return false; } // itemId(u16) + subtype(u8)
                if !skip_string(msg) { return false; } // name
                if !skip(msg, 12) { return false; } // weight(u32) + buy(u32) + sell(u32)
            }
            true
        }

        // HIGHSCORES (0xB1): complex but deterministic with explicit counts
        0xB1 => {
            if !skip(msg, 1) { return false; } // data available flag
            if !skip(msg, 1) { return false; } // world count (always 1)
            if !skip_string(msg) { return false; } // world name
            if !skip_string(msg) { return false; } // selected world
            if !skip(msg, 2) { return false; } // category + battleye
            if msg.remaining() < 1 { return false; }
            let voc_count = msg.get_u8() as usize;
            for _ in 0..voc_count {
                if !skip(msg, 4) { return false; } // vocation id
                if !skip_string(msg) { return false; } // vocation name
            }
            if !skip(msg, 4) { return false; } // selected vocation u32
            if msg.remaining() < 1 { return false; }
            let cat_count = msg.get_u8() as usize;
            for _ in 0..cat_count {
                if !skip(msg, 1) { return false; } // category id
                if !skip_string(msg) { return false; } // category name
            }
            if !skip(msg, 1 + 2 + 2) { return false; } // selected + page + pages
            if msg.remaining() < 1 { return false; }
            let char_count = msg.get_u8() as usize;
            for _ in 0..char_count {
                if !skip(msg, 4) { return false; } // rank
                if !skip_string(msg) { return false; } // name
                if !skip_string(msg) { return false; } // title
                if !skip(msg, 1) { return false; } // vocation
                if !skip_string(msg) { return false; } // world
                if !skip(msg, 2 + 1 + 8) { return false; } // level + isPlayer + points
            }
            skip(msg, 3 + 4) // mystery bytes (0xFF, 0, 1) + timer
        }

        // HOUSES_INFO (0xC6): u32 houseId + fixed bytes + u16 count × u32
        0xC6 => {
            if !skip(msg, 4 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 4) { return false; } // fixed header
            if msg.remaining() < 2 { return false; }
            let count = msg.get_u16() as usize;
            skip(msg, count * 4) // u32 per house
        }

        // ITEMS_PRICE (0xCD): u16 count × (u16 itemId + u8 tier + u64 price)
        0xCD => {
            if msg.remaining() < 2 { return false; }
            let count = msg.get_u16() as usize;
            for _ in 0..count {
                if msg.remaining() < 2 { return false; }
                let item_id = msg.get_u16();
                // Check if item has upgrade classification (tier byte present)
                if db.get(item_id).upgrade_class > 0 && !skip(msg, 1) { return false; }
                if !skip(msg, 8) { return false; } // u64 price
            }
            true
        }

        // INVENTORY_IDS (0xF5): u16 count × (u16 slotOrItemId + u8 tier + variable count encoding)
        // First 11 entries are equipment slots (u16+u8+u8), rest are items
        0xF5 => {
            if msg.remaining() < 2 { return false; }
            let total = msg.get_u16() as usize;
            for _ in 0..total {
                if !skip(msg, 2 + 1) { return false; } // itemId/slot + tier
                if msg.remaining() < 1 { return false; }
                let first = msg.get_u8();
                if first >= 0x80 {
                    if !skip(msg, 3) { return false; } // 3 more bytes for large count
                } else if first >= 0x40
                    && !skip(msg, 1) { return false; } // 1 more byte for medium count
                // else: first byte IS the count (< 0x40), already consumed
            }
            true
        }

        // MARKET_ENTER (0xF6): u8 offerCount + u16 entriesCount × (u16 itemId + optional u8 tier + u16 count)
        0xF6 => {
            if !skip(msg, 1) { return false; } // offer count
            if msg.remaining() < 2 { return false; }
            let entries = msg.get_u16() as usize;
            for _ in 0..entries {
                if msg.remaining() < 2 { return false; }
                let item_id = msg.get_u16();
                if db.get(item_id).upgrade_class > 0 && !skip(msg, 1) { return false; }
                if !skip(msg, 2) { return false; } // count
            }
            true
        }

        // BESTIARY_CHARMS (0xD8): u64 resetCost + u8 charmCount × charm data +
        //   u8 slots + u16 raceCount × u32
        0xD8 => {
            if !skip(msg, 8) { return false; } // resetCost u64
            if msg.remaining() < 1 { return false; }
            let charm_count = msg.get_u8() as usize;
            for _ in 0..charm_count {
                if msg.remaining() < 3 { return false; }
                let _charm_id = msg.get_u8();
                let tier = msg.get_u8();
                let has_race = msg.get_u8();
                if tier > 0 && has_race == 1
                    && !skip(msg, 2 + 4) { return false; } // raceId + removeCost
            }
            if !skip(msg, 1) { return false; } // available slots
            if msg.remaining() < 2 { return false; }
            let race_count = msg.get_u16() as usize;
            skip(msg, race_count * 4) // u32 per raceId (note: uses u32 not u16)
        }

        // BOSSTIARY_SLOTS (0x62): 12 bytes fixed + 3 conditional slot blocks + optional boss list
        0x62 => {
            if !skip(msg, 4 + 4 + 2 + 2) { return false; } // points + nextBonus + current + next
            // 3 slot blocks, each: u8 unlocked + u32 bossId + optional slot bytes
            for _ in 0..3 {
                if msg.remaining() < 5 { return false; }
                let unlocked = msg.get_u8();
                let boss_id = msg.get_u32();
                if unlocked != 0 && boss_id != 0 {
                    // sendBosstiarySlotsBytes: u8 race + u32 kills + u16 bonus + u8 killBonus + u8 inactive + u32 removePrice
                    if !skip(msg, 1 + 4 + 2 + 1 + 1 + 4) { return false; }
                }
            }
            // Optional unlocked bosses list
            if msg.remaining() < 1 { return false; }
            let has_list = msg.get_u8();
            if has_list != 0 {
                if msg.remaining() < 2 { return false; }
                let count = msg.get_u16() as usize;
                // Each: u32 bossId + u8 race + u32 kills + u8 + u8 tracker
                skip(msg, count * 11)
            } else {
                true
            }
        }

        // ITEM_INSPECTION (0x76): u8 + u8 type + u32 creatureId + u8 + string + item + u8 +
        //   u8 descCount × (string + string)
        0x76 => {
            if !skip(msg, 1 + 1 + 4 + 1) { return false; } // padding + type + creatureId + flag
            if !skip_string(msg) { return false; } // item name
            if !skip_thing(msg, db) { return false; } // item
            if !skip(msg, 1) { return false; } // padding
            if msg.remaining() < 1 { return false; }
            let desc_count = msg.get_u8() as usize;
            for _ in 0..desc_count {
                if !skip_string(msg) { return false; } // key
                if !skip_string(msg) { return false; } // value
            }
            true
        }

        // Remaining truly unparseable opcodes:
        // 0x4B (FLOOR_DESCRIPTION — not implemented in server),
        // 0x5B (TASK_BOARD — deeply nested state machine),
        // 0x5F (OPEN_WHEEL — delegated to wheel class),
        // 0x86 (FORGING_DATA — nested classification loops),
        // 0x87 (OPEN_FORGE — buffer position manipulations),
        // 0xBB (does NOT exist in server — safe to skip 0 bytes),
        // 0xC7 (CYCLOPEDIA_HOUSE_LIST — house state branches),
        // 0xC8 (OUTFIT_WINDOW — deeply nested outfit/mount/familiar loops),
        // 0xD7 (BESTIARY_MONSTER_DATA — multi-level conditionals with loot/element loops),
        // 0xDA (CYCLOPEDIA_CHARACTER — 10+ sub-type variants),
        // 0xE8 (PREY_DATA — 6 state branches with outfit conditionals),
        // 0xEB (IMBUEMENT_WINDOW — type-dependent with item/imbuement loops),
        // 0xF8 (MARKET_DETAIL — 20+ conditional property blocks),
        // 0xF9 (MARKET_BROWSE — 3 sub-variants with oldProtocol branches)
        0x4B | 0x5B | 0x5F |
        0x86 | 0x87 |
        0xC7 | 0xC8 |
        0xD7 | 0xDA | 0xE8 |
        0xEB | 0xF8 | 0xF9 => false,

        // 0xBB does not exist in the server — treat as 0-byte opcode
        0xBB => true,

        // Unknown opcode
        _ => false,
    }
}

// =============================================================================
// Helper functions
// =============================================================================

#[inline]
fn skip(msg: &mut InputMessage, n: usize) -> bool {
    if msg.remaining() >= n {
        msg.skip(n);
        true
    } else {
        false
    }
}

fn skip_string(msg: &mut InputMessage) -> bool {
    if msg.remaining() < 2 {
        return false;
    }
    let len = msg.get_u16() as usize;
    skip(msg, len)
}

fn skip_outfit(msg: &mut InputMessage) -> bool {
    if msg.remaining() < 2 {
        return false;
    }
    let look_type = msg.get_u16();
    if look_type != 0 {
        skip(msg, 5) // head, body, legs, feet, addons
    } else {
        skip(msg, 2) // lookTypeEx
    }
}

fn skip_mount(msg: &mut InputMessage) -> bool {
    if msg.remaining() < 2 {
        return false;
    }
    let mount = msg.get_u16();
    if mount != 0 {
        skip(msg, 4) // head, body, legs, feet
    } else {
        true
    }
}

fn skip_creature_icons(msg: &mut InputMessage) -> bool {
    if msg.remaining() < 1 {
        return false;
    }
    let count = msg.get_u8() as usize;
    skip(msg, count * 4) // each: u8 + u8 + u16
}

/// Skip a full unknown creature (0x61) in tile data.
pub fn skip_unknown_creature(msg: &mut InputMessage) -> bool {
    if msg.remaining() < 10 {
        return false;
    }
    skip(msg, 4); // remove
    skip(msg, 4); // creatureId
    let ct = msg.get_u8();
    if ct == 3 || ct == 4 {
        skip(msg, 4);
    } // masterId
    skip_string(msg); // name
    if !skip(msg, 2) {
        return false;
    } // health + direction
    if !skip_outfit(msg) {
        return false;
    }
    if !skip_mount(msg) {
        return false;
    }
    if !skip(msg, 4) {
        return false;
    } // light + color + speed(u8+u8+u16)
    if !skip_creature_icons(msg) {
        return false;
    }
    if msg.remaining() < 3 {
        return false;
    }
    skip(msg, 3); // skull + shield + emblem
    if msg.remaining() < 1 {
        return false;
    }
    let ct2 = msg.get_u8();
    if ct2 == 0 {
        skip(msg, 1);
    } // vocationId
    if ct2 == 3 || ct2 == 4 {
        skip(msg, 4);
    } // masterId
    skip(msg, 3); // speech + mark + inspection
    skip(msg, 1) // walkthrough
}

/// Skip a known/outdated creature (0x62) in tile data.
pub fn skip_outdated_creature(msg: &mut InputMessage) -> bool {
    if msg.remaining() < 6 {
        return false;
    }
    skip(msg, 4); // creatureId
    skip(msg, 2); // health + direction
    if !skip_outfit(msg) {
        return false;
    }
    if !skip_mount(msg) {
        return false;
    }
    if !skip(msg, 4) {
        return false;
    } // light + color + speed
    if !skip_creature_icons(msg) {
        return false;
    }
    if msg.remaining() < 2 {
        return false;
    }
    skip(msg, 2); // skull + shield
    if msg.remaining() < 1 {
        return false;
    }
    let ct2 = msg.get_u8();
    if ct2 == 0 {
        skip(msg, 1);
    }
    if ct2 == 3 || ct2 == 4 {
        skip(msg, 4);
    }
    skip(msg, 3); // speech + mark + inspection
    skip(msg, 1) // walkthrough
}

/// Skip a creature direction update (0x63) in tile data.
pub fn skip_creature_turn(msg: &mut InputMessage) -> bool {
    skip(msg, 4 + 1 + 1) // creatureId + direction + walkthrough
}

/// Skip unknown creature data AFTER removeId and creatureId have already been read.
/// Used by bot.rs 0x6A handler which reads the IDs itself.
pub fn skip_unknown_creature_after_id(msg: &mut InputMessage, db: &ItemDatabase) -> bool {
    if msg.remaining() < 1 {
        return false;
    }
    let ct = msg.get_u8();
    skip_unknown_creature_after_type(msg, db, ct)
}

/// Skip unknown creature data AFTER removeId, creatureId AND creatureType have been read.
pub fn skip_unknown_creature_after_type(
    msg: &mut InputMessage,
    _db: &ItemDatabase,
    ct: u8,
) -> bool {
    if (ct == 3 || ct == 4) && !skip(msg, 4) {
        return false;
    }
    skip_string(msg);
    if !skip(msg, 2) {
        return false;
    }
    if !skip_outfit(msg) {
        return false;
    }
    if !skip_mount(msg) {
        return false;
    }
    if !skip(msg, 4) {
        return false;
    }
    if !skip_creature_icons(msg) {
        return false;
    }
    if msg.remaining() < 3 {
        return false;
    }
    skip(msg, 3);
    if msg.remaining() < 1 {
        return false;
    }
    let ct2 = msg.get_u8();
    if ct2 == 0 {
        skip(msg, 1);
    }
    if ct2 == 3 || ct2 == 4 {
        skip(msg, 4);
    }
    skip(msg, 3);
    skip(msg, 1)
}

/// Skip outdated creature data AFTER creatureId has already been read.
pub fn skip_outdated_creature_after_id(msg: &mut InputMessage) -> bool {
    if !skip(msg, 2) {
        return false;
    } // health + direction
    if !skip_outfit(msg) {
        return false;
    }
    if !skip_mount(msg) {
        return false;
    }
    if !skip(msg, 4) {
        return false;
    } // light + color + speed
    if !skip_creature_icons(msg) {
        return false;
    }
    if msg.remaining() < 2 {
        return false;
    }
    skip(msg, 2); // skull + shield
    if msg.remaining() < 1 {
        return false;
    }
    let ct2 = msg.get_u8();
    if ct2 == 0 {
        skip(msg, 1);
    }
    if ct2 == 3 || ct2 == 4 {
        skip(msg, 4);
    }
    skip(msg, 3); // speech + mark + inspection
    skip(msg, 1) // walkthrough
}

/// Skip a thing (item or creature) in tile data.
pub fn skip_thing(msg: &mut InputMessage, db: &ItemDatabase) -> bool {
    if msg.remaining() < 2 {
        return false;
    }
    let thing_id = msg.get_u16();
    match thing_id {
        0x61 => skip_unknown_creature(msg),
        0x62 => skip_outdated_creature(msg),
        0x63 => skip_creature_turn(msg),
        item_id => skip_item_attributes(msg, db, item_id),
    }
}

/// Skip item attributes based on ItemDatabase flags.
pub fn skip_item_attributes(msg: &mut InputMessage, db: &ItemDatabase, item_id: u16) -> bool {
    let info = db.get(item_id);
    if info.stackable && !skip(msg, 1) {
        return false;
    }
    if info.fluid && !skip(msg, 1) {
        return false;
    }
    if info.container {
        if msg.remaining() < 1 {
            return false;
        }
        let ct = msg.get_u8();
        let extra = match ct {
            1 | 2 | 8 => 4,
            3 | 9 => 8,
            10 => 8,
            11 => 12,
            _ => 0,
        };
        if !skip(msg, extra) {
            return false;
        }
    }
    if info.podium {
        if !skip_outfit(msg) {
            return false;
        }
        if !skip_mount(msg) {
            return false;
        }
        if !skip(msg, 2) {
            return false;
        } // direction + visibility
    }
    if info.upgrade_class > 0 && !skip(msg, 1) {
        return false;
    }
    if info.has_timer && !skip(msg, 5) {
        return false;
    }
    if info.wear_out && !skip(msg, 5) {
        return false;
    }
    if info.deco_kit && !skip(msg, 2) {
        return false;
    }
    true
}

/// Skip a single tile description (items + creatures until 0xFF00+ marker).
pub fn skip_tile_description(msg: &mut InputMessage, db: &ItemDatabase) -> bool {
    for _ in 0..11 {
        if msg.remaining() < 2 {
            return false;
        }
        let peek = msg.peek_u16();
        if peek >= 0xFF00 {
            msg.get_u16(); // consume marker
            return true;
        }
        if !skip_thing(msg, db) {
            return false;
        }
    }
    // Consume end marker if present
    if msg.remaining() >= 2 && msg.peek_u16() >= 0xFF00 {
        msg.get_u16();
    }
    true
}
