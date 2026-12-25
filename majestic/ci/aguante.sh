#!/usr/bin/env bash
# aguante.sh <nadie|jugadores>: un mundo hecho con el motor anterior, el panel abierto, se actualiza y se deja encendido
# seis minutos. Si el proceso del motor cambia, es que se ha apagado o reiniciado solo.
set -uo pipefail
gente=$1
H=./MajesticHost.exe
MAJESTIC_HOST_DATOS=$(cygpath -m "$RUNNER_TEMP/datos"); export MAJESTIC_HOST_DATOS
mkdir -p aguante "$MAJESTIC_HOST_DATOS/motor/anterior"
cp anterior/majestic-motor-windows-x64-v3.exe "$MAJESTIC_HOST_DATOS/motor/anterior/"
echo '{"version":"anterior","minecraft":"26.4.1","configuracion":"core.toml","archivos":{}}' > "$MAJESTIC_HOST_DATOS/motor/motor.json"
motores() { tasklist //fo csv //nh | grep -i 'majestic-motor' | cut -d, -f2 | tr -d '"\r' | sort | tr '\n' ' '; }
visita() {
  timeout 60 target/debug/majestic-banco.exe --visitar 127.0.0.1:25565 --jugadores 2 --segundos 20 --velocidad 10 2>&1 | tail -1
  timeout 60 target/debug/majestic-banco.exe --visitar 127.0.0.1:19132 --bedrock --jugadores 1 --segundos 20 --velocidad 10 2>&1 | tail -1
}

$H crear Mio --jugadores 10 --modo creative --bedrock --sin-cuentas --para este-pc | cat
$H config mio networking.java.encryption false | cat
$H config mio networking.bedrock.online_mode false | cat
powershell -File majestic/ci/fotos.ps1 -Programa "$(cygpath -w "$PWD/MajesticHost.exe")" -Carpeta "$(cygpath -w "$PWD/aguante")" -Fotos 60 -Cada 7 &
sleep 8
echo "── con el motor anterior"; $H encender mio | cat; sleep 5; $H estado mio | cat
if [[ $gente == jugadores ]]; then visita; fi
$H apagar mio | cat; sleep 3
echo "── actualizar"; $H motor bajar 2>&1 | tail -1; $H encender mio | cat
sleep 3; antes=$(motores); echo "motor: $antes"
($H consola mio < /dev/null | while IFS= read -r l; do echo "$(date +%T) $l"; done) > aguante/consola.txt 2>&1 &
mal=0; fin=$((SECONDS + 360))
while ((SECONDS < fin)); do
  if [[ $gente == jugadores ]]; then visita >> aguante/jugadores.txt; else sleep 10; fi
  ahora=$(motores)
  echo "$(date +%T) motor $ahora· $($H estado mio | head -2 | tr '\r\n' '  ')" | tee -a aguante/estado.txt
  if [[ $ahora != "$antes" ]]; then echo "::error::el motor ha cambiado: $antes → $ahora"; mal=1; antes=$ahora; fi
done
cp -r "$MAJESTIC_HOST_DATOS/servidores/mio/logs" aguante/ 2>/dev/null
echo "── consola"; tail -40 aguante/consola.txt | cut -c1-220
cat aguante/jugadores.txt aguante/panel.txt 2>/dev/null
$H apagar mio | cat
exit $mal
