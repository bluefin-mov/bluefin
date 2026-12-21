"""Build the Parlor material charts and indexed armchair. See cabinets/README.md."""
import hashlib
from pathlib import Path
import sys
import zlib
import numpy as np
from PIL import Image

src, dest = map(Path, sys.argv[1:])
dest.mkdir(exist_ok=True, parents=True)
# ArmChair_01 1k glTF. Preserve the split normals, seams and winding.
chair = (src / "ArmChair_01.bin").read_bytes()
assert hashlib.sha256(chair).hexdigest() == "42a4206ea8bb3f7c3c1500ca3e408e084e8687cd3cc9cbf095b3344e215e0db6"
points, normals = np.frombuffer(chair, "<f4", 3758*6).reshape(2, 3758, 3)
uv = np.frombuffer(chair, "<f4", 3758*2, 90192).reshape(-1, 2)
triangles = np.frombuffer(chair, "<u2", 16878, 120256)
assert triangles.max() < len(points) and np.all((uv >= 0) & (uv < 2))
points = points.copy()
points[:, 1] -= points[:, 1].min()
mesh = (np.rint(points*20000).astype("<i2").tobytes() +
        np.rint(normals*127).astype("i1").tobytes() +
        np.rint(uv*32768).astype("<u2").tobytes() + triangles.tobytes())
(dest / "parlor-chair.bin").write_bytes(zlib.compress(mesh, 9))


def sample(file, dims=(512, 512), crop=None):
    im = Image.open(src / (file + ".jpg")).convert("RGB")
    if crop:
        im = im.crop(crop)
    return im.resize(dims, Image.Resampling.LANCZOS)


def finish(rgb):
    return Image.fromarray(np.clip(np.rint(rgb), 0, 255).astype("u1"))


# Map the woven relief onto the ochre and olive inks in the room reference.
pattern = np.asarray(sample("floral_jacquard_diff_1k").convert("L"), dtype=float)
weight = np.clip((pattern-46.)/25., -.25, 1.3)[:, :, None]
paper = finish([66, 58, 34] + weight * [35, 29, 15])
parquet = sample("herringbone_parquet_diff_1k")
walnut = sample("fine_grained_wood_col_1k")
cloth = np.asarray(sample("Armchair_01_diff_1k"), dtype=float)
dye = np.clip((cloth.mean(2)-80)/50, 0, 1)[:, :, None]
upholstery = finish(cloth * ((1-dye)*[1.26, 1., .8] + dye*[.84, .62, .29]))
carpet = sample("448422", (512,1024), (17,23,312,603)).transpose(Image.Transpose.ROTATE_90)
atlas = Image.new("RGB", (2048,1024))
for i, im in enumerate([paper, parquet, walnut, upholstery, carpet]):
    atlas.paste(im, ((i%4)*512, (i//4)*512))
for i, name in enumerate(["10497", "11145"]):
    atlas.paste(sample(name, (512,256)), (1024, 512+256*i))
roughness = Image.merge("RGB", [sample(name+"_rough_1k").convert("L") for name in
                                ["floral_jacquard", "herringbone_parquet", "fine_grained_wood"]])
atlas.paste(roughness, (1536,512))
atlas.save(dest / "parlor-360.webp", quality=88, method=6)
