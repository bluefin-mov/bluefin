"""Offline supplementary checks. No signing, gate changes, or release assertions."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def execute(work, *argv, code=0, env=None):
    result = subprocess.run(argv, cwd=work, text=True, stdout=subprocess.PIPE,
                            stderr=subprocess.STDOUT, timeout=180, env=env)
    require(result.returncode == code, result.stdout[-3000:])
    return result.stdout


def extract(source, pattern):
    match, = re.findall(pattern, source, re.M | re.S)
    return match


def kani(work, src, tools):
    for name in ("resource_grant.rs", "storage_capacity.rs", "trust.rs"):
        shutil.copyfile(src / name, work / name)
    review = extract((src / "account/authority/operation.rs").read_text(),
                     r"^fn reviewer_allowed\(scope: Scope, member: Id, signer: Id\) -> bool \{.*?^\}")
    (work / "lib.rs").write_text((HERE / "authority.in").read_text() + "\n" + review + "\n")
    result = execute(work, tools["kani-driver"], "lib.rs", "--solver", "cadical",
                     "--output-format", "terse", env=dict(os.environ, RUSTFLAGS="--edition=2024"))
    expected = {"independent_enrollment": 3, "storage_request": 4, "rotating_library": 2}
    parts = re.split(r"^Checking harness (\w+)\.\.\.$", result, flags=re.M)
    require(len(parts) == 1 + 2 * len(expected), result[-1500:])
    for name, body in zip(parts[1::2], parts[2::2]):
        count = expected.pop(name)
        require(f"** {count} of {count} cover properties satisfied" in body
                and "VERIFICATION:- SUCCESSFUL" in body, body[-1200:])
    print(result[result.index("Checking harness"):].strip())


def verus(work, src, tools):
    grant = (src / "resource_grant.rs").read_text()
    text = (HERE / "lease.in").read_text()
    for marker, pattern in [
        ("SESSION_CONSTANT", r"^pub const SESSION_MS: i64 = [^\n]+;$"),
        ("SESSION_BODY", r"^pub const fn session_current\(start_ms: i64, end_ms: i64, now_ms: i64\)"
                         r" -> bool \{\n(.*?)^\}"),
        ("ROTATION_BODY", r"^pub fn narrows_lease\(old: \(i64, i64\), next: \(i64, i64\), "
                          r"prior: u64, sequence: u64\) -> bool \{\n(.*?)^\}"),
    ]:
        require(text.count(marker) == 1, marker)
        text = text.replace(marker, extract(grant, pattern).rstrip())
    (work / "lease.rs").write_text(text)
    result = execute(work, tools["verus"], "--crate-type=lib", "lease.rs",
                     env=dict(os.environ, VERUS_Z3_PATH=str(tools["z3"])))
    require("4 verified, 0 errors" in result, result)
    print(result.strip())


def tlc(work, src, tools):
    def check(module, text, cfg, fail=None, code=12):
        (work / f"{module}.tla").write_text(text)
        (work / f"{module}.cfg").write_text(cfg)
        result = execute(work, tools["java"], "-XX:+UseParallelGC", "-Xmx256m",
                         f"-Djava.io.tmpdir={work}", "-cp", tools["tla2tools.jar"],
                         "tlc2.TLC", "-workers", "1", "-cleanup", "-metadir", "meta",
                         "-config", f"{module}.cfg", f"{module}.tla", code=code if fail else 0)
        if fail:
            kind = "Invariant" if code == 12 else "Action property"
            require(f"{kind} {fail} is violated" in result, result[-1500:])
        else:
            count = {"Admission": 83, "Suffix": 2910}[module]
            line = extract(result, rf"^\d+ states generated, {count} distinct states found, 0 states left on queue\.$")
            require("Model checking completed. No error has been found." in result, result[-1500:])
            print(module, line)

    def explore(module, witnesses):
        model = (HERE / f"{module}.tla").read_text()
        config = (HERE / f"{module}.cfg").read_text()
        check(module, model, config)
        for witness in witnesses:
            check(module, model, config + f"INVARIANT {witness}\n", witness)
            print("Reached counterexample to", witness)
        return model, config

    model, config = explore("Suffix", ["NoRace", "NoSwap", "NoRemoval"])
    for guard, replacement, name, code in [
        ("s[1] = db", "TRUE", "Descends", 13),
        ("s[2] = s[3]", "TRUE", "Coherent", 12),
        (r"h \in Prefix(db)", "TRUE", "Coherent", 12),
        (r"Rights(h) \subseteq Rights(pin)",
         "Cardinality(Rights(h)) <= Cardinality(Rights(pin))", "Subset", 13),
    ]:
        require(model.count(guard) == 1, guard)
        check("Suffix", model.replace(guard, replacement), config, name, code)
        print(name, "violated without", guard)

    model, config = explore("Admission", ["NoPlayer", "NoRejoin", "NoStaleCheck"])
    for layer in ("0", "3 - bound"):
        check("Admission", model.replace("layer == bound", "layer == " + layer), config, "InnerOnly")
        print("InnerOnly violated on layer", layer)
    for guard in [
        'h = 1 \\/ m # "player"', 'peer = m', 'd[1] = "device"', 'i[1] = "installation"',
        'd[2] = "local"', 'i[2] = "local"', "d[3] = h", "i[3] = h", "i[4] = m",
        "d[5] = b", "i[5] = b", "pending[3] = tip",
    ]:
        require(model.count(guard) == 1, guard)
        check("Admission", model.replace(guard, "TRUE"), config, "Admitted")
        print("Admitted violated without", guard)


def lean(work, src, tools):
    (work / "src").mkdir()
    for name in ("resource_grant.rs", "trust.rs"):
        shutil.copyfile(src / name, work / "src" / name)
    (work / "src/lib.rs").write_text("pub mod resource_grant;\npub mod trust;\n")
    (work / "Cargo.toml").write_text('[package]\nname="invariants"\nversion="0.0.0"\nedition="2024"\n')
    env = dict(os.environ, CARGO_NET_OFFLINE="true", CARGO_TARGET_DIR=str(work / "target"))
    print(execute(work, "cargo-hax", "--version", env=env).strip())
    print(execute(work, "lean", "--version").strip())
    execute(work, "cargo", "hax", "into", "lean",
            "--charon-args=--opaque 'crate::resource_grant::{impl core::fmt::Debug for _}::fmt'", env=env)
    extraction = work / "proofs/lean/Invariants/Extraction"
    items = []
    for file, name in [
        ("Types", "structure resource_grant.LibraryBinding"),
        ("Funs", "def resource_grant.LibraryBinding.accepts"),
        ("Funs", "def resource_grant.narrows_lease"),
        ("Funs", "def trust.both_verified"),
    ]:
        source = (extraction / (file + ".lean")).read_text()
        items.append(extract(source, "^" + re.escape(name) + r"\b.*?(?=\n\n)"))
    proof = (HERE / "Comparison.in").read_text().replace("EXTRACTED", "\n\n".join(items))
    (work / "Comparison.lean").write_text(proof)
    result = execute(work, "lean", "-j1", "-M512", "Comparison.lean")
    require("sorryAx" not in result and result.count("axioms") == 4, result)
    print(result.strip())


def main():
    checks = {"kani": (kani, ["kani-driver", "kani-compiler", "cbmc"]),
              "verus": (verus, ["verus", "z3"]),
              "tlc": (tlc, ["java", "tla2tools.jar"]), "lean": (lean, [])}
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("checks", choices=checks, nargs="+")
    parser.add_argument("--root", type=Path, default=HERE.parents[1])
    args = parser.parse_args()
    root = args.root.resolve(strict=True)
    src = root / "crates/mesh-connect/src"
    pins = root / "gates/playback/tools.sha256"
    expected = dict(line.split() for line in pins.read_text().splitlines())
    inputs = [pins, src / "account/authority/operation.rs", src / "resource_grant.rs",
              src / "trust.rs", src / "storage_capacity.rs"]
    inputs += [HERE / name for name in ("verify.py", "lease.in", "authority.in",
                                         "Comparison.in", "Admission.tla", "Admission.cfg",
                                         "Suffix.tla", "Suffix.cfg")]
    before = {p: digest(p) for p in inputs}
    for path, value in before.items():
        print(value, path.name, flush=True)
    for name in args.checks:
        check, names = checks[name]
        tools = {}
        for tool in names:
            path = os.environ["TLA2TOOLS_JAR"] if tool.endswith(".jar") else shutil.which(tool)
            require(path and digest(Path(path)) == expected[tool], "Missing or unapproved " + tool)
            tools[tool] = Path(path).absolute()
        with tempfile.TemporaryDirectory() as folder:
            print("Checking", name, flush=True)
            check(Path(folder), src, tools)
        require(all(digest(p) == expected[n] for n, p in tools.items()), "Tool changed")
    require(before == {p: digest(p) for p in inputs}, "Source changed during verification")


if __name__ == "__main__":
    main()
