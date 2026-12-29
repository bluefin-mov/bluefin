#!/bin/sh
# Extract only native textures and geometry from a local GPUI build.
set -eu
if [ "$#" -ne 1 ] || [ ! -d "$1" ]; then
    echo "Usage: $0 /path/to/bluefin-gpui-web" >&2
    exit 2
fi
root=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
stage=$(mktemp -d "$root/.native-rooms.XXXXXXXX")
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
if [ ! -f "$source_dir/heritage.bin" ]; then
    echo "The player build must include the room assets." >&2
    exit 1
fi
for file in heritage.bin furnishings.bin fixtures.bin lunar.bin \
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
cp "$root/NativeRooms/README.md" "$stage/dist/README.md"
mv "$root/NativeRooms" "$stage/previous"
if ! mv "$stage/dist" "$root/NativeRooms"; then
    mv "$stage/previous" "$root/NativeRooms"
    exit 1
fi
echo "Staged native room geometry and textures."
