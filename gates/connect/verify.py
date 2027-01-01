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
          GRANT.parent / 'framing.rs', GRANT.parent / 'library_forward.rs', GRANT.parent / 'account/mesh_proxy.rs',
          GRANT.parent / 'personal_screen.rs', GRANT.parent / 'membership.rs', GRANT.parent / 'membership_consent.rs', GRANT.parent / 'device_link_journal.rs',
          GRANT.parent / 'account/authority.rs', GRANT.parent / 'account/authority/operation.rs',
          GRANT.parent / 'account/authority/ledger.rs', GRANT.parent / 'account/mesh_connection.rs',
          GRANT.parent / 'account/authority/recovery.rs', GRANT.parent / 'account/authority/personal_bootstrap.rs',
          GRANT.parent / 'account/vault.rs', ROOT / 'apps/bluefin-universal/src/desktop_credential_store.rs',
          ROOT / 'apps/bluefin-universal/src/desktop_account_vault.rs', ROOT / 'apps/bluefin-universal/src/desktop_device_vault.rs',
          GRANT.parent / 'library_link.rs', GRANT.parent / 'library_link_runtime.rs',
          GRANT.parent / 'update_host.rs', GRANT.parent / 'approval_request.rs',
          ROOT / 'apps/bluefin-gpui/site/check-release.py',
          ROOT / 'apps/bluefin-gpui/site/vault.js', ROOT / 'apps/bluefin-gpui/site/boot.js',
          ROOT / 'apps/bluefin-gpui/src/browser.rs', ROOT / 'apps/bluefin-gpui/src/settings.rs',
          ROOT / 'apps/bluefin-universal/src/mesh_library_links.rs',
          ROOT / 'apps/bluefin-universal/src/mesh.rs', ROOT / 'apps/bluefin-universal/src/web_device_links.rs',
          HERE / 'authority.in', HERE / 'Connect.tla', HERE / 'Connect.cfg', HERE / 'Membership.tla', HERE / 'Membership.cfg',
          HERE / 'Enrollment.tla', HERE / 'Enrollment.cfg',
          HERE / 'Receiver.tla', HERE / 'Receiver.cfg', HERE / 'verify.py', forge.HERE / 'verify.py', forge.HERE / 'tools.sha256')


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
                           dict(kind='kani', harnesses=dict(bounded_session=3, exact_service_and_lifetime=6, exact_trust=5, pinned_library=3, receiver_activation=3, receiver_rotation=3, receiver_scope=3)),
                           binding, name='bluefin-connect')
        for before, after, reason in [
            ('mesh && !compatibility', 'mesh', 'signed listener by default'),
            ('!provisioned && !adopted', '!provisioned', 'no compatibility after adoption'),
            ('!provisioned && !adopted', '!adopted', 'no standalone after adoption'),
            ('sequence >= prior', 'true', 'no extended lease or stale head'),
            ('next.1 <= old.1', 'true', 'no extended lease or stale head'),
            ('start_ms <= now_ms', 'true', 'bounded session interval'),
            ('end_ms - start_ms <= SESSION_MS', 'true', 'bounded session interval'),
            ('generation == expected', 'true', 'current issuer and unambiguous session'),
            ('shared == folder.is_some()', 'true', 'current issuer and unambiguous session'),
            ('self.0 == folder', 'self.0.is_some() == folder.is_some()', 'exact library viewer'),
            ('!requests && !storage', '!requests', 'pinned read-only library'),
            ('self.folder == observed.folder', 'true', 'pinned read-only library'),
            ('self.viewer == observed.viewer', 'true', 'pinned read-only library'),
            ('self.library == observed.library', 'true', 'pinned read-only library'),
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
        for filename in ('Membership.tla', 'Membership.cfg'):
            shutil.copyfile(HERE / filename, t / filename)
        cmd[-2:] = ['Membership.cfg', 'Membership.tla']
        membership = forge.prove(t, tools['forge'], cmd,
                                 ['Membership.cfg', 'Membership.tla', 'tla2tools.jar'],
                                 dict(kind='tlc', states=5696), binding, name='bluefin-membership')
        for before, after in [(r'p \in queued /\ p[1] = head', r'p \in queued'),
                              ('/\\ Quorum(c)', '/\\ TRUE'),
                              ('<<head,t,c>> \\in votes', '<<0,t,c>> \\in votes'),
                              ("replacement' = c /\\ head' = head + 1 /\\ active' = {}",
                               "replacement' = c /\\ head' = head + 1 /\\ UNCHANGED active")]:
            forge.reject(t, cmd, 'Membership.tla', before, after, 'Invariant Current is violated', 12)
        for filename in ('Receiver.tla', 'Receiver.cfg'):
            shutil.copyfile(HERE / filename, t / filename)
        cmd[-2:] = ['Receiver.cfg', 'Receiver.tla']
        receiver = forge.prove(t, tools['forge'], cmd,
                               ['Receiver.cfg', 'Receiver.tla', 'tla2tools.jar'],
                               dict(kind='tlc', states=1616), binding, name='bluefin-receiver')
        for before, after in [(r'image=pin /\ ready', r'TRUE /\ ready'),
                              ('staged=pending', 'db=pending'),
                              (r"live'=live \cap Rights(i)", "live'=live"),
                              (r'g \in Rights(image)', r'g \in All'),
                              (r'age<2 /\ live', r'age<=2 /\ live'),
                              ("consent'=TRUE", "consent'=FALSE"),
                              ('i<=tip', 'TRUE')]:
            forge.reject(t, cmd, 'Receiver.tla', before, after, 'Invariant Safe is violated', 12)
        forge.reject(t, cmd, 'Receiver.tla', r'Rights(i) \subseteq Rights(pin)',
                     'Cardinality(Rights(i)) <= Cardinality(Rights(pin))',
                     'Action property Narrows is violated', 13)
        for filename in ('Enrollment.tla', 'Enrollment.cfg'):
            shutil.copyfile(HERE / filename, t / filename)
        cmd[-2:] = ['Enrollment.cfg', 'Enrollment.tla']
        enrollment = forge.prove(t, tools['forge'], cmd,
                                 ['Enrollment.cfg', 'Enrollment.tla', 'tla2tools.jar'],
                                 dict(kind='tlc', states=84), binding, name='bluefin-enrollment')
        for before, after, invariant in [
            (r's \in {"root","admin"}', 'TRUE', 'Explicit'),
            (r's="root" \/ r#"admin"', 'TRUE', 'Explicit'),
            ("role'=r", "role'=\"admin\"", 'Explicit'),
            (r'known \cup LocalCopy', r'known \cup LocalCopy \cup {"credential"}', 'Custody'),
            (r'd[1]="member" /\ i[1]="member"', 'TRUE', 'Bound'),
            ('d[2]=c', 'TRUE', 'Bound'),
            ('i[2]=c', 'TRUE', 'Bound'),
        ]:
            forge.reject(t, cmd, 'Enrollment.tla', before, after,
                         f'Invariant {invariant} is violated', 12)
    forge.require(snapshot() == sources and forge.check_tools() == tools, 'Inputs changed')
    if archive:
        forge.require(archive_hash == forge.digest(archive.read_bytes()), 'Source archive changed')
    with out.open('x') as f:
        json.dump(dict(sources=sources, source_archive_sha256=archive_hash,
                       proofs=[kani, tlc, membership, receiver, enrollment]), f, indent=2)
    print("Bluefin CI SHA-256 connect", forge.digest(out.read_bytes()))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--source-archive', type=Path)
    os.umask(0o077)
    args = parser.parse_args()
    run(args.out.resolve(), args.source_archive)
