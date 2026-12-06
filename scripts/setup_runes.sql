-- ============================================================================
-- setup_runes.sql — Add a third sub-backpack of runes to every Stress bot.
-- ============================================================================
-- Runs alongside `equip_bots.sql` (which already creates the main backpack
-- at pid=3 and HP/Mana sub-bps at pid=30/31). This adds a third sub-bp at
-- pid=32 (slot 2 of the main backpack) and fills it with 20×100 stackable
-- runes — 2000 charges total, enough to sustain ~2 hours of combat at the
-- 4s rune cooldown per bot.
--
-- Why this matters for stress testing:
--   The bot uses runes via 0x84 USE_ON_CREATURE which exercises
--   `Spells::getRuneSpellByName` on the server. Without this setup the
--   FALCON_OPTIMIZED_SPELLS_FIRST_CHAR_INDEX patch is only partially
--   covered (it indexes BOTH instant spells AND rune spells in PR #15).
--
-- Default rune: 3155 = sudden death rune. Override `@RUNE_ID` below for
-- avalanche (3175), ultimate healing (3198), heavy magic missile (3198),
-- great fireball (3174), etc.
--
-- IMPORTANT: Run with characters logged OUT or server stopped.
-- ============================================================================

SET @BACKPACK_ID = 2854;   -- Backpack
SET @RUNE_ID     = 3155;   -- Sudden Death rune (override here for other runes)
SET @STACK_SIZE  = 100;    -- Max stack per slot — runes stack in Canary

-- === Drop any pre-existing rune sub-bp at pid=32 to keep this script idempotent ===
DELETE pi FROM player_items pi
INNER JOIN players p ON pi.player_id = p.id
WHERE p.name LIKE 'Stress%' AND pi.pid IN (32);

-- === Drop the rune sub-bp itself (slot 2 of main bp) so we can re-create it ===
DELETE pi FROM player_items pi
INNER JOIN players p ON pi.player_id = p.id
WHERE p.name LIKE 'Stress%' AND pi.pid = 3 AND pi.sid = 2;

-- === Create rune sub-backpack (slot 2 of main backpack at pid=3) ===
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, 3, 2, @BACKPACK_ID, 1, '' FROM players p WHERE p.name LIKE 'Stress%';

-- === 2000 runes (20 stacks × 100) inside rune sub-bp at pid=32 ===
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, 32, 0,  @RUNE_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 32, 1,  @RUNE_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 32, 2,  @RUNE_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 32, 3,  @RUNE_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 32, 4,  @RUNE_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 32, 5,  @RUNE_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 32, 6,  @RUNE_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 32, 7,  @RUNE_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 32, 8,  @RUNE_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 32, 9,  @RUNE_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 32, 10, @RUNE_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 32, 11, @RUNE_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 32, 12, @RUNE_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 32, 13, @RUNE_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 32, 14, @RUNE_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 32, 15, @RUNE_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 32, 16, @RUNE_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 32, 17, @RUNE_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 32, 18, @RUNE_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 32, 19, @RUNE_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%';

-- === Verify first bot ===
SELECT p.name,
  CASE pi.pid
    WHEN 0  THEN CONCAT('slot ', pi.sid)
    WHEN 3  THEN CONCAT('main-bp slot ', pi.sid)
    WHEN 30 THEN CONCAT('hp-bp slot ', pi.sid)
    WHEN 31 THEN CONCAT('mana-bp slot ', pi.sid)
    WHEN 32 THEN CONCAT('rune-bp slot ', pi.sid)
  END as location,
  pi.itemtype, pi.count
FROM player_items pi
INNER JOIN players p ON pi.player_id = p.id
WHERE p.name = 'StressBot 1' AND pi.pid IN (3, 32)
ORDER BY pi.pid, pi.sid;
