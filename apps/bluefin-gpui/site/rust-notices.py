"""Collect exact notice files and source attributions for the static Rust inventory.

After cargo fetch --locked, run python3 site/rust-notices.py --check (offline).
Use --write to refresh the report, or omit both flags to print it. Pinned upstream
files and supplemental standard texts can be reused from the report offline,
even in a downloaded source release. Package declarations remain separate.
Use --write --fetch to bootstrap without the report or repair missing texts.
Review dependency and notice changes together with check-release.py --inventory.
"""
import argparse
import base64
from collections import defaultdict
import hashlib
import io
import json
import os
from pathlib import Path
import re
import sys
import tarfile
import tomllib
from urllib.request import urlopen

SITE = Path(__file__).resolve().parent
ROOT = SITE.parents[2]
REPORT = SITE / "rust-notices.txt"
CACHE = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry/cache"
START = "Rust runtime candidates | declared license | Cargo checksum or local source\n"
END = "\n\nSite inputs and notices | SHA-256\n"
SEPARATOR = b"\n===== Rust notice =====\n"

# No standalone package text found at these exact releases. Pin the reviewed
# archives independently of the inventory. Never infer a copyright from authors.
GAPS = {
    "binary-merge v0.1.2": ("MIT OR Apache-2.0",
        "597bb81c80a54b6a4381b23faba8d7774b144c94cbd1d6fe3f1329bd776554ab"),
    "genawaiter v0.99.1": ("MIT",
        "c86bd0361bcbde39b13475e6e36cb24c329964aa2611be285289d1e4b751c1a0"),
    "genawaiter-macro v0.99.1": ("MIT/Apache-2.0",
        "0b32dfe1fdfc0bbde1f22a5da25355514b5e450c33a6af6770884c8750aedfbc"),
    "hexf-parse v0.2.1": ("CC0-1.0",
        "dfa686283ad6dd069f105e5ab091b04c62850d3e4cf5d67debad1933f55023df"),
    "inplace-vec-builder v0.1.1": ("MIT OR Apache-2.0",
        "cf64c2edc8226891a71f127587a2861b132d2b942310843814d5001d99a1d307"),
    "pharos v0.5.3": ("Unlicense",
        "e9567389417feee6ce15dd6527a8a1ecac205ef62c2932bcf3d9f6fc5b78b414"),
    "seahash v4.1.0": ("MIT",
        "1c107b6f4780854c8b126e228ea8869f4d7b71260f962fefb57b996b8959ba6b"),
}

# Upstream added only LICENSE in the immediate child of the published revision.
# Preserve its exact text, including the absence of a copyright line. Never
# replace this with an attribution inferred from Cargo authors or distributors.
SEAHASH_RELEASE = "94b632aeac099031c373599313d5b5f0acbbaec0"
SEAHASH_LICENSE_REV = "3088c5c912b70b586d27bf553fbe964e025a2c89"
SEAHASH_LICENSE = (
    "https://gitlab.redox-os.org/redox-os/seahash/-/raw/"
    f"{SEAHASH_LICENSE_REV}/LICENSE",
    "23f18e03dc49df91622fe2a76176497404e46ced8a715d9d2b67a7446571cca3",
)
SEAHASH_KIND = "MIT upstream text from immediate successor"

# Supply the Apache option for these dual declarations. Cargo's historical
# slash convention is documented at https://doc.rust-lang.org/style-guide/cargo.html
OPTIONS = {"MIT OR Apache-2.0": "Apache-2.0", "MIT/Apache-2.0": "Apache-2.0"}
SPDX = "https://raw.githubusercontent.com/spdx/license-list-data/v3.27.0/text"
UNLICENSE_REV = "5b05e26d711e32508f46d7a1381f988079e42b4e"
STANDARD = {
    "Apache-2.0": ("https://www.apache.org/licenses/LICENSE-2.0.txt",
        "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30"),
    "CC0-1.0": (f"{SPDX}/CC0-1.0.txt",
        "a2010f343487d3f7618affe54f789f5487602331c0a8d03f49e9a7c547cf0499"),
    "MIT": (f"{SPDX}/MIT.txt",
        "b05785f9f18e6716bab63424b11454513b9943a222595b70411009202fc592b5"),
    "Unlicense": (f"https://github.com/unlicense/unlicense.org/blob/{UNLICENSE_REV}/public/UNLICENSE",
        "b5065838cbac452dfc855ba6e6e031481ad2c68406f70d21ead9321374653e6c"),
}


# Repository-root files at the git.sha1 from each checksum-verified crate's
# .cargo_vcs_info.json. Both published Lyon revisions have the same two blobs.
LYON = {
    "LICENSE-APACHE": "216486f29671a4262efe32af6d84a75bef398127f8c5f369b5c8305983887a06",
    "LICENSE-MIT": "80f275e90d799911ed3830a7f242a2ef5a4ade2092fe0aa07bfb2d2cf2f2b95e",
}
IROH = "21eba9a79aacee3542db5ca2e820c8414e36f26f"
TERMINAL = "1283c0f5b99a2961673249fa77c6b986efb5086c"
UPSTREAM = {
    "ed4ad631f22b05055c21a3a4127eb7cf6d75bb62": ("akhilles/crc-catalog", {
        "LICENSES/Apache-2.0.txt": "d3cdb764b98283ee7c3a3cea8d374e2a2957322374378d1f3263f4d512741fc3",
        "LICENSES/MIT.txt": "5ef8fcfb6cccec8fcae043c834099a60c8b7406408db576e026d2b7e67dc5cf5",
    }),
    "a55d3e1a18bb9ef0e4bccc9083fb13c3e0ad8969": ("AccessKit/accesskit", {
        "AUTHORS": "3bab8c36f6a85657504aaefb37c7ff34e29b8c917290f3d28a1f0920c992e502",
        "LICENSE-APACHE": "62c7a1e35f56406896d7aa7ca52d0cc0d272ac022b5d2796e7d6905db8a3636a",
        "LICENSE-MIT": "23f18e03dc49df91622fe2a76176497404e46ced8a715d9d2b67a7446571cca3",
        "LICENSE.chromium": "845022e0c1db1abb41a6ba4cd3c4b674ec290f3359d9d3c78ae558d4c0ed9308",
    }),
    "1d8a04d1510071931132ce11e988ced0d41807c8": ("analog-hors/cozy-chess", {
        "LICENSE": "c842e98d11e9c162fd785d273ecf0fdde064d3d01472861ac59ffe0242e02c56",
    }),
    "44cdd653e2317d300fb8a6c9c36b03f23991e803": ("emilk/egui", {
        "LICENSE-APACHE": "8173d5c29b4f956d532781d2b86e4e30f83e6b7878dce18c919451d6ba707c90",
        "LICENSE-MIT": "95ca92f5f8ea5231f1580b3a2a799e8260af3114b900e1def5355a7f44bcf60c",
    }),
    "74e5ff6cb542a1d63200d8dea77c88926b203eb7": ("rustwasm/gloo", {
        "LICENSE-APACHE": "a60eea817514531668d7e00765731449fe14d059d3249e0bc93b36de45f759f2",
        "LICENSE-MIT": "5a6f5443ea473f130adbdcf84254761d1292bc79759b5253915d4b5e7afbef66",
    }),
    "efdae3142ab76a2f1524d72cff9e3dfdc5afd7ca": ("harfbuzz/harfrust", {
        "LICENSE": "3a7c3f0b887abb7c638faf022d29257418458614c6724b120ceeffb279f9c7d2",
    }),
    IROH: ("n0-computer/iroh", {
        "LICENSE-APACHE": "903131e2786f073a942fbf8fae122d9e576e4dad758c6da7f9f2ba58fd8611ab",
        "LICENSE-MIT": "f169adb8124d3b005416d8485d00777c9a7bdd9099982c52a4493f9732e6d050",
    }),
    "56219c95c658d4f39de7b190d98e57d5773ba241": ("nical/lyon", LYON),
    "db98d26a1a90076a7a894262dcb51117eef643c8": ("nical/lyon", LYON),
    "8271551172eb6fa4cba47369aedd93790c623df9": ("aclysma/profiling", {
        "LICENSE-APACHE": "10d30a673cd5e9349bdc02aeb48f14b3386d27d0da32df8f0a555d4aa16aa551",
        "LICENSE-MIT": "c8167fdeeed46d3f244d3f85c5bf998ce889343691c32be2c61a8bc4b5c08333",
    }),
    "93f414cd572b5c2781df93dbdc068ed13443d05a": ("nical/rust_debug", {
        "LICENSE": "7e98bed7f100747aaae7d82ab94fbe6b76fd6b84b09a3aaa413bff8196d0fbb1",
    }),
    "45a56299d366ddb383e593a1f0372158d00e8530": ("DioxusLabs/taffy", {
        "LICENSE": "f97daf1a0124413dccf399a4e6626b4b74acd05282f80b6d64ac82225650b77a",
    }),
    "515b40f50af02a0399aac0efc02f86c80e7bf015": ("lukexor/tetanes", {
        "LICENSE-APACHE": "aaff376532ea30a0cd5330b9502ad4a4c8bf769c539c87ffe78819d188a18ebf",
        "LICENSE-MIT": "31c76124b54c86f20be5871fec6eb34738df92bf1aba2469282fa34f2b2fc6b3",
    }),
    "69502ce83fdfecdd0beefd677e2abb3781b29d98": ("etemesi254/zune-image", {
        "LICENSE-ZLIB": "7fa429541e55b1509909e058f2d21a37467e4958ec713b357f6e0cf9dc4ee352",
        "LICENSE.md": "e870d7fd7819a9f0453c62798cb52ae95d148a8c91dc2de1d983f997143c72de",
    }),
    # Adapted code credited in the vendored GPUI src/platform.rs.
    TERMINAL: ("microsoft/terminal", {
        "LICENSE": "5d177f23ecfeb0ea8e050b6a5a16355e1ae9a0b286436ca8f83ed08b3795be6b",
    }),
}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def pinned_text(url, digest, cached, fetch):
    if digest in cached:
        data = cached[digest]
    elif fetch:
        if url.startswith("https://github.com/"):
            repo, path = url.removeprefix("https://github.com/").split("/blob/")
            revision, name = path.split("/", 1)
            api = f"https://api.github.com/repos/{repo}/contents/{name}?ref={revision}"
            with urlopen(api, timeout=30) as response:
                data = base64.b64decode(json.load(response)["content"])
        else:
            with urlopen(url, timeout=30) as response:
                data = response.read()
    else:
        raise ValueError(f"Missing or changed pinned text {url}. Recover with --write --fetch.")
    if sha(data) != digest:
        raise ValueError(f"Wrong upstream notice for {url}")
    cached[digest] = data
    return data


def supplements(revision, cached, fetch):
    repo, files = UPSTREAM[revision]
    for name, digest in files.items():
        url = f"https://github.com/{repo}/blob/{revision}/{name}"
        if revision == IROH:
            # Verified copies also recorded in native-runtime-20261226.json.
            data = (ROOT / "vendor/iroh-server-1.7.0" / name).read_bytes()
            if sha(data) != digest:
                raise ValueError(f"Wrong upstream notice for {url}")
        else:
            data = pinned_text(url, digest, cached, fetch)
        yield url, data


NOTICE = re.compile(r"(?:^|[-_])(?:licen[cs]e|unlicense|copying|copyright|authors|notices?|"
                    r"ofl|ufl|patents|third[-_]party[-_]licenses)(?:$|[-_.])", re.I)
SOURCE = (".rs", ".h", ".c", ".cc", ".S")
# Some embedded MIT licenses (e.g. sha1_smol) use blank lines between
# paragraphs. Keep the grant and disclaimer together without swallowing code
# or unrelated documentation in subsequent comment blocks.
COMMENT = re.compile(
    rb"(?m)(?:^[ \t]*//(?![/!])[^\n]*(?:\n|\Z)"
    rb"(?:\r?\n(?=// (?:Copyright |Permission |The above copyright|THE SOFTWARE )))?)+"
    rb"|^[ \t]*//[/!][ \t]*(?i:copyright)[^\n]*|/\*[\s\S]*?\*/"
)
COPYRIGHT = re.compile(rb"(?i:copyright)\s*(?:\([cC]\)|\d|\xc2\xa9|[Tt]he |[A-Z][a-z]+ [A-Z])"
                       rb"|(?i:permission is hereby granted|any copyright to)")


def wanted(path):
    return (path in ("Cargo.toml", "Cargo.toml.orig", ".cargo_vcs_info.json")
            or NOTICE.search(path.rsplit("/", 1)[-1])
            or (path.endswith(SOURCE) and not path.startswith(("benches/", "examples/", "tests/"))))


def registry_files(slug, checksum):
    for file in sorted(CACHE.glob(f"*/{slug}.crate")):
        archive = file.read_bytes()
        if sha(archive) == checksum:
            break
    else:
        raise ValueError(f"Missing or incorrect archive for {slug}. Run cargo fetch --locked.")
    # Only read regular members of the verified archive. Never unpack onto disk.
    with tarfile.open(fileobj=io.BytesIO(archive), mode="r:gz") as tar:
        for member in tar:
            prefix, _, path = member.name.partition("/")
            if prefix != slug or ".." in path.split("/") or path.startswith("/"):
                raise ValueError(f"Unexpected archive path for {slug}")
            readme = slug == "pharos-0.5.3" and path == "README.md"
            if member.isfile() and (wanted(path) or readme):
                yield path, tar.extractfile(member).read()


def local_files(pin):
    folder = ROOT / pin
    if (not pin.startswith(("vendor/", "apps/bluefin-gpui/vendor/",
                            "apps/bluefin-apple/iroh-modern/vendor/"))
            or folder.resolve() != folder):
        raise ValueError("Invalid local crate path")
    for file in sorted(folder.rglob("*")):
        path = file.relative_to(folder).as_posix()
        if file.is_file() and wanted(path):
            if file.is_symlink() or file.resolve() != file:
                raise ValueError("Unexpected symlink in vendored notices")
            yield path, file.read_bytes()


def collect(label, license_id, pin, cached, fetch):
    name, version = label.split(" v")
    slug = f"{name}-{version}"
    if (name.startswith("bluefin-") or name == "mesh-connect") and pin in {
        f"apps/{name}", f"crates/{name}"
    } and license_id == "GPL-3.0-only":
        yield "Bluefin LICENSE", (ROOT / "LICENSE").read_bytes()
        return
    files = dict(registry_files(slug, pin) if re.fullmatch("[a-f0-9]{64}", pin) else local_files(pin))
    meta = tomllib.loads(files["Cargo.toml"].decode())["package"]
    if (meta["name"], meta["version"], meta["license"]) != (name, version, license_id):
        raise ValueError(f"Manifest differs from inventory for {label}")

    notices = {p: data for p, data in files.items() if NOTICE.search(p.rsplit("/", 1)[-1])}
    if "license-file" in meta:
        notices[meta["license-file"]] = files[meta["license-file"]]
    revision = None
    if ".cargo_vcs_info.json" in files and re.fullmatch("[a-f0-9]{64}", pin):
        revision = json.loads(files[".cargo_vcs_info.json"])["git"]["sha1"]
        if revision in UPSTREAM:
            notices.update(supplements(revision, cached, fetch))
    if name == "mhr-gpui":
        if TERMINAL.encode() not in files["src/platform.rs"]:
            raise ValueError("Review GPUI's adapted Terminal notice")
        notices.update(supplements(TERMINAL, cached, fetch))
    if label in GAPS:
        if not revision or notices or (license_id, pin) != GAPS[label]:
            raise ValueError(f"Review notice coverage for {label}")
        line = re.search(rb"(?m)^license\s*=.*$", files["Cargo.toml.orig"])
        if not line or tomllib.loads(line[0].decode())["license"] != license_id:
            raise ValueError(f"Review license declaration for {label}")
        repo = meta["repository"]
        yield f"Cargo.toml.orig (declaration only) | {repo} @ {revision}", line[0]
        if name == "seahash":
            if revision != SEAHASH_RELEASE:
                raise ValueError("Review SeaHash release revision")
            url, digest = SEAHASH_LICENSE
            yield f"upstream LICENSE added immediately after release | {url}", pinned_text(url, digest, cached, fetch)
        if name == "pharos":
            _, heading, link = files.get("README.md", b"").rpartition(b"## License\n")
            if not heading or link != b"\n[Unlicence](https://unlicense.org/)\n":
                raise ValueError("Review pharos README license link")
            yield f"{repo}/blob/{revision}/README.md#license (excerpt)", heading + link
    elif not notices:
        raise ValueError(f"Review notice coverage for {label}")
    yield from sorted(notices.items())

    # Keep full copyright comments, including grants embedded in individual files.
    # A repeated comment needs only one example location per package.
    seen = set()
    for path, data in sorted(files.items()):
        if not path.endswith(SOURCE):
            continue
        if b"copyright" not in data.lower() and b"Permission is hereby granted" not in data:
            continue
        for match in COMMENT.finditer(data):
            block = match[0].rstrip(b"\r\n")
            # QOI's block comment contains a license followed by a format manual.
            if path.startswith("ext/qoi/") and b"-- LICENSE:" in block:
                block = block[block.index(b"-- LICENSE:"):].partition(b"\n\n-- ")[0]
                block = block.removesuffix(b"*/").rstrip(b"\r\n")
            if COPYRIGHT.search(block) and block not in seen:
                seen.add(block)
                yield path + " (source comment)", block


def generate(previous, fetch=False):
    inventory = (SITE / "web-licenses.txt").read_text(encoding="utf-8")
    rows, end, _ = inventory.partition(START)[2].partition(END)
    if not rows or not end or rows.splitlines() != sorted(set(rows.splitlines())):
        raise ValueError("Invalid Rust inventory in web-licenses.txt")
    locks = defaultdict(list)
    for package in tomllib.loads((SITE.parent / "Cargo.lock").read_text(encoding="utf-8"))["package"]:
        locks[f"{package['name']} v{package['version']}"].append(package.get("checksum"))
    cached = {}
    for section in previous.split(SEPARATOR)[1:]:
        data = section.partition(b"\n\n")[2].removesuffix(b"\n")
        cached[sha(data)] = data

    groups = defaultdict(list)
    gaps = []
    standards = []
    for row in rows.splitlines():
        label, license_id, pin = row.split(" | ")
        if not re.fullmatch(r"[\w-]+ v[0-9][\w.+-]*", label) or locks[label] != [pin if "/" not in pin else None]:
            raise ValueError(f"Check inventory against Cargo.lock for {label}")
        if label in GAPS:
            standard = OPTIONS.get(license_id, license_id)
            kind = (SEAHASH_KIND if label == "seahash v4.1.0" else
                    "MIT template only" if standard == "MIT" else standard)
            gaps.append(f"{label} | {license_id} | {kind}")
            if label != "seahash v4.1.0":
                standards.append((label, standard, kind))
        for origin, data in collect(label, license_id, pin, cached, fetch):
            if not data.strip() or b"\0" in data or SEPARATOR in data:
                raise ValueError(f"Invalid notice in {label}")
            data.decode("utf-8")
            groups[data].append(f"{label} | {origin}")

    # Keep package origins first when their exact bytes also serve as a standard.
    for label, standard, kind in standards:
        url, digest = STANDARD[standard]
        data = pinned_text(url, digest, cached, fetch)
        groups[data].append(f"{label} | supplemental standard text ({kind}) | {url}")

    lines = [
        "Bluefin static player — Rust copyright and license notices",
        f"{len(rows.splitlines())} candidate package versions. Identical texts appear once.",
        f"Rust inventory rows (SHA-256) {sha(rows.encode())}",
        "File names are relative to each package unless a repository source is given.",
        "Source comments supplement the dedicated notice files. This inventory does",
        "not establish final linkage or identify every notice embedded in source code.",
    ]
    if gaps:
        lines += [
            "", "Gaps — no standalone package license file was recovered for these versions.",
            "Each declaration is preserved below. Supplemental standard texts come from",
            "the cited publishers. They do not supply missing package-specific notices.",
            "For dual declarations the supplement covers the Apache-2.0 option.",
            "The MIT template retains its placeholders. No package copyright notice",
            "was recovered for genawaiter. SeaHash's cited upstream LICENSE was added",
            "in the immediate successor commit and has no copyright line. Its text",
            "is preserved exactly. The released archive itself still lacks this file.",
            "", "Package | declared license | supplemental standard text", *gaps,
        ]
    report = bytearray(("\n".join(lines) + "\n").encode())
    for data, sources in sorted(groups.items(), key=lambda item: item[1][0]):
        report.extend(SEPARATOR + "\n".join(sources).encode() + b"\n\n" + data + b"\n")
    return bytes(report)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true", help="verify the checked-in report offline")
    mode.add_argument("--write", action="store_true", help="replace the report")
    parser.add_argument("--fetch", action="store_true", help="download missing pinned texts")
    args = parser.parse_args()
    if args.fetch and not args.write:
        parser.error("--fetch requires --write")
    previous = REPORT.read_bytes() if REPORT.is_file() else b""
    expected = generate(previous, args.fetch)
    if args.check:
        if previous != expected:
            raise ValueError("Stale rust-notices.txt. Review python3 site/rust-notices.py --write.")
        print(f"Verified {expected.count(SEPARATOR)} distinct Rust notices and declarations")
    elif args.write:
        REPORT.write_bytes(expected)
    else:
        sys.stdout.buffer.write(expected)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, tarfile.TarError) as error:
        sys.exit(str(error))
