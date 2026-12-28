#!/bin/bash
# deep_profile.sh - Rigorous Crystal profiling: perf + strace + per-thread
# Runs 200 bots as load, captures multiple profiles for cross-validation

set -e
PERF=perf
FG=/tmp/FlameGraph
REPO=${PROJECTS_ROOT:-$HOME/projects}/nexus-bot-stress
OUT="$REPO/dashboard/deep_profile_$(date +%H%M%S)"
mkdir -p "$OUT"

# Ensure perf is unlocked
sudo sh -c 'echo -1 > /proc/sys/kernel/perf_event_paranoid' 2>/dev/null
sudo sh -c 'echo 0 > /proc/sys/kernel/kptr_restrict' 2>/dev/null

# Stress bot binary (use cached build)
BOT=${PROJECTS_ROOT:-$HOME/projects}/nexus-bot-stress/target/release/nexus-bot-stress
if [ ! -f "$BOT" ]; then
    echo "ERROR: bot binary not found. Run run_perf_bot.sh first."
    exit 1
fi

SERVER_PID=$(pidof crystalserver)
if [ -z "$SERVER_PID" ]; then
    echo "ERROR: crystalserver not running"
    exit 1
fi

echo "========================================"
echo "  DEEP PROFILING — Crystal PID: $SERVER_PID"
echo "  Output: $OUT"
echo "========================================"

# ============================================================================
# Start stress bot (200 bots, 4 minutes total)
# ============================================================================
echo ""
echo "[1/5] Starting stress bot (200 bots, 240s)..."
"$BOT" 200 --no-tui --duration 240 \
    --host 127.0.0.1 --game-port 7172 \
    --login-url http://127.0.0.1:7777/login \
    --appearances-dat "$REPO/data/appearances.dat" \
    --enable-walk --enable-attack --enable-spell \
    --login-delay-ms 200 --burst-size 5 --burst-pause-ms 500 \
    > "$OUT/bot.log" 2>&1 &
BOT_PID=$!

# Wait 30s for bots to connect and stabilize
sleep 30
echo "Bots warming up complete"

# ============================================================================
# 1. perf record with higher frequency (997 Hz, 90s)
# ============================================================================
echo ""
echo "[2/5] perf record @997Hz for 90s..."
sudo $PERF record -F 997 -g \
    --call-graph dwarf \
    -p $SERVER_PID \
    -o "$OUT/crystal.data" \
    -- sleep 90 2>&1 | tail -3

# ============================================================================
# 2. perf stat — hardware counters
# ============================================================================
echo ""
echo "[3/5] perf stat — hardware counters (30s)..."
sudo $PERF stat \
    -e cycles,instructions,cache-references,cache-misses,branches,branch-misses,context-switches,cpu-migrations,page-faults \
    -p $SERVER_PID \
    -- sleep 30 2>&1 > "$OUT/perf_stat.txt"
cat "$OUT/perf_stat.txt"

# ============================================================================
# 3. perf sched record — wakeup analysis
# ============================================================================
echo ""
echo "[4/5] perf sched (wakeups) for 30s..."
sudo $PERF sched record \
    -o "$OUT/sched.data" \
    -- sleep 30 2>&1 | tail -3

# ============================================================================
# 4. Per-thread state histogram via /proc
# ============================================================================
echo ""
echo "[5/5] Per-thread state snapshots..."
(
    for i in $(seq 1 20); do
        TS=$(date +%H:%M:%S)
        echo "=== [$TS] ==="
        for tid in $(ls /proc/$SERVER_PID/task/ 2>/dev/null); do
            NAME=$(cat /proc/$SERVER_PID/task/$tid/comm 2>/dev/null)
            STATE=$(awk '{print $3}' /proc/$SERVER_PID/task/$tid/stat 2>/dev/null)
            WCHAN=$(cat /proc/$SERVER_PID/task/$tid/wchan 2>/dev/null)
            echo "  tid=$tid name=$NAME state=$STATE wchan=$WCHAN"
        done
        sleep 2
    done
) > "$OUT/thread_states.txt"

# Wait for bot to finish
wait $BOT_PID 2>/dev/null || true

echo ""
echo "========================================"
echo "  GENERATING REPORTS"
echo "========================================"

# Fix ownership
sudo chown -R $USER:$USER "$OUT" 2>/dev/null

# Flamegraph
echo ""
echo "Generating flamegraph..."
$PERF script -i "$OUT/crystal.data" 2>/dev/null | \
    $FG/stackcollapse-perf.pl 2>/dev/null | \
    $FG/flamegraph.pl --title "Crystal DEEP (200 bots, 997Hz, 90s)" --colors red --width 2400 > "$OUT/crystal_flamegraph.svg" 2>/dev/null
if [ -s "$OUT/crystal_flamegraph.svg" ]; then
    echo "✓ $OUT/crystal_flamegraph.svg ($(du -k $OUT/crystal_flamegraph.svg | cut -f1) KB)"
fi

# Top functions report
echo ""
echo "=== TOP 30 FUNCTIONS (flat) ==="
$PERF report -g none --stdio -i "$OUT/crystal.data" 2>/dev/null | \
    awk '/^[ ]+[0-9]/ && !/^#/' | head -30 | tee "$OUT/top_functions.txt"

# Per-thread breakdown
echo ""
echo "=== PER-THREAD CPU DISTRIBUTION ==="
$PERF report --stdio -i "$OUT/crystal.data" --sort=comm 2>/dev/null | \
    awk '/^[ ]+[0-9]/ && !/^#/' | head -20 | tee "$OUT/per_thread.txt"

# Sched wakeup histogram
echo ""
echo "=== SCHED LATENCY (wakeups) ==="
$PERF sched latency -i "$OUT/sched.data" 2>/dev/null | head -30 | tee "$OUT/sched_latency.txt"

# Thread state histogram
echo ""
echo "=== THREAD STATES SUMMARY ==="
awk '/state=/ {
    match($0, /state=([A-Z])/, arr)
    if (arr[1] != "") states[arr[1]]++
}
END {
    for (s in states) printf "  %s: %d\n", s, states[s]
}' "$OUT/thread_states.txt" | tee "$OUT/state_summary.txt"

echo ""
echo "=== THREAD WCHAN (wait channels) — TOP 10 ==="
awk '/wchan=/ {
    match($0, /wchan=([^ ]+)/, arr)
    if (arr[1] != "") wchans[arr[1]]++
}
END {
    for (w in wchans) printf "%d %s\n", wchans[w], w
}' "$OUT/thread_states.txt" | sort -rn | head -10 | tee "$OUT/wchan_top.txt"

echo ""
echo "========================================"
echo "  DONE — Output: $OUT"
echo "========================================"
ls -la "$OUT/"
