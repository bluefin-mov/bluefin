"""Run analytic room checks on a Mac with the built offline Metal helper."""
import math
from pathlib import Path
import struct
import subprocess
import sys

helper = Path(sys.argv[1]).resolve()


def trace(z, transmission=0., reflectance=(0., 0., 0.), normal=-1):
    # A two metre square screen, one receiver and a single large triangle.
    receiver = [0, 0, 2, 1, 0, 0, normal, 0]
    screen = [0, 0, 0, 4 / math.pi, 2, 0, 0, 2, 0, 2, 0, 0]
    face = [-40, -40, z, transmission, 40, -40, z, sum(reflectance) / 3,
            0, 40, z, 0, *reflectance, 0]
    scene = struct.pack("<4s4I36f", b"BFM1", 1, 1, 0, 1, *receiver, *screen, *face)
    data = subprocess.run([helper], input=scene, check=True, stdout=subprocess.PIPE).stdout
    return struct.unpack("<16f", data)


# Independent midpoint quadrature of the cosine-weighted area integral.
# The same finite-source regularisation as the player is used at close range.
n = 256
grid = [2 * (i + .5) / n - 1 for i in range(n)]
expected = 0.
for x in grid:
    for y in grid:
        r2 = 4 + x*x + y*y
        expected += 4 / (math.pi * r2 * (r2 + .056)) * (2 / n)**2
direct = trace(3.)
assert math.isclose(direct[2], expected, rel_tol=.003)
assert math.isclose(direct[2], sum(direct[5:11]), rel_tol=1e-5)
assert math.isclose(direct[2], direct[11], rel_tol=1e-5)
assert direct[6] > direct[5] and direct[9] > direct[10]
assert max(trace(1.)) == 0.
assert math.isclose(trace(1., transmission=.35)[2], direct[2] * .35, rel_tol=1e-5)
assert max(trace(3., normal=1)) == 0.
returned = trace(3., reflectance=(.8, .15, .025), normal=1)
assert returned[2] > 0. and returned[11] == 0.
assert math.isclose(returned[12] / returned[14], 32., rel_tol=1e-4)
assert math.isclose(returned[13] / returned[14], 6., rel_tol=1e-4)
print(f"Direct {direct[2]:.6f}, quadrature {expected:.6f}, opaque, transmitted and coloured paths passed")

# Very close to the centre of a particular source patch, the direct term
# must come predominantly from that patch, with no left/right or top/bottom
# swaps. A distant diffuse receiver cannot serve as this reference.
points = [(2*(j % 3 - 1)/3, .5 if j < 3 else -.5, .12, 1, 0, 0, -1, 0) for j in range(6)]
scene = struct.pack("<4s4I", b"BFM1", 6, 1, 0, 1)
scene += b"".join(struct.pack("<8f", *p) for p in points)
scene += struct.pack("<12f", 0, 0, 0, 4 / math.pi, 2, 0, 0, 2, 0, 2, 0, 0)
scene += struct.pack("<16f", -40, -40, 3, 0, 40, -40, 3, 0, 0, 40, 3, 0, 0, 0, 0, 0)
data = subprocess.run([helper], input=scene, check=True, stdout=subprocess.PIPE).stdout
assert len(data) == 6 * 64
for j, result in enumerate(struct.iter_unpack("<16f", data)):
    assert result[5+j] > .7 * result[2] > 0, (j, result)
print("Six spatially separated light patches passed")
