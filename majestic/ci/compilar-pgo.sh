#!/usr/bin/env bash
# compilar-pgo.sh <destino de Rust>: compila el motor, lo pone a jugar con el banco para ver qué hace de verdad y lo
# vuelve a compilar con lo aprendido. Queda en target/<destino>/release, y el banco en target/debug.
#
# Las dos compilaciones llevan los mismos ajustes: si cambia el perfil de Cargo, cambian los nombres internos de las
# funciones y lo aprendido no vale. Con `--target`, las banderas no llegan a los scripts de compilación.
set -euo pipefail
destino=$1
exe=
if [[ $destino == *windows* ]]; then exe=.exe; fi
temporal=${RUNNER_TEMP:-$(mktemp -d)}
raiz=$(rustc --print sysroot)
if command -v cygpath >/dev/null; then
  temporal=$(cygpath -m "$temporal")
  raiz=$(cygpath -u "$raiz")
fi
banderas=${RUSTFLAGS:-}
profdata=$(ls "$raiz"/lib/rustlib/*/bin/llvm-profdata* | head -1)

CARGO_PROFILE_DEV_OPT_LEVEL=1 env -u RUSTFLAGS cargo build --locked -p majestic-banco

rm -rf "$temporal/pgo" "$temporal/aprende"
RUSTFLAGS="$banderas -Cprofile-generate=$temporal/pgo --cfg majestic_pgo" \
  cargo build --release --locked --target "$destino" --target-dir "$temporal/aprende" -p pumpkin
"target/debug/majestic-banco$exe" --motor "$temporal/aprende/$destino/release/pumpkin$exe" --segundos 30
"target/debug/majestic-banco$exe" --motor "$temporal/aprende/$destino/release/pumpkin$exe" --segundos 15 \
  --escenas juntos,criaturas --bedrock
if ! ls "$temporal"/pgo/*.profraw >/dev/null 2>&1; then
  echo "::error::el motor no ha dejado lo aprendido"; exit 1
fi
"$profdata" merge -o "$temporal/pgo.profdata" "$temporal/pgo"
rm -rf "$temporal/pgo" "$temporal/aprende"

RUSTFLAGS="$banderas -Cprofile-use=$temporal/pgo.profdata" \
  cargo build --release --locked --target "$destino" -p pumpkin
