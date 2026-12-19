"""Blender 4.5 Cycles lighting cache for the Penthouse. Coordinates are in metres."""
import bpy
import bmesh
import numpy as np
import sys
from pathlib import Path
from math import sin, cos, atan2, pi, asin, sqrt
from mathutils import Vector

root, mode, samples = sys.argv[sys.argv.index('--')+1:]
folder = Path(root).resolve()
bpy.ops.wm.read_factory_settings(use_empty=True)
sc = bpy.context.scene
sc.render.engine = 'CYCLES'
sc.cycles.samples = int(samples)
sc.cycles.use_denoising = True
sc.cycles.max_bounces = 16
sc.cycles.transmission_bounces = 14
sc.cycles.glossy_bounces = 7
sc.cycles.diffuse_bounces = 4
sc.cycles.transparent_max_bounces = 12
sc.cycles.sample_clamp_indirect = 7
sc.cycles.blur_glossy = .18
sc.render.use_stamp = False
sc.render.image_settings.file_format = 'PNG'
sc.render.image_settings.color_mode = 'RGB'
sc.render.image_settings.color_depth = '16'
sc.render.resolution_percentage = 100
sc.view_settings.view_transform = 'Standard'
camera = bpy.data.cameras.new('Seated lens')
eye = bpy.data.objects.new('Seat', camera)
sc.collection.objects.link(eye)
sc.camera = eye
camera.sensor_fit = 'HORIZONTAL'
camera.clip_start = .02
eye.location = (0., 1.224, .108)
eye.rotation_euler.x = -asin(.48)
camera.lens = camera.sensor_width / 1.10
sc.render.resolution_x, sc.render.resolution_y = 1408, 640
proof = mode in ('proof', 'draft', 'turn', 'model')
if proof:
    sc.view_settings.view_transform = 'AgX'
    sc.view_settings.look = 'AgX - Medium High Contrast'
    eye.location = (0., 1.262, .886)
    eye.rotation_euler.x = -.304
    camera.lens = camera.sensor_width / .80
    sc.render.resolution_x, sc.render.resolution_y = 1712, 919
    if mode == 'turn':
        eye.location = (.82, 1.056, .523)
        # The room is Y-up. Keep roll zero when moving off the seat.
        dx,dy,dz = Vector((0.,.78,-.765))-eye.location
        eye.rotation_euler = (atan2(dy,sqrt(dx*dx+dz*dz)),atan2(-dx,-dz),0.)
        camera.lens = 44
    if mode == 'draft':
        sc.render.resolution_percentage = 60

def solid(name, rgb, rough=.45, metal=0., glass=0., ior=1.46):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    shader = mat.node_tree.nodes.get('Principled BSDF')
    for key, value in [('Base Color', (*rgb,1.)), ('Metallic',metal), ('Roughness',rough),
                       ('Transmission Weight',glass), ('IOR',ior)]:
        shader.inputs[key].default_value = value
    return mat

def node(m, kind):
    return m.node_tree.nodes.new('ShaderNode'+kind)

def link(m, a, b):
    m.node_tree.links.new(a, b)

def bs(m):
    return m.node_tree.nodes.get('Principled BSDF')

def ramp(m, fac, knots):
    r = node(m,'ValToRGB')
    r.color_ramp.elements.remove(r.color_ramp.elements[-1])
    for idx,(k,col) in enumerate(knots):
        p = r.color_ramp.elements.new(k) if idx else r.color_ramp.elements[0]
        p.position = k
        p.color = (*col,1.)
    link(m,fac,r.inputs[0])
    return r.outputs[0]

def grain(m,scale,amount):
    tex = node(m,'TexNoise')
    tex.inputs['Scale'].default_value = scale
    tex.inputs['Detail'].default_value = 4.
    tex.inputs['Distortion'].default_value = amount
    link(m,node(m,'TexCoord').outputs['Object'],tex.inputs[0])
    return tex.outputs[0]

def relief(m,src,depth,weight=.32):
    bump = node(m,'Bump')
    bump.inputs['Strength'].default_value = weight
    bump.inputs['Distance'].default_value = depth
    link(m,src,bump.inputs['Height'])
    link(m,bump.outputs[0],bs(m).inputs['Normal'])

def petal(name, inner, outer):
    m = solid(name,outer,.39)
    value = node(m,'Attribute')
    value.attribute_name = 'margin'
    tint = ramp(m,value.outputs['Fac'],[(.17,inner),(.83,outer)])
    link(m,tint,bs(m).inputs['Base Color'])
    bs(m).inputs['Sheen Weight'].default_value = .103
    bs(m).inputs['Subsurface Weight'].default_value = .042
    bs(m).inputs['Subsurface Scale'].default_value = .0009
    tr = node(m,'BsdfTranslucent')
    link(m,tint,tr.inputs['Color'])
    mix = node(m,'MixShader')
    mix.inputs[0].default_value = .34
    link(m,bs(m).outputs[0],mix.inputs[1])
    link(m,tr.outputs[0],mix.inputs[2])
    link(m,mix.outputs[0],m.node_tree.nodes.get('Material Output').inputs[0])
    relief(m,grain(m,630.,.2),.00026,.28)
    return m

def cut(name, scale, tint):
    m = solid(name,tint,.026,.0,1.,1.56)
    attr = node(m,'Attribute')
    attr.attribute_name = 'flutes'
    relief(m,attr.outputs['Fac'],scale,.74)
    return m

def liquid(name, density, ior, color):
    m = solid(name,(1.,.999,.997),.025,0.,1.,ior)
    vol = node(m,'VolumeAbsorption')
    vol.inputs['Color'].default_value = (*color,1.)
    vol.inputs['Density'].default_value = density
    link(m,vol.outputs[0],m.node_tree.nodes.get('Material Output').inputs['Volume'])
    return m

marble = solid('Nero marble',(.023,.017,.014),.13,0.,0.,1.63)
seams = grain(marble,4.9,.57)
link(marble,ramp(marble,seams,[(.1,(.045,.032,.026)),(.461,(.018,.012,.011)),
    (.491,(.058,.050,.048)),(.494,(.64,.56,.48)),(.498,(.088,.075,.069)),
    (.51,(.021,.014,.013)),(.89,(.009,.007,.006))]),bs(marble).inputs['Base Color'])
bs(marble).inputs['Coat Weight'].default_value = .32
bs(marble).inputs['Coat Roughness'].default_value = .094
relief(marble,grain(marble,75.,.4),.000078,.11)
crystal = cut('Cut lead crystal',.0005,(.998,.999,1.))
vase = cut('Etched vase',.00038,(.993,1.,.998))
amber = cut('Honey lattice',.0014,(1.,.76,.42))
flame = solid('Flame',(1.,.39,.04))
bs(flame).inputs['Emission Color'].default_value = (1.,.46,.09,1.)
spirit = liquid('Oak aged spirit',106.,1.36,(.88,.52,.012))
water = liquid('Water',.21,1.333,(.32,.85,1.))
mats = {
    151:petal('Apricot',(.932,.507,.329),(.999,.766,.558)),
    152:petal('Ivory',(.936,.446,.148),(.991,.795,.538)),
    153:petal('Blush',(.762,.421,.377),(.999,.72,.65)),
    154:solid('Peony greens',(.024,.045,.005),.31),
    155:crystal,156:vase,157:solid('Heavy crystal',(.997,.999,1.),.026,0.,1.,1.55),
    159:marble,160:solid('Recessed bronze plinth',(.044,.029,.021),.32,.65),
    161:solid('Flax',(.106,.063,.04)),162:solid('Umber linen',(.033,.016,.009)),
    164:solid('Rag paper',(.64,.43,.304),.62),165:amber,
    166:solid('Charred wick',(.017,.006,.003)),167:flame,
    168:solid('Spun brass',(.206,.107,.045),.273,.89)
}
for tag in (161,162,164):
    m=mats[tag]
    relief(m,grain(m,980.,.1),.00074,.53)
    if tag==164:
        # Cut signatures register as narrow horizontal bands at the fore edge.
        xyz=node(m,'SeparateXYZ')
        link(m,node(m,'TexCoord').outputs['Object'],xyz.inputs[0])
        times=node(m,'Math')
        times.operation='MULTIPLY'
        times.inputs[1].default_value=9481.
        link(m,xyz.outputs['Y'],times.inputs[0])
        waves=node(m,'Math')
        waves.operation='SINE'
        link(m,times.outputs[0],waves.inputs[0])
        link(m,ramp(m,waves.outputs[0],[(0.,(.50,.35,.22)),(1.,(.34,.216,.128))]),bs(m).inputs['Base Color'])
    else:
        base=np.array(bs(m).inputs['Base Color'].default_value[:3])
        link(m,ramp(m,grain(m,630.,.31),[(.32,base*.48),(.68,base*1.38)]),bs(m).inputs['Base Color'])
    bs(m).inputs['Sheen Weight'].default_value = .093 if tag != 164 else .0

def obj(name,pts,faces,material):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(pts,[],faces)
    mesh.update()
    item = bpy.data.objects.new(name,mesh)
    sc.collection.objects.link(item)
    mesh.materials.append(material)
    return item

def bevel(item,w):
    mod = item.modifiers.new('Rounded edge','BEVEL')
    mod.width, mod.segments, mod.harden_normals = w,3,True
    item.modifiers.new('Weighted corners','WEIGHTED_NORMAL')

def lathe(name,x,z,profile,m,segments=96):
    points, faces = [], []
    for y,r in profile:
        for j in range(segments):
            a = j*2*pi/segments
            points.append((x+sin(a)*r,y,z+cos(a)*r))
    for i in range(len(profile)-1):
        for j in range(segments):
            a,b=i*segments+j,i*segments+(j+1)%segments
            faces.append((a,b,b+segments,a+segments))
    o=obj(name,points,faces,m)
    for poly in o.data.polygons:
        poly.use_smooth=True
    return o

def stroke(name,points,r,m):
    curve=bpy.data.curves.new(name,'CURVE')
    curve.dimensions='3D'
    curve.bevel_depth=r
    curve.bevel_resolution=3
    path=curve.splines.new('POLY')
    path.points.add(len(points)-1)
    for a,p in zip(path.points,points):
        a.co=(*p,1.)
    item=bpy.data.objects.new(name,curve)
    sc.collection.objects.link(item)
    curve.materials.append(m)
    return item

with (folder/'seat.mesh').open('rb') as f:
    count = int.from_bytes(f.read(4),'little')
    vertices = np.fromfile(f, dtype=[('pos','<f4',3),('norm','<f4',3),('tag','<u4')], count=count)
    triangles = np.fromfile(f,dtype='<u2').reshape(-1,3)
for tag,m in mats.items():
    subset = triangles[vertices['tag'][triangles[:,0]]==tag]
    idx,faces=np.unique(subset.ravel(),return_inverse=True)
    data=vertices[idx]
    item=obj(m.name,data['pos'].tolist(),faces.reshape(-1,3).tolist(),m)
    mesh=item.data
    for poly in mesh.polygons:
        j=poly.vertices[0]
        if poly.normal.dot(Vector(data['norm'][j]))<0:
            poly.flip()
        poly.use_smooth=tag not in (161,162,164)
    mesh.normals_split_custom_set_from_vertices(data['norm'].tolist())
    if tag in (159,160,161,162,164,168):
        bm=bmesh.new()
        bm.from_mesh(mesh)
        bmesh.ops.remove_doubles(bm,verts=bm.verts[:],dist=.00001)
        bm.to_mesh(mesh)
        bm.free()
        bevel(item,.00115 if tag==159 else .00048)
    if tag in (151,152,153):
        # The unopened buds have different pigmentation from the exposed
        # guard petals. Retain the attachment order used by the room mesh.
        if tag==151:
            mesh.materials.append(petal('Closed coral',(.119,.043,.016),(.455,.24,.135)))
            mesh.materials.append(petal('Tea cream',(.535,.288,.113),(.887,.68,.51)))
        if tag==153:
            mesh.materials.append(petal('Blush bud',(.285,.074,.066),(.83,.447,.41)))
        for poly in mesh.polygons:
            v0=poly.vertices[0]
            if v0>=1360:
                poly.material_index=1+(v0-1360)//225
        attr=mesh.attributes.new('margin','FLOAT','POINT')
        for v,rec in zip(attr.data,data):
            y=rec['pos'][1]
            v.value=min(1.,max(.09,.53+.21*rec['norm'][1]+(y-.87)*6.))
        mod=item.modifiers.new('Petal margins','SUBSURF')
        mod.render_levels=3
        ruffle=bpy.data.textures.new('Crinkled margins',type='CLOUDS')
        ruffle.noise_scale=.006
        ruffle.noise_depth=2
        bend=item.modifiers.new('Papery ripples','DISPLACE')
        bend.texture=ruffle
        bend.strength=.0021
    if tag in (155,156,165):
        x,z,n,k = {155:(.242,-.728,12.,202.),156:(-.100,-.781,11.,221.),165:(.362,-.762,19.,379.)}[tag]
        # Evaluate the diamond cuts in object space at submillimetre resolution.
        attr=mesh.attributes.new('flutes','FLOAT','POINT')
        mod=item.modifiers.new('Facets','SUBSURF')
        mod.subdivision_type='SIMPLE'
        mod.levels=mod.render_levels=4
        bpy.context.view_layer.objects.active=item
        bpy.ops.object.modifier_apply(modifier=mod.name)
        mesh=item.data
        for vert,v in zip(mesh.vertices,mesh.attributes['flutes'].data):
            a,b,c=vert.co
            rot=atan2(c-z,a-x)*n
            t=k*(b-.742)
            edge=min(abs(cos(rot+t)),abs(cos(rot-t)))
            enabled=tag==165 or (tag==155 and .747<b<.807) or (tag==156 and .733<b<.758)
            v.value=min(1.,edge*4.) if enabled else 1.
            if enabled and tag==155:
                s=.0008*(min(1.,edge*2.5)-.5)
                vert.co += Vector((a-x,0.,c-z)).normalized()*s
        if tag==155:
            for poly in mesh.polygons:
                poly.use_smooth=False
            mesh.update()
    if tag==166:
        cotton = item
    if tag==167:
        plume = item
        item.visible_shadow=False
        item.visible_diffuse=False
        m.cycles.emission_sampling='NONE'


# Back faces of the hollow decanter, the menisci and the cut stems.
lathe('Crystal lining',.242,-.728,[(.848,.0001),(.841,.009),(.823,.011),(.808,.046),(.803,.048),(.748,.045),(.746,.001)],crystal)
lathe('Whiskey',.242,-.728,[(.746,.0001),(.747,.044),(.796,.0469),(.794,.045),(.794,.0001)],spirit)
lathe('Whiskey',.014,-.596,[(.742,.0001),(.744,.0305),(.761,.031),(.759,.029),(.759,.0001)],spirit)
lathe('Vase water',-.100,-.781,[(.739,.0001),(.741,.04),(.771,.038),(.769,.036),(.769,.0001)],water)
wax=solid('Ivory wax',(.72,.52,.36),.43)
# Optically thick paraffin glows around the wick. The scattered
# component is part of the candle pass and remains independent of daylight.
dist=node(wax,'VectorMath')
dist.operation='DISTANCE'
link(wax,node(wax,'NewGeometry').outputs['Position'],dist.inputs[0])
dist.inputs[1].default_value=(.362,.764,-.732)
link(wax,ramp(wax,dist.outputs['Value'],[(.0,(1.,.797,.321)),(.008,(.79,.379,.097)),
    (.023,(.164,.048,.006)),(.041,(.009,.002,.0004))]),bs(wax).inputs['Emission Color'])
wax.cycles.emission_sampling='NONE'
pool=lathe('Wax',.362,-.762,[(.742,.0001),(.742,.030),(.775,.030),(.774,.017),(.773,.0001)],wax)
# Raised brass wires follow two families of helices around the votive.
wire=solid('Burnished lattice',(.395,.208,.078),.26,.72)
for j in range(20):
    for sign in (-1,1):
        line=[]
        for t in np.linspace(0.,1.,52):
            a=2*pi*j/20 + sign*t*1.91
            r=.03512
            line.append((.362+sin(a)*r,.737+.055*t,-.762+cos(a)*r))
        stroke('Filigree',line,.00105,wire)
for x,z,r in [(.362,-.762,.03522),(.242,-.728,.05),(.268,-.757,.157)]:
    h=.793 if x==.362 else (.747 if x==.268 else .808)
    lathe('Lip',x,z,[(h-.002,r),(h,r+.0005),(h+.0004,r),(h,r-.001)],mats[168] if x!=.242 else crystal)

def box(name,p,d,m,r=0.):
    bpy.ops.mesh.primitive_cube_add(location=p)
    o=bpy.context.object
    o.name=name
    o.dimensions=d
    bpy.ops.object.transform_apply(location=False,rotation=False,scale=True)
    o.data.materials.append(m)
    if r: bevel(o,r)
    return o

rug=solid('Wool',(.12,.074,.057),.92)
link(rug,ramp(rug,grain(rug,25.,.84),[(.25,(.035,.024,.018)),(.55,(.16,.118,.093)),(.72,(.32,.242,.19))]),bs(rug).inputs['Base Color'])
relief(rug,grain(rug,330.,.56),.007,.95)
wood=solid('Walnut',(.045,.02,.012),.36)
trim=solid('Anodized',(.012,.01,.009),.25,.7)
wall=solid('Plaster',(.064,.048,.041),.66)
# Kick-board and the two concealed linear warm sources.
cove=solid('Recessed cove',(.163,.092,.045))
bs(cove).inputs['Emission Color'].default_value=(1.,.47,.152,1.)
box('Plinth',(0.,.558,-1.533),(2.11,.12,.139),wood,.003)
box('Low reveal',(0.,.562,-1.479),(2.12,.005,.012),cove,.001)
box('Upper reveal',(0.,.751,-1.364),(2.197,.003,.012),cove,.001)
box('Floor',(0.,.413,-.28),(3.56,.02,3.),wood)
box('Carpet',(0.,.423,-.69),(2.65,.004,1.95),rug)
box('Wall',(0.,1.2,-1.80),(3.6,1.62,.01),wall)
box('Ceiling',(0.,2.047,-.28),(3.57,.016,3.1),wall)
box('Console',(0.,.643,-1.547),(2.2,.151,.35),wood,.004)
for i in range(6):
    box('Doors',((i-2.5)*.365,.644,-1.368),(.363,.135,.01),wood,.001)
box('TV',(0.,1.278,-1.587),(1.68,.95,.024),trim,.004)
box('Panel',(0.,1.278,-1.572),(1.667,.938,.005),solid('OLED',(.00025,.0003,.00034),.81))
velvet=solid('Midnight mohair',(.004,.008,.021),.86)
bs(velvet).inputs['Sheen Weight'].default_value=.035
bs(velvet).inputs['Specular IOR Level'].default_value=.08
link(velvet,ramp(velvet,grain(velvet,36.,1.8),[(.26,(.0003,.001,.007)),(.68,(.004,.009,.03))]),bs(velvet).inputs['Base Color'])
relief(velvet,grain(velvet,1350.,.12),.0006)
# The view along the sofa back is outside the cached surfaces.
for x in (-.336,.336):
    pad=box('Seat',(x,.629,-.251),(.696,.198,.38),velvet,.049)
    for poly in pad.data.polygons:
        poly.use_smooth=True
    pad.visible_camera=proof
    roll=pad.modifiers.new('Upholstery','SUBSURF')
    roll.render_levels=5
    nap=bpy.data.textures.new('Folds',type='CLOUDS')
    nap.noise_scale=.053
    fold=pad.modifiers.new('Nap','DISPLACE')
    fold.texture=nap
    fold.strength=.018

if proof:
    # The product camera frames the table from further back than the room seat.
    for o in sc.objects:
        if o.name in ('TV','Panel'):
            o.location.y+=.15
            o.location.z-=.14
        if o.name.startswith(('Console','Doors')):
            o.location.y+=.032
lights=[]
def light(group, p, width, height, power, rgb, target=(0.,.77,-.765)):
    data=bpy.data.lights.new(group,'AREA' if height else 'POINT')
    if height:
        data.shape='RECTANGLE'
        data.size=width
        data.size_y=height
    else:
        data.shadow_soft_size=width
    o=bpy.data.objects.new(group,data)
    o.location=p
    o.rotation_euler=(Vector(target)-Vector(p)).to_track_quat('-Z','Y').to_euler()
    sc.collection.objects.link(o)
    data.color=rgb
    lights.append((group,data,power))
    return o

if mode == 'burn':
    # Fixed seed, identical lens, independent path integrals. Render only
    # the crystal, brass, votive and stone where the parallax is appreciable.
    sc.render.use_border = sc.render.use_crop_to_border = True
    sc.render.border_min_x,sc.render.border_max_x = 944.01/1408,1264.01/1408
    sc.render.border_min_y,sc.render.border_max_y = 64.01/640,544.01/640
    plume.visible_camera=False  # the player draws the live luminous shell
    shape=[v.co.copy() for v in plume.data.vertices]
    level=[v.co.copy() for v in pool.data.vertices]
    # Approximate the radiating soot column by three finite sources.
    emitters=[]
    for weight in (.32,.53,.15):
        lamp=light('fire',(.363,.788,-.762),.0031,0.,.146*weight,(1.,.392,.083))
        emitters.append(lamp)
else:
    light('fire',(.363,.788,-.762),.004,0.,.146,(1.,.392,.083))
light('screen',(0.,1.278,-1.563),1.67,.94,22.,(1.,1.,1.))
for side in (-1.,1.):
    light('room',(.69*side,1.977,-.64),.14,.14,6.6,(1.,.63,.37))
    light('room',(1.44*side,1.996,.735),.14,.14,5.,(1.,.64,.46))
    light('room',(1.48*side,1.11,-.985),.094,.35,7.,(1.,.62,.39))
light('room',(0.,.824,-1.595),1.75,.022,3.1,(1.,.46,.184),(0.,.848,-1.8))
light('room',(0.,.565,-1.37),1.78,.012,1.2,(1.,.46,.177),(0.,.43,-1.57))
light('room',(-.091,1.61,-1.328),.18,.12,5.9,(1.,.775,.64))
light('room',(0.,.642,-1.05),1.15,.026,.94,(1.,.62,.35),(0.,.422,-1.16))
# Soft return from the warm wall behind the sofa.
light('room',(-.16,1.19,.795),1.04,.81,6.6,(1.,.84,.72))
light('room',(-1.73,1.4,-.376),1.67,1.59,3.1,(.53,.69,1.))

# Reflected rectangles of the window, the warm cove and pendant.
# Visible on polished surfaces and through glass, with energy assigned
# to the room circuit. The area sources above supply diffuse light.
cards=[]
for p,d,power in [
    ((0.,.779,-1.339),(1.79,.013,.002),3.1),
    ((0.,1.82,-1.30),(2.1,.42,.002),2.2),
    ((-.814,1.063,-.47),(.024,.733,.036),11.),
    ((.855,1.031,-.416),(.052,.61,.112),15.),
    ((.13,1.481,.561),(.921,.025,.005),5.1),
    ((0.,.762,-.94),(.335,.025,.002),.71),
    ((-.035,.978,-1.05),(.013,.263,.002),2.7),
    ((-.41,.95,-1.11),(.031,.46,.005),1.92),
    ((.524,.925,-1.139),(.018,.48,.005),3.87),
]:
    card=solid('Reflected fixtures',(.008,.005,.002))
    bs(card).inputs['Emission Color'].default_value=(1.,.72,.48,1.)
    card.cycles.emission_sampling='NONE'
    o=box('Emitter reflection',p,d,card)
    o.visible_camera=o.visible_shadow=o.visible_diffuse=False
    if p[1]<.77:
        o.visible_glossy=False
    cards.append((card,power))
passes=['room','screen','fire'] if mode=='atlas' else [mode]
if mode=='burn':
    passes=['burn'+str(i) for i in range(8)]
for name in passes:
    which=name
    if mode=='burn':
        which='fire'
        i=int(name[-1])
        lean=.0058 if i%2 else -.0058
        drop,height=[(0.,1.26),(0.,.74),(.009,1.),(.026,1.)][i//2]
        for v,pt in zip(plume.data.vertices,shape):
            t=(pt.y-.781)/.0155
            v.co=pt+Vector((lean*t*t,(height-1.)*.0155*t-drop,0.))
        for o,t in zip(emitters,(.24,.49,.75)):
            o.location=(.362+(.0024+lean)*t*t,.781+.0155*height*t-drop,-.762)
        for v,pt in zip(pool.data.vertices,level):
            v.co=pt-Vector((0.,drop if pt.y>.75 else 0.,0.))
        cotton.location.y=-drop
        dist.inputs[1].default_value=(.362+.21*lean,.764-drop,-.732)
        plume.data.update()
        pool.data.update()
    for group,source,power in lights:
        source.energy=power if which==group or (proof and group!='screen') else 0.
    for card,power in cards:
        bs(card).inputs['Emission Strength'].default_value=power if which=='room' or proof else 0.
    bs(cove).inputs['Emission Strength'].default_value=1.24 if which=='room' or proof else 0.
    lit=which=='fire' or proof
    bs(wax).inputs['Emission Strength'].default_value=9.3 if lit else 0.
    bs(flame).inputs['Emission Strength'].default_value=34. if lit else 0.
    if not proof:
        sc.view_settings.exposure=-1.65
    sc.render.filepath=str(folder/(name+'.png'))
    if mode=='model':
        bpy.ops.wm.save_as_mainfile(filepath=str(folder/'Penthouse.blend'),compress=True)
    else:
        bpy.ops.render.render(write_still=True)
