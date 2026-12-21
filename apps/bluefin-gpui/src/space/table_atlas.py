"""Pack linear Cycles glass, tissue and metal responses per light circuit.

Rasterize the exported triangles, not the Blender high-detail displacement.
The alpha of the first layer stores perspective-correct metric depth, so a
camera moving off the chart can never reveal a decal on the wrong object.
"""
from pathlib import Path
import sys

import numpy as np
import OpenEXR
from PIL import Image

WIDTH = 976
VIEWS = (
    ('sofa', (0., 1.224581, .5052477), (0., .8, -.76), .787, .308, 0., -.031, 306, 0, 0),
    ('rack', (.5715255, 1.0112702, -.5654154), (0., .772, -.765), .902, .902, .07, -.132, 512, 976, 0),
)


def raster(points, origin, target, sx, sy, cx, cy, height):
    forward = np.subtract(target, origin)
    forward /= np.linalg.norm(forward)
    right = np.cross(forward, [0., 1., 0.])
    right /= np.linalg.norm(right)
    up = np.cross(right, forward)
    x, y, z = np.moveaxis((points-origin) @ np.stack([right, up, forward], axis=1), -1, 0)
    assert z.min() > 0.
    uv = np.stack([WIDTH*(.5+(x/z-cx)/sx), height*(.5-(y/z-cy)/sy)], axis=-1) - .5
    lo = np.maximum(0, np.ceil(uv.min(1)).astype(int))
    dims = np.maximum(0, np.minimum([WIDTH,height], np.floor(uv.max(1)).astype(int)+1)-lo)
    pixels = dims.prod(1)
    a,b,c = uv.transpose(1,0,2)
    ax,ay = (a-c).T
    bx,by = (b-c).T
    det = ax*by-ay*bx
    pixels[np.abs(det)<1.e-8] = 0
    depth = np.zeros((height,WIDTH))
    for start in range(0, len(z), 2048):
        counts = pixels[start:start+2048]
        ids = np.repeat(np.arange(start,start+len(counts)),counts)
        off = np.arange(len(ids))-np.repeat(counts.cumsum()-counts,counts)
        ix = lo[ids,0]+off%dims[ids,0]
        iy = lo[ids,1]+off//dims[ids,0]
        u,v = ix-c[ids,0],iy-c[ids,1]
        s = (by[ids]*u-bx[ids]*v)/det[ids]
        t = (ax[ids]*v-ay[ids]*u)/det[ids]
        inv = s/z[ids,0]+t/z[ids,1]+(1.-s-t)/z[ids,2]
        np.maximum.at(depth,(iy,ix),np.where((s>=0.)&(t>=0.)&(s+t<=1.),inv,0.))
    return np.divide(1.,depth,out=np.zeros_like(depth),where=depth>0.)


def pack(folder, dest):
    atlas = np.zeros((2048,1952,4), np.uint8)
    atlas[:,:,3] = 255
    triangles = np.fromfile(folder/'table.mesh',dtype=[('tag','u1'),('v','<f4',(3,8))])
    static = ~np.isin(triangles['tag'],[160,166,167])
    for view,origin,target,sx,sy,cx,cy,h,x,y in VIEWS:
        d = raster(triangles['v'][static,:,:3], origin,target,sx,sy,cx,cy,h)
        for layer,channel in enumerate(('room','sky','screen','fire')):
            path = folder/f'{view}-{channel}.exr'
            energy = OpenEXR.File(str(path)).channels()['RGB'].pixels.astype('f4')
            assert energy.shape == (h,WIDTH,3) and np.isfinite(energy).all()
            assert np.percentile(energy[d>0],99.9) > .001, path
            target_pixels = atlas[y+h*layer:y+h*(layer+1),x:x+WIDTH]
            log = np.log2(1.+128.*np.maximum(energy,0.))
            log[d==0] = 0.
            target_pixels[:,:,:3] = np.minimum(255,np.rint(log*21.25)).astype('u1')
            if layer==0:
                # Reserve zero for a missing surface. Distances up to 1.78 m.
                target_pixels[:,:,3] = np.rint(np.minimum(255,d*143.)).astype('u1')
        print(view, 'visible texels', np.count_nonzero(d))
    # WebP's separate lossless alpha channel carries metric depth. Keep
    # the original 512 KiB per-room download limit including both seats.
    import io
    for quality in [96, 94, 92, 90, 88, 85, 82, 78]:
        payload = io.BytesIO()
        Image.fromarray(atlas).save(payload, 'WEBP', quality=quality, method=6)
        if payload.tell() <= 512*1024:
            assert np.array_equal(np.array(Image.open(payload))[:,:,3], atlas[:,:,3])
            dest.write_bytes(payload.getvalue())
            print(dest.name, dest.stat().st_size, quality)
            break
    else:
        raise ValueError('Optical data exceeds the shared offline cache budget')


if __name__ == '__main__':
    pack(*map(Path,sys.argv[1:]))
