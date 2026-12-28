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
TRUST = GRANT.with_name('trust.rs')
INPUTS = (GRANT, TRUST, GRANT.parent / 'native/identity.rs', GRANT.parent / 'native/manifest.rs',
          GRANT.parent / 'native/updates.rs', GRANT.parent / 'native/review.rs',
          GRANT.parent / 'native/tls.rs', GRANT.parent / 'transport.rs', GRANT.parent / 'watch.rs',
          GRANT.parent / 'account/authority.rs', GRANT.parent / 'account/authority/operation.rs',
          GRANT.parent / 'account/authority/ledger.rs', GRANT.parent / 'account/mesh_connection.rs',
          GRANT.parent / 'library_link.rs', GRANT.parent / 'library_link_runtime.rs',
          GRANT.parent / 'update_host.rs', GRANT.parent / 'approval_request.rs',
          ROOT / 'apps/bluefin-gpui/site/check-release.py',
          ROOT / 'apps/bluefin-universal/src/mesh_library_links.rs',
          ROOT / 'apps/bluefin-universal/src/mesh.rs',
          HERE / 'authority.in', HERE / 'Connect.tla', HERE / 'Connect.cfg',
          HERE / 'verify.py', forge.HERE / 'verify.py', forge.HERE / 'tools.sha256')


def snapshot():
    return {str(p.relative_to(ROOT)): forge.digest(p.read_bytes()) for p in sorted(INPUTS)}


def run(out, archive=None):
    forge.require(ROOT not in out.parents and not out.exists(), 'Use a fresh external receipt')
    sources = snapshot()
    archive_hash = forge.digest(archive.read_bytes()) if archive else None
    if archive:
        forge.verify_archive(archive, sources)
    binding = forge.fingerprint(sources)
    tools = forge.check_tools()
    with TemporaryDirectory(dir=out.parent) as directory:
        base = Path(directory)
        os.environ['TMPDIR'] = directory
        os.environ['RUSTFLAGS'] = '--edition=2024'
        k = base / 'kani'
        k.mkdir()
        shutil.copyfile(GRANT, k / GRANT.name)
        shutil.copyfile(TRUST, k / TRUST.name)
        shutil.copyfile(HERE / 'authority.in', k / 'lib.rs')
        cmd = [tools['kani-driver'], 'lib.rs', '--solver', 'cadical']
        kani = forge.prove(k, tools['forge'], cmd, [GRANT.name, TRUST.name, 'lib.rs'],
                           dict(kind='kani', harnesses=dict(exact_service_and_lifetime=6, exact_trust=5)),
                           binding, name='bluefin-connect')
        for before, after, reason in [
            ('g.scope == scope', 'true', 'exact action and resource'),
            ('now_ms < g.expires_ms', 'now_ms <= g.expires_ms', 'half-open lifetime'),
            ('|| peer.account == owner.account', '|| true', 'account boundary'),
            ('|| peer == owner', '|| true', 'ownership is never delegated'),
            ('|| peer.endpoint != owner.endpoint', '|| true', 'enrollment requires another key'),
        ]:
            forge.reject(k, cmd, GRANT.name, before, after, f'Failed Checks: "{reason}"', 1)
        for before, after, reason in [
            ('classical && post_quantum', 'classical', 'both signatures required'),
            ('classical && post_quantum', 'post_quantum', 'both signatures required'),
            ('build > installed', 'build >= installed', 'release rollback'),
            ('now_ms - issued_ms < 120_000', 'now_ms - issued_ms <= 120_000', 'review lifetime'),
            ('now < expires', 'now <= expires', 'release validity'),
        ]:
            forge.reject(k, cmd, TRUST.name, before, after, f'Failed Checks: "{reason}"', 1)
        t = base / 'tlc'
        t.mkdir()
        for filename in ('Connect.tla', 'Connect.cfg'):
            shutil.copyfile(HERE / filename, t / filename)
        shutil.copyfile(tools['tla2tools.jar'], t / 'tla2tools.jar')
        cmd = [tools['java'], '-cp', 'tla2tools.jar', 'tlc2.TLC', '-workers', '1',
               '-cleanup', '-metadir', 'meta', '-config', 'Connect.cfg', 'Connect.tla']
        tlc = forge.prove(t, tools['forge'], cmd, ['Connect.cfg', 'Connect.tla', 'tla2tools.jar'],
                          dict(kind='tlc', states=7056), binding, name='bluefin-connect')
        for before, after in [(r'Share(x) == /\ x \in Libraries', r'Share(x) == /\ x \in All'),
                              (r'approved /\ ~paired', '~paired'),
                              (r'/\ p[1] = epoch[p[2]] /\ p[2] \in rights' + '\n', '\n')]:
            forge.reject(t, cmd, 'Connect.tla', before, after, 'Invariant Safe is violated', 12)
        forge.reject(t, cmd, 'Connect.tla', r"live' = {p \in live : p[2] # x}",
                     "live' = {}", 'Action property Independent is violated', 13)
    forge.require(snapshot() == sources and forge.check_tools() == tools, 'Inputs changed')
    if archive:
        forge.require(archive_hash == forge.digest(archive.read_bytes()), 'Source archive changed')
    with out.open('x') as f:
        json.dump(dict(sources=sources, source_archive_sha256=archive_hash,
                       proofs=[kani, tlc]), f, indent=2)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--source-archive', type=Path)
    os.umask(0o077)
    args = parser.parse_args()
    run(args.out.resolve(), args.source_archive)
