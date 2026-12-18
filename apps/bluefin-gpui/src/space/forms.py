"""Offline Blender geometry for Bluefin. Run with --background --factory-startup."""
import bpy
from math import sin, cos, pi
from mathutils import Vector
import struct
import sys

bpy.ops.wm.read_factory_settings(use_empty=True)
stream = open(sys.argv[sys.argv.index("--") + 1], "wb")


def export(name, vertices, faces, subdivision=0):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(vertices, [], faces)
    mesh.update()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    if subdivision:
        surface = obj.modifiers.new("Catmull-Clark", "SUBSURF")
        surface.levels = subdivision
        surface.render_levels = subdivision
    evaluated = obj.evaluated_get(bpy.context.evaluated_depsgraph_get())
    model = evaluated.to_mesh()
    model.calc_loop_triangles()
    points = [v.co.copy() for v in model.vertices]
    lo = Vector(min(p[i] for p in points) for i in range(3))
    hi = Vector(max(p[i] for p in points) for i in range(3))
    size = hi - lo
    stream.write(struct.pack("<HH", len(points), len(model.loop_triangles)))
    for p, vert in zip(points, model.vertices):
        q = [(p[i] - lo[i]) / size[i] - .5 for i in range(3)]
        n = Vector(vert.normal[i] * size[i] for i in range(3)).normalized()
        stream.write(struct.pack("<3h3b", *(round(v * 65534) for v in q),
                                 *(round(v * 127) for v in n)))
    for tri in model.loop_triangles:
        stream.write(struct.pack("<3H", *tri.vertices))
    evaluated.to_mesh_clear()


def turned(name, profile, segments=24, pleats=0):
    points, faces = [], []
    for j, (y, r) in enumerate(profile):
        for i in range(segments):
            a = 2 * pi * i / segments
            radius = r * (1 + pleats * (-1) ** i)
            points.append((sin(a) * radius, y, cos(a) * radius))
            if j:
                k = j * segments
                b, c = k + i, k + (i + 1) % segments
                faces.append((b - segments, c - segments, c, b))
    export(name, points, faces)


# From the underside to the lip and back inside. Open fabric shades let
# light travel through their throats. Glass has a foot, shoulder and stopper.
turned("Fluted linen", [(0, .48), (.018, .49), (.04, .477), (.96, .27),
                        (.99, .276), (1, .263), (.98, .25)], 64, .022)
turned("Glazed stoneware", [(0, .30), (.03, .31), (.07, .25), (.15, .26),
       (.59, .42), (.74, .43), (.81, .39), (.88, .22), (.93, .12), (1, .12)])
turned("Crystal", [(0, .33), (.015, .45), (.05, .46), (.51, .49),
       (.56, .48), (.63, .21), (.68, .134), (.75, .134), (.76, .24),
       (.79, .26), (.81, .235), (.824, .21), (.84, .24), (.85, .26),
       (.98, .26), (1, .24), (1, .001)], 16)
turned("Velvet bolster", [(0, .1), (.01, .35), (.07, .477), (.33, .493),
       (.48, .49), (.5, .505), (.52, .49), (.67, .493), (.93, .477),
       (.99, .35), (1, .1)])

# The cushion's folded edges and indented centre are modelled into the
# subdivision cage. A small asymmetry keeps the corners from looking rigid.
points, faces = [], []
for k, (s, z) in enumerate(((.1, -.29), (.65, -.3), (.91, -.18), (1, -.028),
                            (.962, 0), (1, .028), (.915, .17), (.66, .322), (.13, .255))):
    for i in range(12):
        a = 2 * pi * i / 12
        x, y = cos(a), sin(a)
        x, y = x / max(abs(x), abs(y)), y / max(abs(x), abs(y))
        crease = .06 * sin(a * 5 + .3) * s
        points.append((x * (s + crease) * (.94 + .09*y*y),
                       y * s * (.94 + .09*x*x), z * (1 - .22 * abs(x*y))))
        if k:
            b, c = 12*k + i, 12*k + (i+1)%12
            faces.append((b-12, c-12, c, b))
faces += [tuple(range(11, -1, -1)), tuple(range(96, 108))]
export("Cushion", points, faces, 1)

# Overlapping, scalloped petals in a phyllotactic spiral around the calyx.
points, faces = [], []
for j in range(38):
    a = j * 2.399963
    radius = .10 + .37 * (j / 37) ** .63
    for y in range(5):
        t = y / 4
        for x in range(5):
            u = x / 2 - 1
            r = radius * (.17 + .83 * t * t) + .033 * u*u
            across = u * (.03 + .145 * t) * (radius + .46)
            height = t * (.63 - .59 * radius - .114 * u*u + .027 * cos(u*6+j))
            points.append((r*cos(a) - across*sin(a), height, r*sin(a) + across*cos(a)))
            if x and y:
                b = len(points)-1
                faces.append((b-6, b-5, b, b-1))
export("Peony", points, faces)
stream.close()
