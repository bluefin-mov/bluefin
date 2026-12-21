#!/bin/sh
# Split repeating material channels at the atlas boundaries before filtering.
# Run in the GPUI app directory, with the export directory as the argument.
set -eu
dest=${1:?supply the folder containing the exported room scenes}
mkdir -p "$dest/Textures"
extract() {
    ffmpeg -v error -nostdin -y -i "$1" -vf "$2" -frames:v 1 "$dest/Textures/$3.png"
}
for tile in 1 2 3 4 5 6 7; do
    extract assets/cabinets/waterfront.webp "crop=iw/8:ih/4:$tile*iw/8:0" "Facade$tile"
    extract assets/cabinets/waterfront.webp "crop=iw/8:ih/4:$tile*iw/8:ih/2" "Matte$tile"
done
extract assets/cabinets/textiles.webp 'crop=iw/2:ih/2:0:ih/2' Loop
extract assets/cabinets/textiles.webp 'crop=iw/2:ih/2:iw/2:0' Pile
extract assets/cabinets/textiles.webp 'crop=iw/2:ih/2:iw/2:ih/2' Cord
# Some USD importers ignore UsdUVTexture scale/bias. Bake the same
# room-specific linear reflectance into sRGB textile swatches for those editors.
cloth() {
    channel() {
        printf "255*(1.055*pow((0.45+val/255)*%s\\,1/2.4)-0.055)" "$1"
    }
    extract "$dest/Textures/$1.png" "format=rgb24,lutrgb=r='$(channel "$3")':g='$(channel "$4")':b='$(channel "$5")'" "$2"
}
cloth Cord DenCord .108 .056 .011
cloth Cord PenthouseCord .013 .021 .037
cloth Cord SeatVelour .064 .019 .034
cloth Loop DenCarpet .121 .073 .042
cloth Pile DenShag .215 .075 .015
auditorium=assets/cabinets/auditorium-360.webp
extract "$auditorium" 'crop=iw/2:ih/2:0:0' Velvet
extract "$auditorium" 'crop=iw/2:ih/2:iw/2:0' Mohair
extract "$auditorium" 'crop=iw/2:ih/2:0:ih/2' Gilt
extract "$auditorium" 'crop=iw/2:ih/2:iw/2:ih/2' Damask
parlor=assets/cabinets/parlor-360.webp
extract "$parlor" 'crop=512:512:0:0' Paper
extract "$parlor" 'crop=512:512:512:0' Parquet
extract "$parlor" 'crop=512:512:1024:0' Walnut
extract "$parlor" 'crop=512:512:1536:0' Carved
extract "$parlor" 'crop=1024:512:0:512' Persian
extract "$parlor" 'crop=512:256:1024:512' Landscape
extract "$parlor" 'crop=512:256:1024:768' Harvest
for channel in r g b; do
    extract "$parlor" "crop=512:512:1536:512,format=rgb24,extractplanes=$channel" "Matte-$channel"
done
extract assets/cabinets/oled-360.webp 'crop=iw*51/630:ih*50/315:iw*511/630:ih*115/315' MoonCanvas
# The crafted Den atlas has measured print openings above the baked probes.
# Crop each chart before mip generation to avoid bleeding between finishes.
den=assets/cabinets/moon-print.webp
extract "$den" 'format=rgb24,crop=207:111:1:1' Pines
extract "$den" 'format=rgb24,crop=512:384:0:0' Gallery
extract "$den" 'format=rgb24,crop=191:91:2:130' Teak
extract "$den" 'format=rgb24,crop=115:107:258:258' Barkcloth
extract "$den" 'format=rgb24,crop=76:48:402:260' Cane
extract assets/cabinets/coast.webp 'format=rgb24' Seaside
extract assets/cabinets/textiles.webp 'crop=iw/2:ih/2:0:0' Crochet
