# Setup dos StressBots

> Atalho: o [`docker-compose.yml`](docker-compose.yml) faz os passos 1 a 4 sozinho. Ver [Docker Compose](README.md#docker-compose). O passo a passo abaixo é para o setup manual.

## Requisitos

- [Crystal Server](https://github.com/zimbadev/crystalserver) rodando (protocolo 15.30)
- MySQL com acesso root ao banco `crystalserver`
- `appearances.dat` na pasta `data/` deste repo (copie `data/items/appearances.dat` do Crystal Server)
- Bots devem estar **deslogados** ao rodar os scripts SQL

## 1. Criar Contas e Personagens

Cada bot precisa de 1 conta + 1 personagem. O bot N usa email `{N padded}@stressbot.com`.

```sql
-- Gerar hash Argon2id para a senha:
-- Python: from argon2 import PasswordHasher; print(PasswordHasher().hash("test1234"))

DELIMITER //
CREATE PROCEDURE IF NOT EXISTS create_stress_accounts()
BEGIN
    DECLARE i INT DEFAULT 1;
    WHILE i <= 500 DO
        INSERT IGNORE INTO accounts (name, email, password, type, premdays, creation)
        VALUES (
            CONCAT(LPAD(i, 4, '0'), '@stressbot.com'),
            CONCAT(LPAD(i, 4, '0'), '@stressbot.com'),
            '$argon2id$v=19$m=16384,t=1,p=4$SEU_HASH_AQUI',
            1, 365, UNIX_TIMESTAMP()
        );
        SET i = i + 1;
    END WHILE;
END //
DELIMITER ;
CALL create_stress_accounts();
```

### Personagem (Elite Knight level 1000)

```sql
DELIMITER //
CREATE PROCEDURE IF NOT EXISTS create_stress_players()
BEGIN
    DECLARE i INT DEFAULT 1;
    DECLARE acc_id INT;
    WHILE i <= 500 DO
        SELECT id INTO acc_id FROM accounts
        WHERE email = CONCAT(LPAD(i, 4, '0'), '@stressbot.com') LIMIT 1;

        IF acc_id IS NOT NULL THEN
            INSERT IGNORE INTO players (
                name, account_id, world_id, group_id,
                vocation, level, experience,
                health, healthmax, mana, manamax,
                cap, soul, sex, looktype, town_id,
                posx, posy, posz
            ) VALUES (
                CONCAT('StressBot ', i), acc_id, 1, 1,
                4, 1000, 150881960800,
                15065, 15065, 5000, 5000,
                25270, 100, 1, 128, 1,
                1000, 1000, 7
            );
        END IF;
        SET i = i + 1;
    END WHILE;
END //
DELIMITER ;
CALL create_stress_players();
```

| Campo | Valor | Por que |
|-------|-------|---------|
| vocation | 4 | Elite Knight |
| level | 1000 | Acesso a todas as spells e potions |
| health/max | 15065 | HP de Knight level 1000 |
| mana/max | 5000 | Mana de Knight level 1000 |
| cap | 25270 | Capacidade para carregar items |
| looktype | 128 | Citizen male |

## 2. Equipar e Dar Potions

Script unico que limpa items antigos, equipa e adiciona potions:

```bash
mysql -u root crystalserver < scripts/equip_bots.sql
```

### Equipamento (Knight level 1000)

```
Slot 1 (Head):       Demon Helmet        (3387)
Slot 3 (Backpack):   Backpack            (2854)
  +-- Sub-BP 0:      20x100 Supreme Health Potion (23375) = 2000
  +-- Sub-BP 1:      20x100 Strong Mana Potion    (237)   = 2000
Slot 4 (Armor):      Magic Plate Armor   (3366)
Slot 5 (Weapon):     Crystalline Axe     (16161)
Slot 6 (Shield):     Prismatic Shield    (16116)
Slot 7 (Legs):       Golden Legs         (3364)
Slot 8 (Feet):       Boots of Haste      (3079)
```

### IDs dos Items (Crystal Server)

Os IDs do Crystal Server sao DIFERENTES do CipSoft classico. Para verificar:
```bash
grep -i 'name="ITEM"' data/items/items.xml
```

| Item | Crystal ID | CipSoft ID |
|------|-----------|------------|
| Demon Helmet | 3387 | 2493 |
| Magic Plate Armor | 3366 | 2472 |
| Crystalline Axe | 16161 | 16161 |
| Prismatic Shield | 16116 | 16116 |
| Golden Legs | 3364 | 2470 |
| Boots of Haste | 3079 | 2195 |
| Backpack | 2854 | 1988 |
| Supreme Health Potion | 23375 | 26029 |
| Strong Mana Potion | 237 | 7589 |

### Potions por Vocacao

| Vocacao | HP Potion | Mana Potion |
|---------|-----------|-------------|
| Knight (EK) | Supreme Health (23375) | Strong Mana (237) |
| Paladin (RP) | Supreme Health (23375) | Great Mana (238) |
| Sorcerer (MS) | Great Health (239) | Ultimate Mana (23373) |
| Druid (ED) | Great Health (239) | Ultimate Mana (23373) |

## 3. Distribuir em Areas de Spawn

Escolha o script conforme o mapa do servidor. Os que leem os spawns do datapack usam `DATAPACK_DIR` (default `$HOME/projects/crystalserver`), `DB_USER`, `DB_PASS` e `DB_NAME` (default `crystalserver`):

| Mapa | Comando |
|------|---------|
| `data-crystal` | `bash scripts/distribute_bots_random.sh` |
| `data-global` | `bash scripts/distribute_bots_global.sh` |
| `data-global`, so monstros ate 3500 HP | `python3 scripts/distribute_bots_easy_medium.py` |
| Custom "Holy Baiak" | `mysql -u root crystalserver < scripts/distribute_bots.sql` |

As coordenadas de `distribute_bots.sql` (e do passo 4 de `fix_bots_complete.sql`) **nao existem** nos mapas que acompanham o Crystal Server.

O `INSERT` da etapa 1 usa a posicao `1000, 1000, 7` apenas como valor inicial; rode um destes scripts antes de iniciar os bots.

## 3b. (Opcional) Adicionar Runas

Necessário apenas se for rodar com `--enable-rune-use` para exercitar `Spells::getRuneSpellByName` no servidor. Cria sub-backpack adicional dentro do main bp (sid=400) com 20×100 runas (default sd id=3155).

```bash
mysql -u root crystalserver < scripts/setup_runes.sql
```

Para usar outra runa, editar `@RUNE_ID` no topo do script:

| Runa | Crystal ID | Uso |
|------|-----------|-----|
| Sudden Death | 3155 | Death damage, default |
| Ultimate Healing | 3160 | Self-heal range |
| Heavy Magic Missile | 3198 | Energy damage |
| Great Fireball | 3191 | Fire AoE |
| Avalanche | 3161 | Ice AoE |

## 4. Executar

```bash
# Build
cargo build --release

# 200 bots, WSL local, 10 minutos
cargo run --release -- 200 \
  --host $(wsl hostname -I | awk '{print $1}') --game-port 7172 \
  --login-url http://$(wsl hostname -I | awk '{print $1}'):7777/login \
  --appearances-dat data/appearances.dat \
  --enable-walk --enable-attack --enable-spell \
  --login-delay-ms 1000 --burst-size 1 --burst-pause-ms 1000 \
  --no-tui --duration 600
```

### Comportamento Automatico

O bot segue prioridades a cada tick:

```
1. HEAL (prioridade maxima)
   HP < 80% → heal spell (exura ico) se tem mana
            → Supreme Health Potion se nao tem mana
            → Strong Mana Potion se precisa recuperar mana

2. COMBAT (criatura na tela)
   → Target a criatura mais proxima (com stickiness no target atual)
   → Chase ate ficar adjacente (melee range)
   → Attack spell (exori min) quando adjacente + mana > 50% + sem players perto
   → Re-attack apos chase step

3. EXPLORE (sem criatura)
   → Explorer state machine: busca tiles nao visitados
   → Se preso: FORCE_EDGE → busca escadas/bueiros → DEAD_END
   → Se no templo (area fechada): para e fica em idle combat

Paralelo:
   → Mana > 90% + HP >= 80% → heal spell (treino de magic level)
   → Mana < 70% → Strong Mana Potion
```

### Spells do Knight

| Spell | Uso | Quando |
|-------|-----|--------|
| exura ico | Cura | HP < 80%, se tem mana |
| exori min | Ataque single | Adjacente ao monstro, mana > 50% |
| exori mas | Ataque AoE | Alternado com exori min |

### Flags Principais

| Flag | Default | Descricao |
|------|---------|-----------|
| `--enable-walk` | false | Auto-explorer |
| `--enable-attack` | true | Combat (attack + chase + spell) |
| `--enable-spell` | true | Spells de ataque quando adjacente |
| `--enable-heal` | true | Auto-heal |
| `--enable-potions` | true | Potions automaticas |
| `--health-potion-id` | 23375 | Supreme Health Potion |
| `--mana-potion-id` | 237 | Strong Mana Potion |
| `--heal-threshold` | 80 | HP% para ativar heal |
| `--heal-spell` | exura ico | Spell de cura |
| `--attack-spell` | exori min | Spell de ataque |
| `--chase-range` | 12 | Distancia maxima de chase |
| `--attack-resend-ms` | 1000 | Reenvio do ataque (0xA1) com o mesmo alvo (0 = a cada ~100 ms) |
| `--fight-mode` | 1 | 1=Offensive, 2=Balanced, 3=Defensive |
| `--duration` | 0 | Segundos (0=infinito) |
| `--no-tui` | false | Modo headless |
| `--enable-chat` | false | Chat periodico (combinar com `--chat-pool realistic` pra exercitar `getInstantSpell`) |
| `--chat-pool` | static | `static`=string fixa (legado), `realistic`=pool 60/30/10 |
| `--attack-spell-pool` | "" | CSV de spells de combate; bots fazem round-robin |
| `--enable-rune-use` | false | Usa runa em combate (precisa rodar `setup_runes.sql` antes) |
| `--rune-id` | 3155 | Sprite ID da runa (sd default) |
| `--rune-interval-ms` | 4000 | Cooldown entre runas |
| `--enable-buffs` | false | Cycle de buffs (utito tempo / utamo vita / utura mas sio) |
| `--buff-pool` | "utito tempo,utamo vita,utura mas sio" | CSV de buffs |
| `--buff-interval-ms` | 60000 | Intervalo entre buffs |

## 5. Verificacao

```sql
-- Contas criadas
SELECT COUNT(*) as contas FROM accounts WHERE email LIKE '%stressbot%';

-- Personagens com equipamento
SELECT COUNT(DISTINCT pi.player_id) as equipados
FROM player_items pi JOIN players p ON pi.player_id = p.id
WHERE p.name LIKE 'Stress%' AND pi.pid = 5;

-- Potions por bot
SELECT p.name,
  SUM(CASE WHEN pi.itemtype = 23375 THEN pi.count ELSE 0 END) as hp_pots,
  SUM(CASE WHEN pi.itemtype = 237 THEN pi.count ELSE 0 END) as mana_pots
FROM player_items pi JOIN players p ON pi.player_id = p.id
WHERE p.name LIKE 'Stress%'
GROUP BY p.name LIMIT 5;

-- Distribuicao de spawn
SELECT posx, posy, posz, COUNT(*) as bots
FROM players WHERE name LIKE 'Stress%'
GROUP BY posx, posy, posz ORDER BY bots DESC LIMIT 10;
```
