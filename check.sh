#!/bin/sh
# Verificação completa: Linux (clippy e testes) e Windows (clippy) em paralelo.
set -eu
cd "$(dirname "$0")"
cargo fmt --check
CARGO_TARGET_DIR=target/win cargo clippy -j2 --all-targets --target x86_64-pc-windows-gnu -- -D warnings &
windows=$!
CARGO_TARGET_DIR=target/linux cargo clippy -j2 --all-targets -- -D warnings
CARGO_TARGET_DIR=target/linux cargo test -j2
wait "$windows"
