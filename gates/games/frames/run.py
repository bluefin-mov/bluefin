"""Measure original sample games without touching a real player profile."""
import argparse
import os
from pathlib import Path
from shutil import copyfile
import subprocess
import tomllib

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
APP = ROOT / 'apps/bluefin-gpui'
GAMES = APP / 'src/games'
CRATES = ('smsgg-core', 'pce-core', 'smsgg-config', 'pce-config', 'jgenesis-common')


def dependencies(lock):
    return {(p['name'], p['version'], p['checksum'])
            for p in tomllib.loads(lock.read_text())['package'] if 'source' in p}


def run(work):
    if ROOT == work or ROOT in work.parents:
        raise ValueError('Use a fresh external directory')
    work.mkdir(mode=0o700, parents=True)
    src = work / 'src'
    src.mkdir()
    for path in (HERE / 'main.rs', GAMES / 'cartridge.rs', GAMES / 'samples/sega.rs',
                 GAMES / 'samples/hucard.rs'):
        copyfile(path, src / path.name)
    vendor = APP / 'vendor/jgenesis'
    (work / 'jgenesis').symlink_to(vendor, target_is_directory=True)
    spec = ('[workspace]\n[package]\nname="bluefin-frame-check"\nversion="0.1.0"\n'
            'edition="2024"\npublish=false\n[dependencies]\nbincode="2"\n')
    for name in CRATES:
        spec += f'{name} = {{ path = "jgenesis/{name}" }}\n'
    (work / 'Cargo.toml').write_text(spec)
    lock = work / 'Cargo.lock'
    copyfile(APP / 'Cargo.lock', lock)
    expected = dependencies(lock)
    env = {**os.environ, 'CARGO_TARGET_DIR': str(work / 'target')}
    subprocess.run(['cargo', 'metadata', '--offline', '--format-version', '1'], cwd=work,
                   stdout=subprocess.DEVNULL, env=env, check=True)
    if not dependencies(lock) <= expected:
        raise RuntimeError('Frame check diverged from the player lockfile')
    subprocess.run(['cargo', 'run', '--release', '--locked', '--offline'],
                   cwd=work, env=env, check=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('work', type=Path)
    run(parser.parse_args().work.resolve())
