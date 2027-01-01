"""Verify private, commit-specific Connect evidence before any release job."""
import base64
from collections import Counter
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
FORGE_REMOTE = "https://github.com/omnidia-dev/omnidia-forge.git"
REPO = "bluefin-mov/bluefin"


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def command(*args, cwd=ROOT):
    return subprocess.check_output(args, cwd=cwd, text=True, timeout=120).strip()


def pin(name):
    value = os.environ.get(name, "")
    require(re.fullmatch("[0-9a-f]{64}", value), "Missing or invalid protected " + name)
    return value


def trusted_forge():
    home = Path(os.environ["BLUEFIN_FORGE_CHECKOUT"]).resolve(strict=True)
    require(home != ROOT and ROOT not in home.parents, "Use a separate trusted Forge checkout")
    revision = command("git", "rev-parse", "HEAD", cwd=home)
    require(command("git", "ls-remote", "--exit-code", FORGE_REMOTE, "refs/heads/main", cwd=home)
            == revision + "\trefs/heads/main", "Refresh Forge from main before release")
    if sys.platform == "darwin":
        binary = home / "bin/aarch64-apple-darwin/omnidia-forge"
        expected = "f31706b9ad9190abffba8f695f99508a48a5adfabe5b8b64bd94126fef823301"
    else:
        binary = home / "bin/x86_64-unknown-linux-musl/forge"
        pins = ROOT / "gates/playback/tools.sha256"
        expected = dict(line.split() for line in pins.read_text().splitlines())["forge"]
    require(not binary.is_symlink() and hashlib.sha256(binary.read_bytes()).hexdigest()
            == binary.with_suffix(".sha256").read_text().strip() == expected,
            "Forge executable does not match the reviewed pin")
    return binary


def verify(forge, receipt, commit, key, workflow, github, name):
    # The private evidence is read twice. Require the same signed statement
    # from both commands. Never infer trust from a status string on GitHub.
    result = json.loads(command(forge, "provenance", "verify", receipt, "--trusted-key", key))
    require(all(result.get(k) is True for k in
                ("verified", "signature_verified", "records_and_complete_logs_verified")),
            "Missing signature or incomplete Forge evidence")
    digest = result["statement_sha256"]
    require(re.fullmatch("[0-9a-f]{64}", digest), "Malformed statement digest")
    # The offline status preview additionally checks the signed revision log,
    # workflow, all step receipts and successful first attempt. No network write.
    status = command(forge, "github-status", REPO, commit, receipt, key, workflow, cwd=github)
    require(status == f"{REPO} {commit} forge/{name} Verified Forge statement {digest}",
            "Unexpected project, commit, workflow or statement")
    return digest


def signed_logs(receipt, digest):
    # Only interpret the exact statement already verified by the pinned Forge
    # binary. Reassemble byte chunks by stream before splitting test lines.
    payload = base64.b64decode(json.loads(receipt.read_bytes())["payload"], validate=True)
    require(hashlib.sha256(payload).hexdigest() == digest, "Forge statement changed")
    logs = {}
    for record in json.loads(payload)["predicate"]["records"]:
        if record["key"].startswith("ci/log/"):
            require(record["encoding"] == "gzip+base64", "Unknown log encoding")
            entry = json.loads(gzip.decompress(base64.b64decode(record["data"], validate=True)))
            require(entry["attempt"] == 1, "Unexpected retry in test logs")
            if entry["stream"] == "stdout":
                logs.setdefault(entry["step"], bytearray()).extend(entry["bytes"])
    return {k: v.decode() for k, v in logs.items()}


ROOM = "native::rooms::tests::game_room_loopback_latency"


# Keep the reviewed workload independent of the benchmark's implementation.
# Each schedule acknowledges 64 distinct inputs, reported at five stages.
SCHEDULES = {(50, 137, 1), (25, 137, 1), (0, 137, 1), (0, 17, 1), (0, 17, 2)}
STAGES = {"round_trip", "wake", "outbound", "reply", "return"}


def check_latency(logs):
    import math
    log = logs.get("room", "")
    require(log.count(f"test {ROOM} ... ") == 1 and log.count("test result:") == 1
            and re.search(r"^test result: ok\. 1 passed; 0 failed; 0 ignored;", log, re.M),
            "Missing exact gaming benchmark")
    rows = re.findall(
        r"game loopback cadence=(\d+)ms \(0=event-driven\) arrival_base=(\d+)ms "
        r"batch=(\d+) samples=64 stage=(\w+) p50=(\d+\.\d{3})ms p95=(\d+\.\d{3})ms "
        r"p99=(\d+\.\d{3})ms max=(\d+\.\d{3})ms$", log, re.M)
    expected = {(*schedule, stage) for schedule in SCHEDULES for stage in STAGES}
    require(log.count("game loopback cadence=") == len(rows) == len(expected),
            "Incomplete gaming benchmark evidence")
    for cadence, arrival, batch, stage, *values in rows:
        key = int(cadence), int(arrival), int(batch), stage
        require(key in expected, "Unexpected or duplicate gaming measurement")
        expected.remove(key)
        median, p95, p99, peak = map(float, values)
        require(0 <= median <= p95 <= p99 <= peak and math.isfinite(peak),
                "Invalid gaming latency distribution")


def check_authorization(name, logs):
    # Each source producer runs bench.rs independently. Require its own
    # complete stdout row for the in-memory predicate, in nanoseconds.
    row = re.fullmatch(r"n=100000 p50=([0-9]+)ns p95=([0-9]+)ns p99=([0-9]+)ns\n",
                       logs.get("authorization", ""))
    require(row, "Missing or malformed authorization measurement for " + name)
    median, p95, p99 = map(int, row.groups())
    require(median <= p95 <= p99 < 1_000_000, "Invalid authorization distribution for " + name)


def summarize(logs):
    path = ROOT / "docs/bluefin/connect-test-exclusions.md"
    reviewed = re.findall(r"^\| `([^`]+)` \| (Replay|Block|Exclude|Measure) \| (.+) \|$", path.read_text(), re.M)
    expected = [(name, reason) for name, _, reason in reviewed]
    rows = [row for log in logs.values() for row in
            re.findall(r"^test (\S+) \.\.\. ignored, (.+)$", log, re.M)]
    ignored = sum(int(n) for log in logs.values() for n in
                  re.findall(r"^test result: ok\. \d+ passed; 0 failed; (\d+) ignored;", log, re.M))
    require(len(rows) == ignored == len(set(expected)) and sorted(expected) == sorted(rows)
            and ignored > 0, "Unreviewed or missing Rust test exclusion")
    require([name for name, tag, _ in reviewed if tag == "Measure"] == [ROOM],
            "Unexpected benchmark inventory")
    return mutation_counts(logs), len(rows), sum(tag == "Block" for _, tag, _ in reviewed)


# Keep these counts independent of the producer. A newly added, omitted or
# relocated obligation must be reviewed even when the grand total is unchanged.
MUTATIONS = {
    "connect": {"resource_grant.rs": 19, "trust.rs": 5, "Connect.tla": 4, "Membership.tla": 4,
                "Receiver.tla": 8, "Enrollment.tla": 7},
    "remote": {"lib.rs": 6, "permissions.rs": 12, "lifetime.rs": 1},
    "screen": {"lib.rs": 36, "linked_screen.rs": 9, "protocol.rs": 7},
}


def mutation_counts(logs):
    counts = {}
    for step, reviewed in MUTATIONS.items():
        # Some mutated expressions are multiline. Count only their headers.
        output = logs.get(step + "-proof", "")
        headers = [line for line in output.splitlines() if line.startswith("Rejected fault in ")]
        sources = Counter(line.split(" ", 4)[3] for line in headers)
        require(sources == reviewed, "Proof mutation inventory changed for " + step)
        counts[step] = len(headers)
    return counts


def require_qualification(checklist, blockers):
    # Both signing and release entry points use this CLI. Source verification
    # alone cannot clear a device, recovery or infrastructure blocker.
    section = "## Consolidation and release acceptance"
    require(checklist.count(section) == 1, "Missing Connect acceptance checklist")
    rows = checklist.split(section)[1].split("\n## ", 1)[0].splitlines()
    tasks = [s for s in rows if s.startswith("- ")]
    require(tasks and all(s.startswith("- [x] ") for s in tasks) and not blockers
            and not any(line.lstrip().startswith("- [ ]") for line in checklist.splitlines()),
            "Connect qualification remains open")


def require_product(checklist, blockers, product, android_hardware):
    # The two packaging tools specify their own products. There is no generic
    # exclusion list. All shared checks and signed workflows remain mandatory.
    require(product in ("full", "web", "apple"), "Unknown release product")
    require_qualification(checklist, blockers)
    if product == "full":
        rows = [line for line in android_hardware.splitlines() if line.lstrip().startswith("- ")]
        require(len(rows) >= 2 and all(line.startswith("- [x] ") for line in rows),
                "Android hardware qualification remains open")


def require_product_files(blockers, product="full"):
    docs = ROOT / "docs/bluefin"
    require_product((docs / "connect-security.md").read_text(), blockers, product,
                    (docs / "connect-android-hardware.md").read_text())


def require_release_environment():
    required = (
        "BLUEFIN_FORGE_CHECKOUT", "BLUEFIN_FORGE_RECEIPTS",
        "BLUEFIN_FORGE_PUBLIC_KEY", "BLUEFIN_APPLE_FORGE_PUBLIC_KEY",
        "BLUEFIN_FORGE_WORKFLOW_SHA256", "BLUEFIN_APPLE_FORGE_WORKFLOW_SHA256",
        "BLUEFIN_LATENCY_FORGE_WORKFLOW_SHA256",
    )
    missing = [name for name in required if not os.environ.get(name, "").strip()]
    require(not missing, "Missing protected release settings: " + ", ".join(missing))


def check(commit, *, source=ROOT):
    require(re.fullmatch("[0-9a-f]{40}", commit) and command("git", "rev-parse", "HEAD", cwd=source) == commit,
            "Release checkout does not match the requested commit")
    require(not command("git", "status", "--porcelain", "--untracked-files=normal", cwd=source), "Dirty release checkout")
    require_release_environment()
    forge = trusted_forge()
    folder = Path(os.environ["BLUEFIN_FORGE_RECEIPTS"]).resolve(strict=True)
    github = Path(os.environ.get("BLUEFIN_GITHUB_CHECKOUT", source))
    require(pin("BLUEFIN_FORGE_PUBLIC_KEY") != pin("BLUEFIN_APPLE_FORGE_PUBLIC_KEY"),
            "Use independent Linux and Apple producers")
    digests = []
    for name, prefix, definition, evidence in [
        ("bluefin-connect", "BLUEFIN_FORGE", "forge.json", "run.prov"),
        ("bluefin-apple-connect", "BLUEFIN_APPLE_FORGE", "apple.json", "apple.prov"),
        ("bluefin-game-latency", "BLUEFIN_LATENCY_FORGE", "latency.json", "latency.prov"),
    ]:
        key = pin("BLUEFIN_FORGE_PUBLIC_KEY" if name == "bluefin-game-latency" else prefix + "_PUBLIC_KEY")
        workflow = pin(prefix + "_WORKFLOW_SHA256")
        receipt = folder / commit / evidence
        require(receipt.is_file() and receipt.resolve().parent == folder / commit
                and ROOT not in receipt.resolve().parents and source not in receipt.resolve().parents
                and not receipt.is_symlink(),
                "Expected private evidence for this commit and " + name)
        current = json.loads(command(forge, "--ephemeral", "ci", "check", "gates/connect/" + definition))
        require(current["definition_sha256"] == workflow, "Workflow differs from protected pin for " + name)
        digests.append(verify(forge, receipt, commit, key, workflow, github, name))
        logs = signed_logs(receipt, digests[-1])
        if name == "bluefin-game-latency":
            check_latency(logs)
            print("Verified all 320 game loopback acknowledgements", file=sys.stderr)
        else:
            check_authorization(name, logs)
        if name == "bluefin-connect":
            counts, ignored, blockers = summarize(logs)
            require(counts == dict(connect=47, remote=19, screen=52), "Proof mutation totals changed")
            print(f"Signed mutation counts {counts}, total {sum(counts.values())}", file=sys.stderr)
            print(f"Reviewed {ignored} ignored tests, {blockers} open qualification blockers", file=sys.stderr)
    require(command("git", "rev-parse", "HEAD", cwd=source) == commit and not command("git", "status", "--porcelain", cwd=source),
            "Release checkout changed during verification")
    return digests, blockers


if __name__ == "__main__":
    try:
        require(len(sys.argv) in (2, 3), "Expected the release commit and optional product")
        product = sys.argv[2] if len(sys.argv) == 3 else "full"
        evidence, blockers = check(sys.argv[1])
        print("Verified Bluefin Connect source evidence", evidence)
        require_product_files(blockers, product)
        print("Verified release product", product)
    except (ValueError, KeyError, OSError, subprocess.SubprocessError) as error:
        # Never echo the signed logs, command lines or credentials.
        sys.exit("Release refused. " + (str(error) if type(error) is ValueError else type(error).__name__))
