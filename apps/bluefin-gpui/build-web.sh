#!/usr/bin/env bash
# Stage the modules together so an old binding never ships with a newer Wasm file.
set -euo pipefail
cd "$(dirname "$0")"
target=${CARGO_TARGET_DIR:-target}
dest=${1:-dist}
if [[ -e "$dest" || -L "$dest" ]]; then
    echo "Choose a new output directory." >&2
    exit 1
fi
mkdir -p "$(dirname "$dest")"
stage=$(mktemp -d "$dest.build.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
root=$(cd ../.. && pwd -P)
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$root=/src/bluefin --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=${RUSTUP_HOME:-$HOME/.rustup}=/rust"
export BLUEFIN_MESH_POLICY_JSON=${BLUEFIN_MESH_POLICY_JSON:-$(cat ../bluefin-universal/mesh-policy.json)}
features=()
case "${2:-}" in
    "") ;;
    --static-site)
        # This origin has no trusted server. Even a developer build must not
        # inherit a local short-code service or operator routing preferences.
        export BLUEFIN_CONNECT_DIRECTORY_JSON=""
        export BLUEFIN_MESH_POLICY_JSON="$(cat ../bluefin-universal/mesh-policy.json)"
        features+=(--features static-site) ;;
    --web-admin) features+=(--features web-admin) ;;
    *) echo "Usage: $0 [destination] [--web-admin|--static-site]" >&2; exit 2 ;;
esac
cargo +nightly build "${features[@]}" --profile web-release --locked --lib --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --remove-name-section --remove-producers-section --out-dir "$stage" \
    "$target/wasm32-unknown-unknown/web-release/bluefin_gpui.wasm"
cp site/room-mic.js assets/cabinets/*.webp assets/cabinets/heritage.bin assets/cabinets/furnishings.bin "$stage/"
cp index.html README.md ../../LICENSE ../bluefin-universal/{mesh-policy.json,media-worker.js,assets/legal/font-notices.txt} "$stage/"
printf '\nInter variable font\n' >> "$stage/font-notices.txt"
cat assets/inter/OFL.txt >> "$stage/font-notices.txt"
printf '\nLora variable font\n' >> "$stage/font-notices.txt"
cat assets/lora/OFL.txt >> "$stage/font-notices.txt"
if [[ ${2:-} == --web-admin ]]; then
    printf '%s\n' 'Server dashboard only' > "$stage/web-admin.txt"
fi
if [[ ${2:-} == --static-site ]]; then
    printf '\nInter variable font (Latin web subset)\n' >> "$stage/font-notices.txt"
    cat assets/inter/Web-OFL.txt >> "$stage/font-notices.txt"
    node site/package.mjs "$stage"
fi
mv "$stage" "$dest"
