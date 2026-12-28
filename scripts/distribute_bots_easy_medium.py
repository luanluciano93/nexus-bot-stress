#!/usr/bin/env python3
"""
distribute_bots_easy_medium.py — distribui StressBots em spawns easy/medium
do datapack data-global do Crystal Server.

O data-global usa:
  - monster.lua files com `monster.maxHealth = N` e `Game.createMonsterType("Name")`
  - spawn xml usa <monster centerx="..." ...> como spot e <monster name="..." />
    como creature dentro.

Criterio: spawn eh "easy/medium" se TODOS os monsters listados nele tem
healthmax <= MAX_HP. Default MAX_HP=3500 inclui dragons/hydras/dragon lords
e exclui demons/behemoths/juggernauts.

Uso:
  python3 distribute_bots_easy_medium.py [--max-hp N] [--dry-run]
"""
import os
import argparse, re, sys, random, subprocess
from pathlib import Path

DP = Path(os.environ.get('DATAPACK_DIR', Path.home() / 'projects' / 'crystalserver')) / 'data-global'
MONSTER_DIR = DP / 'monster'
WORLD_DIR = DP / 'world'
DB_USER = os.environ.get('DB_USER', 'crystalserver')
DB_PASS = os.environ.get('DB_PASS', 'crystalserver')
DB_NAME = os.environ.get('DB_NAME', 'crystalserver')

NAME_RE = re.compile(r'createMonsterType\s*\(\s*"([^"]+)"\s*\)', re.IGNORECASE)
MAXHP_RE = re.compile(r'monster\.maxHealth\s*=\s*(\d+)', re.IGNORECASE)
HEALTH_RE = re.compile(r'monster\.health\s*=\s*(\d+)', re.IGNORECASE)

# spawn spot: <monster centerx=".." centery=".." centerz=".." radius=".."> ... </monster>
SPOT_RE = re.compile(
    r'<monster\b[^>]*\bcenterx\s*=\s*"(\d+)"[^>]*\bcentery\s*=\s*"(\d+)"[^>]*\bcenterz\s*=\s*"(\d+)"[^>]*?>(.*?)</monster>',
    re.IGNORECASE | re.DOTALL,
)
INNER_NAME_RE = re.compile(r'<monster\b[^>]*\bname\s*=\s*"([^"]+)"', re.IGNORECASE)

def parse_monster_hp():
    out = {}
    for path in MONSTER_DIR.rglob('*.lua'):
        try:
            txt = path.read_text(encoding='utf-8', errors='ignore')
        except OSError:
            continue
        nm = NAME_RE.search(txt)
        hp = MAXHP_RE.search(txt) or HEALTH_RE.search(txt)
        if not nm or not hp:
            continue
        out[nm.group(1).strip().lower()] = int(hp.group(1))
    return out

def parse_spawns():
    files = sorted(WORLD_DIR.glob('*-monster.xml')) + sorted((WORLD_DIR / 'custom').glob('*-monster.xml'))
    spawns = []
    for path in files:
        try:
            txt = path.read_text(encoding='utf-8', errors='ignore')
        except OSError:
            continue
        for m in SPOT_RE.finditer(txt):
            x, y, z = int(m.group(1)), int(m.group(2)), int(m.group(3))
            names = [n.strip().lower() for n in INNER_NAME_RE.findall(m.group(4))]
            if names:
                spawns.append((x, y, z, names))
    return spawns

def filter_easy_medium(spawns, hp_map, max_hp):
    keep = []
    no_data = 0
    too_hard = 0
    for x, y, z, names in spawns:
        hps = [hp_map.get(n) for n in names]
        if any(h is None for h in hps):
            no_data += 1
            continue
        if max(hps) > max_hp:
            too_hard += 1
            continue
        keep.append((x, y, z))
    return keep, no_data, too_hard

def get_bot_ids():
    out = subprocess.check_output([
        'mysql', '-u', DB_USER, f'-p{DB_PASS}', DB_NAME,
        '-NBe', "SELECT id FROM players WHERE name LIKE 'StressBot %' ORDER BY id"
    ], text=True)
    return [int(x) for x in out.split() if x.strip().isdigit()]

def apply_distribution(bot_ids, spots):
    random.seed(42)
    sql = ['START TRANSACTION;']
    for bid in bot_ids:
        x, y, z = random.choice(spots)
        sql.append(f'UPDATE players SET posx={x}, posy={y}, posz={z} WHERE id={bid};')
    sql.append('COMMIT;')
    p = subprocess.run(
        ['mysql', '-u', DB_USER, f'-p{DB_PASS}', DB_NAME],
        input='\n'.join(sql), text=True, capture_output=True
    )
    if p.returncode != 0:
        print('SQL ERROR:', p.stderr, file=sys.stderr)
        sys.exit(1)

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--max-hp', type=int, default=3500)
    ap.add_argument('--dry-run', action='store_true')
    args = ap.parse_args()

    print(f'parsing monsters from {MONSTER_DIR}...')
    hp_map = parse_monster_hp()
    print(f'  {len(hp_map)} monsters with health data')
    if hp_map:
        sample = sorted(hp_map.items(), key=lambda kv: kv[1])[:5] + sorted(hp_map.items(), key=lambda kv: kv[1])[-5:]
        print(f'  sample (low/high HP): {sample}')

    print(f'parsing spawns from {WORLD_DIR}...')
    spawns = parse_spawns()
    print(f'  {len(spawns)} total spawn spots')

    spots, no_data, too_hard = filter_easy_medium(spawns, hp_map, args.max_hp)
    print(f'  {len(spots)} easy/medium (max_hp <= {args.max_hp})')
    print(f'  {no_data} skipped (missing HP data)  {too_hard} skipped (too hard)')

    if not spots:
        print('NO spots match — aborting.', file=sys.stderr)
        sys.exit(2)

    bot_ids = get_bot_ids()
    print(f'  {len(bot_ids)} StressBot players in DB')

    if args.dry_run:
        sample = random.sample(spots, min(10, len(spots)))
        print('  sample easy/medium spots:', sample)
        return

    apply_distribution(bot_ids, spots)

    out = subprocess.check_output([
        'mysql', '-u', DB_USER, f'-p{DB_PASS}', DB_NAME, '-NBe',
        """SELECT COUNT(*),
                  COUNT(DISTINCT CONCAT(posx,':',posy,':',posz)),
                  MIN(posz), MAX(posz)
           FROM players WHERE name LIKE 'StressBot %'"""
    ], text=True).strip()
    total, uniq, minz, maxz = out.split()
    print(f'verify: total={total} unique_spots_used={uniq} z_range={minz}..{maxz}')

if __name__ == '__main__':
    main()
