#!/bin/bash
# distribute_bots_global.sh — random distribution dos bots no mapa data-global do Crystal Server
set -e
DP=${DATAPACK_DIR:-$HOME/projects/crystalserver}
USER="${DB_USER:-crystalserver}"
PASS="${DB_PASS:-crystalserver}"
DB="${DB_NAME:-crystalserver}"
if [ -n "${DB_HOST:-}" ]; then
  CONN=(-h "$DB_HOST" -P "${DB_PORT:-3306}")
else
  CONN=(-S /run/mysqld/mysqld.sock)
fi

TMP=$(mktemp)
grep -hoE 'centerx="[0-9]+" centery="[0-9]+" centerz="[0-9]+"' \
  "$DP/data-global/world/world-monster.xml" \
  "$DP/data-global/world/custom/"*-monster.xml 2>/dev/null \
  | sed -E 's/centerx="([0-9]+)" centery="([0-9]+)" centerz="([0-9]+)"/\1 \2 \3/' \
  > "$TMP"
TOTAL_SPOTS=$(wc -l < "$TMP")
echo "total_spawn_spots=$TOTAL_SPOTS"
[ "$TOTAL_SPOTS" -gt 0 ] || { echo "ERROR: no spawns found in $DP/data-global/world" >&2; exit 1; }

IDS=$(mysql "${CONN[@]}" -u "$USER" -p"$PASS" "$DB" -NBe "SELECT id FROM players WHERE name LIKE 'StressBot%' ORDER BY id")
BOT_COUNT=$(echo "$IDS" | wc -l)
echo "stress_bots=$BOT_COUNT"

SHUF=$(shuf -r -n "$BOT_COUNT" "$TMP")
SQL=$(mktemp)
{
  echo "START TRANSACTION;"
  paste -d' ' <(echo "$IDS") <(echo "$SHUF") | while read ID X Y Z; do
    echo "UPDATE players SET posx=$X, posy=$Y, posz=$Z WHERE id=$ID;"
  done
  echo "COMMIT;"
} > "$SQL"

echo "applying $(wc -l < $SQL) SQL lines..."
mysql "${CONN[@]}" -u "$USER" -p"$PASS" "$DB" < "$SQL"

mysql "${CONN[@]}" -u "$USER" -p"$PASS" "$DB" -e "
  SELECT
    COUNT(*) as total,
    COUNT(DISTINCT CONCAT(posx,',',posy,',',posz)) as unique_spots,
    MIN(posx) as min_x, MAX(posx) as max_x,
    MIN(posy) as min_y, MAX(posy) as max_y,
    MIN(posz) as min_z, MAX(posz) as max_z
  FROM players WHERE name LIKE 'StressBot%';
"

rm -f "$TMP" "$SQL"
