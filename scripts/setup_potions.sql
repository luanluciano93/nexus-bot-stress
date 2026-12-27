-- ============================================================================
-- setup_potions.sql — Refill stress bot backpacks with potions
-- ============================================================================
-- Layout: main backpack (slot 3) contains 2 sub-backpacks:
--   HP sub-bp:   20 slots x 100 = 2000 Supreme Health Potions
--   Mana sub-bp: 20 slots x 100 = 2000 Strong Mana Potions
--
-- Keeps the equipment and replaces everything carried inside containers, runes
-- included (run setup_runes.sql again afterwards if you use them).
-- See equip_bots.sql for the Crystal Server container model. The main backpack
-- is looked up by slot because the server renumbers `sid` every time it saves.
--
-- IMPORTANT: Run with characters logged OUT or server stopped.
-- ============================================================================

SET @HP_POTION_ID    = 23375;  -- Supreme Health Potion (Knight level 1000)
SET @MANA_POTION_ID  = 237;    -- Strong Mana Potion (Knight level 1000)
SET @BACKPACK_ID     = 2854;   -- Backpack
SET @STACK_SIZE      = 100;    -- Max stack per slot

-- === Clean existing container items for stress bots (pid 1..11 = equipped) ===
DELETE pi FROM player_items pi
INNER JOIN players p ON pi.player_id = p.id
WHERE p.name LIKE 'Stress%'
  AND pi.pid > 11;

-- === HP and mana sub-backpacks inside the main backpack ===
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, bp.sid, s.sid, @BACKPACK_ID, 1, ''
FROM players p
INNER JOIN player_items bp ON bp.player_id = p.id AND bp.pid = 3
CROSS JOIN (SELECT 200 AS sid UNION SELECT 300) s
WHERE p.name LIKE 'Stress%';

-- === 2000 Supreme Health Potions (20 stacks of 100) ===
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, 200, 201 + n.num, @HP_POTION_ID, @STACK_SIZE, ''
FROM players p
CROSS JOIN (
    SELECT 0 AS num UNION SELECT 1 UNION SELECT 2 UNION SELECT 3 UNION SELECT 4
    UNION SELECT 5 UNION SELECT 6 UNION SELECT 7 UNION SELECT 8 UNION SELECT 9
    UNION SELECT 10 UNION SELECT 11 UNION SELECT 12 UNION SELECT 13 UNION SELECT 14
    UNION SELECT 15 UNION SELECT 16 UNION SELECT 17 UNION SELECT 18 UNION SELECT 19
) n
WHERE p.name LIKE 'Stress%';

-- === 2000 Strong Mana Potions (20 stacks of 100) ===
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, 300, 301 + n.num, @MANA_POTION_ID, @STACK_SIZE, ''
FROM players p
CROSS JOIN (
    SELECT 0 AS num UNION SELECT 1 UNION SELECT 2 UNION SELECT 3 UNION SELECT 4
    UNION SELECT 5 UNION SELECT 6 UNION SELECT 7 UNION SELECT 8 UNION SELECT 9
    UNION SELECT 10 UNION SELECT 11 UNION SELECT 12 UNION SELECT 13 UNION SELECT 14
    UNION SELECT 15 UNION SELECT 16 UNION SELECT 17 UNION SELECT 18 UNION SELECT 19
) n
WHERE p.name LIKE 'Stress%';

-- === Verify ===
SELECT 'Potions per bot' as info,
  SUM(CASE WHEN pi.itemtype = @HP_POTION_ID THEN pi.count ELSE 0 END) as hp_potions,
  SUM(CASE WHEN pi.itemtype = @MANA_POTION_ID THEN pi.count ELSE 0 END) as mana_potions
FROM player_items pi
INNER JOIN players p ON pi.player_id = p.id
WHERE p.name = 'StressBot 1';
