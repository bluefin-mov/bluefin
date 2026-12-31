"""Check the staged Remote implementation in a private, disposable checkout."""
import argparse
import difflib
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "gates"))
from connect.release import trusted_forge
import prove

POLICY = "apps/bluefin-universal/src/remote/permissions.rs"
FORMAT = ["rustfmt", "--edition", "2024"]
SUITES = ("remote", "screen")
BENCHMARK = "apps/bluefin-apple/native-remote/qa/benchmark"
MEASUREMENT_TESTS = ("test_capture.py", "test_benchmark.py", "test_stream.py")


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def index(git_env):
    return subprocess.check_output(["git", "ls-files", "--stage", "-z"], cwd=ROOT,
                                   env=git_env, timeout=60)


def snapshot(root, staged, git_env):
    top = subprocess.check_output(["git", "rev-parse", "--show-toplevel"], cwd=ROOT,
                                  env=git_env, text=True, timeout=60)
    require(Path(top.strip()).resolve() == ROOT, "Wrong Git checkout")
    files = {}
    for entry in staged.rstrip(b"\0").split(b"\0"):
        attrs, path = entry.split(b"\t", 1)
        mode, oid, stage = attrs.split()
        require(mode in (b"100644", b"100755") and stage == b"0", "Expected regular staged files")
        files[os.fsdecode(path)] = oid.decode()
    subprocess.run(["git", "checkout-index", "--all", "--prefix", str(root) + "/"],
                   cwd=ROOT, env=git_env, check=True, timeout=120)
    verify_files(root, files)
    pins = "gates/playback/tools.sha256"
    require((root / pins).read_bytes() == (ROOT / pins).read_bytes(), "Different staged proof pins")
    return files


def blob(data, oid):
    return hashlib.new("sha1" if len(oid) == 40 else "sha256",
                       b"blob %d\0" % len(data) + data).hexdigest()


def verify_files(root, files):
    for name, oid in files.items():
        path = root / name
        require(path.resolve(strict=True) == path and path.is_file() and
                blob(path.read_bytes(), oid) == oid, "Staged source mismatch or change")


def workflow(out):
    def step(name, argv, timeout=120):
        return dict(id=name, argv=argv, cwd=None, env={}, timeout_seconds=timeout)

    py = [sys.executable, "-I", "-B"]
    steps = [
        step("format", FORMAT + ["--check", POLICY]),
        step("browser-grants", ["node", "apps/bluefin-apple/native-remote/qa/browser.mjs"]),
        step("measurements", py + ["-m", "unittest", "discover", "-s", BENCHMARK,
                                   "-p", "test_*.py", "-v"]),
        step("compiler", ["rustc", "--version"]),
        step("ownership", py + ["-m", "unittest", "discover", "-s", "gates/tests",
                                "-p", "test_remote_ownership.py", "-v"]),
        step("desktop", ["node", "--test", "apps/bluefin-gpui/tests/desktop-app.test.mjs",
                         "apps/bluefin-gpui/tests/desktop-host.test.mjs"]),
    ]
    for suite in SUITES:
        steps.append(step(suite, py + [f"gates/{suite}/verify.py", "--out",
                                      str(out / f"{suite}.json")], 1800))
    return dict(schema="omnidia-forge-local-ci/v1", name="bluefin-remote-local",
                workdir=".", steps=steps)


def inspect_run(report, definition, digest, root, code):
    steps = definition["steps"]
    receipts = report["receipts"]
    require(report["workflow"] == definition and report["definition_sha256"] == digest
            and report["workdir"] == str(root) and report["attempt"] == 1
            and 0 < len(receipts) <= len(steps), "Mismatched Forge run")
    for step, receipt in zip(steps, receipts):
        require(receipt["step"] == step["id"] and receipt["argv"] == step["argv"]
                and receipt["cwd"] == str(root) and receipt["attempt"] == 1,
                "Unexpected Forge receipt")
        if receipt["state"] == "failed":
            failure = report["failure"]
            require(code == 1 and report["state"] == "failed" and receipt is receipts[-1]
                    and failure["step"] == step["id"] and failure["code"] == "step_exit_nonzero"
                    and failure["exit_code"] == receipt["exit_code"] != 0, "Uncertain Forge failure")
            return step["id"], receipt["exit_code"]
        require(receipt["state"] == "succeeded" and receipt["exit_code"] == 0, "Incomplete step")
    require(code == 0 and report["state"] == "succeeded" and len(receipts) == len(steps),
            "Incomplete Forge run")
    return None


def attempt(forge, root, out):
    out.mkdir(mode=0o700)
    definition = workflow(out)
    path = out / "workflow.json"
    path.write_text(json.dumps(definition))
    with (out / "steps.log").open("xb") as log:
        def ci(command, timeout):
            with (out / (command + ".json")).open("xb") as output:
                result = subprocess.run([forge, "--ephemeral", "ci", command, path], cwd=root,
                                        stdout=output, stderr=log, timeout=timeout)
            return result.returncode, json.loads((out / (command + ".json")).read_bytes())

        code, check = ci("check", 60)
        digest = prove.fingerprint(definition)
        require(code == 0 and check["valid"] is True and check["ready"] is True
                and check["definition_sha256"] == digest, "Forge preflight failed")
        code, report = ci("run", 4200)
    return inspect_run(report, definition, digest, root, code)


def correct(root, out, files):
    # Format through stdin. Never pass paths or suggestions from logs to a tool.
    path = root / POLICY
    before = path.read_bytes()
    with (out / "rustfmt.log").open("xb") as log:
        after = subprocess.run(FORMAT + ["--emit", "stdout"], cwd=root, input=before,
                               stdout=subprocess.PIPE, stderr=log, timeout=60, check=True).stdout
    require(before != after and before.endswith(b"\n") and after.endswith(b"\n")
            and b"".join(before.split()) == b"".join(after.split()),
            "No whitespace-only correction")
    patch = difflib.unified_diff(before.decode().splitlines(True), after.decode().splitlines(True),
                                 "a/" + POLICY, "b/" + POLICY)
    (out / "correction.patch").write_text("".join(patch))
    path.write_bytes(after)
    files[POLICY] = blob(after, files[POLICY])


def verify_proofs(root, folder):
    # The shared release verifier resolves receipt inputs against its checkout.
    original = prove.ROOT
    try:
        prove.ROOT = root
        for name in SUITES:
            path = folder / f"{name}.json"
            require(path.is_file() and not path.is_symlink(), "Missing formal evidence")
            receipt = json.loads(path.read_bytes())
            require(receipt["counterexamples"], "Missing negative checks")
            prove.verify_receipt(name, receipt, None)
    finally:
        prove.ROOT = original


def validate(forge, root, out, files, fix):
    # unittest discovery exits successfully when a matching file is absent.
    require((root / "gates/tests/test_remote_ownership.py").is_file(), "Missing ownership probes")
    for name in MEASUREMENT_TESTS:
        require((root / BENCHMARK / name).is_file(), "Missing measurement tests")
    for number in (1, 2):
        folder = out / f"attempt-{number}"
        failure = attempt(forge, root, folder)
        verify_files(root, files)
        if not failure:
            verify_proofs(root, folder)
            return "passed" if number == 1 else "review-correction"
        if not (fix and number == 1 and failure == ("format", 1)):
            return "failed-" + failure[0]
        correct(root, out, files)
    raise ValueError("Attempt budget exhausted")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reports", type=Path, required=True, help="Existing private external directory")
    parser.add_argument("--fix-format", action="store_true", help="Try one correction on a disposable copy")
    args = parser.parse_args()
    os.umask(0o077)
    parent = args.reports.resolve()
    if not parent.is_dir() or parent == ROOT or ROOT in parent.parents:
        parser.error("Use an existing private report directory outside the checkout")
    out = Path(tempfile.mkdtemp(prefix="remote-", dir=parent))
    print(f"Private Remote validation report in {out}", flush=True)
    summary = {"status": "blocked", "phase": "preflight"}
    try:
        # Git hooks can export a temporary index and routing for the source repo.
        # Preserve these for snapshotting only, never for the independent Forge repo.
        git_env = os.environ.copy()
        for key in git_env:
            if key.startswith("GIT_"):
                del os.environ[key]
        require(sys.platform == "linux", "Expected the Linux proof environment")
        forge = trusted_forge()
        os.environ["PATH"] = str(forge.parent) + os.pathsep + os.environ["PATH"]
        summary.update(phase="snapshot", forge_sha256=prove.digest(forge))
        staged = index(git_env)
        summary["index_sha256"] = prove.sha(staged)
        with tempfile.TemporaryDirectory(dir=out) as work:
            root = Path(work)
            files = snapshot(root, staged, git_env)
            summary["phase"] = "validation"
            status = validate(forge, root, out, files, args.fix_format)
            require(index(git_env) == staged, "Index changed during validation")
        summary.update(status=status, phase="complete")
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        summary["error"] = type(error).__name__
        (out / "error.log").write_text(str(error) + "\n")
    if summary["status"] == "review-correction":
        summary["handoff"] = "Review correction.patch, stage the intended change and rerun."
    elif summary["status"].startswith("failed-"):
        summary["handoff"] = "Inspect the last steps.log, fix the failing gate's cause and rerun."
    elif summary["status"] == "blocked":
        summary["handoff"] = "Inspect error.log and the available attempt logs before retrying."
    (out / "result.json").write_text(json.dumps(summary, indent=2) + "\n")
    if summary["status"] != "passed":
        print("Remote validation blocked.", summary["status"], summary["handoff"], file=sys.stderr)
        return 1
    print("Remote validation passed for the staged files.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
