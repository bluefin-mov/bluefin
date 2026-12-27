"""Collect the Rust toolchain and locked crate notices for a desktop build."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess


def collect(project, triple, destination):
    manifest = Path(__file__).resolve().parent.parent / project / 'Cargo.toml'
    metadata = json.loads(subprocess.check_output([
        'cargo', 'metadata', '--locked', '--format-version', '1',
        '--manifest-path', manifest, '--filter-platform', triple,
    ]))
    for package in metadata['packages']:
        if package['id'] in metadata['workspace_members']:
            continue
        root = Path(package['manifest_path']).parent
        texts = [path for path in root.iterdir() if path.is_file() and
                 path.name.lower().startswith(('license', 'copyright', 'copying', 'notice'))]
        if not texts:
            raise ValueError(f"Review missing notice for {package['name']}")
        folder = destination / f"{package['name']}-{package['version']}"
        folder.mkdir(parents=True, exist_ok=True)
        for text in texts:
            shutil.copyfile(text, folder / text.name)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('triple')
    parser.add_argument('out', type=Path)
    parser.add_argument('--wayland', action='store_true')
    parser.add_argument('--zig-root', type=Path)
    args = parser.parse_args()
    args.out.mkdir(parents=True)
    sysroot = Path(subprocess.check_output(['rustc', '--print', 'sysroot'], text=True).strip())
    shutil.copyfile(sysroot / 'share/doc/rust/COPYRIGHT-library.html',
                    args.out / 'Rust-library-notices.html')
    collect('host', args.triple, args.out)
    if args.wayland:
        collect('wayland', args.triple, args.out)
    if args.zig_root:
        libc = 'mingw/COPYING' if 'windows' in args.triple else 'glibc/LICENSES'
        for file in ('LICENSE', 'lib/libunwind/LICENSE.TXT', 'lib/libc/' + libc):
            dest = args.out / 'ziglang' / file
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(args.zig_root / file, dest)


if __name__ == '__main__':
    main()
