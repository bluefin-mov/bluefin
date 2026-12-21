"""Measure the marginal contribution of successive pairs of diffuse bounces.

Each output row is a percentage of the sum of irradiances sampled at interior
receivers. These sample locations are not uniform in area. This is a check of
the coefficients supplied to playback, not a measure of total radiant power.
"""
import json
from pathlib import Path
import struct
import subprocess
import sys

import numpy as np


def histogram(baker, source):
    # The subprocess inherits the kernel file offset, so avoid buffered read-ahead.
    with source.open("rb", buffering=0) as f:
        header, n = struct.unpack("<4sI", f.read(8))
        assert header == b"BFM1"
        f.seek(0)
        raw = subprocess.check_output([str(baker.resolve()), "--bounces"], stdin=f)
    values = np.frombuffer(raw, dtype="<f4").reshape(n, 2, 8)
    assert np.isfinite(values).all() and (values >= 0).all()
    assert (values[:, 1] <= values[:, 0] * 1.0001).all()
    bins = values.sum(axis=0, dtype=np.float64)
    total = bins.sum(axis=1, keepdims=True)
    assert (total > 0).all()
    percentages = 100 * bins / total
    return dict(total=percentages[0].tolist(), screen=percentages[1].tolist())


if __name__ == "__main__":
    baker, scenes = map(Path, sys.argv[1:])
    rooms = ("Den", "Parlor", "StudioLoft", "HiFi", "Theater", "Penthouse")
    print(json.dumps({name: histogram(baker, scenes / f"{i}.bfm")
                      for i, name in enumerate(rooms)}, indent=2))
