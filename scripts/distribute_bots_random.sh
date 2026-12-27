#!/bin/bash
# distribute_bots_random.sh — distribui bots random pelos spawns do mapa data-crystal
# (o datapack custom do Crystal Server). Para o mapa global use distribute_bots_global.sh.
# Uso: bash distribute_bots_random.sh
set -e

WORLD=${DATAPACK_DIR:-$HOME/projects/crystalserver}/data-crystal/world
DB_USER="${DB_USER:-crystalserver}"
DB_PASS="${DB_PASS:-crystalserver}"
DB_NAME="${DB_NAME:-crystalserver}"
if [ -n "${DB_HOST:-}" ]; then
  CONN=(-h "$DB_HOST" -P "${DB_PORT:-3306}")
else
  CONN=(-S /run/mysqld/mysqld.sock)
fi

# Extrai centerx/centery/centerz como linhas "x y z" do arquivo de spawns
TMPFILE=$(mktemp)
grep -hoE 'centerx="[0-9]+" centery="[0-9]+" centerz="[0-9]+"' \
  "$WORLD"/world-monster.xml \
  | sed -E 's/centerx="([0-9]+)" centery="([0-9]+)" centerz="([0-9]+)"/\1 \2 \3/' \
  > "$TMPFILE"

SPOTS=$(wc -l < "$TMPFILE")
echo "found $SPOTS valid spawn spots"
[ "$SPOTS" -gt 0 ] || { echo "ERROR: no spawns found in $WORLD" >&2; exit 1; }

# Lista de IDs de stress bots ordenada
IDS=$(mysql "${CONN[@]}" -u "$DB_USER" -p"$DB_PASS" "$DB_NAME" -NBe \
  "SELECT id FROM players WHERE name LIKE 'StressBot%' ORDER BY id")
BOT_COUNT=$(echo "$IDS" | wc -l)
echo "found $BOT_COUNT stress bots"

# Shuffle spots 1000 vezes com repeticao (se spots < bots) OU unique se houver spots o bastante
# Aqui queremos random sampling com reposicao — cada bot pega um spot random
# (shuf -r = random com reposicao, -n = contador)
SHUFFLED=$(shuf -r -n "$BOT_COUNT" "$TMPFILE")

# Monta batch UPDATE via multi-statement transaction
SQL_FILE=$(mktemp)
{
  echo "START TRANSACTION;"
  paste -d' ' <(echo "$IDS") <(echo "$SHUFFLED") | while read ID X Y Z; do
    echo "UPDATE players SET posx=$X, posy=$Y, posz=$Z WHERE id=$ID;"
  done
  echo "COMMIT;"
} > "$SQL_FILE"

echo "applying SQL ($(wc -l < $SQL_FILE) statements)..."
mysql "${CONN[@]}" -u "$DB_USER" -p"$DB_PASS" "$DB_NAME" < "$SQL_FILE"

echo "verification:"
mysql "${CONN[@]}" -u "$DB_USER" -p"$DB_PASS" "$DB_NAME" -e "
  SELECT
    COUNT(*) as total,
    COUNT(DISTINCT CONCAT(posx,',',posy,',',posz)) as unique_spots,
    MIN(posx) as min_x, MAX(posx) as max_x,
    MIN(posy) as min_y, MAX(posy) as max_y,
    MIN(posz) as min_z, MAX(posz) as max_z
  FROM players WHERE name LIKE 'StressBot%';
"

rm -f "$TMPFILE" "$SQL_FILE"
