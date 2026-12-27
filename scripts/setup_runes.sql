-- ============================================================================
-- setup_runes.sql — Add a third sub-backpack of runes to every Stress bot.
-- ============================================================================
-- Runs after `equip_bots.sql` (which creates the main backpack and the HP/Mana
-- sub-bps). Adds a third sub-bp (sid=400) with 20×100 stackable runes — 2000
-- charges total, enough to sustain ~2 hours of combat at the 4s rune cooldown
-- per bot. See equip_bots.sql for the Crystal Server container model.
--
-- Why this matters for stress testing:
--   The bot uses runes via 0x84 USE_ON_CREATURE which exercises
--   `Spells::getRuneSpellByName` on the server, a lookup that plain spell
--   casting never reaches.
--
-- Default rune: 3155 = sudden death rune. Override `@RUNE_ID` below for
-- avalanche (3161), ultimate healing (3160), heavy magic missile (3198),
-- great fireball (3191), etc.
--
-- To refill after the bots have played, run equip_bots.sql first: the server
-- renumbers `sid` on save, so the old rune sub-bp is no longer at sid=400.
--
-- IMPORTANT: Run with characters logged OUT or server stopped.
-- ============================================================================

SET @BACKPACK_ID = 2854;   -- Backpack
SET @RUNE_ID     = 3155;   -- Sudden Death rune (override here for other runes)
SET @STACK_SIZE  = 100;    -- Max stack per slot — runes stack in Crystal Server

-- === Drop any pre-existing rune sub-bp to keep this script idempotent ===
DELETE pi FROM player_items pi
INNER JOIN players p ON pi.player_id = p.id
WHERE p.name LIKE 'Stress%' AND (pi.pid = 400 OR pi.sid = 400);

-- === Create rune sub-backpack inside the main backpack (slot 3) ===
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, bp.sid, 400, @BACKPACK_ID, 1, ''
FROM players p
INNER JOIN player_items bp ON bp.player_id = p.id AND bp.pid = 3
WHERE p.name LIKE 'Stress%';

-- === 2000 runes (20 stacks × 100) inside the rune sub-bp ===
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, 400, 401 + n.num, @RUNE_ID, @STACK_SIZE, ''
FROM players p
CROSS JOIN (
    SELECT 0 AS num UNION SELECT 1 UNION SELECT 2 UNION SELECT 3 UNION SELECT 4
    UNION SELECT 5 UNION SELECT 6 UNION SELECT 7 UNION SELECT 8 UNION SELECT 9
    UNION SELECT 10 UNION SELECT 11 UNION SELECT 12 UNION SELECT 13 UNION SELECT 14
    UNION SELECT 15 UNION SELECT 16 UNION SELECT 17 UNION SELECT 18 UNION SELECT 19
) n
WHERE p.name LIKE 'Stress%';

-- === Verify first bot ===
SELECT p.name,
  IF(pi.pid = 400, 'rune-bp', 'main backpack') as location,
  pi.sid, pi.itemtype, pi.count
FROM player_items pi
INNER JOIN players p ON pi.player_id = p.id
WHERE p.name = 'StressBot 1' AND (pi.pid = 400 OR pi.sid = 400)
ORDER BY pi.sid;
