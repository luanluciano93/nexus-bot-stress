-- ============================================================================
-- fix_bots_complete.sql — Corrigir skills, level, items e distribuir bots
-- ============================================================================
-- IMPORTANTE: Rodar com bots DESLOGADOS (parar o stress bot antes)
-- Executar: sudo mysql canary < fix_bots_complete.sql
-- ============================================================================

-- === 1. SKILLS (o mais crítico — sem skills, dano é zero) ===
-- Knight level 1000: axe 120, shielding 110, maglevel 10
-- skill_axe=120 é realista para um EK 1000 treinado
UPDATE players SET
    skill_axe = 120,
    skill_axe_tries = 0,
    skill_sword = 120,
    skill_sword_tries = 0,
    skill_club = 120,
    skill_club_tries = 0,
    skill_fist = 50,
    skill_fist_tries = 0,
    skill_shielding = 110,
    skill_shielding_tries = 0,
    skill_dist = 30,
    skill_dist_tries = 0,
    skill_fishing = 10,
    skill_fishing_tries = 0,
    maglevel = 10,
    manaspent = 0,
    -- Leech stats (realistic for imbuement-era)
    skill_critical_hit_chance = 10,
    skill_critical_hit_damage = 50,
    skill_life_leech_chance = 100,
    skill_life_leech_amount = 5,
    skill_mana_leech_chance = 100,
    skill_mana_leech_amount = 3
WHERE name LIKE 'StressBot %';

-- === 2. LEVEL & STATS (garantir que estão corretos) ===
UPDATE players SET
    level = 1000,
    experience = 150881960800,
    vocation = 4,              -- Elite Knight
    health = 15065,
    healthmax = 15065,
    mana = 5000,
    manamax = 5000,
    cap = 25270,
    soul = 100,
    sex = 1,
    looktype = 128,            -- Citizen male
    lookbody = 116,
    lookfeet = 114,
    lookhead = 95,
    looklegs = 120,
    town_id = 1,
    group_id = 1
WHERE name LIKE 'StressBot %';

-- === 3. EQUIPMENT (limpar e re-equipar) ===
-- Primeiro, limpar todos os items existentes
DELETE pi FROM player_items pi
INNER JOIN players p ON pi.player_id = p.id
WHERE p.name LIKE 'StressBot %';

-- IDs dos itens (Falcon Source / Canary)
SET @HELMET_ID   = 3387;   -- Demon Helmet
SET @ARMOR_ID    = 3366;   -- Magic Plate Armor
SET @WEAPON_ID   = 16161;  -- Crystalline Axe (slot 5, right hand)
SET @SHIELD_ID   = 16116;  -- Prismatic Shield (slot 6, left hand)
SET @LEGS_ID     = 3364;   -- Golden Legs
SET @BOOTS_ID    = 3079;   -- Boots of Haste
SET @BACKPACK_ID = 2854;   -- Backpack
SET @HP_POTION   = 23375;  -- Supreme Health Potion
SET @MANA_POTION = 237;    -- Strong Mana Potion

-- Equipment slots (pid=0)
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, 0, 1, @HELMET_ID, 1, '' FROM players p WHERE p.name LIKE 'StressBot %'
UNION ALL
SELECT p.id, 0, 3, @BACKPACK_ID, 1, '' FROM players p WHERE p.name LIKE 'StressBot %'
UNION ALL
SELECT p.id, 0, 4, @ARMOR_ID, 1, '' FROM players p WHERE p.name LIKE 'StressBot %'
UNION ALL
SELECT p.id, 0, 5, @WEAPON_ID, 1, '' FROM players p WHERE p.name LIKE 'StressBot %'
UNION ALL
SELECT p.id, 0, 6, @SHIELD_ID, 1, '' FROM players p WHERE p.name LIKE 'StressBot %'
UNION ALL
SELECT p.id, 0, 7, @LEGS_ID, 1, '' FROM players p WHERE p.name LIKE 'StressBot %'
UNION ALL
SELECT p.id, 0, 8, @BOOTS_ID, 1, '' FROM players p WHERE p.name LIKE 'StressBot %';

-- Sub-backpacks dentro do main backpack (pid=3)
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, 3, 0, @BACKPACK_ID, 1, '' FROM players p WHERE p.name LIKE 'StressBot %'
UNION ALL
SELECT p.id, 3, 1, @BACKPACK_ID, 1, '' FROM players p WHERE p.name LIKE 'StressBot %';

-- Supreme Health Potions: 20 stacks x 100 no sub-backpack 0 (pid=30)
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, 30, n.num, @HP_POTION, 100, ''
FROM players p
CROSS JOIN (
    SELECT 0 AS num UNION SELECT 1 UNION SELECT 2 UNION SELECT 3 UNION SELECT 4
    UNION SELECT 5 UNION SELECT 6 UNION SELECT 7 UNION SELECT 8 UNION SELECT 9
    UNION SELECT 10 UNION SELECT 11 UNION SELECT 12 UNION SELECT 13 UNION SELECT 14
    UNION SELECT 15 UNION SELECT 16 UNION SELECT 17 UNION SELECT 18 UNION SELECT 19
) n
WHERE p.name LIKE 'StressBot %';

-- Strong Mana Potions: 20 stacks x 100 no sub-backpack 1 (pid=31)
INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes)
SELECT p.id, 31, n.num, @MANA_POTION, 100, ''
FROM players p
CROSS JOIN (
    SELECT 0 AS num UNION SELECT 1 UNION SELECT 2 UNION SELECT 3 UNION SELECT 4
    UNION SELECT 5 UNION SELECT 6 UNION SELECT 7 UNION SELECT 8 UNION SELECT 9
    UNION SELECT 10 UNION SELECT 11 UNION SELECT 12 UNION SELECT 13 UNION SELECT 14
    UNION SELECT 15 UNION SELECT 16 UNION SELECT 17 UNION SELECT 18 UNION SELECT 19
) n
WHERE p.name LIKE 'StressBot %';

-- === 4. DISTRIBUIR NOS MAPAS CUSTOM ===
-- VALIDADO 2026-04-12: apenas (2110,49,z5) foi confirmado como spawn funcional.
-- Outras coordenadas z5/z6/z7 da Easy e Challenge são rejeitadas pelo Falcon
-- (ground tile ausente no OTBM). Solução: todos os bots na mesma coordenada
-- validada — o explorer+walk os espalha naturalmente pelo mapa.
UPDATE players SET posx = 2110, posy = 49, posz = 5
WHERE name LIKE 'StressBot %';

-- === 5. VERIFICAÇÃO ===
SELECT '=== STATS ===' AS info;
SELECT name, level, vocation, skill_axe, skill_shielding, maglevel,
       health, healthmax, mana, manamax
FROM players WHERE name LIKE 'StressBot %' ORDER BY id LIMIT 5;

SELECT '=== EQUIPMENT ===' AS info;
SELECT p.name, pi.sid AS slot, pi.itemtype, pi.count
FROM player_items pi
JOIN players p ON pi.player_id = p.id
WHERE p.name = 'StressBot 1' AND pi.pid = 0
ORDER BY pi.sid;

SELECT '=== POTIONS ===' AS info;
SELECT p.name,
    SUM(CASE WHEN pi.itemtype = 23375 THEN pi.count ELSE 0 END) AS hp_potions,
    SUM(CASE WHEN pi.itemtype = 237 THEN pi.count ELSE 0 END) AS mana_potions
FROM player_items pi
JOIN players p ON pi.player_id = p.id
WHERE p.name = 'StressBot 1'
GROUP BY p.name;

SELECT '=== DISTRIBUTION ===' AS info;
SELECT CONCAT('(', posx, ',', posy, ',z', posz, ')') AS spawn,
    COUNT(*) AS bots
FROM players WHERE name LIKE 'StressBot %'
GROUP BY posx, posy, posz;

SELECT '=== TOTAL ===' AS info;
SELECT COUNT(*) AS total_bots FROM players WHERE name LIKE 'StressBot %';
