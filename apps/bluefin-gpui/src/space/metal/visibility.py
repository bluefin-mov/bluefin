"""Trace short-range visibility of static architecture in the player meshes.

Generate room-N.mesh with the export_architecture test. Then run Blender
in background with this script and pass the mesh directory after --.
The lights remain separate. This is the accessible fraction of a diffuse
hemisphere for the indirect term, including furniture and architectural trim.
"""
import sys
from pathlib import Path
import bpy
from mathutils import Matrix
import numpy as np

root = Path(sys.argv[sys.argv.index('--')+1])
# Horizontal limits, front wall, back wall, floor, ceiling (metres).
limits = [
    (-7.70, 7.02, -2.68, 3.44, 0., 3.20),
    (-3.05, 3.05, -2.68, 2.63, 0., 3.20),
    (-6.67, 3.05, -2.68, 2.63, 0., 3.20),
    (-3.05, 3.05, -5.64, 2.63, 0., 3.20),
    (-4.55, 4.55, -2.48, 4., 0., 4.55),
    (-1.78, 1.78, -1.80, 1.25, .425, 2.035),
]

def model(name, triangles):
    data = bpy.data.meshes.new(name)
    points = triangles.reshape(-1,3).copy()
    data.vertices.add(len(points))
    data.vertices.foreach_set('co',points.ravel())
    data.loops.add(len(points))
    data.loops.foreach_set('vertex_index',np.arange(len(points),dtype='i4'))
    data.polygons.add(len(triangles))
    data.polygons.foreach_set('loop_start',np.arange(0,len(points),3,dtype='i4'))
    data.update()
    obj = bpy.data.objects.new(name,data)
    bpy.context.collection.objects.link(obj)
    return obj

for k, (left,right,front,back,floor,top) in enumerate(limits):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene=bpy.context.scene
    scene.render.engine='CYCLES'
    scene.cycles.samples=4
    scene.cycles.use_denoising=False
    scene.cycles.max_bounces=0
    scene.render.film_transparent=True
    scene.render.resolution_percentage=100
    scene.render.resolution_x=976
    scene.render.image_settings.file_format='OPEN_EXR'
    scene.render.image_settings.color_mode='RGBA'
    scene.render.image_settings.color_depth='16'
    records=np.fromfile(root/f'room-{k}.mesh',dtype=[('p','<f4',3),('m','u1'),('tag','u1')]).reshape(-1,3)
    shell=records[(records[:,0]['m']==52)]
    p=shell['p']
    # Hair and small tufts are shaded by their own pile model. Do not trace
    # an opaque false shadow of these through the rug that supports them.
    keep=~np.isin(shell[:,0]['tag'],[241,173,181])
    model('Occluders',p[keep]).visible_camera=False
    data=bpy.data.cameras.new('Transfer')
    data.type='ORTHO'
    data.ortho_scale=right-left
    camera=bpy.data.objects.new('Transfer',data)
    bpy.context.collection.objects.link(camera)
    scene.camera=camera
    for row in range(3):
        path=root/f'contact-{k}-{row}.exr'
        if path.exists():continue
        wall=row>0
        direction=-1. if row==2 else 1.
        plane=[floor,front,back][row]
        if k==5 and row==1: plane=-1.772  # inner face of the TV lining
        axis=2 if wall else 1
        normal=(0,0,direction) if wall else (0,1,0)
        up=(0,1,0) if wall else (0,0,-1)
        width=right-left
        height=top-floor if wall else back-front
        pixels=205 if wall else 410
        scene.render.resolution_y=pixels
        scene.render.pixel_aspect_y=height/width*976/pixels if height*976>width*pixels else 1.
        scene.render.pixel_aspect_x=max(1.,width*pixels/(height*976))
        center=[(left+right)*.5,(floor+top)*.5,(back+front)*.5]
        center[axis]=plane+direction*8.
        camera.matrix_world=Matrix([(direction,0,0,0),(*up,0),(*normal,0),(*center,1)]).transposed()
        # Trace on the actual stair treads and floor. A small offset isolates
        # the receiving surface from its identical triangles in the scene.
        y=p[:,:,axis]
        mask=np.ptp(y,axis=1)<.0001
        if k==4 and not wall:
            mask &= shell[:,0]['tag']==226
        else:
            mask &= abs(y[:,0]-plane)<.003
        triangles=p[mask].copy()
        assert len(triangles), (k,row)
        triangles[:,:,axis]+=direction*.004
        flip=np.cross(triangles[:,1]-triangles[:,0],triangles[:,2]-triangles[:,0])[:,axis]*direction<0
        triangles[flip]=triangles[flip,::-1]
        receiver=model('Receiver',triangles)
        receiver.visible_shadow=False
        mat=bpy.data.materials.new('Diffuse accessibility')
        mat.use_nodes=True
        nodes=mat.node_tree.nodes
        ao=nodes.new('ShaderNodeAmbientOcclusion')
        ao.samples=24
        ao.inputs['Distance'].default_value=.48 if k!=5 else .26
        ao.inputs['Normal'].default_value=normal
        emit=nodes.new('ShaderNodeEmission')
        mat.node_tree.links.new(ao.outputs['AO'],emit.inputs['Color'])
        mat.node_tree.links.new(emit.outputs['Emission'],nodes['Material Output'].inputs['Surface'])
        receiver.data.materials.append(mat)
        scene.render.filepath=str(path)
        bpy.ops.render.render(write_still=True)
        bpy.data.objects.remove(receiver,do_unlink=True)
