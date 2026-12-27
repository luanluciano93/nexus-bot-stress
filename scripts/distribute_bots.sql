-- ============================================================================
-- distribute_bots.sql — Espalhar stress bots pelas hunts custom
-- ============================================================================
-- Distribui bots em round-robin pelas 5 areas de hunt do Holy Baiak.
-- Max 5 bots por coordenada (regra do SETUP_BOTS.md).
--
-- ATENCAO: estas coordenadas sao do mapa custom "Holy Baiak" e NAO existem nos
-- mapas que acompanham o Crystal Server (data-crystal / data-global). Com os mapas
-- padrao, use distribute_bots_random.sh (data-crystal) ou
-- distribute_bots_global.sh (data-global).
--
-- Areas do mapa custom:
--   Easy     = Minotaurs       (Z5-7)
--   Medium   = Spiders         (Z7-8)
--   Hard     = Burster Spectre (Z7)
--   Challenge = Branchy/Golem  (Z5)
--   Exclusive = Dragon Lord    (Z10)
--
-- IMPORTANTE: Rodar com server PARADO ou bots deslogados.
-- ============================================================================

-- Tabela temporaria com pontos de spawn (1 por area densa de monstros)
DROP TEMPORARY TABLE IF EXISTS spawn_points;
CREATE TEMPORARY TABLE spawn_points (
    spot_id INT AUTO_INCREMENT PRIMARY KEY,
    area_name VARCHAR(32),
    px INT, py INT, pz INT
);

-- === EASY HUNTS — Minotaurs (5 spots, 3 floors) ===
INSERT INTO spawn_points (area_name, px, py, pz) VALUES
('easy',  2110, 49, 5),   -- centro minos floor -2
('easy',  2115, 50, 6),   -- centro minos floor -1
('easy',  2095, 48, 7),   -- minos oeste floor 0
('easy',  2240, 46, 7),   -- minos leste floor 0
('easy',  2395, 48, 7);   -- minos extremo leste floor 0

-- === MEDIUM HUNTS — Poison Spider / Tarantula / Giant Spider (5 spots) ===
INSERT INTO spawn_points (area_name, px, py, pz) VALUES
('medium', 4180, 95,  7),  -- norte spiders
('medium', 4110, 102, 7),  -- oeste spiders
('medium', 4138, 109, 7),  -- centro spiders
('medium', 4152, 123, 7),  -- sul spiders
('medium', 4117, 123, 7);  -- sudoeste spiders

-- === HARD HUNTS — Burster Spectre (5 spots) ===
INSERT INTO spawn_points (area_name, px, py, pz) VALUES
('hard', 6135, 80,  7),   -- norte spectres
('hard', 6121, 90,  7),   -- noroeste spectres
('hard', 6149, 97,  7),   -- leste spectres
('hard', 6135, 104, 7),   -- centro spectres
('hard', 6121, 104, 7);   -- oeste spectres

-- === CHALLENGE HUNTS — Branchy Crawler / Rotten Golem / Mould Phantom (5 spots) ===
INSERT INTO spawn_points (area_name, px, py, pz) VALUES
('challenge', 8129, 86,  5),  -- norte challenge
('challenge', 8115, 93,  5),  -- noroeste challenge
('challenge', 8140, 99,  5),  -- centro challenge
('challenge', 8125, 113, 5),  -- sul challenge
('challenge', 8132, 116, 5);  -- sudeste challenge

-- === EXCLUSIVE CAVES — Dragon Lord (5 spots, floor 10) ===
INSERT INTO spawn_points (area_name, px, py, pz) VALUES
('exclusive', 14619, 248, 10),  -- dragon lord norte
('exclusive', 14297, 250, 10),  -- dragon lord noroeste
('exclusive', 14631, 270, 10),  -- dragon lord centro
('exclusive', 14654, 278, 10),  -- dragon lord sul
('exclusive', 14623, 289, 10);  -- dragon lord sudeste

-- === DISTRIBUIR BOTS ===
-- Round-robin: bot 1 → spot 1, bot 2 → spot 2, ..., bot 26 → spot 1, etc.
-- Max 5 bots por spot (25 spots × 5 = 125 bots max sem repetir)

SET @total_spots = (SELECT COUNT(*) FROM spawn_points);
SET @row_num = 0;

UPDATE players p
INNER JOIN (
    SELECT
        sub.id,
        sub.rn,
        sp.px, sp.py, sp.pz
    FROM (
        SELECT id, @row_num := @row_num + 1 AS rn
        FROM players
        WHERE name LIKE 'StressBot%'
        ORDER BY id
    ) sub
    INNER JOIN spawn_points sp
        ON sp.spot_id = ((sub.rn - 1) % @total_spots) + 1
) mapped ON p.id = mapped.id
SET p.posx = mapped.px, p.posy = mapped.py, p.posz = mapped.pz;

-- === VERIFICAR DISTRIBUICAO ===
SELECT
    sp.area_name,
    p.posx, p.posy, p.posz,
    COUNT(*) AS bots_na_posicao
FROM players p
INNER JOIN spawn_points sp ON p.posx = sp.px AND p.posy = sp.py AND p.posz = sp.pz
WHERE p.name LIKE 'StressBot%'
GROUP BY sp.area_name, p.posx, p.posy, p.posz
ORDER BY sp.area_name, p.posx;

DROP TEMPORARY TABLE spawn_points;
