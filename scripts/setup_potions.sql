-- ============================================================================
-- setup_potions.sql — Fill stress bot backpacks with potions
-- ============================================================================
-- Layout: backpack (slot 3) contains 2 sub-backpacks:
--   Sub-BP 1 (sid=0): 20 slots x 100 = 2000 Supreme Health Potions
--   Sub-BP 2 (sid=1): 20 slots x 100 = 2000 Strong Mana Potions
--
-- Canary container model:
--   Equipment backpack: pid=0, sid=3
--   Items inside backpack: pid=3, sid=0..N
--   Items inside sub-container at sid=0: pid=30 (3*10+0), sid=0..N
--   Items inside sub-container at sid=1: pid=31 (3*10+1), sid=0..N
--
-- IMPORTANT: Run with characters logged OUT or server stopped.
-- ============================================================================

SET @HP_POTION_ID    = 23375;  -- Supreme Health Potion (Knight level 1000)
SET @MANA_POTION_ID  = 237;    -- Strong Mana Potion (Knight level 1000)
SET @BACKPACK_ID     = 2854;   -- Backpack
SET @STACK_SIZE      = 100;    -- Max stack per slot

-- === Clean existing container items for stress bots ===
DELETE pi FROM player_items pi
INNER JOIN players p ON pi.player_id = p.id
WHERE p.name LIKE 'Stress%'
  AND pi.pid > 0;

-- === Sub-backpack 1 (HP potions) at slot 0 inside main backpack ===
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, 3, 0, @BACKPACK_ID, 1, '' FROM players p WHERE p.name LIKE 'Stress%';

-- === Sub-backpack 2 (Mana potions) at slot 1 inside main backpack ===
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, 3, 1, @BACKPACK_ID, 1, '' FROM players p WHERE p.name LIKE 'Stress%';

-- === 2000 Supreme Health Potions (20 stacks of 100 inside sub-BP at pid=30) ===
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, 30, 0, @HP_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 1, @HP_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 2, @HP_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 3, @HP_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 4, @HP_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 5, @HP_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 6, @HP_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 7, @HP_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 8, @HP_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 9, @HP_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 10, @HP_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 11, @HP_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 12, @HP_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 13, @HP_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 14, @HP_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 15, @HP_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 16, @HP_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 17, @HP_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 18, @HP_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 19, @HP_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%';

-- === 2000 Strong Mana Potions (20 stacks of 100 inside sub-BP at pid=31) ===
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, 31, 0, @MANA_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 1, @MANA_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 2, @MANA_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 3, @MANA_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 4, @MANA_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 5, @MANA_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 6, @MANA_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 7, @MANA_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 8, @MANA_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 9, @MANA_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 10, @MANA_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 11, @MANA_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 12, @MANA_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 13, @MANA_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 14, @MANA_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 15, @MANA_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 16, @MANA_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 17, @MANA_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 18, @MANA_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 19, @MANA_POTION_ID, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%';

-- === Verify ===
SELECT 'Potions per bot' as info,
  SUM(CASE WHEN pi.itemtype = @HP_POTION_ID THEN pi.count ELSE 0 END) as hp_potions,
  SUM(CASE WHEN pi.itemtype = @MANA_POTION_ID THEN pi.count ELSE 0 END) as mana_potions
FROM player_items pi
INNER JOIN players p ON pi.player_id = p.id
WHERE p.name = 'StressBot 1' AND pi.pid > 0;
