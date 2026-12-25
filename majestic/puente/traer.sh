#!/usr/bin/env bash
# Deja en ./puente el código del puente en su commit y con nuestros arreglos. Compila contra las interfaces del motor,
# que busca en ./Pumpkin.   ORIGEN=<repo> COMMIT=<commit> traer.sh      (con este repositorio en ./motor)
set -euo pipefail
git init -q puente
git -C puente config core.autocrlf false
git -C puente fetch -q --depth 1 "$ORIGEN" "$COMMIT"
git -C puente checkout -q FETCH_HEAD
git -C puente apply --verbose ../motor/majestic/puente/arreglos.patch
if [[ ! -e Pumpkin ]]; then
  # Los enlaces de Windows piden permisos: mejor una copia de lo que lee.
  if [[ "${OS:-}" == Windows_NT ]]; then cp -r motor Pumpkin; else ln -s motor Pumpkin; fi
fi
