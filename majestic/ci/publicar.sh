#!/usr/bin/env bash
# Pone al día una Release en su sitio, para que su enlace no cambie ni deje de funcionar a medias:
#   publicar.sh <etiqueta> <título> <archivo de notas> <archivos…>      (con GH_TOKEN, GITHUB_REPOSITORY y GITHUB_SHA)
set -euo pipefail
etiqueta=$1 titulo=$2 notas=$3; shift 3
repo=$GITHUB_REPOSITORY
# GitHub no deja al token de Actions poner una etiqueta en un commit cuyos workflows ya no son los de main: entonces va
# a main. Las notas dicen siempre el commit compilado.
destino=$GITHUB_SHA
main=$(gh api "repos/$repo/commits/main" --jq .sha)
if [[ "$main" != "$GITHUB_SHA" ]] && gh api "repos/$repo/compare/$GITHUB_SHA...$main" --jq '.files[]?.filename' |
  grep -q '^\.github/workflows/'; then
  destino=$main
fi
if gh release view "$etiqueta" --repo "$repo" > /dev/null 2>&1; then
  gh release upload "$etiqueta" --repo "$repo" --clobber "$@"
  gh api -X PATCH "repos/$repo/git/refs/tags/$etiqueta" -f sha="$destino" -F force=true > /dev/null
  gh release edit "$etiqueta" --repo "$repo" --title "$titulo" --notes-file "$notas"
else
  gh release create "$etiqueta" --repo "$repo" --target "$destino" --title "$titulo" --notes-file "$notas" "$@"
fi
gh release view "$etiqueta" --repo "$repo" --json tagName,assets --jq '{tagName, assets: [.assets[].name]}'
