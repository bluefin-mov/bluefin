"""Prepare Linux-only third-party notices from the two locked desktop graphs."""

from pathlib import Path
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
GPUI = ROOT / "apps/bluefin-gpui"


def write_legal(legal, notices):
    legal.mkdir()
    sysroot = Path(subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip())
    files = {
        "THIRD-PARTY-NOTICES.txt": notices / "THIRD-PARTY-NOTICES.txt",
        "GPUI-NOTICES.txt": notices / "GPUI-NOTICES.txt",
        "copyright": ROOT / "contrib/debian/copyright",
        "Rust-COPYRIGHT-library.html": sysroot / "share/doc/rust/COPYRIGHT-library.html",
        "GPUI-CHANGES.md": GPUI / "vendor/README.md",
        "Inter-OFL.txt": GPUI / "assets/inter/OFL.txt",
        "Lora-OFL.txt": GPUI / "assets/lora/OFL.txt",
        "font-notices.txt": ROOT / "apps/bluefin-universal/assets/legal/font-notices.txt",
        "T3-MIT-LICENSE.txt": ROOT / "crates/bluefin-contract/third-party/T3-MIT-LICENSE.txt",
        "listenbrainz.NOTICE.md": ROOT / "crates/ferrofin-providers/assets/plugins/listenbrainz.NOTICE.md",
    }
    for name, source in files.items():
        (legal / name).write_bytes(source.read_bytes())
    credits = (GPUI / "README.md").read_text().split("## Credits\n", 1)[1]
    (legal / "CREDITS.md").write_text(credits + """
Heart of Darkness cover from the [Internet Archive edition](https://archive.org/download/joseph-conrad_heart-of-darkness/__ia_thumb.jpg).
""")


def generate(legal):
    legal.mkdir(parents=True)
    with tempfile.TemporaryDirectory(dir=legal.parent) as tmp:
        for name in ("runtime", "gpui"):
            config = (ROOT / "about.toml").read_text()
            template = (ROOT / "about.hbs").read_text()
            # Include MPL notices for Symphonia, WebAuthn and GPUI's option-ext.
            # This affects only notice rendering, never the repository license policy.
            config = config.replace("accepted = [", 'accepted = [\n    "MPL-2.0",', 1)
            output = legal / "THIRD-PARTY-NOTICES.txt"
            if name == "gpui":
                # The server's three native image/allocator libraries aren't in GPUI.
                config = config[:config.index("[turbojpeg-sys.clarify]")] + config[config.index("[aws-lc-sys.clarify]"):]
                template = "Third-party notices for Bluefin GPUI\n\n" + template[template.index("Licenses\n--------"):]
                output = legal / "GPUI-NOTICES.txt"
            config_file = Path(tmp) / "linux.toml"
            config_file.write_text(config)
            template_file = Path(tmp) / "linux.hbs"
            template_file.write_text(template)
            result = subprocess.run([
                "cargo-about", "generate", "--frozen", "--fail", "--target", "x86_64-unknown-linux-gnu",
                "-m", ROOT / f"apps/bluefin-{name}/Cargo.toml", "-c", config_file,
                "-o", output, template_file,
            ], stderr=subprocess.PIPE, text=True)
            if result.returncode or result.stderr.strip():
                raise SystemExit(f"Review {name} license generation before shipping\n{result.stderr}")


if __name__ == "__main__":
    import sys

    generate(Path(sys.argv[1]).resolve())
