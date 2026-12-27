"""Editable level sources. Running this file also solves each maze from scratch."""

import json
from collections import deque
from pathlib import Path

mazes = [
    (
        "Low Tide",
        [
            "S..*....",
            ".##.###.",
            "..#...#.",
            "..###.#.",
            "....#.#.",
            ".##.#.#.",
            ".#..#...",
            ".*....E.",
        ],
    ),
    (
        "Twin Piers",
        [
            ".*....*.",
            ".##..##.",
            "..#..#..",
            "#.#..#.#",
            "*.#..#.*",
            "..#..#..",
            ".##..##.",
            "...SE...",
        ],
    ),
    (
        "Glasshouse",
        [
            "*......*",
            ".##..##.",
            ".#....#.",
            "...##...",
            "..#E.#..",
            ".#...*#.",
            ".##..##.",
            "S......*",
        ],
    ),
    (
        "Anchor Chain",
        [
            "S.#.*...",
            "#.#.###.",
            "..#.#.*.",
            ".#..#.#.",
            ".#.##.#.",
            "*#....#.",
            ".####...",
            "...*..#E",
        ],
    ),
    (
        "Switchback",
        [
            "..*...#*",
            ".####.#.",
            "...*#...",
            "###.###.",
            "S...#*..",
            ".##.#.##",
            ".#*...#E",
            "...##...",
        ],
    ),
    (
        "Night Watch",
        [
            "*..#*..*",
            ".#.#.##.",
            ".#...#..",
            ".###.#.*",
            "..S#E#..",
            ".#.#.##.",
            ".#...#..",
            "*..#*..*",
        ],
    ),
]


def solve(rows):
    if len(rows) != 8 or any(len(row) != 8 for row in rows):
        raise ValueError("Expected eight rows of eight tiles")
    cells = "".join(rows)
    if (
        cells.count("S") != 1
        or cells.count("E") != 1
        or not 1 <= cells.count("*") <= 8
        or set(cells) - set("S.*#E")
    ):
        raise ValueError("Check the start, exit and tiles. Use one to eight gems.")
    gems = {i: 1 << k for k, i in enumerate(i for i, c in enumerate(cells) if c == "*")}
    q = deque([(cells.index("S"), 0, "")])
    seen = set()
    while q:
        p, g, path = q.popleft()
        if (p, g) in seen:
            continue
        seen.add((p, g))
        if cells[p] == "E" and g == (1 << len(gems)) - 1:
            return path
        for dx, dy, key in [(1, 0, "R"), (0, 1, "D"), (-1, 0, "L"), (0, -1, "U")]:
            x = p % 8 + dx
            y = p // 8 + dy
            j = y * 8 + x
            if 0 <= x < 8 and 0 <= y < 8 and cells[j] != "#":
                q.append((j, g | gems.get(j, 0), path + key))
    raise ValueError("No solution")


if __name__ == "__main__":
    base = Path(__file__).resolve().parents[1]
    (base / "Games").mkdir(exist_ok=True)
    hints = [
        "One shortest route per board. R, D, L and U mean right, down, left and up.",
        "",
    ]
    for i, (title, rows) in enumerate(mazes, 1):
        path = solve(rows)
        print(title, len(path))
        hints.append(f"{title} ({len(path)} moves)   {path}")
        payload = dict(version=1, kind="bluefin-maze", title=title, rows=rows)
        (base / "Games" / f"{i:02d} {title}.bluefin-level").write_bytes(
            (json.dumps(payload, indent=2) + "\n").encode()
        )
    (base / "Workshop" / "Maze solutions.txt").write_bytes(
        ("\n".join(hints) + "\n").encode()
    )
