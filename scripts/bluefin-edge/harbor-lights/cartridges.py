"""Two original, standalone programs for the classic CHIP-8 instruction set.
No external assembler or assets required. Each address is resolved at build time.
"""

from itertools import combinations
from pathlib import Path


class Cart:
    def __init__(self):
        self.data = bytearray()
        self.refs = []
        self.labels = {}

    def op(self, *words):
        for word in words:
            self.data.extend(word.to_bytes(2, "big"))

    def label(self, name):
        if name in self.labels:
            raise ValueError("Duplicate label")
        self.labels[name] = 0x200 + len(self.data)

    def ref(self, opcode, name):
        self.refs.append((len(self.data), opcode, name))
        self.op(0)

    def jump(self, name):
        self.ref(0x1000, name)

    def call(self, name):
        self.ref(0x2000, name)

    def image(self, name, x, y):
        self.op(0x6B00 + x, 0x6C00 + y)
        self.ref(0xA000, name)
        self.op(0xDBC0 + len(images[name]))

    def digit(self, register, x, y):
        self.op(0x6B00 + x, 0x6C00 + y, 0xF029 + register * 256, 0xDBC5)

    def save(self, title):
        for name, data in images.items():
            self.label(name)
            self.data.extend(data)
        for i, opcode, name in self.refs:
            self.data[i : i + 2] = (opcode + self.labels[name]).to_bytes(2, "big")
        if len(self.data) > 3584:
            raise ValueError("Game is too large")
        p = Path(__file__).resolve().parents[1] / "Games" / (title + ".ch8")
        p.write_bytes(self.data)
        print(p.name, len(self.data), "bytes")


images = {
    "lamp": [0x38, 0x7C, 0xFE, 0xFE, 0xFE, 0x7C, 0x38],
    "unlit": [0x38, 0x44, 0x82, 0x82, 0x82, 0x44, 0x38],
    "pearl": [0x10, 0x38, 0x7C, 0x38, 0x10],
    "boat": [0x10, 0x18, 0x1C, 0x10, 0xFE, 0x7C, 0x38],
    "wave": [0x66, 0x99],
    "heart": [0x6C, 0xFE, 0xFE, 0x7C, 0x38, 0x10],
    "cup": [0xFF, 0xDB, 0xDB, 0x7E, 0x3C, 0x18, 0x18, 0x7E],
    "cross": [0x82, 0x44, 0x28, 0x10, 0x28, 0x44, 0x82],
    "arrow": [0x20, 0x10, 0xF8, 0x10, 0x20],
    "key": [0x7E, 0x81, 0xBD, 0xA1, 0xBD, 0x85, 0xBD, 0x81, 0x7E],
}


def buoy():
    c = Cart()
    # V1 and V2 are boat and pearl x positions. V3 score, V4 chances,
    # V5 step interval, V6 key, V7 boat y, V8 pearl y. Press 5 to start.
    c.label("title")
    c.op(0x00E0)
    c.image("pearl", 14, 5)
    c.image("boat", 14, 13)
    c.image("arrow", 29, 12)
    c.image("key", 43, 10)
    for x in range(0, 64, 8):
        c.image("wave", x, 24)
    c.label("ready")
    c.op(0xF00A, 0x3005)
    c.jump("ready")
    c.op(0x6100, 0x6300, 0x6403, 0x651C, 0x6605, 0x6712, 0x680A, 0x6220)
    c.label("scene")
    c.op(0x00E0)
    c.image("pearl", 1, 1)
    c.digit(3, 10, 1)
    c.image("key", 28, 0)
    c.image("heart", 48, 1)
    c.digit(4, 58, 1)
    for x in range(0, 64, 8):
        c.image("wave", x, 26)
    c.ref(0xA000, "pearl")
    c.op(0xD285)
    c.label("move")
    c.ref(0xA000, "boat")
    c.op(0xD177, 0xF515)
    c.label("tick")
    c.op(0xE6A1)
    c.jump("press")
    c.op(0xF007, 0x3000)
    c.jump("tick")
    c.op(0xD177, 0x7108, 0x4140, 0x6100)
    c.jump("move")
    c.label("press")
    c.op(0x5120)
    c.jump("miss")
    c.op(0x7301, 0x75FE, 0x4307)
    c.jump("won")
    c.ref(0xA000, "cup")
    c.op(0x6B1C, 0x6C0A, 0xDBC8)
    c.jump("next")
    c.label("miss")
    c.op(0x74FF, 0x4400)
    c.jump("lost")
    c.image("cross", 28, 10)
    c.label("next")
    c.call("wait")
    c.op(0x7108, 0x4140, 0x6100, 0x7228, 0x6038, 0x8202)
    c.jump("scene")
    for status, icon in [("won", "cup"), ("lost", "cross")]:
        c.label(status)
        c.op(0x00E0)
        c.image(icon, 28, 4)
        c.image("pearl", 23, 16)
        c.digit(3, 36, 16)
        c.image("key", 28, 23)
        c.call("wait")
        c.jump("ready")
    c.label("wait")
    c.op(0x6016, 0xF015)
    c.label("hold")
    c.op(0xF007, 0x3000)
    c.jump("hold")
    c.op(0x00EE)
    c.save("07 Signal Buoy")


def lamps():
    # A key flips its lamp plus one to the right and one below, wrapping
    # within each row or column. Generate only boards with known solutions.
    keys = range(1, 10)
    moves = {k: (k, (k - 1) // 3 * 3 + k % 3 + 1, (k + 2) % 9 + 1) for k in keys}
    boards = {}
    for count in keys:
        for seq in combinations(keys, count):
            board = [1] * 9
            for k in seq:
                for j in moves[k]:
                    board[j - 1] ^= 1
            if min(board) == 0:
                boards.setdefault(tuple(board), seq)
    levels = []
    for distance in sorted({len(s) for s in boards.values()}):
        options = [b for b in boards if len(boards[b]) == distance]
        levels.append(options[len(options) // 2])
    if [boards[b] for b in levels] != [(5,), (3, 7), (1, 8, 9), (1, 2, 7, 8)]:
        raise ValueError(
            "Lamp solutions changed. Update the instructions and test each wave."
        )
    c = Cart()
    c.label("title")
    c.op(0x6D01, 0x6A01)
    c.label("next-wave")
    for i, b in enumerate(levels, 1):
        c.op(0x3D00 + i)
        c.jump("next" + str(i))
        for j, v in enumerate(b, 1):
            c.op(0x6000 + j * 256 + v)
        c.jump("render")
        c.label("next" + str(i))
    c.op(0x00E0)
    c.image("cup", 28, 5)
    for x in range(8, 56, 8):
        c.image("lamp", x, 19)
    c.op(0xF00A)
    c.jump("title")
    c.label("render")
    c.op(0x00E0)
    for k in keys:
        x = 2 + ((k - 1) % 3) * 16
        y = 2 + ((k - 1) // 3) * 10
        c.op(0x6000 + k)
        c.digit(0, x, y + 1)
        c.op(0x6B00 + x + 6, 0x6C00 + y, 0x3000 + 256 * k + 1)
        c.ref(0xA000, "unlit")
        c.op(0x4000 + 256 * k + 1)
        c.ref(0xA000, "lamp")
        c.op(0xDBC7)
    c.image("lamp", 54, 2)
    c.image("arrow", 54, 14)
    c.digit(13, 55, 23)
    c.label("read")
    c.op(0xF00A)
    for k in keys:
        c.op(0x3000 + k)
        c.jump("skip" + str(k))
        for bit in moves[k]:
            c.op(0x80A3 + 256 * bit)
        c.jump("check")
        c.label("skip" + str(k))
    c.jump("read")
    c.label("check")
    for k in keys:
        c.op(0x3001 + 256 * k)
        c.jump("render")
    c.op(0x7D01)
    c.jump("next-wave")
    c.save("08 Harbor Lamps")


if __name__ == "__main__":
    (Path(__file__).resolve().parents[1] / "Games").mkdir(exist_ok=True)
    buoy()
    lamps()
