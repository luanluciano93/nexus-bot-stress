#!/bin/bash
# run_perf_crystal.sh - Profile Crystal Server with perf
set -e
PERF=perf
OUT_DIR=${PROJECTS_ROOT:-$HOME/projects}/nexus-bot-stress/dashboard/perf_crystal_$(date +%H%M%S)
mkdir -p "$OUT_DIR"

echo "=== Crystal perf profiling ==="
echo "Output: $OUT_DIR"

# Allow unprivileged perf
sudo sh -c 'echo -1 > /proc/sys/kernel/perf_event_paranoid' 2>/dev/null

# Get Crystal PID
SERVER_PID=$(pidof crystalserver)
if [ -z "$SERVER_PID" ]; then
    echo "ERROR: crystalserver not running"
    exit 1
fi
echo "Crystal PID: $SERVER_PID"

# Profile for 60s
echo "Profiling Crystal for 60s (wait 10s before starting)..."
sleep 10
sudo $PERF record -F 99 -g -p $SERVER_PID -o "$OUT_DIR/crystal.data" -- sleep 60 2>&1 | tail -5

# Generate report
echo ""
echo "=== Top Crystal functions ==="
sudo $PERF report --stdio -i "$OUT_DIR/crystal.data" --percent-limit 0.5 2>&1 | head -40 | tee "$OUT_DIR/crystal_report.txt"

# Flamegraph
if [ -d /tmp/FlameGraph ]; then
    echo ""
    echo "=== Generating Crystal flamegraph ==="
    sudo $PERF script -i "$OUT_DIR/crystal.data" 2>/dev/null | \
        /tmp/FlameGraph/stackcollapse-perf.pl 2>/dev/null | \
        /tmp/FlameGraph/flamegraph.pl --title "Crystal Server" --colors red > "$OUT_DIR/crystal_flamegraph.svg" 2>/dev/null
    if [ -s "$OUT_DIR/crystal_flamegraph.svg" ]; then
        echo "✓ Crystal flamegraph: $OUT_DIR/crystal_flamegraph.svg ($(du -k $OUT_DIR/crystal_flamegraph.svg | cut -f1) KB)"
    fi
fi

echo ""
echo "=== DONE ==="
ls -la "$OUT_DIR/"
