"""Pack the three linear Cycles responses with a lossless depth channel."""
from pathlib import Path
import sys

import numpy as np
from PIL import Image

folder = Path(sys.argv[1])
w, h = 1408, 640
with (folder / 'seat.mesh').open('rb') as f:
    count = int.from_bytes(f.read(4), 'little')
    v = np.fromfile(f, dtype=[('p','<f4',3), ('n','<f4',3), ('id','<u4')], count=count)
    indices = np.fromfile(f, dtype='<u2').reshape(-1, 3)
tags = v['id'][indices[:,0]]
x,y,z = (v['p'] - [0., 1.224, .108]).T
cs = np.sqrt(1.-.48**2)
inv = -1. / (.48*y + cs*z)
xy = np.column_stack((w*.5 + w/1.1*x*inv, h*.5 - w/1.1*(cs*y-.48*z)*inv)) - .5

# A seat ray can land on a different object as the eye turns. Reconstruct
# the nearest triangle at every texel so those samples can be rejected.
near = np.zeros((h,w))
for a,b,c in indices[(tags>=151)&(tags<=170)]:
    pa,pb,pc = xy[a],xy[b],xy[c]
    ax,ay = pa-pc
    bx,by = pb-pc
    det = ax*by-bx*ay
    if abs(det)<1.e-7:
        continue
    left,top = np.maximum(0,np.ceil(np.minimum(np.minimum(pa,pb),pc))).astype(int)
    right,bottom = np.minimum([w,h],np.floor(np.maximum(np.maximum(pa,pb),pc))+1).astype(int)
    if left>=right or top>=bottom:
        continue
    u = np.arange(left,right)[None,:]-pc[0]
    v = np.arange(top,bottom)[:,None]-pc[1]
    s,t = (by*u-bx*v)/det, (ax*v-ay*u)/det
    target = near[top:bottom,left:right]
    depth = s*inv[a]+t*inv[b]+(1.-s-t)*inv[c]
    np.maximum(target,depth,out=target,where=(s>=0.)&(t>=0.)&(s+t<=1.))

atlas = np.empty((3*h,w,4),dtype=np.uint8)
for layer,name in enumerate(('room','screen','fire')):
    data = np.asarray(Image.open(folder / (name+'.png')))
    assert data.shape==(h,w,3)
    part = atlas[layer*h:(layer+1)*h]
    part[:,:,:3] = data
    part[:,:,3] = 255
    part[near==0.,:3] = 0
atlas[:h,:,3] = np.rint(np.clip(400.*(near-.72),0.,255.)).astype(np.uint8)
out = folder / 'still-life.webp'
Image.fromarray(atlas).save(out, quality=94, method=6, exact=True)
check = np.asarray(Image.open(out))
assert np.array_equal(check[:,:,3],atlas[:,:,3])
assert out.stat().st_size <= 512*1024
