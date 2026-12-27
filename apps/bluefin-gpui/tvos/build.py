"""Build the shared Bluefin view as a UIKit/Metal static library for tvOS."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import urllib.request

HERE = Path(__file__).resolve().parent
APP = HERE.parent
ARCHIVES = {
    'gpui': '92c8921628e3982138048a3f759d156040a440ca299c99977a8472e4c311035c',
    'gpui_platform_ios': '68f752d40996a598e51779e512495de347f1e7320c496da2e203b7fc663e5bfd',
    'gpui_platform_apple': '40c66e5c761edd470af0006b280667165bc660767e4baf1f426eed6315ee7c52',
    'zed-font-kit': '45d338313a83b800bcf8a90080799024d0dcab5785127b2f2c28e5863c908c74',
}


def sources(work):
    # Keep Cargo registry sources immutable. Verify each independent archive
    # before extracting and patching a private copy.
    for name, checksum in ARCHIVES.items():
        filename = f'{name}-0.3.0.crate'
        cache = Path(os.environ.get('CARGO_HOME', Path.home() / '.cargo')) / 'registry/cache'
        archive = next(cache.glob('*/' + filename), None)
        if archive is None:
            archive = work / filename
            urllib.request.urlretrieve(f'https://static.crates.io/crates/{name}/{filename}', archive)
        if hashlib.sha256(archive.read_bytes()).hexdigest() != checksum:
            raise ValueError(f'Unexpected contents of {filename}')
        with tarfile.open(archive) as crate:
            crate.extractall(work, filter='data')
    for patch in ('platform.patch', 'display.patch', 'focus.patch'):
        subprocess.run(['patch', '-p1', '-i', str(HERE / patch)], cwd=work, check=True)
    (work / 'gpui-0.3.0').rename(work / 'gpui-tvos')
    (work / 'gpui').symlink_to('gpui-tvos')


def stage(work):
    # The staging manifest selects the native platform without forcing mobile
    # dependencies or build-std on other Cargo workspaces.
    project = work / 'src/apps/bluefin-gpui'
    project.mkdir(parents=True)
    for name in ('src', 'assets', '../bluefin-universal', '../bluefin-apple', '../../crates',
                 '../../vendor', '../../Cargo.toml'):
        (project / name).symlink_to((APP / name).resolve())
    manifest = (APP / 'Cargo.toml').read_text()
    lines = []
    desktop_profile = False
    for line in manifest.splitlines():
        # tvOS has no local cartridge picker or desktop audio backend.
        if line.startswith("["):
            desktop_profile = line in ("[profile.dev.package.tetanes-core]", "[profile.dev.package.vibe-emu-core]")
        if desktop_profile or line.startswith(("tetanes-core = ", "vibe-emu-core = ")) or '"desktop-remote"' in line:
            continue
        # The tvOS crate uses GPUI 0.3 and has no browser or Linux patches.
        if line.startswith(('mhr-gpui = ', 'mhr-gpui-web = ', 'mhr-gpui-wgpu = ')):
            continue
        if line.startswith('gpui_platform = '):
            line = 'gpui_platform_ios = { path = "../../../gpui_platform_ios-0.3.0", features = ["runtime_shaders"] }'
        if line.startswith('gpui = '):
            line = 'gpui = { version = "=0.3.0", default-features = false }'
        if line == '[patch.crates-io]':
            lines += [line, 'gpui = { path = "../../../gpui-tvos" }',
                      'gpui_platform_apple = { path = "../../../gpui_platform_apple-0.3.0" }',
                      'zed-font-kit = { path = "../../../zed-font-kit-0.3.0" }']
            continue
        lines.append(line.replace('"cdylib"', '"staticlib"')
                     .replace('"gpui_platform/bench-support",', '')
                     .replace('target_os="macos"', 'target_os="tvos"'))
    (project / 'Cargo.toml').write_text('\n'.join(lines) + '\n')
    shutil.copyfile(HERE / 'Cargo.lock', project / 'Cargo.lock')
    return project


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--target', choices=['aarch64-apple-tvos', 'aarch64-apple-tvos-sim'], required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--release', action='store_true',
                        help='Optimize the renderer and image decoders for device builds')
    args = parser.parse_args()
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out) as folder:
        work = Path(folder)
        sources(work)
        project = stage(work)
        subprocess.run(['cargo', '+1.101.0', 'build', '--locked', '--lib', '--target',
                        args.target, '-Zbuild-std=std,panic_abort',
                        *(['--release'] if args.release else [])], check=True, cwd=project,
                       env=dict(os.environ, CARGO_TARGET_DIR=str(out), RUSTC_BOOTSTRAP='1',
                                CARGO_PROFILE_DEV_DEBUG='0', TVOS_DEPLOYMENT_TARGET='16.0'))
        print(out / args.target / ('release' if args.release else 'debug') / 'libbluefin_gpui.a')
