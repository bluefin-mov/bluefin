"""Compile identical consumers against supplied native or WASM mesh-connect metadata."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile


def run(args, work):
    wasm = args.target == "wasm32-unknown-unknown"
    cmd = ["rustc", "--edition=2024", "--crate-type=lib", "--emit=metadata",
           "--error-format=json", "--extern", f"mesh_connect={args.metadata.resolve(strict=True)}"]
    if wasm:
        cmd += ["--target", args.target, "-Cpanic=abort"]
    cmd.extend("-Ldependency=" + str(d.resolve(strict=True)) for d in args.deps)

    def check(name, body, expected=None):
        result = subprocess.run(cmd + ["-"], cwd=work, input=body, text=True, capture_output=True)
        diagnostics = [json.loads(line) for line in result.stderr.splitlines()]
        codes = [d["code"]["code"] for d in diagnostics if d.get("code") and d["level"] == "error"]
        if expected is None:
            ok = result.returncode == 0
        else:
            ok = result.returncode == 1 and codes == [expected]
        if not ok:
            raise RuntimeError(f"{name} expected {expected}, got {result.returncode}: {result.stderr}")
        print(args.target, name, expected or "accepted")

    # Each private API probe must compile as written on native. A missing
    # target, crate, dependency, or wrong feature set cannot count as a denial.
    check("public", """
        use mesh_connect::membership::{BrowserFrame, Request, Role, SessionProof};
        pub fn viewer(_: Request, _: SessionProof, _: BrowserFrame) -> Role { Role::Browser }
    """)
    for name, path, error in [
        ("root", "account::authority::Root", "E0433"),
        ("recovery", "account::authority::Recovery", "E0433"),
        ("ledger", "account::authority::ledger::Ledger", "E0433"),
        ("native_consent", "membership::consent::Pending", "E0432"),
        ("vault", "vault::VaultKey", "E0432"),
    ]:
        check(name, f"pub use mesh_connect::{path};", error if wasm else None)
    check("prepare", "pub fn test() { let _ = mesh_connect::membership::Request::prepare; }",
          "E0599" if wasm else None)
    for op in ("AccountAdmin", "RemoteAdmin", "AccountOwner", "RemoteView", "MediaRead"):
        check("playback_to_" + op, """
            use mesh_connect::resource_grant::*;
            pub fn use_grant(p: Permit<'_, MediaRead>) -> Permit<'_, %s> { p }
        """ % op, None if op == "MediaRead" else "E0308")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", choices=("native", "wasm32-unknown-unknown"))
    parser.add_argument("metadata", type=Path)
    parser.add_argument("deps", type=Path, nargs="+")
    with tempfile.TemporaryDirectory() as tmp:
        run(parser.parse_args(), tmp)
