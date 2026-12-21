"""Pack two unlit fibre materials into the existing Den texture binding.

Arguments are the 1K-JPG archives from ambientCG, then textiles.webp.
The crochet and upholstery tiles occupy the diagonal and stay untouched.
"""
from hashlib import sha256
from io import BytesIO
from pathlib import Path
import sys
from zipfile import ZipFile

import numpy as np
from PIL import Image

# https://ambientcg.com/view?id=Carpet013 and Carpet016, CC0.
HASHES = ('77254e2877771524423a6ef8ce2e61aa3ec42ee5962d81d9b328a258afed7e1e',
          'b9e67b5d42cb47cead082dedae3767ae228175c857b6b3af6fe7bd4e69237b81')


def channel(archive, name, rgb=False):
    path = next(p for p in archive.namelist() if p.endswith('_'+name+'.jpg'))
    raw = Image.open(BytesIO(archive.read(path))).convert('RGB' if rgb else 'L')
    return np.asarray(raw.resize((512,512), Image.Resampling.LANCZOS), 'f4')/255.


def pack(shag, carpet, target):
    # Preserve the other two fabric swatches. The alpha channel stores
    # independent relief, with no chroma filtering across strand boundaries.
    atlas = np.array(Image.open(target).convert('RGBA'))
    assert atlas.shape == (1024,1024,4)
    for i, path in enumerate((shag, carpet)):
        assert sha256(path.read_bytes()).hexdigest() == HASHES[i]
        with ZipFile(path) as archive:
            normal = channel(archive,'NormalGL',True)
            pigment = channel(archive,'Color')
            height = channel(archive,'Displacement')
            ao = channel(archive,'AmbientOcclusion')
        # Remove dye, retaining the scanned changes in individual strands.
        # Use the reference brown and burnt ochre at shading time.
        tone = (pigment-pigment.mean())/max(.015,pigment.std())
        relief = (height-height.mean())/max(.015,height.std())
        tuft = np.stack((.54+.134*tone+.3*(ao-ao.mean()),normal[:,:,0],normal[:,:,1],
                         np.clip(.52+.16*relief,.04,1.)),axis=-1)
        tile = np.rint(255*np.clip(tuft,0,1)).astype(np.uint8)
        tile[:,:,3] = np.clip(np.rint(tuft[:,:,3]*15),1,15)*17
        atlas[512*i:512*i+512,512*(1-i):512*(2-i)] = tile

    # Match cabinets::resource's 512 KiB ceiling on all supported encoders.
    for quality in (81, 76, 70, 64):
        raw = BytesIO()
        Image.fromarray(atlas).save(raw,'WEBP',quality=quality,method=4)
        if raw.tell() <= 512*1024:
            target.write_bytes(raw.getvalue())
            return
    raise ValueError('Textile atlas exceeds the room download limit')


if __name__ == '__main__':
    pack(*map(Path,sys.argv[1:]))
