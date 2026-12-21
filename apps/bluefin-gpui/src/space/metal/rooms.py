"""Convert the offline baker's BFM1 inputs to editable OpenUSD lighting studies."""
from collections import defaultdict
import json
import math
from pathlib import Path
import struct
import sys

from pxr import Gf, Sdf, Usd, UsdGeom, UsdLux, UsdShade

ROOMS = ("Den", "Parlor", "StudioLoft", "HiFi", "Theater", "Penthouse")
CIRCUITS = ("Fixture", "Window", "Display", "Backlight", "Candle")


def light(stage, i, record):
    p, u, v = [Gf.Vec3d(*record[j:j+3]) for j in (0, 4, 8)]
    power, channel = record[3], int(record[7])
    path = f"/Room/{CIRCUITS[channel]}_{i:02}"
    width, height = u.GetLength(), v.GetLength()
    if channel in (0, 4):
        # The baker integrates these emitters in all directions. Approximate
        # with a sphere of equal projected area for lighting previews.
        source = UsdLux.SphereLight.Define(stage, path)
        source.CreateRadiusAttr(math.sqrt(width * height / math.pi))
        source.AddTranslateOp().Set(p)
        source.CreateEnableColorTemperatureAttr(True)
        source.CreateColorTemperatureAttr(1850 if channel == 4 else 2700)
    else:
        source = UsdLux.RectLight.Define(stage, path)
        source.CreateWidthAttr(width)
        source.CreateHeightAttr(height)
        # USD rectangle lights emit along local -Z. Aim the glazing into
        # the room, the display towards the seats and the strips at the wall.
        x, y = u.GetNormalized(), v.GetNormalized()
        z = Gf.Cross(x, y).GetNormalized()
        aim = -p if channel == 1 else Gf.Vec3d(0, 0, 1 if channel == 2 else -1)
        if Gf.Dot(z, aim) > 0:
            x, z = -x, -z
        matrix = Gf.Matrix4d(1)
        for row, axis in enumerate((x, y, z)):
            matrix.SetRow(row, Gf.Vec4d(*axis, 0))
        matrix.SetTranslateOnly(p)
        source.AddTransformOp().Set(matrix)
    source.CreateNormalizeAttr(True)
    # The renderer uses relative power. Give editing lights a common
    # exposure scale and preserve the original multipliers in metadata.
    source.CreateIntensityAttr(power * 100.0)
    # Preserve input spans, relative power and the curved tube / projection
    # parameter even in editors that convert intensity to photometric units.
    source.GetPrim().CreateAttribute("bluefin:emitter", Sdf.ValueTypeNames.FloatArray).Set(record)


# Material IDs travel in the unused fourth component of the BFM reflectance.
# Roughness and index are starting values for editing, not measured BRDFs.
FINISH = {
    50: ("Cane", .69), 57: ("LoopCarpet", .97), 60: ("Crochet", .91),
    105: ("Corduroy", .84), 126: ("Drapery", .82),
    151: ("IvoryPetal", .56), 152: ("BlushPetal", .56), 153: ("PeachPetal", .56),
    154: ("Foliage", .4), 155: ("FilledCrystal", .068), 156: ("Crystal", .054),
    157: ("Glass", .064), 158: ("Whisky", .035), 165: ("Votive", .085),
    167: ("Flame", .24), 168: ("Stone", .17), 169: ("Water", .025),
    170: ("Liquid", .035), 188: ("Lampshade", .71), 189: ("OpalescentGlass", .36),
    195: ("Ceiling", .91), 200: ("Glazing", .043), 201: ("Window", .06),
    216: ("Brass", .24), 217: ("Glaze", .23), 218: ("Leaf", .45),
    220: ("Mullion", .33), 251: ("Mirror", .012), 194: ("Lens", .035),
    190: ("LampGlass", .21), 250: ("Diffuser", .57), 252: ("Fern", .54),
    159: ("StoneSlab", .17), 160: ("Plinth", .37), 164: ("Book", .81),
    209: ("Driver", .67), 210: ("Speaker", .69), 211: ("Cone", .73),
    212: ("Grille", .8), 237: ("Curtain", .91), 236: ("Proscenium", .48),
    219: ("Sleeve", .55), 221: ("Plaster", .82), 223: ("Velvet", .91),
    224: ("Velour", .94), 225: ("Trim", .26), 226: ("AuditoriumCarpet", .96),
    227: ("Masking", .99), 228: ("Acoustic", .95), 234: ("Timber", .38),
    235: ("Veneer", .41), 240: ("Panelling", .46), 241: ("CutPile", .98),
    243: ("Moulding", .46), 245: ("Linen", .84), 246: ("Mat", .8),
    247: ("AgedBrass", .44), 249: ("Cushion", .82), 253: ("Pillow", .85),
    171: ("Wallcovering", .84), 172: ("Parquet", .53), 173: ("KnottedWool", .98),
    174: ("Armchair", .67), 175: ("Landscape", .52), 176: ("Harvest", .52),
    177: ("Curtain", .89), 178: ("Lace", .93), 179: ("Cornice", .87),
    180: ("Panelling", .46), 181: ("Leather", .59), 182: ("Sash", .08),
    185: ("AntiqueGlobe", .44), 186: ("Iron", .72), 187: ("HearthFlame", .39),
    242: ("Pines", .51), 248: ("Landscape", .56),
    183: ("FrontWall", .89), 184: ("Casework", .39),
    193: ("Binding", .73), 197: ("Trim", .45), 198: ("Bronze", .36),
    222: ("MoonCanvas", .53), 255: ("Walnut", .33),
}


def material(stage, path, rgb, roughness, metal=0., opacity=1., ior=1.5):
    mat = UsdShade.Material.Define(stage, path)
    shader = UsdShade.Shader.Define(stage, mat.GetPath().AppendChild("Surface"))
    shader.CreateIdAttr("UsdPreviewSurface")
    shader.CreateInput("diffuseColor", Sdf.ValueTypeNames.Color3f).Set(Gf.Vec3f(*rgb))
    for key, value in (("roughness", roughness), ("metallic", metal),
                       ("opacity", opacity), ("ior", ior)):
        shader.CreateInput(key, Sdf.ValueTypeNames.Float).Set(value)
    mat.CreateSurfaceOutput().ConnectToSource(shader.ConnectableAPI(), "surface")
    return mat


def sections(groups):
    # Split disconnected components of a finish for individual editing. Keep
    # microgeometry (yarn, weave, leaves) batched instead of thousands of actors.
    for key, faces in sorted(groups.items()):
        roots = list(range(len(faces)))
        def root(i):
            while i != roots[i]:
                roots[i] = roots[roots[i]]
                i = roots[i]
            return i
        owner = {}
        for i, f in enumerate(faces):
            for j in (0, 4, 8):
                point = tuple(round(v, 5) for v in f[j:j+3])
                roots[root(owner.setdefault(point, i))] = root(i)
        parts = defaultdict(list)
        for i, face in enumerate(faces):
            parts[root(i)].append(face)
        small = []
        for part in parts.values():
            if len(part) >= 96:
                yield key, part
            else:
                small.extend(part)
        if small:
            yield key, small


# Repeat actual material swatches in metres. Project each triangle along
# its dominant axis so fronts, sides and seat tops all retain the weave.
FABRICS = {
    126: ("Barkcloth", .69, .956), 223: ("Cord", .082, .082),
    57: ("Loop", .096, .096), 105: ("Cord", .096, .096), 241: ("Pile", .192, .192),
    224: ("Mohair", .55, .84), 236: ("Gilt", .70, 1.0), 237: ("Velvet", 1.25, 3.1),
    228: ("Damask", 1.555, 4.6),
    171: ("Paper", 1/1.55, 1/1.113), 172: ("Parquet", 1/.397, 1/.397),
    **{key: ("Walnut", 1/.84, 1/.64) for key in (180, 184, 197, 234, 235, 240, 255)},
}


def surface_uv(mesh, points, indices, fabric):
    _, width, height = fabric
    uv = []
    for j in range(0, len(indices), 3):
        a, b, c = (points[k] for k in indices[j:j+3])
        normal = Gf.Cross(b-a, c-a)
        axis = max(range(3), key=lambda k: abs(normal[k]))
        for x, y, z in (a, b, c):
            u = z if axis == 0 else x
            v = -z if axis == 1 else y
            uv.append(Gf.Vec2f(u / width, v / height))
    UsdGeom.PrimvarsAPI(mesh).CreatePrimvar(
        "st", Sdf.ValueTypeNames.TexCoord2fArray, UsdGeom.Tokens.faceVarying).Set(uv)


MAPPED = {173: "Persian", 174: "Carved", 175: "Landscape", 176: "Harvest", 222: "MoonCanvas"}
MATTE = {"Paper": "r", "Parquet": "g", "Walnut": "b"}


def surfaces(stage, faces, normals, part, textures=None, coords=None, room=None, corner_normals=None):
    groups = defaultdict(list)
    mapped = dict(MAPPED)
    fabrics = dict(FABRICS)
    if room == 0:
        fabrics[105] = ("DenCord", .096, .096)
        fabrics[57] = ("DenCarpet", .096, .096)
        fabrics[241] = ("DenShag", .192, .192)
        mapped.update({50:"Cane", 60:"Crochet", 145:"Seaside", 242:"Pines", 248:"Gallery"})
        for finish in (191, 197, 240, 243, 255):
            fabrics[finish] = ("Teak", 1.06, 1.37)
    if room == 5:
        fabrics[105] = ("PenthouseCord", .096, .096)
    if room == 4:
        fabrics[223] = ("SeatVelour", .082, .082)
    if room == 1:
        mapped[145] = "Landscape"
    if coords is not None and len(coords) != (len(faces)//64)*24:
        raise ValueError("Stale material coordinates")
    if corner_normals is not None and len(corner_normals) != (len(faces)//64)*36:
        raise ValueError("Stale face normals")
    for j, face in enumerate(struct.iter_unpack("<16f", faces)):
        if coords is not None and int(face[15]) in mapped:
            face += struct.unpack_from("<6f", coords, j*24)
        if corner_normals is not None:
            face += struct.unpack_from("<9f", corner_normals, j*36)
        pigment = face[12:15]
        if coords is not None and int(face[15]) == 219:
            # Preserve per-jacket colour in the editor with a bounded number
            # of shared materials. Each triangle uses the same integral U.
            jacket = math.floor(struct.unpack_from("<f", coords, j*24)[0])
            weight = (round((jacket * .618034 % 1.) * 7.) / 7.) ** 2
            tint = .63 if jacket * .373 % 1. >= .77 else 0.
            pigment = tuple(((a + weight * (b-a)) * (1.-tint) + tint*c)**2.2
                             for a,b,c in zip((.124,.092,.064), (.757,.618,.427), (.331,.123,.066)))
        groups[int(face[15]), face[3], pigment].append(face)
    materials = {}
    for i, (key, triangles) in enumerate(sections(groups)):
        finish, transmission, rgb = key
        label, roughness = FINISH.get(finish, (f"Surface{finish}", .65))
        authored = coords is not None and finish in mapped
        name_map = mapped[finish] if authored else fabrics.get(finish, (None,))[0]
        chart = name_map and textures and (textures / (name_map+".png")).exists()
        if part == "Cabinet":
            label, roughness, transmission, rgb = (("TubeGlass", .074, .87, (.11, .13, .12))
                if transmission else ("Tuner", .37, 0., (.055, .037, .024)))
        name = f"/Room/{part}/{label}_{i:03}"
        # Bluefin stores diffuse transport coefficients in the BFM.
        # A polished or transmitting object also needs its body colour.
        rgb = {
            251:(.93,.93,.92), 186:(.01,.008,.006), 187:(.93,.204,.016),
            209:(.011,.013,.015), 210:(.015,.014,.014), 211:(.018,.018,.019),
            212:(.013,.014,.013), 220:(.031,.028,.025), 223:(.064,.019,.034),
            216:(.49,.266,.08), 198:(.43,.21,.062), 245:(.34,.237,.143),
            252:(.054,.088,.011), 218:(.031,.055,.009),
        }.get(finish, rgb)
        if room == 5 and finish == 105:
            rgb = (.013,.021,.037)
        if room == 3 and finish == 183:
            rgb = (.016,.023,.032)
        if room == 0 and finish == 105:
            rgb = (.108,.056,.011)
        if room == 0 and finish == 57:
            rgb = (.121,.073,.042)
        if room == 5 and finish == 221:
            rgb = (.247,.215,.194)
        if key not in materials:
            metal = float(finish in (198, 216, 220, 225, 247, 251))
            ior = 1.333 if finish == 169 else 1.36 if finish in (158, 170) else 1.56 if finish in (155,156) else 1.5
            materials[key] = material(stage, f"/Room/Looks/{part}_{label}_{finish}_{i}",
                                      rgb, roughness, metal, 1.-transmission, ior)
            if finish == 187:
                lamp = stage.GetPrimAtPath(materials[key].GetPath().AppendChild("Surface"))
                UsdShade.Shader(lamp).CreateInput("emissiveColor", Sdf.ValueTypeNames.Color3f).Set(
                    Gf.Vec3f(4.3, 1.16, .071))
            if chart:
                rough = "Textures/Matte-" + MATTE[name_map] + ".png" if name_map in MATTE else None
                texture(materials[key], f"Textures/{name_map}.png", roughness=rough,
                        dye=rgb if name_map in ("Loop", "Crochet", "Cord", "Pile") else None)
        mat = materials[key]
        mesh = UsdGeom.Mesh.Define(stage, name)
        mesh.CreateSubdivisionSchemeAttr("none")
        mesh.CreateDoubleSidedAttr(True)
        mesh.CreateDisplayColorAttr([Gf.Vec3f(*rgb)])
        mesh.CreateDisplayOpacityAttr([1 - transmission])
        mesh.GetPrim().CreateAttribute("bluefin:finish", Sdf.ValueTypeNames.Int).Set(finish)
        indices, points, uvs, face_normals = [], {}, [], []
        for f in triangles:
            corners = (0,1,2)
            a, b, c = f[:3], f[4:7], f[8:11]
            if corner_normals is not None:
                ns = [Gf.Vec3d(*f[-9:][k:k+3]) for k in (0, 3, 6)]
                normal = ns[0] + ns[1] + ns[2]
            else:
                normal = normals.get(a)
            if normal is not None:
                cross = Gf.Cross(Gf.Vec3d(*b) - Gf.Vec3d(*a), Gf.Vec3d(*c) - Gf.Vec3d(*a))
                if Gf.Dot(normal, cross) < 0:
                    b, c = c, b
                    corners = (0,2,1)
            if corner_normals is not None:
                face_normals.extend(Gf.Vec3f(ns[k]).GetNormalized() for k in corners)
            if chart and authored:
                for j in corners:
                    u,v = f[16+2*j:18+2*j]
                    if finish == 145 and room == 0:
                        u,v = (u*630-272)/46, (v*315-87)/31
                    if finish == 222:
                        u,v = (u*630-511)/51, (v*315-115)/50
                    uvs.append(Gf.Vec2f(u, 1-v))
            for point in (a, b, c):
                indices.append(points.setdefault(point, len(points)))
        pts = [Gf.Vec3f(*p) for p in points]
        if face_normals:
            mesh.CreateNormalsAttr(face_normals)
            mesh.SetNormalsInterpolation(UsdGeom.Tokens.faceVarying)
        elif normals and all(point in normals for point in points):
            mesh.CreateNormalsAttr([Gf.Vec3f(normals[p]).GetNormalized() for p in points])
            mesh.SetNormalsInterpolation(UsdGeom.Tokens.vertex)
        if uvs:
            UsdGeom.PrimvarsAPI(mesh).CreatePrimvar(
                "st", Sdf.ValueTypeNames.TexCoord2fArray, UsdGeom.Tokens.faceVarying).Set(uvs)
        elif chart:
            surface_uv(mesh, pts, indices, fabrics[finish])
        mesh.CreatePointsAttr(pts)
        mesh.CreateExtentAttr(UsdGeom.PointBased.ComputeExtent(pts))
        mesh.CreateFaceVertexIndicesAttr(indices)
        mesh.CreateFaceVertexCountsAttr([3] * len(triangles))
        UsdShade.MaterialBindingAPI.Apply(mesh.GetPrim()).Bind(mat)


def cut_pile(stage):
    """Editable clumps on the actual Den oval, in metres, for offline renders."""
    from random import Random
    rng = Random(192)
    carpet = UsdGeom.PointInstancer.Define(stage, "/Room/DenPile")
    prototypes = []
    for i, dye in enumerate(((.148,.047,.013), (.221,.079,.016), (.275,.11,.027), (.16,.063,.012))):
        tuft = UsdGeom.Mesh.Define(stage, f"/Room/DenPile/Prototypes/Tuft_{i}")
        points, indices = [], []
        for j in range(8):
            # Bent tapered locks with staggered tips. Keep the roots below
            # the undulating backing even at the short end of the nap.
            t = j*2.4 + rng.random()*.6
            x, z = math.cos(t), math.sin(t)
            length = rng.uniform(.009,.019)
            lean = rng.uniform(.002,.006)
            for k in range(4):
                f = k/3
                offset = .002+lean*f*f
                w = .0015*(1.-.88*f**3)
                b = len(points)
                for a in (-w,w):
                    points.append(Gf.Vec3f(offset*x+a*z, length*f, offset*z-a*x))
                if k:
                    indices.extend((b-2,b-1,b,b,b-1,b+1))
        tuft.CreatePointsAttr(points)
        tuft.CreateExtentAttr(UsdGeom.PointBased.ComputeExtent(points))
        tuft.CreateFaceVertexIndicesAttr(indices)
        tuft.CreateFaceVertexCountsAttr([3]*(len(indices)//3))
        tuft.CreateSubdivisionSchemeAttr("none")
        tuft.CreateDoubleSidedAttr(True)
        finish = material(stage, f"/Room/Looks/Nap_{i}", dye, .97)
        UsdShade.MaterialBindingAPI.Apply(tuft.GetPrim()).Bind(finish)
        prototypes.append(tuft.GetPath())
    carpet.CreatePrototypesRel().SetTargets(prototypes)
    positions, ids, sizes, rotations = [], [], [], []
    for j in range(-164,165):
        for k in range(-223,224):
            x, z = (k+rng.random())*.008, (j+rng.random())*.008
            r = math.hypot(x/1.36,z)
            if r > 1.314:
                continue
            h = .031+.0021*math.sin(x/1.36*41+z*28)*math.cos(z*35-x/1.36*19)
            positions.append(Gf.Vec3f(x,h,.16+z))
            ids.append(rng.randrange(len(prototypes)))
            sizes.append(Gf.Vec3f(1,rng.uniform(.82,1.12),1))
            a = rng.random()*math.pi
            rotations.append(Gf.Quath(math.cos(a),Gf.Vec3h(0,math.sin(a),0)))
    carpet.CreateProtoIndicesAttr(ids)
    carpet.CreatePositionsAttr(positions)
    carpet.CreateOrientationsAttr(rotations)
    carpet.CreateScalesAttr(sizes)
    return 4*8*6


def waterfront(stage, file):
    # Reconstruct uncompressed world metres around the viewer. Skip only the
    # two procedural sky cards, replaced by the engine's atmosphere.
    data = file.read_bytes()
    tag, n = struct.unpack_from("<4sI", data)
    if tag != b"BFH2":
        raise ValueError("Incorrect waterfront format")
    ships = list(struct.iter_unpack("<4f", data[8:168]))
    end = 168 + n*40
    verts = list(struct.iter_unpack("<9fI", data[168:end]))
    batches = defaultdict(list)
    for ids in struct.iter_unpack("<3I", data[end:]):
        rec = verts[ids[0]]
        m, code = int(rec[6]), rec[9]
        if m == 53 and code == 0:
            continue
        if m == 53 and code == 0x770000:
            key = ("River", (.024,.058,.071), .105, .0)
        elif m == 53 and code == 0xcc0000:
            key = ("Quay", (.21,.19,.17), .83, .0)
        elif m == 53:
            facade = (code >> 8) & 255
            tint = ((code >> 16) & 15)/15
            key = (f"Facade_{facade}_{code >> 16}", (.094+.23*tint,.127+.19*tint,.16+.12*tint), .19+.32*tint, .21)
        elif m >= 74 or m == 63:
            key = (f"Beacon_{m}", (.6,.27,.14), .18, .25)
        else:
            rgb = tuple((((code >> s) & 255)/255.)**2.2 for s in (16,8,0))
            key = (f"Vessel{m-64}" if m >= 64 else f"Shore{m}", rgb, .36 if m >= 64 else .74, .0)
        batches[key].append(ids)
    count = 0
    for i, ((label, rgb, rough, metal), faces) in enumerate(batches.items()):
        mesh = UsdGeom.Mesh.Define(stage, f"/Room/NewYork/{label}_{i:03}")
        mesh.CreateSubdivisionSchemeAttr("none")
        mesh.CreateDoubleSidedAttr(True)
        points, lookup, indices = [], {}, []
        for ids in faces:
            for index in ids:
                if index not in lookup:
                    x,y,z,_,_,_,m,_,_,_ = verts[index]
                    if m >= 64:
                        dx,dz,sign,_ = ships[(int(m)-64) % 10]
                        x, y, z = dx+math.copysign(1,sign)*x, y+1.278+(.82-1.278)/.0076, .13+dz+math.copysign(1,sign)*z
                    else:
                        x, y, z = x/.0076, 1.278+(y-1.278)/.0076, .13+(z-.13)/.0076
                    lookup[index] = len(points)
                    points.append(Gf.Vec3f(x,y,z))
                indices.append(lookup[index])
        mesh.CreatePointsAttr(points)
        mesh.CreateExtentAttr(UsdGeom.PointBased.ComputeExtent(points))
        mesh.CreateFaceVertexIndicesAttr(indices)
        mesh.CreateFaceVertexCountsAttr([3]*len(faces))
        mesh.CreateDisplayColorAttr([Gf.Vec3f(*rgb)])
        mat = material(stage, f"/Room/Looks/Harbor_{i}", rgb, rough, metal,
                       ior=1.333 if label == "River" else 1.5)
        UsdShade.MaterialBindingAPI.Apply(mesh.GetPrim()).Bind(mat)
        if label.startswith("Facade_") and (file.parent / "Textures").is_dir():
            # Reuse the finish and metric facade chart from Bluefin's skyline.
            # A wrapping UV per face keeps lines continuous across floors.
            style = int(label.split("_")[1]) % 26
            glass = style in (0,1,2,3,4,5,6,11,19,24,25)
            brick = style in (18,23)
            tile = (5 if glass else 2 if brick else 4 if 7 <= style <= 10
                    else 6 if style in (15,20) else 1 if style in (16,22)
                    else 3 if style in (12,13,14,21) else 7)
            span = 29. if glass else 21. if brick else 45.
            st = [Gf.Vec2f(verts[k][7]/span + (verts[k][9]&255)/255., verts[k][8]/span)
                  for k in lookup]
            UsdGeom.PrimvarsAPI(mesh).CreatePrimvar(
                "st", Sdf.ValueTypeNames.TexCoord2fArray, UsdGeom.Tokens.vertex).Set(st)
            texture(mat, f"Textures/Facade{tile}.png", roughness=f"Textures/Matte{tile}.png")
        count += len(faces)
    return count


# IDs in the cabinet pass encode the optical surface and, on the CRT,
# the ray-to-phosphor coordinates in the colour channels.
DEVICE_FINISH = {
    12: ("Badge", .32), 13: ("Brand", .32), 14: ("Plate", .39), 15: ("Label", .36),
    16: ("Body", .55), 17: ("Wood", .36), 20: ("Panel", .09),
    21: ("Cover", .61), 22: ("Metal", .29), 24: ("Grille", .73),
    26: ("TubeGlass", .074), 27: ("Scale", .2), 29: ("Plastic", .35),
    30: ("Tuner", .36), 31: ("Vinyl", .23), 33: ("Meter", .11),
    34: ("Print", .53), 39: ("Indicator", .18), 54: ("Velvet", .91),
    84: ("StereoComponent", .41), 85: ("Anodized", .31), 86: ("Burl", .36),
    87: ("MeterGlass", .11), 89: ("SegmentDisplay", .17), 90: ("Sleeve", .46),
    91: ("Volume", .22), 92: ("Tuning", .24), 93: ("Brass", .23),
    94: ("Brocade", .92), 95: ("Shellac", .22), 96: ("WirelessDial", .18),
    97: ("Fascia", .29), 98: ("IndicatorLeft", .14), 99: ("IndicatorRight", .14),
    100: ("Grille", .63), 101: ("Valve", .12), 102: ("Driver", .74),
    104: ("ReceiverInk", .39),
    55: ("Masking", .99), 56: ("Diffuser", .51),
}


def texture(mat, filename, dye=None, roughness=None, masked=False):
    uv = UsdShade.Shader.Define(mat.GetPrim().GetStage(), mat.GetPath().AppendChild("ReadUV"))
    uv.CreateIdAttr("UsdPrimvarReader_float2")
    uv.CreateInput("varname", Sdf.ValueTypeNames.String).Set("st")
    sample = UsdShade.Shader.Define(mat.GetPrim().GetStage(), mat.GetPath().AppendChild("Albedo"))
    sample.CreateIdAttr("UsdUVTexture")
    sample.CreateInput("file", Sdf.ValueTypeNames.Asset).Set(Sdf.AssetPath("./" + filename))
    for axis in ("wrapS", "wrapT"):
        sample.CreateInput(axis, Sdf.ValueTypeNames.Token).Set("repeat")
    sample.CreateInput("sourceColorSpace", Sdf.ValueTypeNames.Token).Set("raw" if dye else "sRGB")
    if dye:
        sample.CreateInput("scale", Sdf.ValueTypeNames.Float4).Set(Gf.Vec4f(*dye, 1.))
        sample.CreateInput("bias", Sdf.ValueTypeNames.Float4).Set(Gf.Vec4f(*(c * .45 for c in dye), 0.))
    st = uv.CreateOutput("result", Sdf.ValueTypeNames.Float2)
    sample.CreateInput("st", Sdf.ValueTypeNames.Float2).ConnectToSource(st)
    surface = UsdShade.Shader(mat.GetPrim().GetChild("Surface"))
    surface.GetInput("diffuseColor").ConnectToSource(sample.CreateOutput("rgb", Sdf.ValueTypeNames.Float3))
    if masked:
        surface.GetInput("opacity").ConnectToSource(sample.CreateOutput("a", Sdf.ValueTypeNames.Float))
        surface.CreateInput("opacityThreshold", Sdf.ValueTypeNames.Float).Set(.4)
    if roughness:
        matte = UsdShade.Shader.Define(mat.GetPrim().GetStage(), mat.GetPath().AppendChild("Roughness"))
        matte.CreateIdAttr("UsdUVTexture")
        matte.CreateInput("file", Sdf.ValueTypeNames.Asset).Set(Sdf.AssetPath("./" + roughness))
        matte.CreateInput("sourceColorSpace", Sdf.ValueTypeNames.Token).Set("raw")
        for axis in ("wrapS", "wrapT"):
            matte.CreateInput(axis, Sdf.ValueTypeNames.Token).Set("repeat")
        matte.CreateInput("st", Sdf.ValueTypeNames.Float2).ConnectToSource(st)
        surface.GetInput("roughness").ConnectToSource(matte.CreateOutput("r", Sdf.ValueTypeNames.Float))


def device(stage, file, theater, charts):
    data = file.read_bytes()
    if not data or len(data) % 192:
        raise ValueError("Incomplete device " + file.name)
    groups = defaultdict(list)
    for i in range(0, len(data), 192):
        tri = list(struct.iter_unpack("<12f16x", data[i:i+192]))
        finish = int(tri[0][8])
        if any(v[8] != finish for v in tri):
            raise ValueError("Mixed surfaces in " + file.name)
        rgb = tuple(c ** 2.2 for c in tri[0][9:12]) if finish != 26 else (.11, .13, .12)
        if finish == 20:
            rgb = (.75, .75, .75) if theater else (.009, .011, .014)
        if finish == 55:
            rgb = (.009, .006, .004)
        if finish == 31:
            rgb = (.012, .009, .008)
        groups[finish, rgb].extend(tri)
    for i, ((finish, rgb), vertices) in enumerate(sorted(groups.items())):
        label, rough = DEVICE_FINISH[finish]
        key = f"{label}_{i:02}"
        mesh = UsdGeom.Mesh.Define(stage, f"/Room/Device/{key}")
        points, normals, st = [], [], []
        for x, y, z, nx, ny, nz, u, v, _, r, g, b in vertices:
            if finish == 54:  # Open travellers, as in the playing shader.
                x += math.copysign(1, x) * (2.262 * (1-u) - .002)
                nx, ny, nz = nx * 2.96 / (3.333-2.262), 0., 1.
            elif finish == 87:
                u = .003 + .994 * ((u * 2) % 1.)
                v = (1026 + v * 331) / 1536
            elif finish in (85, 86, 93, 94):
                ox, oy = {85: (772, 580), 86: (772, 388),
                          93: (964, 580), 94: (964, 388)}[finish]
                if finish == 86:
                    u = abs(((x+z)*.59 % 1) * 2 - 1)
                    v = abs(((y+ny*z)*1.07 % 1) * 2 - 1)
                u, v = (ox + u*184)/1152, (oy + v*184)/1536
            elif finish in (13, 14, 15):
                u = (min(2, finish-12)+max(.003, min(.997, u))) / 3
                v = max(.003, min(.997, .134+.866*v if finish == 14 else v))
            points.append(Gf.Vec3f(x, y, z))
            normals.append(Gf.Vec3f(nx, ny, nz).GetNormalized())
            st.append(Gf.Vec2f(u, 1-v))
        mesh.CreatePointsAttr(points)
        mesh.CreateNormalsAttr(normals)
        mesh.SetNormalsInterpolation(UsdGeom.Tokens.vertex)
        mesh.CreateExtentAttr(UsdGeom.PointBased.ComputeExtent(points))
        mesh.CreateFaceVertexIndicesAttr(list(range(len(points))))
        mesh.CreateFaceVertexCountsAttr([3]*(len(points)//3))
        mesh.CreateSubdivisionSchemeAttr("none")
        mesh.CreateDoubleSidedAttr(True)
        mesh.CreateDisplayColorAttr([Gf.Vec3f(*rgb)])
        primvars = UsdGeom.PrimvarsAPI(mesh)
        primvars.CreatePrimvar("st", Sdf.ValueTypeNames.TexCoord2fArray, UsdGeom.Tokens.vertex).Set(st)
        if finish == 26:
            primvars.CreatePrimvar("phosphor", Sdf.ValueTypeNames.TexCoord2fArray, UsdGeom.Tokens.vertex).Set(
                [Gf.Vec2f(v[9], 1-v[10]) for v in vertices])
        mat = material(stage, f"/Room/Device/Looks/{key}", rgb, rough,
                       float(finish in (22, 85, 91, 92, 93)), .13 if finish == 26 else 1.)
        if finish == 54 and charts:
            texture(mat, "Textures/Velvet.png")
        elif finish in (84, 85, 86, 87, 93, 94, 97):
            texture(mat, "Hardware.png")
        elif finish in (12, 104):
            texture(mat, "Atlas.png", masked=True)
        elif finish in (13, 14, 15, 30):
            texture(mat, "Heritage.png" if finish == 30 else "Atlas.png")
        UsdShade.MaterialBindingAPI.Apply(mesh.GetPrim()).Bind(mat)
    return len(data) // 192


def devices(stage, directory, room):
    group = UsdGeom.Xform.Define(stage, "/Room/Device")
    group.AddTranslateOp().Set(Gf.Vec3d(0., .722, -2.118 if room == 0 else -1.59))
    # One physical installation per room. Do not resurrect stale device
    # files from an earlier export when reusing a bake directory.
    name = ("TV_00", "Radio_01", "TV_04", "TV_01", "TV_02", "TV_10")[room]
    group.GetPrim().SetCustomDataByKey("installation", name)
    return device(stage, directory / f"{room}-{name}.bfv", room == 4,
                  (directory.parent / "Textures").is_dir())


def convert(folder, i, name):
    data = (folder / f"{i}.bfm").read_bytes()
    magic, n, walls, case, lights = struct.unpack_from("<4s4I", data)
    end = 20 + n * 32
    start = end + lights * 48
    if magic != b"BFM1" or len(data) != start + (walls + case) * 64:
        raise ValueError(f"Invalid room data for {name}")
    stage = Usd.Stage.CreateInMemory()
    UsdGeom.SetStageMetersPerUnit(stage, 1.)
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.y)
    stage.SetDefaultPrim(UsdGeom.Xform.Define(stage, "/Room").GetPrim())
    eye = ((0, 1.38, 1.30) if i == 0 else (0, 1.54, .48) if i == 4 else (0, 1.278, .13) if i == 5 else (0, 1.211, .714))
    if i == 5:
        # Follow the same axis as the fixed stereo, under the moon print.
        chair = UsdGeom.Camera.Define(stage, "/Room/ListeningSeat")
        chair.AddTranslateOp().Set(Gf.Vec3d(.652, 1.107, -.52))
        chair.AddRotateYOp().Set(-90.)
        chair.CreateFocalLengthAttr(15.)
        chair.CreateClippingRangeAttr(Gf.Vec2f(.02,65000.))
    camera = UsdGeom.Camera.Define(stage, "/Room/Seat")
    camera.AddTranslateOp().Set(Gf.Vec3d(*eye))
    camera.CreateHorizontalApertureAttr(36.)
    camera.CreateVerticalApertureAttr(20.25)
    camera.CreateFocalLengthAttr(36. / 2.6)
    camera.CreateClippingRangeAttr(Gf.Vec2f(.03, 65000. if i == 5 else 100.))
    normals = {r[:3]: Gf.Vec3d(*r[4:7]) for r in struct.iter_unpack("<8f", data[20:end])}
    for j, record in enumerate(struct.iter_unpack("<12f", data[end:start])):
        if i == 1 and int(record[7]) in (2, 3):
            lights -= 1
            continue  # No television or wall LEDs in the acoustic Parlor.
        light(stage, j, record)
    split = start + walls * 64
    uvfile = folder / f"{i}.uv"
    nrmfile = folder / f"{i}.nrm"
    surfaces(stage, data[start:split], normals, "Interior", folder / "Textures",
             uvfile.read_bytes() if uvfile.exists() else None, i,
             nrmfile.read_bytes() if nrmfile.exists() else None)
    if (folder / "devices").is_dir():
        case = devices(stage, folder / "devices", i)
    else:
        surfaces(stage, data[split:], {}, "Cabinet")
    pile = cut_pile(stage) if i == 0 else 0
    coast = folder / "Waterfront.bin"
    exterior = waterfront(stage, coast) if i == 5 and coast.exists() else 0
    dest = str(folder / (name + ".usdc"))
    stage.GetRootLayer().Export(dest)
    saved = Usd.Stage.Open(dest)
    count = sum(len(UsdGeom.Mesh(p).GetFaceVertexCountsAttr().Get())
                for p in saved.Traverse() if p.IsA(UsdGeom.Mesh))
    # USD translators generate transient actors, so give the editor the
    # exact prim paths to inspect on a second load.
    (folder / (name + ".paths")).write_text(json.dumps(
        [str(p.GetPath()) for p in saved.Traverse() if p.IsA(UsdGeom.Mesh)]))
    sources = sum(p.HasAPI(UsdLux.LightAPI) for p in saved.Traverse())
    if count != walls + case + exterior + pile or sources != lights:
        raise ValueError(f"Incomplete stage for {name}")
    print(name, count, "triangles,", sources, "lights")


if __name__ == "__main__":
    for index, room in enumerate(ROOMS):
        convert(Path(sys.argv[1]), index, room)
