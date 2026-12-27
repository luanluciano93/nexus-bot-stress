#!/bin/bash
# setup.sh — prepara o banco do Crystal Server para os bots (serviço `setup` do compose).
# Pode rodar de novo: só mexe nas contas NNNN@stressbot.com e nos personagens "StressBot N".
set -euo pipefail

SCRIPTS=/app/scripts
DOMAIN=stressbot.com
export DB_HOST DB_PORT DB_USER DB_PASS DB_NAME DATAPACK_DIR

die() { echo "ERRO: $*" >&2; exit 1; }

[[ $BOT_COUNT =~ ^[1-9][0-9]{0,3}$ ]] || die "BOT_COUNT deve ser um número de 1 a 9999 (recebi '$BOT_COUNT')"
case "$BOT_MAP" in
    global | crystal | baiak | temple) ;;
    *) die "BOT_MAP inválido: '$BOT_MAP' (use global, crystal, baiak ou temple)" ;;
esac

db() {
    MYSQL_PWD="$DB_PASS" mysql --default-character-set=utf8 \
        -h "$DB_HOST" -P "$DB_PORT" -u "$DB_USER" "$DB_NAME" "$@"
}

echo "[1/4] aguardando o banco $DB_NAME em $DB_HOST:$DB_PORT..."
for try in $(seq 30); do
    # A tabela players confirma que o schema.sql do Crystal já foi importado.
    if err=$(db -NBe 'SELECT 1 FROM players LIMIT 1' 2>&1 >/dev/null); then break; fi
    [ "$try" -lt 30 ] || die "banco indisponível: $err"
    sleep 2
done

echo "      aguardando o servidor em $SERVER_HOST:$SERVER_PORT (carregar o mapa pode levar minutos)..."
for try in $(seq 100); do
    if timeout 3 bash -c 'exec 3<>"/dev/tcp/$0/$1"' "$SERVER_HOST" "$SERVER_PORT" 2>/dev/null; then break; fi
    [ "$try" -lt 100 ] || die "o servidor não abriu a porta $SERVER_PORT em $SERVER_HOST em 5 minutos"
    sleep 3
done

# O servidor regrava o personagem no logout, desfazendo o que mudarmos com ele online. Quem
# ficou em combate no teste anterior demora a sair; o bot retoma esse personagem como está.
for try in $(seq 10); do
    online=$(db -NBe "SELECT COUNT(*) FROM players_online o JOIN players p ON p.id = o.player_id WHERE p.name LIKE 'StressBot %'")
    [ "$online" -gt 0 ] || break
    [ "$try" -gt 1 ] || echo "      $online bots ainda online, aguardando até 30 s..."
    [ "$try" -lt 10 ] || echo "      AVISO: $online bots continuam online e vão manter posição e itens atuais"
    sleep 3
done

echo "[2/4] criando $BOT_COUNT contas e personagens..."
# O Crystal aceita SHA1 (padrão do config.lua.dist) ou Argon2id.
hash=$(printf %s "$BOT_PASSWORD" | sha1sum | cut -d' ' -f1)
{
    echo "START TRANSACTION;"
    for i in $(seq "$BOT_COUNT"); do
        email=$(printf '%04d@%s' "$i" "$DOMAIN")
        cat <<SQL
INSERT INTO accounts (name, email, password, type, premdays, creation)
VALUES ('$email', '$email', '$hash', 1, 365, UNIX_TIMESTAMP())
ON DUPLICATE KEY UPDATE password = VALUES(password);
INSERT INTO players (name, account_id, conditions)
SELECT 'StressBot $i', id, '' FROM accounts WHERE name = '$email'
ON DUPLICATE KEY UPDATE name = players.name;
SQL
    done
    echo "COMMIT;"
} | db

echo "[3/4] ajustando nível, skills e equipamento..."
db < "$SCRIPTS/fix_bots_complete.sql" > /dev/null

echo "[4/4] distribuindo os bots (BOT_MAP=$BOT_MAP)..."
case "$BOT_MAP" in
    global)  bash "$SCRIPTS/distribute_bots_global.sh" ;;
    crystal) bash "$SCRIPTS/distribute_bots_random.sh" ;;
    baiak)   db < "$SCRIPTS/distribute_bots.sql" ;;
    # (0,0,0) faz o Crystal colocar o personagem no templo da cidade dele.
    temple)  db -e "UPDATE players SET posx = 0, posy = 0, posz = 0 WHERE name LIKE 'StressBot %'" ;;
esac

echo "pronto: $BOT_COUNT bots, contas 0001@$DOMAIN a $(printf '%04d' "$BOT_COUNT")@$DOMAIN"
