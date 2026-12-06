#!/bin/bash
# run_perf_bot.sh - Profile stress bot with perf on WSL
# Uses linux-tools-6.8.0-107/perf since WSL kernel perf is missing

set -e
export PATH="$HOME/.cargo/bin:/usr/local/cargo/bin:$PATH"
source "$HOME/.cargo/env" 2>/dev/null || true
PERF=perf
REPO=${PROJECTS_ROOT:-$HOME/projects}/nexus-bot-stress
OUT_DIR="$REPO/dashboard/perf_$(date +%H%M%S)"
mkdir -p "$OUT_DIR"

echo "=== Perf profiling setup ==="
echo "Perf: $PERF"
echo "Output: $OUT_DIR"

# Allow unprivileged perf
sudo sh -c 'echo -1 > /proc/sys/kernel/perf_event_paranoid' 2>/dev/null
sudo sh -c 'echo 0 > /proc/sys/kernel/kptr_restrict' 2>/dev/null

echo ""
echo "=== Building stress bot in WSL ==="
cd /tmp
if [ ! -d nexus-bot-stress ]; then
    cp -r "$REPO" nexus-bot-stress
    # Remove target dirs from the Windows copy
    rm -rf nexus-bot-stress/target nexus-bot-stress/target2 nexus-bot-stress/target3 nexus-bot-stress/target_console nexus-bot-stress/target_flame 2>/dev/null
fi
cd nexus-bot-stress

# Build with debug symbols. Use rust 1.89 to avoid 1.94 ICE in bot module.
cargo +1.89.0 build --profile profiling 2>&1 | tail -5

BIN="$PWD/target/profiling/nexus-bot-stress"
if [ ! -f "$BIN" ]; then
    echo "ERROR: binary not found at $BIN"
    ls target/profiling/ 2>/dev/null
    exit 1
fi
echo "Binary: $BIN"

echo ""
echo "=== Starting stress bot + perf record (120s, 99Hz) ==="
# Start bot in background
"$BIN" 200 --no-tui --duration 120 \
    --host 127.0.0.1 --game-port 7172 \
    --login-url http://127.0.0.1:7777/login \
    --appearances-dat data/appearances.dat \
    --enable-walk --enable-attack --enable-spell \
    --login-delay-ms 200 --burst-size 5 --burst-pause-ms 500 \
    > "$OUT_DIR/bot.log" 2>&1 &
BOT_PID=$!
echo "Bot PID: $BOT_PID"

# Wait 10s for bot to warm up then start profiling
sleep 10
echo "Starting perf record..."
sudo $PERF record -F 99 -g -p $BOT_PID -o "$OUT_DIR/perf.data" -- sleep 60 2>&1 | tail -5
echo "Perf record done"

# Wait for bot to finish
wait $BOT_PID 2>/dev/null

echo ""
echo "=== Generating perf report (top functions) ==="
sudo $PERF report --stdio -i "$OUT_DIR/perf.data" --percent-limit 0.5 2>&1 | head -60 > "$OUT_DIR/perf_report.txt"
cat "$OUT_DIR/perf_report.txt"

echo ""
echo "=== Generating flamegraph ==="
if ! command -v flamegraph.pl &> /dev/null; then
    echo "Installing FlameGraph tools..."
    cd /tmp
    git clone --depth 1 https://github.com/brendangregg/FlameGraph.git 2>&1 | tail -3 || true
    export PATH="/tmp/FlameGraph:$PATH"
fi

sudo $PERF script -i "$OUT_DIR/perf.data" 2>/dev/null | \
    /tmp/FlameGraph/stackcollapse-perf.pl 2>/dev/null | \
    /tmp/FlameGraph/flamegraph.pl --title "Stress Bot 200 bots" > "$OUT_DIR/flamegraph.svg" 2>/dev/null

if [ -s "$OUT_DIR/flamegraph.svg" ]; then
    echo "✓ Flamegraph generated: $OUT_DIR/flamegraph.svg ($(du -k $OUT_DIR/flamegraph.svg | cut -f1) KB)"
else
    echo "✗ Flamegraph failed — check perf.data"
fi

echo ""
echo "=== DONE ==="
echo "Output: $OUT_DIR"
ls -la "$OUT_DIR/"
