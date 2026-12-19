#!/bin/sh
# Build the same Rust scene pass for a single Apple architecture.
set -eu
case "${1:-}" in
    aarch64-apple-ios|aarch64-apple-ios-sim|aarch64-apple-tvos|aarch64-apple-tvos-sim) target=$1 ;;
    *) echo 'Expected an arm64 iOS or tvOS Rust target.' >&2; exit 2 ;;
esac
root=$(CDPATH= cd -- "$(dirname "$0")/../.." && pwd)
cd "$root/bluefin-gpui/apple-room"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
case "$target" in
    *tvos*) cargo +nightly build --locked --release --target "$target" -Zbuild-std=std,panic_abort ;;
    *) cargo build --locked --release --target "$target" ;;
esac
printf '%s/%s/release/libbluefin_room.a\n' "$CARGO_TARGET_DIR" "$target"
