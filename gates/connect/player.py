"""Release a web player built from the independently pinned production tree."""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import runpy
import subprocess
import sys
import tarfile
import zipfile

# This file and the workflow pins come from the protected release checkout.
# Never load a verifier or workflow from the incoming player patch.
HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("release", HERE / "release.py")
release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release)
require = release.require
CHECK = "apps/bluefin-gpui/site/check-release.py"
package = runpy.run_path(str(release.ROOT / CHECK))
TESTS = frozenset({
    "chromium", "webkit", "pip", "safari", "scope", "edge", "remote",
    "policy-chromium", "policy-webkit", "room", "den", "den-full",
})
REMOVED = "apps/bluefin-gpui/src/space/presenter.rs"
PLAYER = frozenset("""
apps/bluefin-gpui/assets/media-dock.css
apps/bluefin-gpui/assets/room.html
apps/bluefin-gpui/assets/television.html
apps/bluefin-gpui/assets/transport.html
apps/bluefin-gpui/src/presentation.rs
apps/bluefin-gpui/src/room.rs
apps/bluefin-gpui/src/space.rs
apps/bluefin-gpui/src/space/camera.rs
apps/bluefin-gpui/src/space/controls.rs
apps/bluefin-gpui/src/space/gpu.rs
apps/bluefin-gpui/src/space/interior.wgsl
apps/bluefin-gpui/src/space/lens.rs
apps/bluefin-gpui/src/space/render.rs
apps/bluefin-gpui/src/space/scene_tests.rs
apps/bluefin-gpui/src/tv_controls.rs
apps/bluefin-gpui/tests/media-matrix.mjs
apps/bluefin-gpui/tests/player-layout.mjs
apps/bluefin-gpui/tests/stream-capabilities.test.mjs
apps/bluefin-universal/src/playback.rs
apps/bluefin-universal/web-player.js
""".split())


def git(source, *args):
    return release.command("git", "--no-replace-objects", *args, cwd=source)


def changes(source, base, commit):
    require(all(re.fullmatch("[0-9a-f]{40}", v) for v in (base, commit)) and base != commit,
            "Expected distinct exact production and candidate commits")
    require(git(source, "rev-parse", "HEAD") == commit
            and not git(source, "status", "--porcelain", "--untracked-files=all"),
            "Expected a pristine candidate checkout")
    require(git(source, "rev-list", "--parents", "-1", commit) == f"{commit} {base}",
            "Expected one reviewed player patch directly on production")
    raw = git(source, "diff", "--raw", "--no-abbrev", "--no-renames",
              "--no-ext-diff", "--no-textconv", "-z", base, commit, "--").split("\0")
    require(raw.pop() == "" and raw and len(raw) % 2 == 0, "Missing player changes")
    for header, name in zip(raw[::2], raw[1::2]):
        if name == REMOVED:
            require(re.fullmatch(r":100644 000000 [0-9a-f]{40} 0{40} D", header),
                    "Only removal of the old presenter is supported")
        else:
            require(name in PLAYER and re.fullmatch(
                r":100644 100644 [0-9a-f]{40} [0-9a-f]{40} M", header),
                "Change requires general release qualification")
    require(any("/tests/" not in p and not p.endswith("scene_tests.rs") for p in raw[1::2]),
            "No production player changes")
    return sorted(raw[1::2])


def inventory(site):
    require(site.is_absolute() and site.resolve(strict=True) == site, "Use a real site directory")
    data = package["signed_inventory"](site)
    build = json.loads((site / "manifest.webmanifest").read_bytes())["bluefin"]["id"]
    require(re.fullmatch("[0-9a-f]{24}", build), "Invalid site build")
    assets = site / "assets"
    require(list(assets.iterdir()) == [assets / build] and (assets / build).is_dir(),
            "Expected exactly one matching player build")
    return build, data


def unchanged(build, data):
    # All unrelated site bytes, including Connect, policy, callbacks, Games,
    # the service worker and Remote downloads, must survive the release.
    files = {}
    for name, size, digest in json.loads(data)[1]:
        if name in {"_headers", "index.html", "manifest.webmanifest", "play.html"}:
            continue
        if name.startswith("assets/"):
            name = "assets/" + name.removeprefix(f"assets/{build}/")
            if re.fullmatch(
                r"assets/(?:bluefin\.wasm(?:\.br)?\.bin|bluefin_gpui\.js|boot\.js|play\.js|"
                r"desktop\.bin|source\.tar\.gz|player\.\d+\.bin|update(?:-\d+)?(?:\.\d+)?\.bin|"
                r"snippets/bluefin-universal-[a-f0-9]{16}/web-player\.js)", name
            ):
                continue
        files[name] = (size, digest)
    return files


def archive_files(directory):
    sources, portable = {}, {}
    with tarfile.open(directory / "source.tar.gz", "r:gz") as tar:
        for member in tar:
            require(member.isfile() and member.name.startswith("bluefin/")
                    and member.name not in sources, "Unexpected source entry")
            sources[member.name] = hashlib.file_digest(tar.extractfile(member), "sha256").digest()
    if (directory / "desktop.bin").exists():
        with zipfile.ZipFile(directory / "desktop.bin") as archive:
            for item in archive.infolist():
                require(item.filename not in portable, "Duplicate portable download entry")
                if item.filename not in {"Bluefin/Bluefin.player", "Bluefin/SOURCE.txt"}:
                    with archive.open(item) as handle:
                        portable[item.filename] = hashlib.file_digest(handle, "sha256").digest()
    return sources, portable


def verify_archives(old, new, paths):
    before, launchers = archive_files(old)
    after, updated = archive_files(new)
    require(launchers == updated, "Portable launchers or Remote host changed")
    delta = {k for k in before.keys() | after.keys() if before.get(k) != after.get(k)}
    if REMOVED in paths:
        delta.discard("bluefin/bluefin-source-files.txt")
    require(delta == {"bluefin/" + p for p in paths}, "Source download exceeds player scope")


def manifest_line(build, data):
    files = {"/" + n: h for n, _, h in json.loads(data)[1] if n != "_headers"}
    digest = hashlib.sha256(json.dumps(files, indent=2).encode()).hexdigest()
    return f"{build} manifest {digest}"


def scope(source, base, commit, live, site, installed):
    paths = changes(source, base, commit)
    old, previous = inventory(live)
    build, data = inventory(site)
    require(build != old and unchanged(old, previous) == unchanged(build, data),
            "Non-player files changed or version was reused")
    require((live / "_headers").read_bytes().replace(old.encode(), build.encode())
            == (site / "_headers").read_bytes(), "Only versioned header paths may change")
    verify_archives(live / "assets" / old, site / "assets" / build, paths)
    return dict(schema="bluefin/web-player/v1", base=base, commit=commit, files=paths,
                base_tree=git(source, "rev-parse", base + "^{tree}"),
                tree=git(source, "rev-parse", commit + "^{tree}"),
                installed=installed, live=old, build=build,
                live_sha256=hashlib.sha256(previous).hexdigest(),
                manifests=[manifest_line(old, previous), manifest_line(build, data)],
                inventory_sha256=hashlib.sha256(data).hexdigest()), data


def read_review(source, site, live):
    path = Path(os.environ["BLUEFIN_SCOPE_REVIEW"])
    require(path.is_absolute() and path.resolve(strict=True) == path and path.is_file()
            and not {source, site, live, release.ROOT}.intersection(path.parents)
            and path.stat().st_size <= 65536, "Use an independent player review")
    data = path.read_bytes()
    require(hashlib.sha256(data).hexdigest() == release.pin("BLUEFIN_SCOPE_REVIEW_SHA256"),
            "Untrusted player review")
    return json.loads(data)


def check_tests(tests, commit, tree, source, manifests):
    require(isinstance(tests, dict) and set(tests) == TESTS, "Incomplete player test set")
    forge = release.trusted_forge()
    folder = Path(os.environ["BLUEFIN_FORGE_RECEIPTS"]).resolve(strict=True) / commit
    github = Path(os.environ.get("BLUEFIN_GITHUB_CHECKOUT", source))
    seen = set()
    for suite in sorted(TESTS):
        row = tests[suite]
        name = row["name"]
        require(set(row) == {"name", "workflow_sha256", "statement_sha256"}
                and re.fullmatch(f"qa-player-{commit[:10]}-{suite}-[1-9][0-9]*", name)
                and re.fullmatch("[0-9a-f]{64}", row["workflow_sha256"]),
                "Wrong player suite or workflow")
        receipt = folder / (name + ".prov")
        require(receipt.is_file() and receipt.resolve() == receipt, "Missing player receipt")
        digest = release.verify(forge, receipt, commit, release.pin("BLUEFIN_FORGE_PUBLIC_KEY"),
                                row["workflow_sha256"], github, name)
        require(digest == row["statement_sha256"] and digest not in seen,
                "Player statement differs from review or was reused")
        logs = release.signed_logs(receipt, digest)
        require(logs.get("revision") == f"{commit}\n{tree}\n" and logs.get("check", "").strip(),
                "Expected a player test result on the exact candidate tree")
        if suite == "scope":
            require(logs["check"].splitlines()[:2] == manifests, "Unverified asset manifests")
        seen.add(digest)


def preflight(source, site, packaged, build, data):
    # The edge adds preserved Games and Remote downloads after packaging.
    # Its legacy Brotli response header lives in the Worker instead.
    if packaged != site:
        packaged_build, raw = inventory(packaged)
        require(packaged_build == build, "Another package was tested")
        def files(blob, deployed):
            return {k: (n, h) for k, n, h in json.loads(blob)[1] if k != "_headers" and not (
                deployed and (k in {"games.json", "Harbor-Lights.zip"}
                              or k.startswith(("games/", "remote-host/1/"))))}
        require(files(raw, False) == files(data, True), "Staged site differs from tested package")
        before = (packaged / "_headers").read_text()
        suffix = (f"/assets/{build}/bluefin.wasm.br.bin\n"
                  "  Content-Encoding: br\n  Content-Type: application/wasm\n")
        games = "".join(f"{path}\n  Access-Control-Allow-Origin: *\n  Cache-Control: public, no-cache\n"
                        for path in ("/games.json", "/games/*"))
        after = (site / "_headers").read_text()
        require(before.removesuffix(suffix).rstrip() in {after.rstrip(), after.removesuffix(games).rstrip()},
                "Unreviewed edge header transformation")
    # Use the unmodified preflight from the pinned baseline, including older
    # packages whose CLI predates the --preflight spelling. No signing inputs.
    code = ("import runpy,sys; from pathlib import Path; "
            "runpy.run_path(sys.argv[1])['verify'](Path(sys.argv[2]))")
    subprocess.run([sys.executable, "-I", "-B", "-c", code, source / CHECK, packaged],
                   cwd=source, check=True,
                   env={k: v for k, v in os.environ.items() if not k.startswith("BLUEFIN_")})


def qualify(source, commit, live, site, installed, packaged):
    require(source.is_absolute() and source.resolve(strict=True) == source
            and installed > 0, "Expected a real checkout and installed version")
    base = os.environ["BLUEFIN_PRODUCTION_BASE"]
    review = read_review(source, site, live)
    tests = review.pop("tests")
    expected, data = scope(source, base, commit, live, site, installed)
    require(review == expected and type(review["installed"]) is int,
            "Review does not match production or candidate")
    # Preserve every source requirement and ignored-test blocker. Only the
    # shared product checklist is outside a verified player-only change.
    _, blockers = release.check(commit, source=source)
    require(not blockers, "Open test blocker")
    check_tests(tests, commit, expected["tree"], source, expected["manifests"])
    preflight(source, site, packaged, expected["build"], data)
    require(scope(source, base, commit, live, site, installed) == (expected, data),
            "Player or production snapshot changed during verification")
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("commit")
    for name in ("source", "live", "site"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--installed", required=True, type=int)
    parser.add_argument("--package", type=Path, help="unmodified pre-edge site")
    parser.add_argument("--signing-input", type=Path)
    parser.add_argument("--record", action="store_true")
    for name in ("verifier", "publisher-pin", "signature", "state"):
        parser.add_argument("--" + name, type=Path)
    args = parser.parse_args()
    trust = (args.verifier, args.publisher_pin, args.signature, args.state)
    if args.signing_input:
        if args.record or any(trust):
            parser.error("separate signing and publication")
        require(not {args.live, args.site, args.source, release.ROOT}.intersection(
            args.signing_input.resolve().parents), "Use an external signing input")
    elif not all(trust):
        parser.error("publication requires verifier, publisher pin, signature and checkpoint")
    data = qualify(args.source, args.commit, args.live, args.site, args.installed, args.package or args.site)
    if args.signing_input:
        with args.signing_input.open("xb") as output:
            output.write(data)
        print("Verified web player inventory for offline signing only")
    else:
        package["verify_signed"](args.site, args.verifier, args.installed, args.publisher_pin,
                                 args.signature, args.state, record=args.record, reviewed=data)
        print("Verified signed web player inventory")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, TypeError, OSError, subprocess.SubprocessError) as error:
        sys.exit("Player release refused. " + (str(error) if type(error) is ValueError else type(error).__name__))
