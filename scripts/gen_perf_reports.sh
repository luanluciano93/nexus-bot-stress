#!/bin/bash
# Generate perf reports and flamegraphs from captured perf.data files
PERF=perf
FG_DIR=/tmp/FlameGraph

# Find latest perf dirs
BOT_DIR=$(ls -td ${PROJECTS_ROOT:-$HOME/projects}/nexus-bot-stress/dashboard/perf_[0-9]* 2>/dev/null | head -1)
FALCON_DIR=$(ls -td ${PROJECTS_ROOT:-$HOME/projects}/nexus-bot-stress/dashboard/perf_falcon_* 2>/dev/null | head -1)

echo "=== BOT perf directory: $BOT_DIR ==="
if [ -n "$BOT_DIR" ] && [ -f "$BOT_DIR/perf.data" ]; then
    echo ""
    echo "--- Bot top functions ---"
    $PERF report --stdio -i "$BOT_DIR/perf.data" --percent-limit 0.5 --no-children 2>&1 | \
        sed -n '/^# Overhead/,/^$/p' | head -40 | tee "$BOT_DIR/bot_top_functions.txt"

    echo ""
    echo "--- Bot call graph (top 10 stacks) ---"
    $PERF report --stdio -i "$BOT_DIR/perf.data" --percent-limit 1.0 2>&1 | \
        sed -n '/^# Overhead/,/^$/p' | head -50 | tee "$BOT_DIR/bot_callgraph.txt"

    echo ""
    echo "--- Generating bot flamegraph ---"
    $PERF script -i "$BOT_DIR/perf.data" 2>/dev/null | \
        $FG_DIR/stackcollapse-perf.pl 2>/dev/null | \
        $FG_DIR/flamegraph.pl --title "Stress Bot 200 bots" --width 1800 > "$BOT_DIR/flamegraph.svg" 2>/dev/null
    if [ -s "$BOT_DIR/flamegraph.svg" ]; then
        echo "✓ $BOT_DIR/flamegraph.svg ($(du -k $BOT_DIR/flamegraph.svg | cut -f1) KB)"
    else
        echo "✗ Bot flamegraph failed"
    fi
fi

echo ""
echo "=== FALCON perf directory: $FALCON_DIR ==="
if [ -n "$FALCON_DIR" ] && [ -f "$FALCON_DIR/falcon.data" ]; then
    echo ""
    echo "--- Falcon top functions ---"
    $PERF report --stdio -i "$FALCON_DIR/falcon.data" --percent-limit 0.5 --no-children 2>&1 | \
        sed -n '/^# Overhead/,/^$/p' | head -60 | tee "$FALCON_DIR/falcon_top_functions.txt"

    echo ""
    echo "--- Falcon call graph ---"
    $PERF report --stdio -i "$FALCON_DIR/falcon.data" --percent-limit 1.0 2>&1 | \
        sed -n '/^# Overhead/,/^$/p' | head -80 | tee "$FALCON_DIR/falcon_callgraph.txt"

    echo ""
    echo "--- Generating Falcon flamegraph ---"
    $PERF script -i "$FALCON_DIR/falcon.data" 2>/dev/null | \
        $FG_DIR/stackcollapse-perf.pl 2>/dev/null | \
        $FG_DIR/flamegraph.pl --title "Falcon Server (Canary)" --colors red --width 1800 > "$FALCON_DIR/flamegraph.svg" 2>/dev/null
    if [ -s "$FALCON_DIR/flamegraph.svg" ]; then
        echo "✓ $FALCON_DIR/flamegraph.svg ($(du -k $FALCON_DIR/flamegraph.svg | cut -f1) KB)"
    else
        echo "✗ Falcon flamegraph failed"
    fi
fi

echo ""
echo "=== SUMMARY ==="
ls -la "$BOT_DIR/" 2>/dev/null
echo ""
ls -la "$FALCON_DIR/" 2>/dev/null
