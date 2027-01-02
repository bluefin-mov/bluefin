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
# Load the optional Home Assistant controls only on explicit request.
for module in "$stage"/snippets/bluefin-gpui-*/music-assistant.js; do
    if [[ -f "$module" ]]; then cp home-assistant.js "$(dirname "$module")/"; fi
done
node --input-type=module - "$stage/bluefin_gpui.js" <<'JS'
import {readFileSync,writeFileSync} from 'node:fs'
import {adaptRelaySockets} from './site/relay-socket.mjs'
import {adaptWebGPU} from './site/webgpu.mjs'
const file = process.argv[2]
writeFileSync(file, adaptRelaySockets(adaptWebGPU(readFileSync(file,'utf8')),JSON.parse(process.env.BLUEFIN_MESH_POLICY_JSON)))
JS
cp site/room-mic.js assets/cabinets/*.webp assets/cabinets/heritage.bin assets/cabinets/furnishings.bin assets/cabinets/fixtures.bin assets/cabinets/lunar.bin "$stage/"
cp index.html README.md ../../LICENSE ../bluefin-universal/{mesh-policy.json,media-worker.js} "$stage/"
cat > "$stage/font-notices.txt" <<'CREDITS'
Bluefin room assets
Den fibre materials from ambientCG, Carpet013 and Carpet016 (CC0), https://ambientcg.com/

Vintage Stereo Hi-Fi Stack w/ Speakers by Glowbox 3D
https://sketchfab.com/3d-models/vintage-stereo-hi-fi-stack-w-speakers-31f5862ac47b436f8db70f8aa47d2b07
Separated, mirrored, rescaled, quantized and retextured for the Den.
CC BY 4.0 https://creativecommons.org/licenses/by/4.0/

Statue of Liberty 3D Scan by gomeasure3d, via Objaverse and Sketchfab
https://doi.org/10.5281/zenodo.10307962
Simplified, reoriented, rescaled and recoloured.
CC BY 4.0 https://creativecommons.org/licenses/by/4.0/

Lunar relief and relative surface reflectance derived from NASA's CGI Moon Kit
NASA/GSFC/Arizona State University/MIT, LRO WAC and LOLA
https://science.nasa.gov/svs/cgi-moon-kit/

HYG Database v4.1 by David Nash
https://github.com/astronexus/HYG-Database
The selected and compressed bright-star catalogue retains its licence.
CC BY-SA 4.0 https://creativecommons.org/licenses/by-sa/4.0/

City of New York 3D Model, NYC Building Footprints and NYC Shoreline
https://maps.nyc.gov/download/3dmodel/
https://data.cityofnewyork.us/d/5zhs-2jue
https://data.cityofnewyork.us/d/59xk-wagz

US Census Bureau, TIGER/Line 2025 area water
https://www2.census.gov/geo/tiger/TIGER2025/AREAWATER/
FAA Digital Obstacle File, November 2026
https://www.faa.gov/air_traffic/flight_info/aeronav/digital_products/dof/
USGS 3DEP Lidar Point Cloud, NJ_NE6County_B23, sampled for the port
https://www.usgs.gov/3d-elevation-program/what-3dep
Terrain elevation from USGS via Mapzen Terrain Tiles
https://github.com/tilezen/joerd/blob/master/docs/attribution.md

Facade materials by ambientCG, CC0
https://ambientcg.com/

Font notices

CREDITS
cat ../bluefin-universal/assets/legal/font-notices.txt >> "$stage/font-notices.txt"
printf '\nInter variable font\n' >> "$stage/font-notices.txt"
cat assets/inter/OFL.txt >> "$stage/font-notices.txt"
printf '\nLora variable font\n' >> "$stage/font-notices.txt"
cat assets/lora/OFL.txt >> "$stage/font-notices.txt"
printf "\n" >> "$stage/font-notices.txt"
cat assets/wada/LICENSE.txt >> "$stage/font-notices.txt"
if [[ ${2:-} == --web-admin ]]; then
    printf '%s\n' 'Server dashboard only' > "$stage/web-admin.txt"
fi
if [[ ${2:-} == --static-site ]]; then
    printf '\nInter variable font (Latin web subset)\n' >> "$stage/font-notices.txt"
    cat assets/inter/Web-OFL.txt >> "$stage/font-notices.txt"
    # The city shares the room asset cache. A static launch only needs
    # the small skyline occlusion mask until someone opens a windowed room.
    python3 - "$stage/bay.bin" <<'PYTHON'
import sys, zlib
from pathlib import Path
records = bytearray(b"NYH1")
for name in ("harbor", "liberty", "rooflines", "facades", "obstacles"):
    data = Path("assets", name + ".bin").read_bytes()
    records.extend(len(data).to_bytes(4, "little"))
    records.extend(data)
Path(sys.argv[1]).write_bytes(zlib.compress(records, 9))
PYTHON
    node site/package.mjs "$stage"
fi
if [[ ${2:-} != --static-site ]]; then
    for notice in wasm-stdlib.txt web-licenses.txt rust-notices.txt; do
        printf '\n' >> "$stage/font-notices.txt"
        cat "site/$notice" >> "$stage/font-notices.txt"
    done
    cp remote.html "$stage/"
fi
mv "$stage" "$dest"
