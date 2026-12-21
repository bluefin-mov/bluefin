"""Build the lazy hi-fi atlas from the attributed GLB in assets/cabinets/README.md.

Run with Python, Pillow, NumPy and resvg. Arguments are the source GLB,
furnishings.bin, a separate output path and the fallback badge output.
"""
import hashlib
import io
import json
import math
from pathlib import Path
import struct
import subprocess
import sys
import xml.etree.ElementTree as ET
import zlib

import numpy as np
from PIL import Image, ImageDraw, ImageFont


def extract(src):
    if hashlib.sha256(src).hexdigest() != "fcc1f840ab59f55476dcd532cc5eda78be7cb74b89ff742d0b3e68e71fad3fd2":
        raise ValueError("Expected Glowbox 3D Stereo SM, original Objaverse GLB")
    length = int.from_bytes(src[12:16], "little")
    scene = json.loads(src[20:20 + length])
    binary = src[28 + length:]

    def view(i):
        b = scene["bufferViews"][i]
        start = b.get("byteOffset", 0)
        return binary[start:start + b["byteLength"]]

    def accessor(i):
        a = scene["accessors"][i]
        width = {"SCALAR": 1, "VEC2": 2, "VEC3": 3}[a["type"]]
        return np.frombuffer(view(a["bufferView"]), "<u4" if width == 1 else "<f4",
                             count=a["count"] * width, offset=a.get("byteOffset", 0)).reshape(-1, 3 if width == 1 else width)

    p, n, uv, faces = map(accessor, (0, 1, 3, 4))
    albedo = scene["images"][scene["textures"][0]["source"]]["bufferView"]

    def part(mask):
        # The deck and monitor have disconnected geometry within one primitive.
        tri = faces[mask[faces].all(axis=1)].flatten()
        pos = p[tri][:, [0, 2, 1]] * [1, 1, -1]
        norm = n[tri][:, [0, 2, 1]] * [1, 1, -1]
        pos -= (pos.min(axis=0) + pos.max(axis=0)) / 2
        pos /= np.ptp(pos[:, 0])
        data = np.empty(len(tri), dtype=[("point", "<i2", 3), ("normal", "i1", 3), ("uv", "<u2", 2)])
        data["point"] = np.rint(pos * 30000)
        data["normal"] = np.rint(norm * 127)
        data["uv"] = np.rint((uv[tri] * [380 / 1152, 380 / 1536] + [770 / 1152, 2 / 1536]) * 65535)
        # Deduplicate before quantization is undone on the GPU. Consecutive
        # triangles share edges. Delta packing leaves room for finish charts.
        _, first, inv = np.unique(data.view("V13"), return_index=True, return_inverse=True)
        order = np.argsort(first)
        chart = data[first[order]].view("u1").reshape(-1, 13).T
        indices = np.argsort(order)[inv].reshape(-1).astype("<u2")
        delta = np.diff(chart, axis=1, prepend=np.zeros((13, 1), dtype="u1"))
        steps = np.diff(indices, prepend=np.zeros(1, dtype="<u2"))
        return zlib.compress(struct.pack("<H", len(first)) + delta.tobytes() + steps.tobytes(), 9)

    return Image.open(io.BytesIO(view(albedo))).convert("RGB"), part(p[:, 0] < -3.6), part(p[:, 2] > 1.48)


def badge(surface):
    # Same 33 : 8 : 23 icon, gap and Inter Bold as the app header.
    root = Path(__file__).resolve().parents[2]
    artwork = root.parent / "bluefin-universal/assets" / f"bluefin-connect-{surface}.svg"
    svg = ET.parse(artwork).getroot()
    svg.remove(svg.find("{*}rect"))
    ink = svg.find("{*}path").get("fill")
    ET.register_namespace("", "http://www.w3.org/2000/svg")
    png = subprocess.run(["resvg", "-", "-c"], input=ET.tostring(svg),
                         stdout=subprocess.PIPE, check=True).stdout
    icon = Image.open(io.BytesIO(png)).convert("RGBA")
    font = ImageFont.truetype(root / "assets/inter/Inter[wght].ttf", 23 * 16)
    font.set_variation_by_name("Bold")
    mark = Image.new("RGBA", (120 * 16, 32 * 16))
    mark.alpha_composite(icon.resize((528, 528), Image.Resampling.LANCZOS), (-8, -12))
    ImageDraw.Draw(mark).text((648, 256), "bluefin", anchor="lm", font=font, fill=ink)
    # Only coverage is antialiased. Keep the ink constant even at the
    # silhouette, so texture filtering never introduces a dark outline.
    coverage = mark.getchannel("A").resize((360, 96), Image.Resampling.LANCZOS)
    result = Image.new("RGBA", coverage.size, ink)
    ImageDraw.Draw(result).rectangle((0, 72, 100, 95), svg.findall("{*}path")[1].get("stroke"))
    result.putalpha(coverage)
    return result


def labels(previous, silver):
    # Only the centre chart is the weathered TUNR plate. The other two
    # charts are now transparent inks, never a baked rectangular plaque.
    atlas = Image.new("RGBA", (1152, 384))
    original = Image.open(io.BytesIO(previous))
    atlas.paste(original.crop((384, 0, 768, 384)), (384, 0))
    for x, mark in [(12, silver), (780, badge("light"))]:
        atlas.paste(mark, (x, 144))
    out = io.BytesIO()
    atlas.save(out, "WEBP", lossless=True, method=6, exact=True)
    return out.getvalue()


def bare_faces():
    # Restore horizontal grain under the stock lettering. Ink is applied
    # on the 3D face separately, at full resolution even at close range.
    faces = np.array(Image.open(Path(__file__).with_name("fascias.webp")).convert("RGB"))
    for x, y, width, height in [(286, 7, 67, 16), (306, 207, 86, 20),
                                (172, 394, 63, 16), (64, 585, 83, 24)]:
        # Interpolate the local brushed finish in each scanline. Borrow
        # only the fine grain, never the brightness of another metal panel.
        rows = faces[y:y+height].astype(float)
        left = rows[:, x-5:x].mean(axis=1, keepdims=True)
        right = rows[:, x+width:x+width+5].mean(axis=1, keepdims=True)
        t = (np.arange(width)[:, None] + .5) / width
        grain = rows[:, x-5:x]
        grain -= grain.mean(axis=1, keepdims=True)
        pixels = left * (1-t) + right * t + grain[:, np.arange(width) % grain.shape[1]]
        faces[y:y+height, x:x+width] = np.clip(pixels.round(), 0, 255)
    return Image.fromarray(faces)


def scales(albedo):
    # Two UV islands below the model chart. The needle, tuning cursor,
    # backlight and specular response are applied by the runtime shaders.
    atlas = Image.new("RGB", (1152, 1536), "#171919")
    atlas.paste(albedo.resize((380, 380), Image.Resampling.LANCZOS), (770, 2))
    atlas.paste(bare_faces())
    atlas.paste(Image.open(Path(__file__).with_name("finishes.webp")).resize((384,384),Image.Resampling.LANCZOS), (768,384))
    draw = ImageDraw.Draw(atlas)

    def label(x, y, text, size, color):
        draw.text((x, y), text, fill=color, anchor="mm",
                  font=ImageFont.truetype("AdwaitaSans-Regular.ttf", size))

    ink = "#271f14"
    red = "#b12e11"
    draw.rectangle((0, 1024, 1151, 1359), "#fff4db")

    def arc(angle, radius):
        return 576 + radius * math.sin(angle), 1544 - radius * math.cos(angle)

    for a, b, color in [(-1, 0.43, ink), (0.43, 1, red)]:
        draw.line([arc(t, 400) for t in np.linspace(a, b, 180)], color, 7)
    for value in [-20, -10, -7, -5, -3, -2, -1, 0, 1, 2, 3]:
        t = (10 ** (value / 20) - .75) * 1.5
        color = red if value > 0 else ink
        draw.line([arc(t, 397), arc(t, 420)], color, 5)
        label(*arc(t, 450), str(value), 30, color)
    for i in range(51):
        t = (i / 50 - .75) * 1.5
        draw.line([arc(t, 375), arc(t, 391 if i % 5 == 0 else 384)], ink, 3)
    label(576, 1286, "V U", 46, ink)
    for i in range(201):
        x = 36 + 5.4 * i
        draw.line([(x, 1416), (x, 1448 if i % 10 == 0 else 1431)], "#fcebc2", 2)
        if i % 20 == 0:
            label(x, 1393, str(88 + i // 10), 32, "#fff2dc")
    for i, k in enumerate(["AM", "530", "600", "700", "850", "1000", "1200", "1400", "1700", "kHz"]):
        label(48 + i * 117, 1490, k, 29, "#edd5b5")
    result = io.BytesIO()
    atlas.save(result, "WEBP", quality=79, method=6)
    return result.getvalue()


def pack(data, src, silver):
    assert data[:4] == b"BFK9"
    label = 8 + struct.unpack_from("<I", data, 4)[0]
    wood = label + 4 + struct.unpack_from("<I", data, label)[0]
    charts = labels(data[label+4:wood], silver)
    offset = wood + 4 + struct.unpack_from("<I", data, wood)[0]
    end = offset + 4 + struct.unpack_from("<I", data, offset)[0]
    albedo, speaker, deck = extract(src)
    body = scales(albedo) + b"HIF2" + struct.pack("<I", len(speaker)) + speaker + deck
    return (data[:label] + struct.pack("<I", len(charts)) + charts + data[wood:offset]
            + struct.pack("<I", len(body)) + body + data[end:])


if __name__ == "__main__":
    source, base, output, fallback = map(Path, sys.argv[1:])
    silver = badge("dark")
    output.write_bytes(pack(base.read_bytes(), source.read_bytes(), silver))
    silver.save(fallback, "WEBP", lossless=True, method=6)
