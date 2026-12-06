#!/bin/bash
# Get flat perf report (top symbols only, no call graph)
PERF=perf

BOT_DATA=$(ls -t ${PROJECTS_ROOT:-$HOME/projects}/nexus-bot-stress/dashboard/perf_[0-9]*/perf.data 2>/dev/null | head -1)
FALCON_DATA=$(ls -t ${PROJECTS_ROOT:-$HOME/projects}/nexus-bot-stress/dashboard/perf_falcon_*/falcon.data 2>/dev/null | head -1)

echo "=== BOT TOP 30 FUNCTIONS ($BOT_DATA) ==="
$PERF report -g none --stdio -i "$BOT_DATA" 2>/dev/null | awk '/^[ ]+[0-9]/ && !/^#/' | head -30
echo ""
echo "=== FALCON TOP 40 FUNCTIONS ($FALCON_DATA) ==="
$PERF report -g none --stdio -i "$FALCON_DATA" 2>/dev/null | awk '/^[ ]+[0-9]/ && !/^#/' | head -40
