"""Losslessly repack BFK9's Blender templates and six baked light planes. Requires zopfli."""
from pathlib import Path
import struct
import sys
import zlib

import zopfli.zlib


def compact(data):
    if data[:4] != b'BFK9':
        raise ValueError("Expected BFK9")
    out = bytearray(data[:4])
    offset = 4
    for index in range(13):
        length, = struct.unpack_from('<I', data, offset)
        offset += 4
        part = data[offset:offset + length]
        offset += length
        if len(part) != length:
            raise ValueError("Truncated room payload")
        if index == 6 and not part.startswith(b"ZFR1"):
            encoded = zopfli.zlib.compress(part, numiterations=8)
            if len(part) != 77037 or zlib.decompress(encoded) != part:
                raise ValueError("Invalid Blender library")
            part = b"ZFR1" + encoded
        if index >= 7:
            raw = zlib.decompress(part)
            encoded = zopfli.zlib.compress(raw, numiterations=8)
            if zlib.decompress(encoded) != raw:
                raise ValueError("Lighting differs after compression")
            part = min(part, encoded, key=len)
        out.extend(struct.pack('<I', len(part)))
        out.extend(part)
    if offset != len(data):
        raise ValueError("Unexpected trailing data")
    return out


if __name__ == '__main__':
    source, dest = map(Path, sys.argv[1:])
    dest.write_bytes(compact(source.read_bytes()))
