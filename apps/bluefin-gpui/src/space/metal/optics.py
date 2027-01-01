"""Bake four optical responses on the actual, depth-tested tabletop meshes.
In the app directory, set BLUEFIN_TABLE_MESH to <out>/table.mesh and run
cargo test --features render-tests --lib export_table_optics -- --ignored
then blender -b -t 12 -P src/space/metal/optics.py -- <out> both 64 <Unreal Surface9 folder>
then python3 src/space/table_atlas.py <out> assets/cabinets/still-life.webp
Use a fresh output directory for each geometry revision.
"""
import bpy
import bmesh
import numpy as np
import sys
from pathlib import Path
from math import sin, cos, pi
from mathutils import Vector, Matrix

root, mode, samples, probe = sys.argv[sys.argv.index('--')+1:]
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
sc.cycles.sample_clamp_indirect = 9
sc.cycles.blur_glossy = .11
sc.render.use_stamp = False
sc.render.use_persistent_data = True
sc.cycles.use_adaptive_sampling = True
sc.cycles.adaptive_threshold = .013
sc.cycles.adaptive_min_samples = 10
sc.render.image_settings.file_format = 'OPEN_EXR'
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
    tint = ramp(m,value.outputs['Fac'],[(.05,inner),(.88,outer)])
    link(m,tint,bs(m).inputs['Base Color'])
    bs(m).inputs['Sheen Weight'].default_value = .06
    bs(m).inputs['Subsurface Weight'].default_value = .06
    bs(m).inputs['Subsurface Scale'].default_value = .0009
    tr = node(m,'BsdfTranslucent')
    link(m,tint,tr.inputs['Color'])
    mix = node(m,'MixShader')
    mix.inputs[0].default_value = .23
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
seams = grain(marble,6.4,.91)
link(marble,ramp(marble,seams,[(.1,(.045,.032,.026)),(.461,(.018,.012,.011)),
    (.491,(.054,.048,.043)),(.494,(.42,.36,.305)),(.497,(.092,.071,.063)),
    (.51,(.021,.014,.013)),(.89,(.009,.007,.006))]),bs(marble).inputs['Base Color'])
bs(marble).inputs['Coat Weight'].default_value = .32
bs(marble).inputs['Coat Roughness'].default_value = .094
relief(marble,grain(marble,75.,.4),.000078,.11)
crystal = cut('Cut lead crystal',.0012,(.998,.999,1.))
vase = cut('Etched vase',.001,(.993,1.,.998))
amber = cut('Honey lattice',.0014,(1.,.76,.42))
flame = solid('Flame',(1.,.39,.04))

spirit = liquid('Oak aged spirit',106.,1.36,(.92,.56,.018))
water = liquid('Water',.21,1.333,(.32,.85,1.))
mats = {
    151:petal('Apricot',(.59,.165,.072),(.995,.702,.52)),
    152:petal('Ivory',(.98,.64,.31),(.997,.97,.892)),
    153:petal('Blush',(.39,.099,.102),(.98,.624,.639)),
    154:solid('Peony greens',(.016,.043,.009),.33),
    155:crystal,156:vase,157:solid('Heavy crystal',(.997,.999,1.),.026,0.,1.,1.55),
    159:marble,160:solid('Recessed bronze plinth',(.044,.029,.021),.32,.65),
    161:solid('Flax',(.112,.077,.055)),162:solid('Umber linen',(.067,.038,.027)),
    164:solid('Rag paper',(.64,.43,.304),.62),165:amber,
    166:solid('Charred wick',(.017,.006,.003)),167:flame,
    168:solid('Spun brass',(.225,.118,.051),.217,.92)
}
for tag in (161,162,164):
    m=mats[tag]
    relief(m,grain(m,1640.,.1),.00028,.52)
    bs(m).inputs['Sheen Weight'].default_value = .23 if tag != 164 else .0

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
    if name in ('Votive','Single malt','Measure','Water','Bottle inner wall'):
        o.cycles.is_caustics_caster=True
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

# Preserve shared edges in the exported mesh and keep its split loop normals.
# The liquid surfaces and the ridged jar are reconstructed below as volumes.
tri = np.fromfile(folder/'table.mesh', dtype=[('tag','u1'),('v','<f4',(3,8))])
for tag in (151,152,153,154,155,156,157,159,160,161,162,164,168):
    v = tri['v'][tri['tag']==tag].reshape((-1,3,8)).copy()
    opposite = (np.cross(v[:,1,:3]-v[:,0,:3],v[:,2,:3]-v[:,0,:3])*v[:,:,3:6].mean(1)).sum(1)<0.
    v[opposite] = v[opposite,::-1]
    # Revolved lids and some petal poles collapse to points. Discard the
    # zero-area faces before assigning split normals to the welded mesh.
    cross=np.cross(v[:,1,:3]-v[:,0,:3],v[:,2,:3]-v[:,0,:3])
    v=v[(cross*cross).sum(1)>1.e-23].reshape((-1,8))
    print('Building',tag,len(v)//3,flush=True)
    pos,first,idx=np.unique(v[:,:3],axis=0,return_index=True,return_inverse=True)
    item=obj(mats[tag].name,pos.tolist(),idx.reshape(-1,3).tolist(),mats[tag])
    mesh=item.data
    mesh.polygons.foreach_set('use_smooth',np.full(len(mesh.polygons),True))
    mesh.validate()
    if tag == 159:
        # Split the horizontal stone from the curved side, even when
        # welding merges their vertices. The bevel supplies edge normals.
        for poly in mesh.polygons:
            if abs(poly.normal.y) > .99:
                poly.use_smooth = False
    elif tag not in (160,161,162,164,168):
        mesh.normals_split_custom_set_from_vertices(v[first,3:6].tolist())
    if tag in (155,156,157):
        item.cycles.is_caustics_caster=True
    if tag in (159,160,161,162,164,168):
        item.cycles.is_caustics_receiver=True
        bevel(item,.0011 if tag==159 else .00042)
    elif tag in (151,152,153):
        margin=mesh.attributes.new('margin','FLOAT','POINT')
        margin.data.foreach_set('value',np.clip(v[first,7]*.89+.09,0.,1.).astype('f4'))
        # Curl translucent petal edges at millimetre scale, below the cage.
        noise=bpy.data.textures.new('Petal edge',type='CLOUDS')
        noise.noise_scale=.0045
        noise.noise_depth=2
        curl=item.modifiers.new('Petal veins','DISPLACE')
        curl.texture=noise
        curl.strength=.0013
    elif tag in (155,156):
        # Physically grind two crossing sets of cuts. Preserve the heavy foot,
        # flat facets on the stopper, and the thin polished vase lip.
        sub=item.modifiers.new('Diamond mitres','SUBSURF')
        sub.subdivision_type='SIMPLE'
        sub.render_levels=sub.levels=2 if tag==155 else 3
        bpy.context.view_layer.objects.active=item
        bpy.ops.object.modifier_apply(modifier=sub.name)
        mesh=item.data
        p=np.empty(len(mesh.vertices)*3,'f4')
        mesh.vertices.foreach_get('co',p)
        a,b,c=p.reshape(-1,3).T
        x,z,n,k,r,low,high=(.242,-.728,9.,175.,.047,.747,.81) if tag==155 else (-.1,-.781,11.,239.,.041,.737,.758)
        rad=np.maximum(.0001,np.hypot(a-x,c-z))
        rot=np.arctan2(c-z,a-x)*n
        t=k*(b-low)
        edge=np.minimum(abs(np.cos(rot+t)),abs(np.cos(rot-t)))
        enabled=(b>low)&(b<high)&(rad>r)
        groove=np.where(enabled,np.minimum(1.,edge*3.9),1.)
        shift=.00104*(groove-1.)/rad
        a+=(a-x)*shift
        c+=(c-z)*shift
        mesh.vertices.foreach_set('co',p)
        attr=mesh.attributes.new('flutes','FLOAT','POINT')
        attr.data.foreach_set('value',groove.astype('f4'))
        mesh.update()

# Closed internal boundaries follow the actual fill heights of the three
# vessels. Their dielectric boundaries and extinction are traced separately.
lathe('Bottle inner wall',.242,-.728,[(.846,.0001),(.842,.009),(.826,.010),(.806,.047),(.795,.0465),(.748,.043),(.746,.0001)],crystal)
lathe('Single malt',.242,-.728,[(.746,.0001),(.747,.0429),(.795,.0463),(.794,.044),(.794,.0001)],spirit)
lathe('Measure',.014,-.596,[(.742,.0001),(.742,.0278),(.745,.0308),(.761,.031),(.759,.030),(.759,.0001)],spirit)
lathe('Water',-.1,-.781,[(.740,.0001),(.741,.0398),(.770,.0384),(.769,.037),(.769,.0001)],water)
lathe('Votive',.362,-.762,[(.735,.001),(.735,.03),(.738,.034),(.742,.035),(.791,.035),(.793,.0345),(.793,.0325),(.790,.032),(.742,.032),(.740,.0001)],amber)
wax=solid('Paraffin',(.76,.65,.49),.44)
dist=node(wax,'VectorMath')
dist.operation='DISTANCE'
link(wax,node(wax,'NewGeometry').outputs['Position'],dist.inputs[0])
dist.inputs[1].default_value=(.362,.784,-.762)
link(wax,ramp(wax,dist.outputs['Value'],[(.0,(1.,.797,.321)),(.008,(.63,.299,.054)),
    (.023,(.108,.032,.005)),(.041,(.009,.002,.0004))]),bs(wax).inputs['Emission Color'])
wax.cycles.emission_sampling='NONE'
lathe('Wax',.362,-.762,[(.741,.0001),(.741,.0319),(.780,.0319),(.779,.017),(.777,.0001)],wax)
wire=solid('Burnished lattice',(.34,.17,.055),.225,.88)
for j in range(20):
    for sign in (-1,1):
        line=[]
        for t in np.linspace(0.,1.,56):
            a=2*pi*j/20 + sign*t*1.71
            line.append((.362+sin(a)*.03525,.739+.052*t,-.762+cos(a)*.03525))
        stroke('Filigree',line,.00072,wire)
for h in [.739,.791]:
    lathe('Rolled rim',.362,-.762,[(h-.001,.0356),(h,.03595),(h+.001,.0354),(h+.001,.0348)],wire)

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
box('Low reveal',(0.,.501,-1.451),(2.12,.005,.012),cove,.001)
box('Upper reveal',(0.,.734,-1.364),(2.197,.003,.012),cove,.001)
box('Floor',(0.,.413,-.28),(3.56,.02,3.),wood)
box('Carpet',(0.,.423,-.69),(2.65,.004,1.95),rug)
box('Wall',(0.,1.2,-1.80),(3.6,1.62,.01),wall)
box('Ceiling',(0.,2.047,-.28),(3.57,.016,3.1),wall)
box('Console',(0.,.643,-1.547),(2.2,.151,.35),wood,.004)
for i in range(6):
    box('Doors',((i-2.5)*.365,.644,-1.368),(.363,.135,.01),wood,.001)
box('TV',(0.,1.278,-1.587),(1.68,.95,.024),trim,.004)
box('Panel',(0.,1.278,-1.572),(1.667,.938,.005),solid('OLED',(.00025,.0003,.00034),.81))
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
    data.cycles.is_caustics_light=True
    lights.append((group,data,power))

white=(1.,1.,1.)
light('fire',(.363,.788,-.762),.0045,0.,.235,(1.,.435,.134))
light('screen',(0.,1.278,-1.564),1.67,.94,15.,white,(0.,1.278,.1))
for side in (-1.,1.):
    light('room',(.69*side,1.977,-.64),.097,.097,7.8,white)
    light('room',(1.44*side,1.996,.735),.106,.106,3.3,white)
light('room',(1.56,1.15,-.996),.117,.177,4.,white)
light('room',(-1.485,.956,-.98),.12,.15,4.2,white)
light('sky',(-1.755,1.23,-.275),2.99,1.56,26.,white,(0.,1.23,-.275))
light('sky',(1.755,1.23,.774),.90,1.56,9.,white,(0.,1.23,.774))
# Rotate window rectangles so their edges coincide with the actual glazing.
for o in bpy.data.objects:
    if o.type=='LIGHT' and o.name.startswith('sky'):
        o.rotation_euler[2]=(-1. if o.location.x<0. else 1.)*pi/2.
        o.rotation_euler[0]=pi/2.
# The incoming bounced field uses the original Unreal path-traced HDR
# cube faces, in the same handedness as prefilter.sample. Keep these
# distant emitters out of direct shadow rays and the primary view.
cube = []
for face,(front,horiz,down) in enumerate([
    ((0,0,-1),(1,0,0),(0,-1,0)), ((1,0,0),(0,0,1),(0,-1,0)),
    ((0,0,1),(-1,0,0),(0,-1,0)), ((-1,0,0),(0,0,-1),(0,-1,0)),
    ((0,1,0),(1,0,0),(0,0,-1)), ((0,-1,0),(1,0,0),(0,0,1)),
]):
    env=bpy.data.materials.new('Unreal incoming radiance')
    env.use_nodes=True
    tex=node(env,'TexImage')
    emitter=node(env,'Emission')
    link(env,tex.outputs[0],emitter.inputs[0])
    link(env,emitter.outputs[0],env.node_tree.nodes.get('Material Output').inputs[0])
    corners=[(-1,1),(1,1),(1,-1),(-1,-1)]
    points=[Vector((.085,.956,-.60))+3.3*(Vector(front)+u*Vector(horiz)+v*Vector(down)) for u,v in corners]
    o=obj('Incident boundary',points,[(0,1,2,3)],env)
    uv=o.data.uv_layers.new()
    for loop,(u,v) in zip(uv.data,corners):
        loop.uv=((1+u)*.5,(1-v)*.5)
    o.visible_camera=o.visible_shadow=False
    cube.append((tex,emitter))
# The source plate is a diffuse + specular environment, not a second
# copy of the tabletop. The local meshes intercept all close paths.
def incoming(which):
    label,gain={'room':('Fixture',.37),'sky':('Window',.061),
                'screen':('Display',.11),'fire':('Candle',.07)}[which]
    for face,(tex,emitter) in enumerate(cube):
        image=Path(probe)/f'Penthouse-{label}-{face}_PreTonemapHDRColor.exr'
        tex.image=bpy.data.images.load(str(image),check_existing=True)
        emitter.inputs['Strength'].default_value=gain

# Two rectangular charts anchored to the stereo and sofa seats. The shader
# projects world points onto these ray bundles and validates the depth.
for seat,origin,target,sx,sy,cx,cy,height in [
    ('rack',(.5715255,1.0112702,-.5654154),(0.,.772,-.765),.902,.902,.07,-.132,512),
    ('sofa',(0.,1.224581,.5052477),(0.,.8,-.76),.787,.308,0.,-.031,306),
]:
    if mode not in (seat,'both'):
        continue
    eye.location=origin
    fwd=(Vector(target)-Vector(origin)).normalized()
    right=fwd.cross(Vector((0.,1.,0.))).normalized()
    up=right.cross(fwd)
    eye.rotation_euler=Matrix((right,up,-fwd)).transposed().to_euler()
    camera.lens=camera.sensor_width/sx
    camera.shift_x=cx/sx
    camera.shift_y=cy/sx
    sc.render.resolution_x, sc.render.resolution_y=976,height
    sc.render.pixel_aspect_y=976.*sy/(height*sx)
    for which in ('room','fire','sky','screen'):
        dst=folder/(seat+'-'+which+'.exr')
        if dst.exists():
            continue
        incoming(which)
        for group,source,power in lights:
            source.energy=power if which==group else 0.
        bs(wax).inputs['Emission Strength'].default_value=4.1 if which=='fire' else 0.
        sc.render.filepath=str(dst)
        bpy.ops.render.render(write_still=True)
