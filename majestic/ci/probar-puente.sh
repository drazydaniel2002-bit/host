#!/usr/bin/env bash
# El puente de Paper como lo pondría cualquiera: bajarlo con su Java, añadir LuckPerms, encender, mandarle un comando y que
# conteste.   probar-puente.sh <majestic-host-cli>
set -euo pipefail
H=$(realpath "$1")
MAJESTIC_HOST_DATOS=$(mktemp -d); export MAJESTIC_HOST_DATOS
if command -v cygpath > /dev/null; then MAJESTIC_HOST_DATOS=$(cygpath -m "$MAJESTIC_HOST_DATOS"); fi
D="$MAJESTIC_HOST_DATOS"
paso() { echo "── $*"; }
consola() { (timeout 3 "$H" consola con-puente < /dev/null || true) > "$D/consola.txt"; }
mal() { echo "::error::$*"; consola; tail -60 "$D/consola.txt"; exit 1; }
trap '"$H" forzar con-puente > /dev/null 2>&1 || true' EXIT

if [[ -z "${MAJESTIC_HOST_MOTOR:-}" ]]; then paso bajar el motor; "$H" motor bajar; fi
paso crear; "$H" crear "Con puente" --puerto 25598 --jugadores 5 --para dedicado
paso el puente; "$H" puente con-puente poner; "$H" puente con-puente
paso LuckPerms
curl -fsSL -A majestic-host 'https://api.modrinth.com/v2/project/luckperms/version?loaders=%5B%22paper%22%5D' -o "$D/versiones.json"
url=$(grep -o 'https://cdn.modrinth.com/[^"]*Bukkit[^"]*\.jar' "$D/versiones.json" | head -1)
curl -fsSL -A majestic-host "$url" -o "$D/LuckPerms.jar"
"$H" anadir con-puente "$D/LuckPerms.jar"; "$H" plugins con-puente
paso encender; "$H" encender con-puente
for _ in $(seq 80); do consola; grep -q 'plugins enabled' "$D/consola.txt" && break; sleep 1; done
grep -q 'Enabling LuckPerms' "$D/consola.txt" || mal "LuckPerms no ha cargado"
"$H" estado con-puente
paso que conteste; "$H" comando con-puente lp info; sleep 2; consola
grep -q 'Running LuckPerms' "$D/consola.txt" || mal "LuckPerms no contesta"
grep -m1 'Running LuckPerms' "$D/consola.txt"
echo "líneas en la consola: $(wc -l < "$D/consola.txt")"
paso apagar; "$H" apagar con-puente
echo "todo bien"
