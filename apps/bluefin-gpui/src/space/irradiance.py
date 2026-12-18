"""Bake seated-view transport with Cycles. Input comes from bake_sets.rs."""
import bpy
from mathutils import Vector
from pathlib import Path
from struct import unpack
import sys

args = sys.argv[sys.argv.index("--")+1:]
folder = Path(args[0])
for i in map(int, args[1:] or range(6)):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.engine = 'CYCLES'
    scene.cycles.samples = 32
    scene.cycles.max_bounces = 6
    scene.cycles.diffuse_bounces = 5
    scene.cycles.use_denoising = True
    scene.cycles.seed = 19
    scene.render.resolution_x = 768
    scene.render.resolution_y = 448
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = 'PNG'
    scene.render.image_settings.color_mode = 'RGB'
    scene.render.image_settings.color_depth = '16'
    scene.render.use_stamp = False
    scene.view_settings.view_transform = 'Standard'
    scene.render.filepath = str(folder / f"light{i}.png")
    camera = bpy.data.cameras.new("Seat")
    eye = bpy.data.objects.new("Seat", camera)
    scene.collection.objects.link(eye)
    scene.camera = eye
    eye.location = (0., 1.54, .48) if i == 4 else ((0., 1.278, .13) if i==5 else (0.,1.211,.714))
    camera.sensor_fit = 'HORIZONTAL'
    camera.lens = camera.sensor_width / 2.6
    camera.clip_start = .03
    walls = bpy.data.meshes.new("Interior")
    room = bpy.data.objects.new("Interior", walls)
    scene.collection.objects.link(room)
    with (folder / f"{i}.mesh").open('rb') as geometry:
        n, t, count = unpack('<III', geometry.read(12))
        points = [unpack('<6f',geometry.read(24)) for _ in range(n)]
        triangles = [unpack('<3H',geometry.read(6)) for _ in range(t)]
        lights = [unpack('<11f',geometry.read(44)) for _ in range(count)]
    walls.from_pydata([p[:3] for p in points], [], triangles)
    walls.update()
    # Account for winding changes between bevels and mirrored chart islands.
    for face in walls.polygons:
        n = Vector(points[face.vertices[0]][3:])
        if n.dot(face.normal) < 0:
            face.flip()
        face.use_smooth = True
    walls.normals_split_custom_set_from_vertices([p[3:] for p in points])
    material = bpy.data.materials.new("Neutral transport")
    material.use_nodes = True
    nodes = material.node_tree.nodes
    surface = nodes.new("ShaderNodeBsdfDiffuse")
    surface.inputs["Color"].default_value = (.48,.48,.48,1.)
    material.node_tree.links.new(surface.outputs[0], nodes.get("Material Output").inputs[0])
    walls.materials.append(material)
    for source in lights:
        p, u, v = [Vector(source[j:j+3]) for j in (0,3,6)]
        channel = int(source[9])
        # Channel 3 is integrated separately on the CPU so individual strips
        # can change independently of the programme projected onto the screen.
        if channel >= 3:
            continue
        emitter = bpy.data.lights.new(("Fixture","Exterior","Display")[channel], 'AREA')
        emitter.shape = 'RECTANGLE'
        emitter.size = u.length
        emitter.size_y = v.length
        emitter.color = [(1,0,0),(0,1,0),(0,0,1)][channel]
        emitter.energy = source[10] * (13 if channel==2 else 22)
        obj = bpy.data.objects.new(emitter.name, emitter)
        scene.collection.objects.link(obj)
        obj.location = p
        normal = [Vector((0,-1,0)),Vector((1,0,0)) if i==5 else Vector((0,0,1)),Vector((0,0,1))][channel]
        if channel == 0 and p.y < 2.8 and p.z < -1.8 and i != 0:
            normal = Vector((0,-.55,.84))
        obj.rotation_euler = normal.to_track_quat('-Z','Y').to_euler()
    bpy.ops.render.render(write_still=True)
