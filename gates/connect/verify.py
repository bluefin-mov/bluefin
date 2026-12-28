"""Bind the actual Connect grant predicate and the concurrency model to Forge."""
import argparse
import json
import os
from pathlib import Path
import shutil
import sys
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.dont_write_bytecode = True
sys.path.insert(0, str(HERE.parent))
from playback import verify as forge

GRANT = ROOT / 'crates/mesh-connect/src/resource_grant.rs'
INPUTS = (GRANT, HERE / 'authority.in', HERE / 'Connect.tla', HERE / 'Connect.cfg',
          HERE / 'verify.py', forge.HERE / 'verify.py', forge.HERE / 'tools.sha256')


def snapshot():
    return {str(p.relative_to(ROOT)): forge.digest(p.read_bytes()) for p in sorted(INPUTS)}


def run(out):
    forge.require(ROOT not in out.parents and not out.exists(), 'Use a fresh external receipt')
    sources = snapshot()
    binding = forge.fingerprint(sources)
    tools = forge.check_tools()
    with TemporaryDirectory(dir=out.parent) as directory:
        base = Path(directory)
        os.environ['TMPDIR'] = directory
        os.environ['RUSTFLAGS'] = '--edition=2024'
        k = base / 'kani'
        k.mkdir()
        shutil.copyfile(GRANT, k / GRANT.name)
        shutil.copyfile(HERE / 'authority.in', k / 'lib.rs')
        cmd = [tools['kani-driver'], 'lib.rs', '--solver', 'cadical']
        kani = forge.prove(k, tools['forge'], cmd, [GRANT.name, 'lib.rs'],
                           dict(kind='kani', harnesses=dict(exact_service_and_lifetime=6)),
                           binding, name='bluefin-connect')
        for before, after, reason in [
            ('g.scope == scope', 'true', 'exact action and resource'),
            ('now_ms < g.expires_ms', 'now_ms <= g.expires_ms', 'half-open lifetime'),
            ('|| peer == owner', '|| true', 'ownership is never delegated'),
            ('|| peer.endpoint != owner.endpoint', '|| true', 'enrollment requires another key'),
        ]:
            forge.reject(k, cmd, GRANT.name, before, after, f'Failed Checks: "{reason}"', 1)
        t = base / 'tlc'
        t.mkdir()
        for filename in ('Connect.tla', 'Connect.cfg'):
            shutil.copyfile(HERE / filename, t / filename)
        shutil.copyfile(tools['tla2tools.jar'], t / 'tla2tools.jar')
        cmd = [tools['java'], '-cp', 'tla2tools.jar', 'tlc2.TLC', '-workers', '1',
               '-cleanup', '-metadir', 'meta', '-config', 'Connect.cfg', 'Connect.tla']
        tlc = forge.prove(t, tools['forge'], cmd, ['Connect.cfg', 'Connect.tla', 'tla2tools.jar'],
                          dict(kind='tlc', states=2984), binding, name='bluefin-connect')
        for before, after in [(r'x \in Libraries', r'x \in All'),
                              (r'approved /\ ~paired', '~paired'),
                              (r'/\ p[1] = epoch /\ p[2] \in rights' + '\n', '\n')]:
            forge.reject(t, cmd, 'Connect.tla', before, after, 'Invariant Safe is violated', 12)
    forge.require(snapshot() == sources and forge.check_tools() == tools, 'Inputs changed')
    with out.open('x') as f:
        json.dump(dict(sources=sources, proofs=[kani, tlc]), f, indent=2)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    os.umask(0o077)
    run(parser.parse_args().out.resolve())
