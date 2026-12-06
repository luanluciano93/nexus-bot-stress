#!/usr/bin/env python3
"""
Analyze stress bot log to find:
1. Bots stuck on the same tile for >1 minute
2. Bots passing through the same tile >10 times
3. Bot count over time
4. Top stuck positions across all bots
"""
import re
import sys
from collections import defaultdict, Counter

LOG = sys.argv[1] if len(sys.argv) > 1 else "dashboard/test1000_remote_v2.log"

# POS sample parser: [BOT123] POS (x,y,zZ) hp=A/B mana=C/D uniq=N
POS_RE = re.compile(r'\[BOT(\d+)\] POS \((\d+),(\d+),z(\d+)\) hp=(\d+)/(\d+) mana=(\d+)/(\d+) uniq=(\d+)')

# Per bot: list of (sample_index, x, y, z, uniq)
# Sample index is just the order they appear (each bot prints every 30s)
bot_samples = defaultdict(list)

with open(LOG, 'r', encoding='utf-8', errors='replace') as f:
    for line in f:
        m = POS_RE.search(line)
        if m:
            bot_id = int(m.group(1))
            x, y, z = int(m.group(2)), int(m.group(3)), int(m.group(4))
            uniq = int(m.group(9))
            bot_samples[bot_id].append((x, y, z, uniq))

print(f"=== ANÁLISE DE LOG ({LOG}) ===")
print(f"Total bots únicos com POS samples: {len(bot_samples)}")
print(f"Total POS samples: {sum(len(s) for s in bot_samples.values())}")
print()

# === 1. Bots stuck > 1 minute (=2+ samples consecutivos no mesmo tile) ===
print("=== BOTS STUCK >1 minuto (2+ samples consecutivos no mesmo tile) ===")
stuck_bots = []
for bot_id, samples in bot_samples.items():
    if len(samples) < 2:
        continue
    max_streak = 1
    cur_streak = 1
    streak_pos = samples[0][:3]
    longest_streak_pos = streak_pos
    for i in range(1, len(samples)):
        if samples[i][:3] == samples[i-1][:3]:
            cur_streak += 1
            if cur_streak > max_streak:
                max_streak = cur_streak
                longest_streak_pos = samples[i][:3]
        else:
            cur_streak = 1
    if max_streak >= 2:
        # >= 2 samples = >= 30s stuck (samples sao a cada 30s)
        # >= 3 samples = >= 60s stuck
        stuck_bots.append((bot_id, max_streak, longest_streak_pos, samples[-1][3]))

stuck_bots.sort(key=lambda x: -x[1])
print(f"Total bots stuck (>=30s no mesmo tile): {len(stuck_bots)}")
print(f"Bots stuck >1 minuto (>=3 samples): {sum(1 for b in stuck_bots if b[1] >= 3)}")
print(f"Bots stuck >5 minutos (>=11 samples): {sum(1 for b in stuck_bots if b[1] >= 11)}")
print()
print("Top 20 bots mais travados:")
for bot_id, streak, pos, uniq in stuck_bots[:20]:
    minutes = streak * 30 / 60
    print(f"  BOT{bot_id:04d}: {minutes:.1f}min stuck at ({pos[0]},{pos[1]},z{pos[2]}) uniq={uniq}")
print()

# === 2. Tiles where many bots got stuck (hot spots) ===
print("=== HOT SPOTS — tiles onde múltiplos bots ficaram travados ===")
stuck_tile_count = Counter()
for bot_id, streak, pos, _ in stuck_bots:
    if streak >= 2:
        stuck_tile_count[pos] += 1
print("Top 15 tiles que mais travam bots:")
for pos, count in stuck_tile_count.most_common(15):
    print(f"  ({pos[0]},{pos[1]},z{pos[2]}): {count} bots travaram aqui")
print()

# === 3. Bots que passam muito pelo mesmo tile (tile visit count) ===
print("=== BOTS PASSANDO REPETIDAMENTE PELOS MESMOS TILES ===")
worst_repeats = []
for bot_id, samples in bot_samples.items():
    tile_visits = Counter()
    for x, y, z, _ in samples:
        tile_visits[(x, y, z)] += 1
    if not tile_visits:
        continue
    most = tile_visits.most_common(1)[0]
    if most[1] >= 5:
        worst_repeats.append((bot_id, most[0], most[1], len(samples), samples[-1][3]))

worst_repeats.sort(key=lambda x: -x[2])
print(f"Bots com 5+ visitas ao mesmo tile: {len(worst_repeats)}")
print(f"Bots com 10+ visitas ao mesmo tile: {sum(1 for b in worst_repeats if b[2] >= 10)}")
print()
print("Top 20 bots com mais repetição em um tile:")
for bot_id, pos, count, total, uniq in worst_repeats[:20]:
    pct = count * 100 / total
    print(f"  BOT{bot_id:04d}: visitou ({pos[0]},{pos[1]},z{pos[2]}) {count}x de {total} samples ({pct:.0f}%) uniq_total={uniq}")
print()

# === 4. Distribuição de bots ativos vs travados ===
print("=== DISTRIBUIÇÃO ===")
active_bots = sum(1 for s in bot_samples.values() if len(set((x,y,z) for x,y,z,_ in s)) > 5)
moderately_stuck = sum(1 for s in bot_samples.values() if 2 <= len(set((x,y,z) for x,y,z,_ in s)) <= 5)
totally_stuck = sum(1 for s in bot_samples.values() if len(set((x,y,z) for x,y,z,_ in s)) <= 1)
print(f"  Ativos (visitaram >5 tiles únicos): {active_bots}")
print(f"  Moderadamente travados (2-5 tiles): {moderately_stuck}")
print(f"  Totalmente travados (<=1 tile): {totally_stuck}")
print()

# === 5. Bots com uniq alta (mais explorados) ===
print("=== TOP 15 BOTS MAIS EXPLORADORES (uniq tiles do explorer) ===")
top_explorers = sorted(
    [(bot_id, samples[-1][3]) for bot_id, samples in bot_samples.items()],
    key=lambda x: -x[1]
)[:15]
for bot_id, uniq in top_explorers:
    last = bot_samples[bot_id][-1]
    print(f"  BOT{bot_id:04d}: uniq={uniq} pos=({last[0]},{last[1]},z{last[2]})")
