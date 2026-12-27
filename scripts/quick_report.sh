#!/bin/bash
# Quick report from captured deep_profile data
PERF=perf
OUT=${PROJECTS_ROOT:-$HOME/projects}/nexus-bot-stress/dashboard/deep_profile_024925

echo "========================================"
echo "  CRYSTAL DEEP PROFILE REPORT"
echo "========================================"
echo ""
echo "=== TOP 30 FLAT FUNCTIONS (28312 samples, 997Hz, 90s, 200 bots) ==="
$PERF report -g none --stdio -i $OUT/crystal.data 2>/dev/null | awk '/^[ ]+[0-9]/ && !/^#/' > $OUT/flat_top.txt
head -30 $OUT/flat_top.txt

echo ""
echo "=== PER-THREAD CPU DISTRIBUTION ==="
$PERF report --stdio -i $OUT/crystal.data --sort=comm,overhead 2>/dev/null | awk '/^[ ]+[0-9]/ && !/^#/' > $OUT/per_thread.txt
head -20 $OUT/per_thread.txt

echo ""
echo "=== PER-DSO (where CPU goes) ==="
$PERF report --stdio -i $OUT/crystal.data --sort=dso 2>/dev/null | awk '/^[ ]+[0-9]/ && !/^#/' > $OUT/per_dso.txt
head -15 $OUT/per_dso.txt

echo ""
echo "=== USER-SPACE ONLY (crystalserver binary, exclude kernel) ==="
$PERF report --stdio -i $OUT/crystal.data --dsos=crystalserver -g none 2>/dev/null | awk '/^[ ]+[0-9]/ && !/^#/' > $OUT/user_only.txt
head -40 $OUT/user_only.txt

echo ""
echo "=== THREAD STATES ANALYSIS ==="
awk '/state=/ {
    match($0, /state=([A-Z])/, arr)
    if (arr[1] != "") states[arr[1]]++
}
END {
    for (s in states) printf "  %s: %d\n", s, states[s]
}' $OUT/thread_states.txt

echo ""
echo "=== WAIT CHANNEL (wchan) HISTOGRAM ==="
awk '/wchan=/ {
    match($0, /wchan=([^ ]+)/, arr)
    if (arr[1] != "" && arr[1] != "0") wchans[arr[1]]++
}
END {
    for (w in wchans) printf "%d %s\n", wchans[w], w
}' $OUT/thread_states.txt | sort -rn | head -10

echo ""
echo "=== THREAD NAMES HISTOGRAM ==="
awk '/name=/ {
    match($0, /name=([^ ]+)/, arr)
    if (arr[1] != "") names[arr[1]]++
}
END {
    for (n in names) printf "%d %s\n", names[n], n
}' $OUT/thread_states.txt | sort -rn | head -15

echo ""
echo "=== Done. Files in $OUT ==="
