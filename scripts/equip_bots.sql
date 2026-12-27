-- ============================================================================
-- equip_bots.sql — Equip stress bot Knights (level 1000) with best gear
-- ============================================================================
-- Equipment slots (pid = slot):
--   1=Head, 2=Necklace, 3=Backpack, 4=Armor,
--   5=Right Hand (weapon), 6=Left Hand (shield),
--   7=Legs, 8=Feet, 9=Ring, 10=Ammo/Quiver
--
-- Container model (Crystal Server, IOLoginDataLoad::loadPlayerInventoryItems):
--   sid must be unique per player and greater than 100
--   pid 1..11  → item is equipped in that slot
--   pid > 100  → item is inside the container whose sid = pid
-- Layout used here:
--   sid 101..108 equipment (103 = main backpack)
--   sid 200 → HP sub-backpack,   201..220 → HP potions   (pid=200)
--   sid 300 → Mana sub-backpack, 301..320 → Mana potions (pid=300)
--   sid 400 → Rune sub-backpack, added by setup_runes.sql
--
-- IMPORTANT: Run with characters logged OUT or server stopped.
-- ============================================================================

-- === CONFIGURATION (Knight level 1000) ===
SET @HELMET_ID   = 3387;   -- Demon Helmet
SET @ARMOR_ID    = 3366;   -- Magic Plate Armor
SET @WEAPON_ID   = 16161;  -- Crystalline Axe
SET @SHIELD_ID   = 16116;  -- Prismatic Shield
SET @LEGS_ID     = 3364;   -- Golden Legs
SET @BOOTS_ID    = 3079;   -- Boots of Haste
SET @BACKPACK_ID = 2854;   -- Backpack

SET @HP_POTION   = 23375;  -- Supreme Health Potion
SET @MANA_POTION = 237;    -- Strong Mana Potion
SET @STACK_SIZE  = 100;    -- Max stack per slot

-- === CLEAN all equipment and container items ===
DELETE pi FROM player_items pi
INNER JOIN players p ON pi.player_id = p.id
WHERE p.name LIKE 'Stress%';

-- === EQUIPMENT (pid = slot) ===
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, 1, 101, @HELMET_ID, 1, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL
SELECT p.id, 3, 103, @BACKPACK_ID, 1, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL
SELECT p.id, 4, 104, @ARMOR_ID, 1, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL
SELECT p.id, 5, 105, @WEAPON_ID, 1, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL
SELECT p.id, 6, 106, @SHIELD_ID, 1, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL
SELECT p.id, 7, 107, @LEGS_ID, 1, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL
SELECT p.id, 8, 108, @BOOTS_ID, 1, '' FROM players p WHERE p.name LIKE 'Stress%';

-- === SUB-BACKPACKS inside main backpack (sid=103) ===
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, 103, 200, @BACKPACK_ID, 1, '' FROM players p WHERE p.name LIKE 'Stress%'  -- HP sub-bp
UNION ALL
SELECT p.id, 103, 300, @BACKPACK_ID, 1, '' FROM players p WHERE p.name LIKE 'Stress%'; -- Mana sub-bp

-- === 2000 Supreme Health Potions (20 stacks x 100) ===
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, 200, 201 + n.num, @HP_POTION, @STACK_SIZE, ''
FROM players p
CROSS JOIN (
    SELECT 0 AS num UNION SELECT 1 UNION SELECT 2 UNION SELECT 3 UNION SELECT 4
    UNION SELECT 5 UNION SELECT 6 UNION SELECT 7 UNION SELECT 8 UNION SELECT 9
    UNION SELECT 10 UNION SELECT 11 UNION SELECT 12 UNION SELECT 13 UNION SELECT 14
    UNION SELECT 15 UNION SELECT 16 UNION SELECT 17 UNION SELECT 18 UNION SELECT 19
) n
WHERE p.name LIKE 'Stress%';

-- === 2000 Strong Mana Potions (20 stacks x 100) ===
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, 300, 301 + n.num, @MANA_POTION, @STACK_SIZE, ''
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
  CASE
    WHEN pi.pid <= 11 THEN CONCAT('slot ', pi.pid)
    WHEN pi.pid = 103 THEN 'main backpack'
    WHEN pi.pid = 200 THEN 'hp-bp'
    WHEN pi.pid = 300 THEN 'mana-bp'
  END as location,
  pi.sid, pi.itemtype, pi.count
FROM player_items pi
INNER JOIN players p ON pi.player_id = p.id
WHERE p.name = 'StressBot 1'
ORDER BY pi.sid;
