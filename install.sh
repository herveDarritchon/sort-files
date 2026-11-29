#!/usr/bin/env bash
# Compile en release puis lie le binaire dans ~/.bin (déjà dans le PATH).
# Le lien symbolique pointe vers target/release : chaque rebuild release
# met donc à jour la commande sans réexécuter ce script.
set -euo pipefail

cd "$(dirname "$0")"
cargo build --release "$@"

dest="${BIN_DIR:-$HOME/.bin}"
mkdir -p "$dest"
ln -sf "$PWD/target/release/sort-files" "$dest/sort-files"
echo "Lien créé : $dest/sort-files -> $PWD/target/release/sort-files"
