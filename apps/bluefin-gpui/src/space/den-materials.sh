#!/bin/sh
# Preserve the print faces from the original room at native resolution.
# The remaining islands contain small patches of veneer, fabric and pile.
# Nothing in the sheet is projected from the viewpoint.
set -eu
light=${1:?supply the PGM from bake-sets --den-shadows}
probe=${2:?supply the PGM from bake-sets --den-glass}
glass=${3:?supply Television_01_diff_2k.jpg from Poly Haven}
# The Heritage faceplate occupies its own rotated UV island. Invert the
# original model's UV transform, excluding the narrow gasket at the rim.
assets="$(dirname "$0")/../../assets/cabinets"
ffmpeg -loglevel error -i "$assets/den-360.webp" -i "$light" -i "$probe" -i "$glass" -filter_complex '
  [0:v]split=9[a][b][c][d][e][f][g][h][i];
  [a]crop=210:114:784:238[moon];
  [b]crop=54:100:332:322[pines];
  [c]crop=14:22:132:198[hall];
  [d]crop=108:32:96:580[loop];
  [e]crop=196:96:820:388[veneer];
  [f]crop=244:64:780:704[pile];
  [g]crop=192:48:768:808[sofa];
  [h]crop=120:112:1210:282[drape];
  [i]crop=80:56:838:560[cane];
  [2:v]format=yuv420p[bounce];
  [3:v]crop=588:442:94:1484,hflip,vflip,scale=112:84:flags=area,format=yuv420p[tube];
  [moon][pines][hall][loop][veneer][pile][sofa][drape][cane][bounce][tube]
  xstack=inputs=11:layout=0_0|256_0|318_0|352_0|0_128|256_128|0_256|256_256|400_256|260_196|352_40:fill=black,
  pad=512:384:0:0,format=yuv420p[top];
  [1:v]format=yuv420p[light];
  [top][light]vstack=inputs=2
' -frames:v 1 -map_metadata -1 -c:v libwebp -quality 95 -compression_level 6 -y "$assets/moon-print.webp"
