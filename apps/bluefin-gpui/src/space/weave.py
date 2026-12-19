"""Build seamless octagonal cane with Blender Cycles."""
from math import pi, cos, sin
from pathlib import Path
import bpy
from mathutils import Vector
import sys

target = Path(sys.argv[sys.argv.index("--")+1])

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
scene.render.engine = "CYCLES"
scene.cycles.samples = 24
scene.cycles.max_bounces = 4
scene.cycles.use_denoising = True
scene.render.resolution_x = scene.render.resolution_y = 384
scene.render.resolution_percentage = 100
scene.render.use_stamp = False
scene.render.image_settings.file_format = "PNG"
scene.render.image_settings.color_mode = "RGB"
name = "cane"
scene.render.filepath = str(target / (name + ".png"))
camera = bpy.data.cameras.new("Swatch")
camera.type = 'ORTHO'
camera.ortho_scale = 4.
scene.camera = bpy.data.objects.new("Swatch", camera)
scene.camera.location = (2,2,6)
scene.collection.objects.link(scene.camera)
for p, energy in [((-1,4,5),460),((6,1,2),106)]:
    lamp = bpy.data.lights.new("Softbox", 'AREA')
    lamp.size = 4
    lamp.energy = energy
    obj = bpy.data.objects.new(lamp.name, lamp)
    scene.collection.objects.link(obj)
    obj.location = p
    obj.rotation_euler = (Vector((2,2,0))-Vector(p)).to_track_quat('-Z','Y').to_euler()

for row in range(4):
    mat = bpy.data.materials.new("Rattan")
    color = (.486,.209,.066)
    mat.diffuse_color = (*color,1.)
    curve = bpy.data.curves.new(name, 'CURVE')
    curve.dimensions = '3D'
    curve.resolution_u = 2
    curve.bevel_depth = .058
    curve.bevel_resolution = 2
    curve.materials.append(mat)
    obj = bpy.data.objects.new(name,curve)
    scene.collection.objects.link(obj)
    def strand(points):
        spline=curve.splines.new('POLY')
        spline.points.add(len(points)-1)
        for point,co in zip(spline.points, points):
            point.co=(*co,1)
    for j in range(-6,11):
        for offset in ([-.088,.088] if row<2 else [0]):
            pts=[]
            for k in range(-20,101):
                x=k/20
                y=j+offset
                h=.068*sin((x-offset)*2*pi+row*pi)+.022*cos(x*4*pi)
                if row==0: pts.append((x,y,h))
                if row==1: pts.append((y,x,-h))
                if row==2: pts.append((x,x+y+.5,.068*cos(x*2*pi)+.055))
                if row==3: pts.append((x,y+.5-x,-.068*cos(x*2*pi)-.028))
            strand(pts)
bpy.ops.render.render(write_still=True)
