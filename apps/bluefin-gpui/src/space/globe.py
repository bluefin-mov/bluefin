"""Generate the engraved land mask for the Parlor globe from Natural Earth 1:110m land.

Use nvkelso/natural-earth-vector geojson/ne_110m_land.geojson as input.
The two hemispheres are laid out from south to north, west to east.
"""
import json
from pathlib import Path
import sys

# A separate tiny bitfield keeps the print attached to the surface when
# the user walks round the globe. Even-odd fill handles islands and holes.
width, height = 128, 64
bits = bytearray(width*height//8)
for item in json.loads(Path(sys.argv[1]).read_bytes())["features"]:
    geometry = item["geometry"]
    polygons = geometry["coordinates"]
    if geometry["type"] == "Polygon":
        polygons = [polygons]
    for polygon in polygons:
        for j in range(height):
            lat = (j + .5)*180/height - 90
            hits = []
            for ring in polygon:
                for (x, y), (u, v) in zip(ring, ring[1:]):
                    if (lat < y) != (lat < v):
                        hits.append(x + (u-x)*(lat-y)/(v-y))
            hits.sort()
            for start, end in zip(hits[::2], hits[1::2]):
                for i in range(width):
                    if start <= (i+.5)*360/width - 180 < end:
                        bits[(j*width+i)//8] |= 1 << (i%8)
Path(__file__).with_suffix(".bin").write_bytes(bits)
