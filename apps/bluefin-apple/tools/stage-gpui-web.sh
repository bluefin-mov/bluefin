#!/bin/sh
# Stage a trusted, locally built wasm-bindgen web release. No runtime downloads.
set -eu
if [ "$#" -ne 1 ] || [ ! -d "$1" ]; then
    echo "Usage: $0 /path/to/bluefin-gpui-web" >&2
    exit 2
fi
root=$(CDPATH= cd -- "$(dirname "$0")/../GPUIWeb" && pwd)
stage=$(mktemp -d "$root/.staging.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
mkdir "$stage/dist"
source_dir=$1
if [ -e "$source_dir/web-admin.txt" ]; then echo "Use the app build, without --web-admin." >&2; exit 1; fi
copy_asset() {
    name=$1
    if [ ! -f "$source_dir/$name" ] || [ ! -s "$source_dir/$name" ] || [ -L "$source_dir/$name" ]; then
        echo "Missing or invalid GPUI release file: $name" >&2
        exit 1
    fi
    cp "$source_dir/$name" "$stage/dist/$name"
}
for file in index.html bluefin_gpui.js bluefin_gpui_bg.wasm LICENSE font-notices.txt; do
    copy_asset "$file"
done
# Include the same lazy room resources as the shared player. Never copy
# catalog policy, private media, or arbitrary files from the build directory.
if [ -f "$source_dir/heritage.bin" ]; then
    for file in heritage.bin furnishings.bin fixtures.bin lunar.bin room-mic.js \
        amplifier.webp auditorium-360.webp cinema-360.webp cinema.webp coast.webp \
        den-360.webp den.webp heritage.webp loft-360.webp loft.webp moon-print.webp \
        nocturne.webp oled-360.webp parlor-360.webp parlor.webp still-life.webp \
        textiles.webp walnut.webp waterfront.webp; do
        copy_asset "$file"
    done
    for n in 0 1 2 3 4 5; do
        copy_asset "radiance-$n.webp"
    done
    for n in 0 1 2 3 4 5 6 7 8 9 10; do
        copy_asset "seat-$n.webp"
        copy_asset "upright-$n.webp"
    done
fi
# The release archive includes credits. Raw wasm-bindgen output can use the
# accompanying GPUI source tree's copy instead.
if [ -f "$source_dir/README.md" ]; then
    copy_asset README.md
else
    cp "$root/../../bluefin-gpui/README.md" "$stage/dist/README.md"
fi
# Only stage the referenced wasm-bindgen modules. Never copy a whole build
# directory, server configuration, profiles or symlinks into the app.
if grep -Fq './snippets/' "$stage/dist/bluefin_gpui.js"; then
    copy_asset media-worker.js
    [ ! -L "$source_dir/snippets" ] || exit 1
    LC_ALL=C grep -Eo 'snippets/[a-zA-Z0-9_-]+-[0-9a-f]{16}/[a-zA-Z0-9_-]+\.js' \
        "$stage/dist/bluefin_gpui.js" | sort -u > "$stage/modules"
    [ -s "$stage/modules" ] || exit 1
    while IFS= read -r file; do
        package=$(dirname "$file")
        [ ! -L "$source_dir/$package" ] || exit 1
        mkdir -p "$stage/dist/$package"
        copy_asset "$file"
    done < "$stage/modules"
elif [ -f "$source_dir/media-worker.js" ]; then
    copy_asset media-worker.js
fi
if [ "$(od -An -tx1 -N8 "$stage/dist/bluefin_gpui_bg.wasm" | tr -d '[:space:]')" != 0061736d01000000 ] ||
   ! grep -Fq './bluefin_gpui.js' "$stage/dist/index.html" ||
   ! grep -Fq 'bluefin_gpui_bg.wasm' "$stage/dist/bluefin_gpui.js"; then
    echo "Expected the shared Bluefin GPUI web release" >&2
    exit 1
fi
if [ -d "$root/dist" ]; then mv "$root/dist" "$stage/previous"; fi
if ! mv "$stage/dist" "$root/dist"; then
    if [ -d "$stage/previous" ]; then mv "$stage/previous" "$root/dist"; fi
    exit 1
fi
echo "Staged the shared GPUI release in $root/dist"
