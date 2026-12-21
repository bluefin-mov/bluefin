"""Pack static hemisphere visibility in the alpha plane of the HDR probes."""
import sys
from pathlib import Path
import numpy as np
import OpenEXR
from PIL import Image, ImageFilter

root, probes = map(Path,sys.argv[1:])
for k in range(6):
    path = probes/f'radiance-{k}.webp'
    color = Image.open(path).convert('RGB')
    assert color.size == (976,820)
    rows = []
    for row in range(3):
        fp = root/f'contact-{k}-{row}.exr'
        image = OpenEXR.File(str(fp)).channels()['RGBA'].pixels.astype('f4')
        mask = image[:,:,3] > .1
        values = np.where(mask,image[:,:,0]/np.maximum(image[:,:,3],.1),1.)
        assert np.isfinite(values).all() and np.ptp(values[mask]) > .35
        if row == 2:
            values = values[:,::-1]
        access = Image.fromarray(np.rint(values.clip(0.,1.)*255).astype('u1'))
        rows.append(np.asarray(access.filter(ImageFilter.GaussianBlur(1.35))))
    transfer = np.concatenate(rows).astype('f4')
    for levels in (32,24,16,12,8):
        # Preserve every RGB byte, including those at zero accessibility.
        alpha = 1 + np.rint(254.*np.rint(transfer*levels/255.)/levels)
        combined=color.copy()
        combined.putalpha(Image.fromarray(alpha.astype('u1')))
        combined.save(path,lossless=True,method=6,exact=True)
        if path.stat().st_size <= 512*1024:
            break
    assert path.stat().st_size <= 512*1024
    assert Image.open(path).convert('RGB').tobytes() == color.tobytes()
    print(k,levels,path.stat().st_size,flush=True)
