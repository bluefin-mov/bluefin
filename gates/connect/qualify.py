"""Qualify an exact artifact for a scope. This command never signs or publishes."""
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import sys

# The protected worker runs Python in isolated mode, without a project import path.
_spec = importlib.util.spec_from_file_location("release", Path(__file__).with_name("release.py"))
release = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(release)
require = release.require

# Eligibility is deliberately narrow. Even these files require an independent
# review of the complete source delta and of the exact packaged artifact.
PRESENTATION = frozenset({
    "apps/bluefin-gpui/src/player_layout.rs",
    "apps/bluefin-gpui/src/motion.rs",
    "apps/bluefin-gpui/src/games/boards.rs",
})
FEATURES = {
    "browser-approval": frozenset({
        "crates/mesh-connect/src/membership_consent.rs",
        "apps/bluefin-universal/src/desktop_browser_consent.rs",
        "apps/bluefin-universal/src/desktop_device_links_view.rs",
        "apps/bluefin-universal/src/web_device_links.rs",
        "apps/bluefin-universal/device-links-view.js",
    }),
}
COMMON = {"regression", "security-baseline", "package-isolation", "rollback"}
FEATURE = {"authenticated-consent", "withdrawal", "migration", "physical-acceptance"}


def eligible(kind, paths):
    if kind == "rollout":
        return COMMON | FEATURE | {"full-acceptance"}
    allowed = PRESENTATION if kind == "application" else FEATURES.get(kind)
    require(allowed and paths and set(paths) <= allowed,
            "Change set requires full qualification")
    return COMMON if kind == "application" else COMMON | FEATURE


def changes(base, commit, kind):
    require(re.fullmatch("[a-f0-9]{40}", base) and base != commit, "Missing production baseline")
    release.command("git", "merge-base", "--is-ancestor", base, commit)
    if kind == "rollout":
        names = release.command("git", "diff", "--name-only", "--no-renames",
                                "--no-ext-diff", "-z", base, commit, "--").split("\0")
        require(names.pop() == "" and names and all(names), "Missing rollout files")
        return names
    # Reject additions, deletions, renames, submodules and mode changes. The
    # protected baseline must match what the user has installed, not HEAD~1.
    raw = release.command("git", "diff", "--raw", "--no-abbrev", "--no-renames",
                          "--no-ext-diff", "-z", base, commit, "--")
    fields = raw.split("\0")
    require(fields.pop() == "" and len(fields) % 2 == 0, "Invalid file inventory")
    paths = []
    for header, path in zip(fields[::2], fields[1::2]):
        require(re.fullmatch(r":100644 100644 [a-f0-9]{40} [a-f0-9]{40} M", header),
                "Unsupported change type")
        paths.append(path)
    return paths


def sha(path):
    require(path.is_file() and not path.is_symlink() and path.stat().st_size > 0,
            "Missing regular evidence or artifact")
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def confirm(review, commit, artifact, digests, paths):
    require(set(review) == {"schema", "base", "commit", "artifact_sha256", "statements",
                            "category", "files", "evidence"}
            and review["schema"] == "bluefin-qualification/v1"
            and review["commit"] == commit and review["statements"] == digests
            and review["artifact_sha256"] == sha(artifact)
            and review["files"] == sorted(paths), "Review does not match candidate")
    required = eligible(review["category"], paths)
    require(set(review["evidence"]) == required, "Incomplete scope review")
    return required


def qualify(commit, artifact):
    digests, blockers = release.check(commit)
    require(not blockers, "Open test blocker")
    path = Path(os.environ["BLUEFIN_SCOPE_REVIEW"])
    require(path.is_absolute() and not path.is_symlink() and release.ROOT not in path.resolve().parents
            and path.is_file() and path.stat().st_size <= 65536, "Use private protected review")
    data = path.read_bytes()
    require(hashlib.sha256(data).hexdigest() == release.pin("BLUEFIN_SCOPE_REVIEW_SHA256"),
            "Untrusted review")
    review = json.loads(data)
    require(review["base"] == os.environ["BLUEFIN_PRODUCTION_BASE"], "Wrong production baseline")
    kind = review["category"]
    if kind == "rollout":
        release.require_qualification(
            (release.ROOT / "docs/bluefin/connect-security.md").read_text(), blockers)
    paths = changes(review["base"], commit, kind)
    for name in confirm(review, commit, artifact, digests, paths):
        # Digests come from the reviewed manifest, never from these files.
        require(sha(path.with_name(name + ".evidence")) == review["evidence"][name],
                "Missing or changed scope evidence")
    require(release.command("git", "rev-parse", "HEAD") == commit
            and not release.command("git", "status", "--porcelain")
            and sha(artifact) == review["artifact_sha256"], "Candidate changed during review")
    return kind


if __name__ == "__main__":
    try:
        require(len(sys.argv) == 3, "Expected commit and candidate artifact")
        print("Scoped qualification only, publication disabled", qualify(sys.argv[1], Path(sys.argv[2])))
    except (KeyError, ValueError, TypeError, OSError, subprocess.SubprocessError) as exc:
        sys.exit("Qualification refused. " + (str(exc) if type(exc) is ValueError else type(exc).__name__))
