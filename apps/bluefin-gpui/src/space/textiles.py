"""Offline Cycles fibre swatches. One repeating square per fabric, in mm."""
import bpy
from math import cos, sin, pi, tau
from mathutils import Vector
from pathlib import Path
import random
import sys

target = Path(sys.argv[sys.argv.index("--") + 1])
for name, span in [('afghan', 96), ('shag', 192), ('loop', 96), ('rib', 96)]:
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.engine = 'CYCLES'
    scene.cycles.samples = 12
    scene.cycles.use_denoising = True
    scene.cycles.max_bounces = 3
    scene.render.resolution_x = scene.render.resolution_y = 512
    scene.render.resolution_percentage = 100
    scene.render.use_stamp = False
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGB"
    scene.render.filepath = str(target / (name + ".png"))
    camera = bpy.data.cameras.new("Loom")
    camera.type = 'ORTHO'
    camera.ortho_scale = 4.
    scene.camera = bpy.data.objects.new("Loom", camera)
    scene.camera.location = (2, 2, 6)
    scene.collection.objects.link(scene.camera)
    for xyz, energy in [((-1, 4, 4), 285), ((5, 2, 3), 98)]:
        lamp = bpy.data.lights.new("Softbox", 'AREA')
        lamp.size = 5
        lamp.energy = energy
        obj = bpy.data.objects.new(lamp.name, lamp)
        scene.collection.objects.link(obj)
        obj.location = xyz
        obj.rotation_euler = (Vector((2, 2, 0))-Vector(xyz)).to_track_quat('-Z', 'Y').to_euler()
    yarn = bpy.data.curves.new(name, 'CURVE')
    yarn.dimensions = '3D'
    yarn.bevel_resolution = 1
    yarn.bevel_depth = {'afghan': 1.06, 'shag': 1.08, 'rib': .57, 'loop': .86}[name]*4/span
    obj = bpy.data.objects.new(name, yarn)
    scene.collection.objects.link(obj)
    for shade in [.32, .46, .56, .63, .77]:
        mat = bpy.data.materials.new("Fibre")
        mat.diffuse_color = (shade, shade, shade, 1)
        yarn.materials.append(mat)
    rng = random.Random(369)
    def filament(path, shade):
        # Repeat only strands crossing the tile's apron.
        for i in [-1, 0, 1]:
            x = path[0][0] + i*span
            if x < -28 or x > span+28:
                continue
            for j in [-1, 0, 1]:
                y = path[0][1] + j*span
                if y < -28 or y > span+28:
                    continue
                curve = yarn.splines.new('POLY')
                curve.material_index = shade
                curve.points.add(len(path)-1)
                for q, (a, b, c) in zip(curve.points, path):
                    q.co = (4*(a/span+i), 4*(b/span+j), 4*c/span, 1)
    if name == 'afghan':
        # Four groups by six courses. Three double crochets share each
        # chain space. Wind three plies around the local yarn tangent.
        def cord(path, turns):
            points = list(map(Vector, path))
            for ply in range(3):
                twists = []
                for k, p in enumerate(points):
                    t = (points[min(k+1,len(path)-1)]-points[max(0,k-1)]).normalized()
                    side = t.cross(Vector((0, 0, 1))).normalized()
                    a = tau*(ply/3+turns*k/(len(points)-1))
                    twists.append(p+1.07*(cos(a)*side+sin(a)*side.cross(t)))
                filament(twists, 2+ply%2)
        for row in range(6):
            for col in range(4):
                x, y = 24*col + 12*(row%2), row*16.
                for tilt in (-7.3, 0., 7.3):
                    path = []
                    for k in range(97):
                        a = tau*k/96
                        v = .5-.5*cos(a)
                        path.append((x+tilt*(.29+.71*v)+2.21*sin(a),
                                     y-1.9+19.7*v, 2.35*sin(2*a)+.86*cos(a)+1.1))
                    cord(path, 5)
                for side in (-1, 1):
                    cord([(x+k*.5, y+15+side*(.72+1.31*abs(sin(pi*k/16))),
                           3.26+side*1.05*cos(pi*k/8)) for k in range(49)], 3)
    elif name == 'rib':
        for i in range(12):
            for j in range(8):
                filament([(8*i+j, k*.5, 2.0*sin(pi*j/8)+.22*cos(pi*k/3+j*pi))
                          for k in range(-3,196)], rng.randrange(2,5))
    else:
        long = name == 'shag'
        count = 56 if long else 44
        for row in range(count):
            for col in range(count):
                x, y = [(k+rng.random())*span/count for k in (col,row)]
                a = rng.uniform(-pi,pi)
                bend = rng.uniform(4,13) if long else 1.7
                h = rng.uniform(19,33) if long else rng.uniform(4,6)
                for ply in range(2):
                    pts = []
                    for i in range(11):
                        t = i/10
                        twist = pi*(ply+t*3)
                        u = t**1.8*bend if long else -bend*cos(t*pi)
                        z = h*t if long else h*sin(t*pi)
                        pts.append((x+u*cos(a)+.74*cos(twist), y+u*sin(a)+.74*sin(twist), z))
                    filament(pts, rng.randrange(5))
    bpy.ops.render.render(write_still=True)
