#!/bin/bash
# ab_profile_combat_sound.sh
# A/B profiling for the combatTileEffects sound-batching patch.
#
# Runs in two modes. User controls the branch switch + rebuild between
# invocations, so we never touch the server source working tree.
#
#   # 1. Make sure crystalserver is built from origin/main and running via systemd.
#   sudo bash scripts/ab_profile_combat_sound.sh capture baseline
#
#   # 2. Rebuild crystalserver from the perf branch, restart systemd, wait for warmup.
#   sudo bash scripts/ab_profile_combat_sound.sh capture patched
#
#   # 3. Compare.
#   bash scripts/ab_profile_combat_sound.sh compare
#
# "capture" produces an output dir under dashboard/ab_combat_sound/<label>/
# with perf.data, flamegraph, top-functions and focused frame counts.
# "compare" reads the two most recent labeled runs and writes ab_report.md.

set -euo pipefail

PERF=perf
FG=/tmp/FlameGraph
REPO=${PROJECTS_ROOT:-$HOME/projects}/nexus-bot-stress
ROOT_OUT="$REPO/dashboard/ab_combat_sound"

# Frames of interest: what the patch should remove or reduce.
FRAMES_OF_INTEREST=(
    "Spectators::find"
    "Game::sendSingleSoundEffect"
    "Game::sendDoubleSoundEffect"
    "Game::addMagicEffect"
    "Combat::combatTileEffects"
    "Combat::doCombatArea"
)

BOT_BIN=${PROJECTS_ROOT:-$HOME/projects}/nexus-bot-stress/target/release/nexus-bot-stress
BOT_COUNT=${BOT_COUNT:-200}
BOT_DURATION=${BOT_DURATION:-180}   # seconds total bot run
PROFILE_DURATION=${PROFILE_DURATION:-90}
BOT_WARMUP=${BOT_WARMUP:-30}

MODE=${1:-}
LABEL=${2:-}

usage() {
    sed -n '2,22p' "$0"
    exit 1
}

require_sudo() {
    if [ "$EUID" -ne 0 ]; then
        echo "ERROR: capture requires root (perf_event_paranoid + kptr_restrict)." >&2
        echo "Run: sudo bash $0 $*" >&2
        exit 1
    fi
}

capture_one() {
    local label="$1"
    [ -n "$label" ] || { echo "ERROR: label required (baseline|patched|<name>)"; exit 1; }

    local out="$ROOT_OUT/$(date +%Y%m%d_%H%M%S)_${label}"
    mkdir -p "$out"
    echo "=== capture label=$label output=$out ==="

    echo -1 > /proc/sys/kernel/perf_event_paranoid
    echo  0 > /proc/sys/kernel/kptr_restrict

    local server_pid
    server_pid=$(pidof crystalserver || true)
    [ -n "$server_pid" ] || { echo "ERROR: crystalserver not running"; exit 1; }
    echo "Crystal PID: $server_pid"

    # Record git state so the two runs can be cross-checked.
    local fs=${SERVER_SRC:-$HOME/projects/crystalserver}
    (
        echo "label=$label"
        echo "ts=$(date --iso-8601=seconds)"
        echo "server_pid=$server_pid"
        echo "bot_count=$BOT_COUNT"
        echo "bot_duration=$BOT_DURATION"
        echo "profile_duration=$PROFILE_DURATION"
        echo "profile_freq=997"
        git -C "$fs" rev-parse HEAD 2>/dev/null | sed 's/^/server_head=/'
        git -C "$fs" rev-parse --abbrev-ref HEAD 2>/dev/null | sed 's/^/server_branch=/'
    ) > "$out/meta.txt"

    [ -x "$BOT_BIN" ] || { echo "ERROR: bot binary missing: $BOT_BIN"; exit 1; }

    echo "[1/3] launching $BOT_COUNT bots for ${BOT_DURATION}s..."
    "$BOT_BIN" "$BOT_COUNT" --no-tui --duration "$BOT_DURATION" \
        --host 127.0.0.1 --game-port 7172 \
        --login-url http://127.0.0.1:7777/login \
        --appearances-dat "$REPO/data/appearances.dat" \
        --enable-walk --enable-attack --enable-spell \
        --login-delay-ms 200 --burst-size 5 --burst-pause-ms 500 \
        > "$out/bot.log" 2>&1 &
    local bot_pid=$!

    echo "waiting ${BOT_WARMUP}s for warmup..."
    sleep "$BOT_WARMUP"

    echo "[2/3] perf record -F 997 --call-graph dwarf for ${PROFILE_DURATION}s..."
    "$PERF" record -F 997 -g --call-graph dwarf \
        -p "$server_pid" \
        -o "$out/crystal.data" \
        -- sleep "$PROFILE_DURATION" 2>&1 | tail -3

    wait "$bot_pid" 2>/dev/null || true
    chown -R "$SUDO_USER:$SUDO_USER" "$out" 2>/dev/null || true

    echo "[3/3] reports..."
    "$PERF" report --stdio -i "$out/crystal.data" --percent-limit 0.1 --no-children 2>/dev/null \
        | sed -n '/^# Overhead/,/^$/p' | head -80 > "$out/top_functions.txt"

    # Focused percentages for the frames we care about.
    : > "$out/frames_of_interest.txt"
    for frame in "${FRAMES_OF_INTEREST[@]}"; do
        local pct
        pct=$(grep -F "$frame" "$out/top_functions.txt" | awk '{sum += $1} END { if (NR) printf "%.3f", sum; else print "0.000" }')
        printf "%-40s %s%%\n" "$frame" "$pct" >> "$out/frames_of_interest.txt"
    done
    cat "$out/frames_of_interest.txt"

    if [ -d "$FG" ]; then
        "$PERF" script -i "$out/crystal.data" 2>/dev/null \
            | "$FG/stackcollapse-perf.pl" 2>/dev/null \
            | "$FG/flamegraph.pl" --title "Crystal $label" --colors red --width 2400 \
            > "$out/flamegraph.svg" 2>/dev/null || true
    fi

    ln -sfn "$(basename "$out")" "$ROOT_OUT/latest_${label}"
    echo "done. symlink: $ROOT_OUT/latest_${label}"
}

compare_runs() {
    local baseline="$ROOT_OUT/latest_baseline"
    local patched="$ROOT_OUT/latest_patched"
    [ -d "$baseline" ] || { echo "ERROR: missing $baseline"; exit 1; }
    [ -d "$patched"  ] || { echo "ERROR: missing $patched";  exit 1; }

    local out="$ROOT_OUT/ab_report_$(date +%Y%m%d_%H%M%S).md"
    {
        echo "# A/B combat sound batching"
        echo
        echo "## Meta"
        echo
        echo '```'
        echo "### baseline"
        cat "$baseline/meta.txt"
        echo
        echo "### patched"
        cat "$patched/meta.txt"
        echo '```'
        echo
        echo "## Frames of interest (% self-time in crystalserver)"
        echo
        printf "| Frame | baseline | patched | delta |\n"
        printf "|---|---|---|---|\n"
        for frame in "${FRAMES_OF_INTEREST[@]}"; do
            local b p d
            b=$(grep -F "$frame" "$baseline/frames_of_interest.txt" | awk '{print $(NF)}' | tr -d '%' || echo 0)
            p=$(grep -F "$frame" "$patched/frames_of_interest.txt"  | awk '{print $(NF)}' | tr -d '%' || echo 0)
            b=${b:-0}; p=${p:-0}
            d=$(awk -v b="$b" -v p="$p" 'BEGIN { printf "%+0.3f", p - b }')
            printf "| %s | %s%% | %s%% | %s%% |\n" "$frame" "$b" "$p" "$d"
        done
        echo
        echo "## Top functions — baseline"
        echo '```'
        head -30 "$baseline/top_functions.txt"
        echo '```'
        echo
        echo "## Top functions — patched"
        echo '```'
        head -30 "$patched/top_functions.txt"
        echo '```'
    } > "$out"
    echo "report: $out"
    cat "$out"
}

case "$MODE" in
    capture)  require_sudo "$@"; capture_one "$LABEL" ;;
    compare)  compare_runs ;;
    *)        usage ;;
esac
