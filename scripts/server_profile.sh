#!/bin/bash
# server_profile.sh - Captura métricas do Crystal Server durante stress test
# Uso: ./scripts/server_profile.sh <duration_seconds> [output_dir]

DURATION="${1:-300}"
OUT="${2:-dashboard/server_profile_$(date +%H%M%S)}"
mkdir -p "$OUT"

echo "=== Server Profiling: ${DURATION}s → $OUT ==="
echo "Start: $(date)"

# 1. CPU/RAM samples via top/ps every 5s
(
    for i in $(seq 1 $((DURATION/5))); do
        TS=$(date +%H:%M:%S)
        # Crystal Server process
        CAN=$(ps -p $(pidof crystalserver 2>/dev/null) -o pid,%cpu,%mem,rss,vsz,nlwp --no-headers 2>/dev/null)
        # MariaDB
        MDB=$(ps -p $(pidof mariadbd 2>/dev/null) -o pid,%cpu,%mem,rss --no-headers 2>/dev/null)
        # Login server
        LGN=$(pgrep -f "${LOGIN_PROC:-login}" | head -1)
        LGN_STATS=""
        if [ -n "$LGN" ]; then
            LGN_STATS=$(ps -p $LGN -o pid,%cpu,%mem,rss --no-headers 2>/dev/null)
        fi
        echo "[$TS] crystalserver: $CAN"
        echo "[$TS] mariadb: $MDB"
        echo "[$TS] login: $LGN_STATS"
        echo "---"
        sleep 5
    done
) > "$OUT/resources.log" &
RES_PID=$!

# 2. Network - connections to port 7172
(
    for i in $(seq 1 $((DURATION/5))); do
        TS=$(date +%H:%M:%S)
        EST=$(ss -tan 2>/dev/null | grep ':7172 ' | grep ESTAB | wc -l)
        TW=$(ss -tan 2>/dev/null | grep ':7172 ' | grep TIME-WAIT | wc -l)
        LGN_EST=$(ss -tan 2>/dev/null | grep ':9876 ' | grep ESTAB | wc -l)
        MYSQL_EST=$(ss -tan 2>/dev/null | grep ':3306 ' | grep ESTAB | wc -l)
        echo "[$TS] game_est=$EST time_wait=$TW login_est=$LGN_EST mysql_est=$MYSQL_EST"
        sleep 5
    done
) > "$OUT/connections.log" &
NET_PID=$!

# 3. Crystal /metrics endpoint - grab raw metrics every 10s
(
    for i in $(seq 1 $((DURATION/10))); do
        TS=$(date +%H:%M:%S)
        echo "=== [$TS] ===" >> "$OUT/crystal_metrics.log"
        curl -s http://localhost:9464/metrics 2>/dev/null | \
            grep -E "^(query_latency|lua_latency|task_latency|lock_latency|operations_per_second|players_online)" | \
            head -40 >> "$OUT/crystal_metrics.log"
        sleep 10
    done
) &
MET_PID=$!

# 4. System load
(
    for i in $(seq 1 $((DURATION/5))); do
        TS=$(date +%H:%M:%S)
        LOAD=$(uptime | awk -F'load average:' '{print $2}')
        MEM=$(free -m | grep Mem: | awk '{printf "used=%dMB avail=%dMB", $3, $7}')
        echo "[$TS] load=$LOAD mem=$MEM"
        sleep 5
    done
) > "$OUT/system.log" &
SYS_PID=$!

echo "PIDs: res=$RES_PID net=$NET_PID met=$MET_PID sys=$SYS_PID"
echo "Waiting ${DURATION}s..."
sleep "$DURATION"

# Ensure all finished
wait $RES_PID $NET_PID $MET_PID $SYS_PID 2>/dev/null

echo "End: $(date)"
echo ""
echo "=== SUMMARY ==="
echo "Output dir: $OUT"
echo ""
echo "Resource samples: $(wc -l < $OUT/resources.log)"
echo "Connection samples: $(wc -l < $OUT/connections.log)"
echo "Crystal metric snapshots: $(grep -c '=== \[' $OUT/crystal_metrics.log)"
echo ""
echo "Crystal peak CPU: $(grep -oP 'crystalserver.*?\d+\.\d+' $OUT/resources.log 2>/dev/null | awk '{print $3}' | sort -rn | head -1 || echo 'N/A')"
echo "Crystal peak RSS: $(awk '/crystalserver:/{print $(NF-2)}' $OUT/resources.log | sort -rn | head -1) KB"
echo "MariaDB peak CPU: $(awk '/mariadb:/{print $(NF-2)}' $OUT/resources.log | sort -rn | head -1)"
echo "Peak game connections: $(awk '/game_est=/{gsub(/game_est=/, \"\"); gsub(/ .*/, \"\"); print}' $OUT/connections.log | sort -rn | head -1)"
