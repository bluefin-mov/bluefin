"""Compress the independent M4 fixture paths without changing the video bake."""
from pathlib import Path
import struct
import sys
import zlib

import numpy as np

PROFILES = 96


def profiles(path, raw):
    scene = path.read_bytes()
    magic, n, _, _, count = struct.unpack_from("<4s4I", scene)
    assert magic == b'BFM1'
    lights = np.frombuffer(scene, dtype='<f4', offset=20+n*32, count=count*12).reshape(count, 12)
    slots = np.where(lights[:, 7] == 0)[0]
    samples = np.fromfile(raw, dtype='<f4').reshape(n, 32)[:, slots].copy()
    assert np.isfinite(samples).all() and (samples >= 0).all() and (samples.max(0) > 0).all()
    energy = samples.sum(axis=1, keepdims=True)
    samples /= np.maximum(energy, 1e-12)
    # A receiver that is the bulb itself is often occluded from its centre.
    # Give the visible diffuser its own colour even inside a closed shade.
    positions = np.frombuffer(scene, dtype='<f4', offset=20, count=n*8).reshape(n, 8)[:, :3]
    k = len(slots)
    for j, lamp in enumerate(lights[slots]):
        radius = max(.052, min(.29, np.linalg.norm(lamp[4:7]) * 1.15))
        near = np.sum((positions-lamp[:3])**2,axis=1) < radius**2
        samples[near] = np.eye(k)[j]
    active = samples.sum(1) > .5
    assert 0 < k <= 32
    # Deterministic vector quantisation. Retain one pure profile per bulb,
    # then fit the rest to mixtures actually observed on surfaces.
    x = samples[active]
    centers = np.zeros((PROFILES, k), dtype=np.float32)
    centers[:k] = np.eye(k)
    best = np.full(len(x), np.inf)
    for i in range(PROFILES-1):
        best = np.minimum(best, ((x-centers[i])**2).sum(1))
        if i+1 >= k:
            centers[i+1] = x[best.argmax()]
    for _ in range(9):
        labels = (2 * (x @ centers.T) - (centers**2).sum(1)).argmax(1)
        sums = np.bincount(labels, minlength=PROFILES)
        for j in range(k, PROFILES):
            if sums[j]:
                centers[j] = x[labels == j].mean(0)
    ids = np.zeros(n, dtype=np.uint8)
    ids[active] = labels
    err = np.abs(x-centers[labels]).mean(0).max()
    print(path.name, k, 'bulbs, max per-lamp mean absolute error', round(float(err), 4))
    data = np.rint(centers * 255).astype('u1').tobytes() + ids.tobytes()
    return bytes([k]) + zlib.compress(data, 9)


def build(folder, raw):
    chunks = [profiles(folder/f'{i}.bfm', raw/f'{i}.raw') for i in range(6)]
    return b'BFL1' + b''.join(struct.pack('<I', len(b)) + b for b in chunks)


if __name__ == '__main__':
    meshes, paths, output = map(Path, sys.argv[1:])
    data = build(meshes, paths)
    assert len(data) <= 128 * 1024
    print(len(data), 'bytes')
    output.write_bytes(data)
