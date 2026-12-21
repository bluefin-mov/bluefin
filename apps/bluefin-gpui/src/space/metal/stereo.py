"""Transfer the installed TVs and audio equipment into the M4 room tracer.

Run on the output of bake-sets + export_room_devices. Faces use world metres.
Decode the matching TUNR albedo into the input folder before tracing, e.g.
ffmpeg -i assets/cabinets/heritage.webp -vf scale=1024:1024 -pix_fmt rgb24 -f rawvideo Heritage.rgb
The additional geometry occludes direct paths and participates in every bounce.
"""
from pathlib import Path
import struct
import subprocess
import sys
import zlib

import numpy as np

SCENES = ("TV_00", "Radio_01", "TV_04", "TV_01", None, "TV_10")


# Stable surfaces in export order. The animated curtain and the video
# itself are emitters or moving geometry and do not receive this field.
# Keep this list in step with Bank::equipment.
CASES = [12, 13, 14, 15, 16, 22, 29, 30, 56]


def trace(folder, room, executable):
    data = (folder / f"{room}.bfm").read_bytes()
    magic, n, walls, cabinet, lamps = struct.unpack_from("<4s4I", data)
    assert magic == b"BFM1" and 0 < lamps <= 32
    start = 20 + n * 32
    lights = np.frombuffer(data, "<f4", lamps * 12, start).reshape(lamps, 12)
    start += 48 * lamps
    if room == 1:
        lights = lights[~np.isin(lights[:, 7], [2, 3])]
    device = folder / "devices" / f"{room}-{SCENES[room]}.bfv"
    verts = np.fromfile(device, dtype="<f4").reshape(-1, 16)
    verts = verts[(verts[:, 8] >= 84) | np.isin(verts[:, 8], CASES)]
    assert len(verts) and not np.any(verts[:, 8] == 90)
    verts[:, :3] += [0, .722, -2.118 if room == 0 else -1.59]
    unique, labels = np.unique(verts[:, :6], axis=0, return_inverse=True)
    points = np.zeros((len(unique), 8), "<f4")
    points[:, :3], points[:, 3], points[:, 4:7] = unique[:, :3], 1., unique[:, 3:]
    assert np.isfinite(points).all()
    faces = np.zeros((len(verts)//3, 4, 4), "<f4")
    faces[:, :3, :3] = verts[:, :3].reshape(-1, 3, 3)
    # Linear diffuse reflectance. Specular energy is evaluated by the viewer.
    material = verts[::3, 8]
    albedo = np.clip(verts[::3, 9:12]**2, .015, .66)
    albedo[material == 84] = [.095, .061, .038]
    albedo[np.isin(material, [85, 91, 92, 93])] *= .31
    albedo[np.isin(material, [87, 89, 95, 96])] = .035
    faces[:, 3, :3] = albedo
    faces[:, 1, 3] = albedo.mean(axis=1)
    faces[:, 3, 3] = material
    # BFM already contains every original TUNR triangle, including the
    # glass. Keep that independent acceleration structure for phosphor rays.
    # Give the opaque surfaces real diffuse reflectance in secondary paths.
    scenery = data[start:]
    if room == 0:
        model = verts[verts[:, 8] == 30]
        case = np.frombuffer(scenery, "<f4").reshape(-1, 4, 4)[walls:].copy()
        shell = case[:, 0, 3] == 0
        assert cabinet == len(case) and shell.sum()*3 == len(model)
        # Mesh ordering differs after BVH construction. Match by position.
        surface = model.reshape(-1, 3, 16)
        def key(tri):
            return tuple(np.rint(tri.mean(0)*1e5).astype(int))
        if (folder / "Heritage.rgb").exists():
            chart = np.fromfile(folder/"Heritage.rgb", "u1").reshape(1024,1024,3)
            uv = np.clip(surface[:,:,6:8].mean(1)*1024,0,1023).astype(int)
            base = np.clip((chart[uv[:,1],uv[:,0]]/255.)**2.2,.012,.63)
        else:
            raise ValueError("Decode assets/cabinets/heritage.webp to 1024x1024 RGB24 first")
        table = {key(t):c for t,c in zip(surface[:,:,:3],base)}
        colors = np.array([table.get(key(t),[.045,.034,.028]) for t in case[shell,:3,:3]])
        case[shell,3,:3] = colors
        case[shell,1,3] = colors.mean(1)
        scenery = scenery[:walls*64] + case.tobytes()
        faces = faces[material != 30]
    header = struct.pack("<4s4I", magic, len(points), walls+len(faces), cabinet, len(lights))
    scene = header + points.tobytes() + lights.tobytes() + faces.tobytes() + scenery
    print(room, len(verts), "vertices,", len(points), "distinct receivers", flush=True)
    raw = subprocess.run([executable, "--fixtures"], input=scene, stdout=subprocess.PIPE, check=True)
    result = np.frombuffer(raw.stdout, "<f4").reshape(len(points), 32)[:, :len(lights)]
    assert np.isfinite(result).all() and result.min() >= 0
    np.savez(folder / f"stereo{room}.npz", samples=result, channels=lights[:, 7], labels=labels.ravel())


def pack(folder, source):
    original = source.read_bytes()
    assert original[:4] in (b"BFL1", b"BFL2", b"BFL3")
    pos = 4
    blocks = []
    for room, model in enumerate(SCENES):
        length, = struct.unpack_from("<I", original, pos)
        pos += 4
        chunk = original[pos:pos+length]
        pos += length
        if not model:
            blocks.append(b"")
            continue
        n = chunk[0]
        centers = np.frombuffer(zlib.decompress(chunk[1:]), "u1", 96*n).reshape(-1, n)
        samples = np.load(folder / f"stereo{room}.npz")
        light, channels = samples["samples"], samples["channels"]
        house = light[:, channels == 0]
        assert house.shape[1] == n
        ratios = house / np.maximum(house.sum(1, keepdims=True), 1e-10)
        basis = centers.astype(np.float32) / 255.
        power = np.stack([light[:, channels == c].sum(1) for c in range(5)], axis=1)
        # Quantise in amplitude rather than energy so dim paths survive.
        limit = np.array([2, 1, .125, .03125, .0078125])
        amplitude = np.minimum(1., np.sqrt(power / limit))
        # One index per vertex. Cluster neighbouring energy distributions
        # jointly with the lamp mixture. Preserve dark areas during fitting.
        x = np.column_stack((amplitude, ratios*amplitude[:, :1]))
        groups = [np.arange(len(x))]
        for _ in range(8):
            halves = []
            for g in groups:
                k = x[g].var(axis=0).argmax()
                a, b = np.array_split(g[np.argsort(x[g, k], kind="stable")], 2)
                halves.extend((a, b))
            groups = halves
        codes = np.empty(len(x), "u1")
        rows = []
        for i, g in enumerate(groups):
            codes[g] = i
            gains = np.sqrt(np.mean(amplitude[g]**2, axis=0))
            energy = house[g].sum(0)
            lamp = energy / max(1.e-10, energy.sum())
            profile = ((basis - lamp)**2).sum(1).argmin()
            rows.append([*np.rint(gains*255.), profile+1])
        blocks.append(zlib.compress(np.array(rows, "u1").tobytes() +
                                    codes[samples["labels"]].tobytes(), 9))
    return b"BFL3" + original[4:pos] + b"".join(struct.pack("<I", len(b))+b for b in blocks)


if __name__ == "__main__":
    if len(sys.argv) == 3:
        for index, name in enumerate(SCENES):
            if name:
                trace(Path(sys.argv[1]), index, sys.argv[2])
    else:
        folder, old, output = map(Path, sys.argv[1:])
        output.write_bytes(pack(folder, old))
