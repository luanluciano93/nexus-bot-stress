//! Complete server opcode skip table for the Tibia 15.30 protocol.
//! Follows Crystal Server's `src/server/network/protocol/protocolgame.cpp`
//! (<https://github.com/zimbadev/crystalserver>) — enables the parser to advance past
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
        0x1B | // MULTI_OFFLINE_TRAINING_DIALOG
        0x1D | // PING_BACK
        0x1E | // PING
        0x7C | // CLOSE_NPC_TRADE
        0x7F | // CLOSE_TRADE
        0x89 | // CLOSE_FORGE_WINDOW
        0x9A | // CLOSE_DEPOT_SEARCH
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
        0x5C => skip(msg, 7),  // WEAPON_PROFICIENCY_EXP: u16 itemId + u32 exp + u8
        0x5E => skip(msg, 11), // PASSIVE_COOLDOWN: u8 id + u8 enum + u32 + u32 + u8 decreasing
        0x63 => skip(msg, 5),  // SEND_CLIENT_CHECK: u32 + u8
        0x6F => skip(msg, 1),  // CLOSE_CONTAINER: u8
        0x79 => skip(msg, 1),  // DELETE_INVENTORY: u8
        0x82 => skip(msg, 2),  // WORLD_LIGHT: u8 + u8
        0x85 => skip(msg, 3),  // START_STOP_MUSIC: u8 + u16
        0x8D => skip(msg, 6),  // CREATURE_LIGHT: u32 + u8 + u8
        0x8F => skip(msg, 8),  // CREATURE_SPEED: u32 + u16 + u16
        0x90 => skip(msg, 5),  // CREATURE_SKULL: u32 + u8
        0x91 => skip(msg, 5),  // CREATURE_SHIELD: u32 + u8
        0x92 => skip(msg, 5),  // CREATURE_WALKTHROUGH: u32 + u8
        0x93 => skip(msg, 6),  // CREATURE_SQUARE: u32 + u8 + u8
        0x98 => skip(msg, 5),  // GAME_NEWS: u32 + u8
        0x9C => skip(msg, 3),  // BLESSINGS: u16 + u8
        0x9D => skip(msg, 4),  // PRESET: u32
        0xA2 => skip(msg, 9),  // PLAYER_FLAGS: u64 + u8
        0xA3 => skip(msg, 8),  // CANCEL_ATTACK: u32 + u32
        0xA4 => skip(msg, 6),  // SPELL_DELAY: u16 + u32
        0xA5 => skip(msg, 5),  // SPELL_GROUP_DELAY: u8 + u32
        0xA6 => skip(msg, 4),  // MULTI_USE_DELAY: u32
        0xA7 => skip(msg, 4),  // FIGHT_MODES: 4× u8
        0xA8 => skip(msg, 1),  // STORE_DEEP_LINK: u8
        0xAF => skip(msg, 16), // EXPERIENCE_TRACKER: u64 + u64
        0xB3 => skip(msg, 2),  // CLOSE_PRIVATE: u16
        0xB5 => skip(msg, 1),  // CANCEL_WALK: u8
        0xB6 => skip(msg, 2),  // WALK_WAIT: u16
        0xB7 => skip(msg, 7),  // UNJUSTIFIED_STATS: 7× u8
        0xB8 => skip(msg, 1),  // PVP_SITUATIONS: u8
        0xC5 => skip(msg, 2),  // GEM_ATELIER_GEM_REVEALED: u16 gemIndex
        0xCE => skip(msg, 2),  // UPDATE_SUPPLY_TRACKER: u16
        0xD3 => skip(msg, 5),  // VIP_STATE: u32 + u8
        0xD9 => skip(msg, 2),  // BESTIARY_ENTRY_CHANGED: u16
        0xDB => skip(msg, 8),  // HIRELING_NAME_CHANGE: u32 + u32
        0xDC => skip(msg, 1),  // TUTORIAL: u8
        0xDE => skip(msg, 1),  // DAILY_REWARD_COLLECTION_STATE: u8
        0xE1 => skip(msg, 4),  // REQUEST_PURCHASE_DATA: u32
        // RESOURCE_BALANCE: u8 resourceType + u32 or u64 depending on type.
        // Charm (0x1E-0x21) and task-board (0x56/0x57) balances are u32, the rest
        // (bank, money, prey cards, forge, ...) are u64.
        0xEE => {
            if msg.remaining() < 1 { return false; }
            match msg.get_u8() {
                0x1E..=0x21 | 0x56 | 0x57 => skip(msg, 4),
                _ => skip(msg, 8),
            }
        }
        0xEF => skip(msg, 2),  // TIBIA_TIME: u8 hour + u8 minute
        0xF2 => skip(msg, 1),  // COIN_BALANCE_UPDATING: u8

        // =====================================================================
        // String-only opcodes
        // =====================================================================
        0x11 | // UPDATE_NEEDED: string
        0x14 | // LOGIN_ERROR: string
        0x15 | // LOGIN_ADVICE: string
        0xAD | // OPEN_PRIVATE_CHANNEL: string
        0xAE | // RULE_VIOLATION_CHANNEL: string
        0xB0   // RULE_VIOLATION_CANCEL: string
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

        // REMOVE_MAGIC_EFFECT: position + u16 effectId
        0x84 => skip(msg, 5 + 2),

        // TEXT_FOR_REPORT: u32 textId + string text + string author
        0x81 => skip(msg, 4) && skip_string(msg) && skip_string(msg),

        // CHANNEL_EVENT: u16 channelId + string playerName + u8 event
        0xF3 => skip(msg, 2) && skip_string(msg) && skip(msg, 1),

        // RESTING_AREA_STATE: u8 + u8 + string
        0xA9 => { skip(msg, 2); skip_string(msg) }

        // UPDATE_LOOT_TRACKER: item + string
        0xCF => skip_thing(msg, db) && skip_string(msg),

        // STORE_ERROR / SEND_ERROR: u8 + string
        0xE0 | 0xED => { skip(msg, 1); skip_string(msg) }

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
            if msg.get_u8() == CREATURE_TYPE_OWN_SUMMON { return skip(msg, 4); }
            true
        }

        // =====================================================================
        // Count + loop opcodes
        // =====================================================================

        // GM_ACTIONS: 32× u8 (protocol 15.30)
        0x0B => skip(msg, 32),

        // NPC_DIALOG_OPTIONS: u8 + u8 conversationId; 0 = closed (one more u8),
        // otherwise u32 npcId + u8 count × (u8 + string)
        0x1C => {
            if msg.remaining() < 3 { return false; }
            msg.get_u8();
            if msg.get_u8() == 0 { return skip(msg, 1); }
            if !skip(msg, 4) || msg.remaining() < 1 { return false; }
            let count = msg.get_u8();
            (0..count).all(|_| skip(msg, 1) && skip_string(msg))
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

        // IMBUEMENT_DURATIONS: u8 count × (u8 slot + item + u8 slots ×
        //   (u8 hasImbuement [+ string name + u16 icon + u32 duration + u8 decaying]))
        0x5D => {
            if msg.remaining() < 1 { return false; }
            let count = msg.get_u8();
            for _ in 0..count {
                if !skip(msg, 1) || !skip_thing(msg, db) || msg.remaining() < 1 { return false; }
                let slots = msg.get_u8();
                for _ in 0..slots {
                    if msg.remaining() < 1 { return false; }
                    if msg.get_u8() == 1 && !(skip_string(msg) && skip(msg, 2 + 4 + 1)) {
                        return false;
                    }
                }
            }
            true
        }

        // SPELL_DATA_MODIFICATION: u16 count × (u16 spellId + u8 + u32)
        0x60 => {
            if msg.remaining() < 2 { return false; }
            let count = msg.get_u16() as usize;
            skip(msg, count * 7)
        }

        // DEPOT_ITEMS: u16 count × (u16 itemId + optional u8 tier + u16 count)
        0x94 => {
            if msg.remaining() < 2 { return false; }
            let count = msg.get_u16();
            for _ in 0..count {
                if msg.remaining() < 2 { return false; }
                let item_id = msg.get_u16();
                if db.get(item_id).upgrade_class > 0 && !skip(msg, 1) { return false; }
                if !skip(msg, 2) { return false; }
            }
            true
        }

        // TASK_HUNTING_BASE_DATA: u16 count × u16 raceId
        0xBA => {
            if msg.remaining() < 2 { return false; }
            let count = msg.get_u16() as usize;
            skip(msg, count * 2)
        }

        // WEAPON_PROFICIENCY_RESHAPE_OFFERS: u16 itemId + u8 + u8 + u8 count × 3 bytes
        0xBB => {
            if !skip(msg, 2 + 1 + 1) || msg.remaining() < 1 { return false; }
            let count = msg.get_u8() as usize;
            skip(msg, count * 3)
        }

        // MONK_STATUS / STANCES: u8 sub-channel
        //   0 (harmony) and 1 (serene): u8; 2 (active stances): u8 count × u16 spellId
        0xC1 => {
            if msg.remaining() < 2 { return false; }
            match msg.get_u8() {
                0 | 1 => skip(msg, 1),
                2 => {
                    let count = msg.get_u8() as usize;
                    skip(msg, count * 2)
                }
                _ => false,
            }
        }

        // EXIVA_RESTRICTIONS: 6× u8 + 4 name lists (players added/removed, guilds
        // added/removed), each u16 count × string.
        // Crystal may send this *before* 0x17 (LOGIN_SUCCESS): stopping here would
        // lose the player id and the first map.
        0xCA => skip(msg, 6) && (0..4).all(|_| skip_string_list(msg)),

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

        // CHANGE_IN_CONTAINER: u8 containerId + u16 slot + item
        0x71 => skip(msg, 3) && skip_thing(msg, db),

        // DELETE_IN_CONTAINER: u8 containerId + u16 slot + (item that took its place, or u16 0)
        0x72 => {
            if !skip(msg, 3) || msg.remaining() < 2 { return false; }
            if msg.peek_u16() == 0 { return skip(msg, 2); }
            skip_thing(msg, db)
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
        // Commands: 0x01=delta(u8), 0x02=delay(u16), 0x03=effect(u16+u8),
        //   0x04=distance(u16+u8+u8+u8), 0x05=dist_reversed(same),
        //   0x06=main sound(u8+u16), 0x07=secondary sound(u8+u8+u16)
        0x83 => {
            skip(msg, 5); // position
            loop {
                if msg.remaining() < 1 { return false; }
                let cmd = msg.get_u8();
                match cmd {
                    0x00 => break, // MAGIC_EFFECTS_END_LOOP
                    0x01 => { if !skip(msg, 1) { return false; } } // delta: u8
                    0x02 => { if !skip(msg, 2) { return false; } } // delay: u16
                    0x03 | 0x06 => { if !skip(msg, 3) { return false; } } // effect: u16 type + u8 source | sound: u8 source + u16 id
                    0x07 => { if !skip(msg, 4) { return false; } } // sound: u8 type + u8 source + u16 id
                    0x04 | 0x05 => { if !skip(msg, 5) { return false; } } // distance: u16 type + u8 dx + u8 dy + u8 source
                    _ => return false, // unknown command
                }
            }
            true
        }

        // OPEN_CONTAINER (0x6E): u8 cid + item + string name + u8 capacity +
        //   u8 hasParent + u8 depotSearch + u8 unlocked + u8 pagination +
        //   u16 totalSize + u16 firstIndex + u8 itemCount + items... +
        //   u8 category + u8 categoryCount × (u8 + string) + u8 movable + u8 holding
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
            if !skip(msg, 1) || msg.remaining() < 1 { return false; } // selected category
            let category_count = msg.get_u8();
            for _ in 0..category_count {
                if !skip(msg, 1) || !skip_string(msg) { return false; }
            }
            skip(msg, 2) // movable + holding player
        }

        // CREATURE_UPDATE (0x8B): u32 creatureId + u8 updateType + type-specific data
        0x8B => {
            if msg.remaining() < 5 { return false; }
            skip(msg, 4); // creatureId
            match msg.get_u8() {
                0 => skip_thing(msg, db),         // full creature (0x61/0x62, as in tiles)
                11..=13 => skip(msg, 1),          // mana percent | show status | vocation
                14 => skip_creature_icons(msg),   // icon list
                _ => false,
            }
        }

        // CREATURE_HEALTH (0x8C): u32 creatureId + u8 healthPercent
        0x8C => skip(msg, 5),

        // EDIT_TEXT (0x96): u32 windowId + item + u16 maxLen +
        //   string text + string author + u8 + string date
        0x96 => {
            if !skip(msg, 4) { return false; } // windowId
            if !skip_thing(msg, db) { return false; } // item
            if !skip(msg, 2) { return false; } // maxLen
            if !skip_string(msg) { return false; } // text
            if !skip_string(msg) { return false; } // author
            if !skip(msg, 1) { return false; }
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

        // CREATE_PRIVATE_CHANNEL (0xB2): u16 channelId + string name +
        //   u16 invitedCount × string + u16 excludedCount × string
        0xB2 => {
            skip(msg, 2) && skip_string(msg) && skip_string_list(msg) && skip_string_list(msg)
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

        // CYCLOPEDIA_MAP_DATA (0xDD): u8 sub-type + data
        0xDD => {
            if msg.remaining() < 1 { return false; }
            match msg.get_u8() {
                // MINIMAP_MARKER: position(5) + u8 type + string description
                0 => skip(msg, 5 + 1) && skip_string(msg),
                // DISCOVERY_DATA: u16 count × 4 bytes + 2 lists of u16 count × u16
                1 => [4, 2, 2].into_iter().all(|entry| {
                    if msg.remaining() < 2 { return false; }
                    let count = msg.get_u16() as usize;
                    skip(msg, count * entry)
                }),
                // u16 + u8 + u8 + u8 count × 6 bytes
                5 => {
                    if !skip(msg, 2 + 1 + 1) || msg.remaining() < 1 { return false; }
                    let count = msg.get_u8() as usize;
                    skip(msg, count * 6)
                }
                // DONATIONS: u64 goal + u8 count × (u16 area + u8 improved + u64 donated)
                9 => {
                    if !skip(msg, 8) || msg.remaining() < 1 { return false; }
                    let count = msg.get_u8() as usize;
                    skip(msg, count * 11)
                }
                // SET_CURRENT_AREA | SET_EXPLORING_AREA: u16 areaId
                10 | 11 => skip(msg, 2),
                _ => false,
            }
        }

        // ADD_IN_CONTAINER (0x70): u8 containerId + u16 slot + thing
        0x70 => {
            if !skip(msg, 3) { return false; } // containerId + slot
            skip_thing(msg, db)
        }

        // =====================================================================
        // Newly cataloged opcodes (from server source analysis)
        // =====================================================================

        // BOSSTIARY_DATA (0x61): 18× u16 = 36 bytes fixed
        0x61 => skip(msg, 36),

        // BOSSTIARY_ENTRY_CHANGED (0xE6): u32 bossId
        0xE6 => skip(msg, 4),

        // PREY_TIME_LEFT (0xE7): u8 slotId + u16 timeLeft
        0xE7 => skip(msg, 3),

        // PREY_PRICES (0xE9): u32 rerollPrice + u8 bonusReroll + u8 listPrice
        0xE9 => skip(msg, 6),

        // UPDATE_IMPACT_TRACKER (0xCC): u8 type + u32 amount + type-specific data
        0xCC => {
            if msg.remaining() < 1 { return false; }
            match msg.get_u8() {
                0 => skip(msg, 4),                             // heal
                1 => skip(msg, 4 + 1),                         // damage dealt: + u8 element
                2 => skip(msg, 4 + 1) && skip_string(msg),     // damage received: + target name
                _ => false,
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

        // BESTIARY_SEARCH (0xD6): string text + u16 count × (u16 raceId + u8 leader +
        //   u8 progress [+ u8 occurrence + u8 if progress > 0] + u16 animusBonus) + u16
        0xD6 => {
            if !skip_string(msg) { return false; } // search text
            if msg.remaining() < 2 { return false; }
            let count = msg.get_u16();
            for _ in 0..count {
                if !skip(msg, 2 + 1) || msg.remaining() < 1 { return false; }
                let progress = msg.get_u8();
                if progress > 0 && !skip(msg, 2) { return false; }
                if !skip(msg, 2) { return false; }
            }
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

        // PLAYER_GOODS (0x7B): u16 count × (u16 itemId + u16 count)
        0x7B => {
            if msg.remaining() < 2 { return false; }
            let count = msg.get_u16() as usize;
            skip(msg, count * 4) // itemId(2) + count(2)
        }

        // WEAPON_PROFICIENCY_INFO (0xC4): u16 itemId + u32 exp + u8 count × (u8 + u8) +
        //   u8 modifiedCount × (u8 level + u8 position + u16 perkType + u8 value)
        0xC4 => {
            if !skip(msg, 6) { return false; } // itemId + experience
            if msg.remaining() < 1 { return false; }
            let count = msg.get_u8() as usize;
            if !skip(msg, count * 2) { return false; } // level + position per perk
            if msg.remaining() < 1 { return false; }
            let modified = msg.get_u8() as usize;
            skip(msg, modified * 5)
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

        // These opcodes should never be sent to bots or are client-to-server only:
        // 0xD0 (unused), 0xF0/0xF1/0xF4 (client requests), 0xFB-0xFE (store)
        0xD0 | 0xF0 | 0xF1 | 0xF4 |
        0xFB | 0xFC | 0xFD | 0xFE => true, // Should never arrive; skip gracefully

        // SCREENSHOT_BANNER (0x75): u8 subType + type-specific data
        0x75 => {
            if msg.remaining() < 1 { return false; }
            match msg.get_u8() {
                1 => skip(msg, 1),                                          // BANNER_INFO: u8
                2 | 3 => skip_string(msg),                                  // ACHIEVEMENT | TITLE: string
                4 | 11 | 12 => skip(msg, 2),                                // LEVEL | BOUNTY_TASK | WEEKLY_TASK: u16
                5 => skip(msg, 3),                                          // SKILL: u8+u16
                6 | 7 => skip(msg, 3),                                      // BESTIARY/BOSSTIARY_PROGRESS: u16+u8
                8 => skip_string(msg) && skip(msg, 1),                      // QUEST: string+u8
                9 => skip(msg, 2) && skip_string(msg) && skip(msg, 1),      // COSMETIC: u16+string+u8
                10 => skip(msg, 2) && skip_string(msg),                     // PROFICIENCY: u16+string
                13 => skip(msg, 4),                                         // SPELL: u32
                14 => skip(msg, 2 + 4),                                     // LEADER_MONSTER: u16+u32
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
            if msg.remaining() < 1 { return false; }
            if msg.get_u8() == 1 { return true; } // no data available
            if msg.remaining() < 1 { return false; }
            let world_count = msg.get_u8();
            for _ in 0..world_count {
                if !skip_string(msg) { return false; } // world name
            }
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

        // BESTIARY_CHARMS (0xD8): u64 resetCost + u8 charmCount × (u8 id + u8 tier +
        //   u8 hasRace [+ u16 raceId + u32 removeCost]) + u8 slots +
        //   u16 raceCount × (u16 raceId + u8 + u8 flag [+ u8])
        0xD8 => {
            if !skip(msg, 8) { return false; } // resetCost u64
            if msg.remaining() < 1 { return false; }
            let charm_count = msg.get_u8();
            for _ in 0..charm_count {
                if msg.remaining() < 3 { return false; }
                skip(msg, 2); // charm id + tier
                if msg.get_u8() == 1 && !skip(msg, 2 + 4) { return false; }
            }
            if !skip(msg, 1) { return false; } // available slots
            if msg.remaining() < 2 { return false; }
            let race_count = msg.get_u16();
            for _ in 0..race_count {
                if msg.remaining() < 4 { return false; }
                skip(msg, 3);
                if msg.get_u8() == 1 && !skip(msg, 1) { return false; }
            }
            true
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
        // 0xC7 (CYCLOPEDIA_HOUSE_LIST — house state branches),
        // 0xC8 (OUTFIT_WINDOW — deeply nested outfit/mount/familiar loops),
        // 0xD7 (BESTIARY_MONSTER_DATA — multi-level conditionals with loot/element loops),
        // 0xDA (CYCLOPEDIA_CHARACTER — 10+ sub-type variants),
        // 0xE8 (PREY_DATA — 6 state branches with outfit conditionals),
        // 0xE2/0xE4/0xE5 (DAILY_REWARD — reward lists per day),
        // 0xEB (IMBUEMENT_WINDOW — type-dependent with item/imbuement loops),
        // 0xF8 (MARKET_DETAIL — 20+ conditional property blocks),
        // 0xF9 (MARKET_BROWSE — 3 sub-variants with oldProtocol branches)
        0x4B | 0x5B | 0x5F |
        0x86 | 0x87 |
        0xC7 | 0xC8 |
        0xD7 | 0xDA | 0xE8 |
        0xE2 | 0xE4 | 0xE5 |
        0xEB | 0xF8 | 0xF9 => false,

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

/// List of u16 count × string.
fn skip_string_list(msg: &mut InputMessage) -> bool {
    if msg.remaining() < 2 {
        return false;
    }
    let count = msg.get_u16();
    (0..count).all(|_| skip_string(msg))
}

/// The only creature type followed by a `u32 masterId` on the wire
/// (`CREATURETYPE_SUMMON_PLAYER` in Crystal Server).
pub const CREATURE_TYPE_OWN_SUMMON: u8 = 3;

/// Bytes per creature icon: u8 icon + u8 category + u16 count + u8 (added in 15.25).
pub const CREATURE_ICON_SIZE: usize = 5;

fn skip_creature_icons(msg: &mut InputMessage) -> bool {
    if msg.remaining() < 1 {
        return false;
    }
    let count = msg.get_u8() as usize;
    skip(msg, count * CREATURE_ICON_SIZE)
}

/// Skip a full unknown creature (0x61) in tile data.
pub fn skip_unknown_creature(msg: &mut InputMessage, db: &ItemDatabase) -> bool {
    // removeId + creatureId
    skip(msg, 4 + 4) && skip_unknown_creature_after_id(msg, db)
}

/// Skip a known/outdated creature (0x62) in tile data.
pub fn skip_outdated_creature(msg: &mut InputMessage) -> bool {
    // creatureId
    skip(msg, 4) && skip_outdated_creature_after_id(msg)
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
    if ct == CREATURE_TYPE_OWN_SUMMON && !skip(msg, 4) {
        return false;
    } // masterId
    skip_string(msg) && skip_creature_body(msg, 3) // name; skull + shield + emblem
}

/// Skip outdated creature data AFTER creatureId has already been read.
pub fn skip_outdated_creature_after_id(msg: &mut InputMessage) -> bool {
    skip_creature_body(msg, 2) // skull + shield (no guild emblem)
}

/// Skip the part shared by 0x61 and 0x62, from the health percent to the end.
/// `marks` is the size of the skull/shield/emblem run, the only difference between them.
fn skip_creature_body(msg: &mut InputMessage, marks: usize) -> bool {
    let ok = skip(msg, 2) // health + direction
        && skip_outfit(msg)
        && skip_mount(msg)
        && skip(msg, 4) // light + color + speed(u8+u8+u16)
        && skip_creature_icons(msg)
        && skip_creature_icons(msg) // second icon list (since 15.25)
        && skip(msg, marks);
    if !ok || msg.remaining() < 1 {
        return false;
    }
    let extra = match msg.get_u8() {
        0 => 1,                        // player: vocationId
        CREATURE_TYPE_OWN_SUMMON => 4, // masterId
        _ => 0,
    };
    skip(msg, extra + 3 + 1) // speech + mark + inspection + walkthrough
}

/// Skip a thing (item or creature) in tile data.
pub fn skip_thing(msg: &mut InputMessage, db: &ItemDatabase) -> bool {
    if msg.remaining() < 2 {
        return false;
    }
    let thing_id = msg.get_u16();
    match thing_id {
        0x61 => skip_unknown_creature(msg, db),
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

#[cfg(test)]
mod tests {
    //! Packets are built field by field in the order Crystal Server writes them
    //! (`protocolgame.cpp`). Each one is followed by a sentinel: a skip that is one
    //! byte short or long would desynchronise every packet after it.

    use super::*;
    use crate::appearances::ItemInfo;
    use crate::network::message::OutputMessage;

    const PLAIN_ITEM: u16 = 100;
    const STACKABLE_ITEM: u16 = 101;
    const TIERED_ITEM: u16 = 102;

    fn db() -> ItemDatabase {
        ItemDatabase::from_items([
            (PLAIN_ITEM, ItemInfo::default()),
            (
                STACKABLE_ITEM,
                ItemInfo {
                    stackable: true,
                    ..Default::default()
                },
            ),
            (
                TIERED_ITEM,
                ItemInfo {
                    upgrade_class: 4,
                    ..Default::default()
                },
            ),
        ])
    }

    /// Build a payload from a compact list of fields.
    enum F {
        B(u8),
        W(u16),
        D(u32),
        Q(u64),
        S(&'static str),
        /// n zero bytes
        Z(usize),
    }
    use F::*;

    fn payload(fields: &[F]) -> Vec<u8> {
        let mut m = OutputMessage::new();
        for f in fields {
            match f {
                B(v) => m.add_u8(*v),
                W(v) => m.add_u16(*v),
                D(v) => m.add_u32(*v),
                Q(v) => m.add_bytes(&v.to_le_bytes()),
                S(v) => m.add_string(v),
                Z(n) => m.add_bytes(&vec![0; *n]),
            }
        }
        m.into_bytes()
    }

    #[track_caller]
    fn assert_skips(op: u8, fields: &[F]) {
        let body = payload(fields);
        let mut data = body.clone();
        data.extend_from_slice(&[0xAB; 8]);
        let mut msg = InputMessage::new(data);
        assert!(
            skip_server_opcode(op, &mut msg, &db()),
            "0x{op:02X} rejected"
        );
        assert_eq!(msg.remaining(), 8, "0x{op:02X} desynchronised");
    }

    /// Everything `AddCreature` writes from the health percent on.
    fn creature_tail(icons: u8, unknown: bool, ctype: u8) -> Vec<F> {
        let mut f = vec![B(100), B(2)]; // health + direction
        f.extend([W(128), Z(5), W(0)]); // outfit + no mount
        f.extend([B(0), B(0), W(117)]); // light + speed
        f.push(B(icons));
        for _ in 0..icons {
            f.extend([B(1), B(0), W(3), B(0)]);
        }
        f.push(B(0)); // second icon list
        f.extend([B(0), B(0)]); // skull + shield
        if unknown {
            f.push(B(0)); // emblem
        }
        f.push(B(ctype));
        match ctype {
            0 => f.push(B(4)),           // vocation
            3 => f.push(D(0x1000_0001)), // master
            _ => {}
        }
        f.extend([B(0), B(0xFF), B(0), B(1)]); // bubble + mark + inspection + walkthrough
        f
    }

    #[test]
    fn creatures_match_crystal_layout() {
        for ctype in 0..=5u8 {
            for icons in 0..=3u8 {
                // TILE_ADD_THING with a creature the client does not know yet
                let mut f = vec![Z(6), W(0x61), D(0), D(0x5000_0001), B(ctype)];
                if ctype == 3 {
                    f.push(D(0x1000_0001));
                }
                f.push(S("Dragon Lord"));
                f.extend(creature_tail(icons, true, ctype));
                assert_skips(0x6A, &f);

                // ... and one it already knows
                let mut f = vec![Z(6), W(0x62), D(0x5000_0001)];
                f.extend(creature_tail(icons, false, ctype));
                assert_skips(0x6A, &f);
            }
        }
    }

    #[test]
    fn creature_updates() {
        assert_skips(0x8B, &[D(7), B(11), B(50)]);
        assert_skips(0x8B, &[D(7), B(14), B(2), Z(10)]);
        let mut f = vec![D(7), B(0), W(0x62), D(7)];
        f.extend(creature_tail(1, false, 0));
        assert_skips(0x8B, &f);
        assert_skips(0x95, &[D(7), B(3), D(9)]);
        assert_skips(0x95, &[D(7), B(4)]);
    }

    #[test]
    fn exiva_restrictions_before_login_success() {
        assert_skips(
            0xCA,
            &[
                Z(6),
                W(2),
                S("Alice"),
                S("Bob"),
                W(0),
                W(1),
                S("Guild"),
                W(0),
            ],
        );
        assert_skips(0xCA, &[Z(6), W(0), W(0), W(0), W(0)]);
    }

    #[test]
    fn fixed_size_packets() {
        assert_skips(0x1B, &[]);
        assert_skips(0x9A, &[]);
        assert_skips(0x5C, &[W(3264), D(10), B(0)]);
        assert_skips(0x5E, &[B(1), B(0), D(1), D(2), B(0)]);
        assert_skips(0x84, &[Z(5), W(12)]);
        assert_skips(0xA3, &[D(0), D(1)]);
        assert_skips(0xC5, &[W(1)]);
        assert_skips(0xDB, &[D(1), D(2)]);
    }

    #[test]
    fn resource_balances() {
        for t in [0x00, 0x01, 0x0A, 0x14, 0x46] {
            assert_skips(0xEE, &[B(t), Q(1)]);
        }
        for t in [0x1E, 0x1F, 0x20, 0x21, 0x56, 0x57] {
            assert_skips(0xEE, &[B(t), D(1)]);
        }
    }

    #[test]
    fn combat_effects_and_stances() {
        assert_skips(
            0x83,
            &[
                Z(5),
                B(1),
                B(1),
                B(2),
                W(100),
                B(3),
                W(12),
                B(0),
                B(4),
                W(5),
                Z(3),
                B(6),
                B(1),
                W(2041),
                B(7),
                B(1),
                B(1),
                W(2042),
                B(0),
            ],
        );
        assert_skips(0xC1, &[B(0), B(3)]);
        assert_skips(0xC1, &[B(1), B(1)]);
        assert_skips(0xC1, &[B(2), B(2), W(10), W(11)]);
        assert_skips(0xCC, &[B(0), D(1)]);
        assert_skips(0xCC, &[B(1), D(1), B(2)]);
        assert_skips(0xCC, &[B(2), D(1), B(2), S("Rat")]);
    }

    #[test]
    fn containers_and_items() {
        let mut open = vec![
            B(0),
            W(PLAIN_ITEM),
            S("backpack"),
            B(20),
            B(0),
            B(0),
            B(1),
            B(0),
            W(2),
            W(0),
            B(2),
            W(STACKABLE_ITEM),
            B(100),
            W(TIERED_ITEM),
            B(1),
        ];
        open.extend([B(0), B(1), B(3), S("Potions"), B(1), B(0)]);
        assert_skips(0x6E, &open);
        assert_skips(0x71, &[B(0), W(3), W(STACKABLE_ITEM), B(99)]);
        assert_skips(0x72, &[B(0), W(3), W(0)]);
        assert_skips(0x72, &[B(0), W(3), W(STACKABLE_ITEM), B(5)]);
        assert_skips(0x7B, &[W(1), W(STACKABLE_ITEM), W(100)]);
        assert_skips(
            0x94,
            &[W(2), W(PLAIN_ITEM), W(1), W(TIERED_ITEM), B(2), W(1)],
        );
        assert_skips(0xCF, &[W(STACKABLE_ITEM), B(3), S("gold coin")]);
        assert_skips(
            0x5D,
            &[
                B(1),
                B(4),
                W(TIERED_ITEM),
                B(0),
                B(2),
                B(0),
                B(1),
                S("Powerful Void"),
                W(1),
                D(72000),
                B(1),
            ],
        );
        assert_skips(
            0x96,
            &[D(1), W(PLAIN_ITEM), W(100), S("text"), S("me"), B(0), S("")],
        );
    }

    #[test]
    fn dialogs_channels_and_cyclopedia() {
        assert_skips(0x1C, &[B(0), B(0), B(0)]);
        assert_skips(
            0x1C,
            &[
                B(0),
                B(1),
                D(0x8000_0001),
                B(2),
                B(0),
                S("hi"),
                B(1),
                S("bye"),
            ],
        );
        assert_skips(0x60, &[W(2), Z(14)]);
        assert_skips(0x81, &[D(1), S("text"), S("author")]);
        assert_skips(0xAE, &[S("x")]);
        assert_skips(0xB2, &[W(10), S("ch"), W(1), S("me"), W(0)]);
        assert_skips(0xED, &[B(1), S("error")]);
        assert_skips(0xF3, &[W(1), S("me"), B(0)]);
        assert_skips(0xB1, &[B(1)]);
        assert_skips(0xBA, &[W(2), W(1), W(2)]);
        assert_skips(0xBB, &[W(1), B(0), B(0), B(2), Z(6)]);
        assert_skips(0xC4, &[W(1), D(5), B(1), Z(2), B(1), Z(5)]);
        assert_skips(
            0xD6,
            &[
                S("Dragons"),
                W(2),
                W(34),
                B(0),
                B(0),
                W(0),
                W(39),
                B(0),
                B(2),
                Z(2),
                W(0),
                W(0),
            ],
        );
        assert_skips(
            0xD8,
            &[
                Q(1),
                B(2),
                B(0),
                B(0),
                B(0),
                B(1),
                B(1),
                B(1),
                W(34),
                D(100),
                B(2),
                W(2),
                W(34),
                B(0),
                B(0),
                W(39),
                B(0),
                B(1),
                B(2),
            ],
        );
        assert_skips(0xDD, &[B(0), Z(5), B(1), S("mark")]);
        assert_skips(0xDD, &[B(1), W(1), Z(4), W(2), Z(4), W(1), Z(2)]);
        assert_skips(0xDD, &[B(9), Q(1), B(2), Z(22)]);
        assert_skips(0xDD, &[B(10), W(3)]);
    }

    #[test]
    fn banners() {
        assert_skips(0x75, &[B(1), B(2)]);
        assert_skips(0x75, &[B(2), S("Achievement")]);
        assert_skips(0x75, &[B(4), W(100)]);
        assert_skips(0x75, &[B(5), B(1), W(80)]);
        assert_skips(0x75, &[B(9), W(1), S("Mount"), B(0)]);
        assert_skips(0x75, &[B(10), W(1), S("Sword")]);
        assert_skips(0x75, &[B(13), D(1)]);
        assert_skips(0x75, &[B(14), W(1), D(1)]);
    }

    #[test]
    fn truncated_packets_are_rejected_without_panicking() {
        for op in 0..=0xFFu8 {
            for len in 0..12 {
                let mut msg = InputMessage::new(vec![0xFF; len]);
                skip_server_opcode(op, &mut msg, &db());
            }
        }
    }
}
