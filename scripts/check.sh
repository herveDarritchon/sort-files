#!/usr/bin/env sh
# Mêmes vérifications que la CI (.github/workflows/ci.yml). À lancer avant tout commit.
set -eu
cd "$(dirname "$0")/.."

cargo build --all-targets --locked
cargo test --locked
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
echo "OK : build, tests, fmt et clippy passent."
