"""Compare the locked Apple and Android Rust runtime graphs to shipped notice indexes."""
import hashlib
import json
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
LEGAL = ROOT / "docs/legal/bluefin-clients"
TARGETS = LEGAL / "third-party/client-runtime-20261130.json"


def candidates(metadata):
    packages = {p["id"]: p for p in metadata["packages"]}
    nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}
    pending = [metadata["resolve"]["root"]]
    visited = set()
    while pending:
        key = pending.pop()
        if key in visited or any("proc-macro" in t["kind"] for t in packages[key]["targets"]):
            continue
        visited.add(key)
        for edge in nodes[key]["deps"]:
            if any(kind["kind"] is None for kind in edge["dep_kinds"]):
                pending.append(edge["pkg"])
    return {(packages[k]["name"], packages[k]["version"]) for k in visited}


def check(target):
    index = LEGAL / "indexes" / target["index"]
    data = json.loads(index.read_text())
    if data["target"] != target["target"]:
        raise ValueError(f"Wrong index for {target['target']}")
    covered = set()
    for item in data["packages"]:
        if not item["texts"]:
            raise ValueError(f"Empty notice list for {item['package']}")
        for relative in item["texts"]:
            file = (index.parent / relative).resolve()
            if not file.is_relative_to(LEGAL) or not file.is_file() or file.stat().st_size == 0:
                raise ValueError(f"Missing or invalid notice in {index.name} for {item['package']}")
            if re.fullmatch("[0-9a-f]{64}", file.stem):
                if hashlib.sha256(file.read_bytes()).hexdigest() != file.stem:
                    raise ValueError(f"Changed notice for {item['package']}")
        covered.add((item["package"], item["version"]))
    metadata = subprocess.check_output([
        "cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform",
        target["target"], "--manifest-path", target["manifest"],
    ], cwd=ROOT)
    required = candidates(json.loads(metadata))
    if not required or required - covered:
        raise ValueError(f"Check {index.name} against the current graph. Missing {sorted(required - covered)}")
    print(target["target"], len(required), "package versions covered", flush=True)


if __name__ == "__main__":
    targets = json.loads(TARGETS.read_text())["targets"]
    if not targets or {i["index"] for i in targets} != {p.name for p in (LEGAL / "indexes").glob("*.json")}:
        raise ValueError("Reconcile the target list and notice indexes")
    for target in targets:
        check(target)
    subprocess.check_call(["python3", "-B", "scripts/game-runtime-notices.py", "--check"], cwd=ROOT)
    subprocess.check_call(["python3", "-B", "scripts/test_game_runtime_notices.py"], cwd=ROOT)
