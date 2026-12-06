-- ============================================================================
-- equip_bots.sql — Equip stress bot Knights (level 1000) with best gear
-- ============================================================================
-- Equipment slots (pid=0):
--   1=Head, 2=Necklace, 3=Backpack, 4=Armor,
--   5=Right Hand (weapon), 6=Left Hand (shield),
--   7=Legs, 8=Feet, 9=Ring, 10=Ammo/Quiver
--
-- Container model:
--   pid=0, sid=3 → main backpack (slot 3)
--   pid=3, sid=0..N → items inside main backpack
--   pid=30 (3*10+0), sid=0..N → items inside sub-backpack at main bp slot 0
--   pid=31 (3*10+1), sid=0..N → items inside sub-backpack at main bp slot 1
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

-- === EQUIPMENT (pid=0) ===
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, 0, 1, @HELMET_ID, 1, '' FROM players p WHERE p.name LIKE 'Stress%'    -- Demon Helmet
UNION ALL
SELECT p.id, 0, 3, @BACKPACK_ID, 1, '' FROM players p WHERE p.name LIKE 'Stress%'  -- Backpack
UNION ALL
SELECT p.id, 0, 4, @ARMOR_ID, 1, '' FROM players p WHERE p.name LIKE 'Stress%'     -- Magic Plate Armor
UNION ALL
SELECT p.id, 0, 5, @WEAPON_ID, 1, '' FROM players p WHERE p.name LIKE 'Stress%'    -- Crystalline Axe
UNION ALL
SELECT p.id, 0, 6, @SHIELD_ID, 1, '' FROM players p WHERE p.name LIKE 'Stress%'    -- Prismatic Shield
UNION ALL
SELECT p.id, 0, 7, @LEGS_ID, 1, '' FROM players p WHERE p.name LIKE 'Stress%'      -- Golden Legs
UNION ALL
SELECT p.id, 0, 8, @BOOTS_ID, 1, '' FROM players p WHERE p.name LIKE 'Stress%';    -- Boots of Haste

-- === SUB-BACKPACKS inside main backpack ===
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, 3, 0, @BACKPACK_ID, 1, '' FROM players p WHERE p.name LIKE 'Stress%'  -- HP sub-bp
UNION ALL
SELECT p.id, 3, 1, @BACKPACK_ID, 1, '' FROM players p WHERE p.name LIKE 'Stress%'; -- Mana sub-bp

-- === 2000 Supreme Health Potions (20 stacks x 100 inside sub-BP at pid=30) ===
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, 30, 0,  @HP_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 1,  @HP_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 2,  @HP_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 3,  @HP_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 4,  @HP_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 5,  @HP_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 6,  @HP_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 7,  @HP_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 8,  @HP_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 9,  @HP_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 10, @HP_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 11, @HP_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 12, @HP_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 13, @HP_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 14, @HP_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 15, @HP_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 16, @HP_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 17, @HP_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 18, @HP_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 30, 19, @HP_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%';

-- === 2000 Strong Mana Potions (20 stacks x 100 inside sub-BP at pid=31) ===
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, 31, 0,  @MANA_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 1,  @MANA_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 2,  @MANA_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 3,  @MANA_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 4,  @MANA_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 5,  @MANA_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 6,  @MANA_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 7,  @MANA_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 8,  @MANA_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 9,  @MANA_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 10, @MANA_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 11, @MANA_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 12, @MANA_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 13, @MANA_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 14, @MANA_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 15, @MANA_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 16, @MANA_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 17, @MANA_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 18, @MANA_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%'
UNION ALL SELECT p.id, 31, 19, @MANA_POTION, @STACK_SIZE, '' FROM players p WHERE p.name LIKE 'Stress%';

-- === Verify first bot ===
SELECT p.name,
  CASE pi.pid
    WHEN 0 THEN CONCAT('slot ', pi.sid)
    WHEN 3 THEN CONCAT('bp slot ', pi.sid)
    WHEN 30 THEN CONCAT('hp-bp slot ', pi.sid)
    WHEN 31 THEN CONCAT('mana-bp slot ', pi.sid)
  END as location,
  pi.itemtype, pi.count
FROM player_items pi
INNER JOIN players p ON pi.player_id = p.id
WHERE p.name = 'StressBot 1'
ORDER BY pi.pid, pi.sid;
