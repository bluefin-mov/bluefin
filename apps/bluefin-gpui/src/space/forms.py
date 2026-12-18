"""Offline Blender geometry for Bluefin. Run with --background --factory-startup."""
import bpy
from math import sin, cos, pi, hypot
from pathlib import Path
import hashlib
import bmesh
from mathutils import Vector
import struct
import sys

bpy.ops.wm.read_factory_settings(use_empty=True)
stream = open(sys.argv[sys.argv.index("--") + 1], "wb")


def export(name, vertices, faces, subdivision=0, pigment=None):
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
        if pigment is not None:
            stream.write(bytes(pigment[vert.index]))
    for tri in model.loop_triangles:
        stream.write(struct.pack("<3H", *tri.vertices))
    evaluated.to_mesh_clear()


def turned(name, profile, segments=24, pleats=0):
    points, faces = [], []
    for j, (y, r) in enumerate(profile):
        for i in range(segments):
            a = 2 * pi * i / segments
            radius = r * (1 + pleats * (-1) ** i)
            if name == "Crystal" and y >= .837:
                # Rectangular stopper with chamfered corners and broad facets.
                radius = .95*r/(abs(sin(a+.24))**9 + abs(cos(a+.24))**9)**(1/9)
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
# Thick optical foot, fluted body, bevelled shoulders, neck and stopper.
turned("Crystal", [(.005,.0001),(0,.32),(0,.415),(.012,.438),(.033,.466),(.078,.466),(.09,.45),
       (.105,.453),(.49,.49),(.526,.49),(.543,.477),(.61,.258),(.64,.174),
       (.67,.15),(.735,.15),(.748,.198),(.76,.204),(.775,.202),(.786,.165),
       (.805,.13),(.822,.133),(.837,.247),(.855,.258),(.965,.258),
       (.982,.246),(.99,.213),(1,.001)], 32, .002)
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

# Six whorls, from broad recurved guard petals to tight upright petaloids.
# Each is its own curved sheet. The two point attributes carry pigment
# density and distance from the throat, independent of the petal normals.
def peony():
    from random import Random
    rng = Random(4118)
    points, faces, pigment = [], [], []
    for count, spread, lift, width, cup in (
        (8, 1., .18, .51, .036), (9, .87, .41, .46, .08),
        (11, .72, .71, .398, .128), (13, .52, .87, .276, .17),
        (14, .35, .98, .198, .12), (13, .15, .92, .143, .097)
    ):
        phase = rng.random()*2*pi
        for j in range(count):
            a = phase + 2*pi*(j+rng.uniform(-.14,.14))/count
            h = lift+rng.uniform(-.10,.092)
            length = spread*rng.uniform(.91,1.07)
            breadth = width*rng.uniform(.77,1.12)
            lean = rng.uniform(-.13,.14)
            stain = rng.uniform(.85,1.)
            for row in range(4):
                v = row/3
                for col in range(5):
                    u = col*.5-1
                    lip = v**3
                    s = v-.21*lip*u*u
                    # A shallow central flute, rolled sides and a divided tip.
                    t = u*breadth*(.055+.945*sin(s*2.02))
                    r = length*(.27+.73*sin(1.65*s)) + cup*sin(s*pi)-.105*u*u*v + .056*sin(u*5+a)*v
                    y = s*h + .089*u*u*v + lean*u*v + .18*(length-.52)*s*(2*s-1) - .11*length*lip
                    y += lip*(rng.uniform(-.048,.047)-.046*(col==2))
                    x,z = r*sin(a)+t*cos(a), r*cos(a)-t*sin(a)
                    points.append((x,y,z))
                    pigment.append((round(stain*255),round(255*(.24+.72*v))))
                    if row and col:
                        k=len(points)-1
                        faces.append((k-6,k-5,k,k-1))
    export("Garden peony",points,faces,pigment=pigment)


def votive(path):
    digest = "32047b6cdb670aea8a40cc1521e9cbeaae5c3b16d97590c27373c842e234df14"
    if hashlib.sha256(path.read_bytes()).hexdigest() != digest:
        raise ValueError(f"Unexpected model revision for {path.name}")
    bpy.ops.object.select_all(action='DESELECT')
    bpy.ops.import_scene.gltf(filepath=str(path.resolve()))
    ob = next(o for o in bpy.context.selected_objects if o.type == 'MESH')
    bpy.context.view_layer.objects.active = ob
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
    bm = bmesh.new()
    bm.from_mesh(ob.data)
    bmesh.ops.remove_doubles(bm, verts=bm.verts[:], dist=.0001)
    cut = [v for v in bm.verts if hypot(v.co.x+.33, v.co.y+.33) > .65]
    bmesh.ops.delete(bm, geom=cut, context='VERTS')
    bm.to_mesh(ob.data)
    bm.free()
    mod = ob.modifiers.new("Preserve silhouette", "DECIMATE")
    mod.ratio = 690/len(ob.data.polygons)
    model = ob.evaluated_get(bpy.context.evaluated_depsgraph_get()).to_mesh()
    # True the foot after simplification so the jar bears evenly on the tray.
    floor = min(v.co.z for v in model.vertices)
    shoulder = floor + .037*(max(v.co.z for v in model.vertices)-floor)
    export("Votive",[(x,floor if z<shoulder else z,-y) for x,y,z in (v.co for v in model.vertices)],
           [tuple(p.vertices) for p in model.polygons])


peony()
votive(Path(sys.argv[-1]))
stream.close()
