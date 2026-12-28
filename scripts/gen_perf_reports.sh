#!/bin/bash
# Generate perf reports and flamegraphs from captured perf.data files
PERF=perf
FG_DIR=/tmp/FlameGraph

# Find latest perf dirs
BOT_DIR=$(ls -td ${PROJECTS_ROOT:-$HOME/projects}/nexus-bot-stress/dashboard/perf_[0-9]* 2>/dev/null | head -1)
CRYSTAL_DIR=$(ls -td ${PROJECTS_ROOT:-$HOME/projects}/nexus-bot-stress/dashboard/perf_crystal_* 2>/dev/null | head -1)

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
echo "=== CRYSTAL perf directory: $CRYSTAL_DIR ==="
if [ -n "$CRYSTAL_DIR" ] && [ -f "$CRYSTAL_DIR/crystal.data" ]; then
    echo ""
    echo "--- Crystal top functions ---"
    $PERF report --stdio -i "$CRYSTAL_DIR/crystal.data" --percent-limit 0.5 --no-children 2>&1 | \
        sed -n '/^# Overhead/,/^$/p' | head -60 | tee "$CRYSTAL_DIR/crystal_top_functions.txt"

    echo ""
    echo "--- Crystal call graph ---"
    $PERF report --stdio -i "$CRYSTAL_DIR/crystal.data" --percent-limit 1.0 2>&1 | \
        sed -n '/^# Overhead/,/^$/p' | head -80 | tee "$CRYSTAL_DIR/crystal_callgraph.txt"

    echo ""
    echo "--- Generating Crystal flamegraph ---"
    $PERF script -i "$CRYSTAL_DIR/crystal.data" 2>/dev/null | \
        $FG_DIR/stackcollapse-perf.pl 2>/dev/null | \
        $FG_DIR/flamegraph.pl --title "Crystal Server" --colors red --width 1800 > "$CRYSTAL_DIR/flamegraph.svg" 2>/dev/null
    if [ -s "$CRYSTAL_DIR/flamegraph.svg" ]; then
        echo "✓ $CRYSTAL_DIR/flamegraph.svg ($(du -k $CRYSTAL_DIR/flamegraph.svg | cut -f1) KB)"
    else
        echo "✗ Crystal flamegraph failed"
    fi
fi

echo ""
echo "=== SUMMARY ==="
ls -la "$BOT_DIR/" 2>/dev/null
echo ""
ls -la "$CRYSTAL_DIR/" 2>/dev/null
