#!/usr/bin/env bash
# Monta un servidor de verdad con la línea de comandos: crearlo, bajar el motor, encenderlo, mandar un comando, copiar,
# cambiar una opción, tirarlo, ver que vuelve solo, volver a la copia y apagarlo.   probar.sh <majestic-host-cli>
set -euo pipefail
H=$(realpath "$1")
MAJESTIC_HOST_DATOS=$(mktemp -d); export MAJESTIC_HOST_DATOS
if command -v cygpath > /dev/null; then MAJESTIC_HOST_DATOS=$(cygpath -m "$MAJESTIC_HOST_DATOS"); fi
S="$MAJESTIC_HOST_DATOS/servidores/prueba-nandu"
paso() { echo "── $*"; }
mal() { echo "::error::$*"; "$H" consola prueba-nandu < /dev/null | tail -30 || true; exit 1; }
espera() { # espera <segundos> <texto que tiene que salir en el estado>
  for _ in $(seq $(($1 * 4))); do "$H" estado prueba-nandu | grep -q "$2" && return 0; sleep 0.25; done
  "$H" estado prueba-nandu; mal "no llega a «$2»"
}
trap '"$H" forzar prueba-nandu > /dev/null 2>&1 || true' EXIT

"$H" equipo
if [[ -z "${MAJESTIC_HOST_MOTOR:-}" ]]; then paso bajar el motor; "$H" motor bajar; fi
paso crear; "$H" crear "Prueba Ñandú" --puerto 25599 --jugadores 5 --semilla hola --para dedicado
paso encender; timeout 60 "$H" encender prueba-nandu | cat || mal "quien lee lo que dice se queda esperando"
# Como el panel cuando nadie toca nada: conectado sin mandar una palabra. No se le puede echar.
paso mirar callado; codigo=0; timeout 12 "$H" consola prueba-nandu < /dev/null > /dev/null || codigo=$?
[[ $codigo == 124 ]] || mal "a quien solo mira se le echa"
"$H" estado prueba-nandu
# La máquina de GitHub es compartida y a veces se para un momento: tiene 20 segundos para coger el ritmo.
espera 20 '^\(19\|20\)[.,]'
paso comando; "$H" comando prueba-nandu say hola a todos; sleep 1
(timeout 3 "$H" consola prueba-nandu < /dev/null || true) > "$MAJESTIC_HOST_DATOS/consola.txt"; grep -q 'hola a todos' "$MAJESTIC_HOST_DATOS/consola.txt" || mal "el comando no llega"
paso copiar; copia=$("$H" copiar prueba-nandu de prueba | awk '{print $1}'); echo "$copia"
paso opción; "$H" config prueba-nandu networking.java.max_players 7
# El motor publicado puede ser aún el que lo guardaba en `pumpkin.toml`.
{ cat "$S"/core.toml "$S"/pumpkin.toml 2> /dev/null || true; } | grep -q 'max_players = 7' || mal "la opción no se guarda"
paso tirarlo
if [[ "${OS:-}" == Windows_NT ]]; then
  taskkill //F //IM 'majestic-motor*'
else
  pkill -9 -P "$(sed -n 's/.*"pid": *\([0-9]*\).*/\1/p' "$S/guardian.json")"
fi
sleep 1; espera 30 encendido
paso apagar; "$H" apagar prueba-nandu
paso volver a la copia; echo marca > "$S/world/marca.txt"; "$H" restaurar prueba-nandu "$copia"
[[ ! -e "$S/world/marca.txt" ]] || mal "la copia no ha sustituido al mundo"
paso encender lo restaurado; "$H" encender prueba-nandu; "$H" apagar prueba-nandu
paso borrar; "$H" borrar prueba-nandu --de-verdad; [[ ! -e "$S" ]] || mal "no se ha borrado"
echo "todo bien"
