#!/bin/bash
# run_perf_falcon.sh - Profile Falcon server with perf
set -e
PERF=perf
OUT_DIR=${PROJECTS_ROOT:-$HOME/projects}/nexus-bot-stress/dashboard/perf_falcon_$(date +%H%M%S)
mkdir -p "$OUT_DIR"

echo "=== Falcon perf profiling ==="
echo "Output: $OUT_DIR"

# Allow unprivileged perf
sudo sh -c 'echo -1 > /proc/sys/kernel/perf_event_paranoid' 2>/dev/null

# Get Falcon PID
FALCON_PID=$(pidof canary)
if [ -z "$FALCON_PID" ]; then
    echo "ERROR: canary not running"
    exit 1
fi
echo "Falcon PID: $FALCON_PID"

# Profile for 60s
echo "Profiling Falcon for 60s (wait 10s before starting)..."
sleep 10
sudo $PERF record -F 99 -g -p $FALCON_PID -o "$OUT_DIR/falcon.data" -- sleep 60 2>&1 | tail -5

# Generate report
echo ""
echo "=== Top Falcon functions ==="
sudo $PERF report --stdio -i "$OUT_DIR/falcon.data" --percent-limit 0.5 2>&1 | head -40 | tee "$OUT_DIR/falcon_report.txt"

# Flamegraph
if [ -d /tmp/FlameGraph ]; then
    echo ""
    echo "=== Generating Falcon flamegraph ==="
    sudo $PERF script -i "$OUT_DIR/falcon.data" 2>/dev/null | \
        /tmp/FlameGraph/stackcollapse-perf.pl 2>/dev/null | \
        /tmp/FlameGraph/flamegraph.pl --title "Falcon Server" --colors red > "$OUT_DIR/falcon_flamegraph.svg" 2>/dev/null
    if [ -s "$OUT_DIR/falcon_flamegraph.svg" ]; then
        echo "✓ Falcon flamegraph: $OUT_DIR/falcon_flamegraph.svg ($(du -k $OUT_DIR/falcon_flamegraph.svg | cut -f1) KB)"
    fi
fi

echo ""
echo "=== DONE ==="
ls -la "$OUT_DIR/"
