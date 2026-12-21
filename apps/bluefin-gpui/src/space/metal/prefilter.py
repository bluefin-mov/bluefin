"""Prefilter UE linear path-traced lighting for the shared room shader.

Run after unreal_probe.py with OpenEXR, NumPy and Pillow. Each atlas belongs
to one room, with separate switchable circuits. No viewport image is used as
a wall texture. The on-device light transports provide local intensity and
shadowing. This atlas supplies directional variation and reflected colour.
"""
import json
import sys
from pathlib import Path

import numpy as np
import OpenEXR
from PIL import Image

ROOMS = ['Den', 'Parlor', 'StudioLoft', 'HiFi', 'Theater', 'Penthouse']
CIRCUITS = ['Fixture', 'Window', 'Display', 'Backlight', 'Candle']


def sample(faces, d):
    x, y, z = np.moveaxis(d, -1, 0)
    ax, ay, az = np.abs(x), np.abs(y), np.abs(z)
    vertical = ay > np.maximum(ax, az)
    side = ax > az
    denom = np.maximum(np.maximum(ax, ay), az)
    face = np.where(vertical, np.where(y > 0, 4, 5),
                    np.where(side, np.where(x > 0, 1, 3), np.where(z < 0, 0, 2)))
    u = np.where(vertical, x, np.where(side, np.sign(x)*z, -np.sign(z)*x))
    v = np.where(vertical, -np.sign(y)*z, -y)
    def pixel(coord):
        return np.minimum(faces.shape[1]-1, ((1+coord/denom)*(.5*faces.shape[1])).astype(int))
    return faces[face, pixel(v), pixel(u)]


def integrate(faces, width, rough, count):
    # Importance sample the GGX half-vector for V=N, then integrate N.L.
    u, v = np.meshgrid((np.arange(width)+.5)/width, (np.arange(width//2)+.5)/(width//2))
    a, b = (u-.5)*2*np.pi, (.5-v)*np.pi
    n = np.stack((np.sin(a)*np.cos(b), np.sin(b), -np.cos(a)*np.cos(b)), -1).astype('f4')
    east = np.stack((np.cos(a), np.zeros_like(a), np.sin(a)), -1).astype('f4')
    north = np.cross(east, n)
    image = np.zeros_like(n)
    total = 0.
    for k in range(count):
        t = (k+.5)/count
        z = 2*(1-t)/(1-t+rough**4*t)-1
        if z <= 0:
            break
        r = (1-z*z)**.5
        phi = k * 2.399963229728653
        direction = n*z + east*float(r*np.cos(phi)) + north*float(r*np.sin(phi))
        image += sample(faces, direction)*z
        total += z
    return image/total


def hemisphere(faces):
    # Cosine-weighted integration over the upper hemisphere in the frame
    # of the receiver normal. Store irradiance / pi, in scene linear RGB.
    u, v = np.meshgrid((np.arange(76)+.5)/76., (np.arange(38)+.5)/38.)
    a, b = (u-.5)*2*np.pi, (.5-v)*np.pi
    n = np.stack((np.sin(a)*np.cos(b), np.sin(b), -np.cos(a)*np.cos(b)), -1).astype('f4')
    east = np.stack((np.cos(a), np.zeros_like(a), np.sin(a)), -1).astype('f4')
    north = np.cross(east,n)
    image = np.zeros_like(n)
    for k in range(256):
        radius = ((k+.5)/256.)**.5
        phi = k*2.399963229728653
        direction = n*(1-radius**2)**.5 + east*(radius*np.cos(phi)) + north*(radius*np.sin(phi))
        image += sample(faces, direction)
    return image/256.


def read(src, room, group):
    faces = []
    for face in range(6):
        path = src / f'{room}-{group}-{face}_PreTonemapHDRColor.exr'
        data = OpenEXR.File(str(path)).channels()['RGBA'].pixels[:,:,:3].astype('f4')
        assert data.shape == (320,320,3) and np.isfinite(data).all()
        faces.append(np.maximum(0, data))
    faces = np.array(faces)
    if group == 'Fixture':
        faces /= np.array([1., .55, .22], 'f4')
    return faces


def pack(src, stereo, surface, dest):
    report = json.loads((src/'report.json').read_text())
    assert list(report) == ROOMS
    extra = json.loads((stereo/'report.json').read_text())
    assert set(extra) == {'Den','Penthouse','StudioLoft','HiFi'}
    assert json.loads((surface/'report.json').read_text()) == report
    anchors = json.loads((surface/'anchors.json').read_text())
    for index, (room, groups) in enumerate(report.items()):
        atlas = np.zeros((820, 976, 3), 'u1')
        for row, group in enumerate(CIRCUITS):
            if group not in groups:
                continue
            # All viewpoints share one exposure for each light circuit.
            # Normalizing them separately makes highlights jump between seats.
            first = read(src,room,group)
            second = first
            if room in extra:
                assert extra[room] == groups
                second = read(stereo,room,group)
            amplitude = np.percentile(first.mean(3), 99.)
            if amplitude <= 0:
                raise ValueError(f'Empty circuit {room} {group}')
            # Reserve extra headroom for the small specular images of lights.
            near = np.minimum(read(surface,room,group)/amplitude,60.).astype('f4')
            if not np.any(near):
                raise ValueError(f'Empty surface probe {room} {group}')
            first, second = [np.minimum(f/amplitude,12.).astype('f4') for f in (first,second)]
            for x,y,w,rough,count,faces in [
                    (0,0,320,.12,32,first), (324,0,160,.32,80,first),
                    (324,84,80,.56,160,first),(408,84,76,0,0,first),
                    (488,0,160,.12,48,second),(488,84,80,.43,128,second),
                    (572,84,76,0,0,second),
                    (652,0,208,.052,24,near),(864,0,108,.23,64,near),
                    (864,58,108,.49,128,near),(652,108,76,0,0,near)]:

                radiance = integrate(faces,w,rough,count) if count else hemisphere(faces)
                # Preserve faint details and bright filaments with a log curve.
                pixels = np.rint(255*np.log2(1+(4 if x >= 652 else 16)*radiance)/8).astype('u1')
                tile = np.pad(np.pad(pixels, ((0,0),(2,2),(0,0)), mode='wrap'),
                              ((2,2),(0,0),(0,0)), mode='edge')
                top = row*164+y
                atlas[top:top+len(tile),x:x+w+4] = tile
        # Preserve the capture origin to within a fifth of a millimetre.
        # The shader fetches these two texels without interpolation.
        origin = np.array(anchors[room])
        assert np.all(np.abs(origin)<4)
        bits = np.rint((origin+4)*8192).astype('u2')
        atlas[160,652] = bits >> 8
        atlas[160,653] = bits & 255
        path = dest / f'radiance-{index}.webp'
        Image.fromarray(atlas).save(path, lossless=True, method=6)
        print(room, path.stat().st_size, flush=True)


if __name__ == '__main__':
    pack(*map(Path, sys.argv[1:]))
