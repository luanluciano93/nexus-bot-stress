#!/bin/bash
# distribute_bots_random.sh — distribui bots random pelos spawns validos do baiak map WSL
# Uso: bash distribute_bots_random.sh
# Alvos: hunts-easy, hunts-medium, hunts-hard, hunts-challlenge, exclusive-caves
set -e

WORLD=${DATAPACK_DIR:-$HOME/projects/canary}/data-canary/world/custom
DB_SOCK=/run/mysqld/mysqld.sock
DB_USER="${DB_USER:-canary}"
DB_PASS="${DB_PASS:-canary}"
DB_NAME=canary

# Extrai centerx/centery/centerz como linhas "x y z" dos arquivos de hunts + exclusive
# (evita baiak-monster.xml = main world; quests = scripted; bosses/events = 0)
TMPFILE=$(mktemp)
grep -hoE 'centerx="[0-9]+" centery="[0-9]+" centerz="[0-9]+"' \
  "$WORLD"/hunts-easy-monster.xml \
  "$WORLD"/hunts-medium-monster.xml \
  "$WORLD"/hunts-hard-monster.xml \
  "$WORLD"/hunts-challlenge-monster.xml \
  "$WORLD"/exclusive-caves-monster.xml \
  | sed -E 's/centerx="([0-9]+)" centery="([0-9]+)" centerz="([0-9]+)"/\1 \2 \3/' \
  > "$TMPFILE"

SPOTS=$(wc -l < "$TMPFILE")
echo "found $SPOTS valid spawn spots"

# Lista de IDs de stress bots ordenada
IDS=$(mysql -S "$DB_SOCK" -u "$DB_USER" -p"$DB_PASS" "$DB_NAME" -NBe \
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
mysql -S "$DB_SOCK" -u "$DB_USER" -p"$DB_PASS" "$DB_NAME" < "$SQL_FILE" 2>&1 | tail -3

echo "verification:"
mysql -S "$DB_SOCK" -u "$DB_USER" -p"$DB_PASS" "$DB_NAME" -e "
  SELECT
    COUNT(*) as total,
    COUNT(DISTINCT CONCAT(posx,',',posy,',',posz)) as unique_spots,
    MIN(posx) as min_x, MAX(posx) as max_x,
    MIN(posy) as min_y, MAX(posy) as max_y,
    MIN(posz) as min_z, MAX(posz) as max_z
  FROM players WHERE name LIKE 'StressBot%';
"

rm -f "$TMPFILE" "$SQL_FILE"
