"""Fail closed on mismatched Forge receipts, missing covers or a surviving fault."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
APP = ROOT / 'apps/bluefin-universal/src'
MESH = ROOT / 'crates/mesh-connect/src'
FILES = [APP / x for x in ('playback.rs', 'peer_audio.rs', 'service.rs', 'service/decision.rs',
                            'public_playback.rs')] + [
    MESH / 'storage_capacity.rs', MESH / 'resource_grant.rs', MESH / 'account/download_capacity.rs',
    *[HERE / x for x in ('verify.py', 'grant.in', 'span.in', 'Playback.tla', 'Playback.cfg', 'tools.sha256')],
]


def digest(data):
    return sha256(data).hexdigest()


def fingerprint(obj):
    return digest(json.dumps(obj, separators=(',', ':'), ensure_ascii=False).encode())


def sources():
    return {str(p.relative_to(ROOT)): digest(p.read_bytes()) for p in sorted(FILES)}


def require(value, reason):
    if not value:
        raise ValueError(reason)


def check_tools():
    found = {}
    for line in (HERE / 'tools.sha256').read_text().splitlines():
        name, expected = line.split()
        loc = os.environ.get('TLA2TOOLS_JAR') if name.endswith('.jar') else shutil.which(name)
        require(loc and digest(Path(loc).read_bytes()) == expected, f'Missing or unapproved {name}')
        found[name] = str(Path(loc).absolute())
    return found


def function(path, name):
    matches = re.findall(r'^(?:pub(?:\(crate\))? )?fn ' + name + r'\([^\n]*\{.*?^\}', path.read_text(), re.M | re.S)
    require(len(matches) == 1, 'Review the extraction for ' + name)
    return matches[0]


def prove(folder, tool, command, files, expected, source, *, name='bluefin-playback', timeout_seconds=360):
    # Forge hashes compact JSON in declaration order, with sorted map keys.
    (folder / "source.sha256").write_text(source)
    files.append("source.sha256")
    contract = dict(checker_sha256=digest(Path(command[0]).read_bytes()),
                    inputs={f: digest((folder / f).read_bytes()) for f in sorted(files)},
                    obligation=expected)
    step = dict(proof=contract, id='verify', argv=command, cwd=None, env={}, timeout_seconds=timeout_seconds)
    workflow = dict(schema='omnidia-forge-local-ci/v1', name=name,
                    workdir=str(folder), steps=[step])
    path = folder.parent / 'workflow.json'
    path.write_text(json.dumps(workflow))
    pin = fingerprint(workflow)
    result = subprocess.run([tool, '--ephemeral', 'ci', 'run', path, '--require-proof', pin],
                            cwd=folder, capture_output=True, text=True, timeout=timeout_seconds + 60)
    require(result.returncode == 0, result.stderr[-1800:] + result.stdout[-1000:])
    report = json.loads(result.stdout)
    receipt, = report['receipts']
    proof = receipt['proof']
    require(report['state'] == receipt['state'] == 'succeeded' and receipt['exit_code'] == 0
            and report['workflow'] == workflow and receipt['argv'] == command
            and receipt['step'] == 'verify' and Path(receipt['cwd']) == folder
            and report['definition_sha256'] == pin and proof['contract_sha256'] == fingerprint(contract)
            and all(re.fullmatch('[0-9a-f]{64}', proof[k + '_sha256']) for k in ('stdout', 'stderr')),
            'Missing or mismatched proof receipt')
    print('Verified', expected, flush=True)
    return dict(definition=pin, contract=contract, receipt=proof)


def reject(folder, command, file, before, after, message, code=None):
    path = folder / file
    good = path.read_text()
    require(good.count(before) == 1, 'Fault injection site changed')
    path.write_text(good.replace(before, after))
    try:
        p = subprocess.run(command, cwd=folder, capture_output=True, text=True, timeout=120)
        require(p.returncode != 0 and (code is None or p.returncode == code)
                and message in p.stderr + p.stdout, 'Missing counterexample for ' + before)
        print('Rejected fault in', file, before, flush=True)
    finally:
        path.write_text(good)


def verify_archive(archive, snapshot):
    # Match the published source without extracting untrusted archive names.
    # Proof tooling is kept outside the shipped client.
    pending = {'bluefin/' + name: expected for name, expected in snapshot.items()
               if not name.startswith('gates/')}
    names = set(pending)
    with tarfile.open(archive, 'r|gz') as bundle:
        for member in bundle:
            if member.name not in names:
                continue
            require(member.name in pending and member.isfile()
                    and member.size == (ROOT / member.name.removeprefix('bluefin/')).stat().st_size,
                    f'Duplicate or invalid proof input {member.name}')
            require(digest(bundle.extractfile(member).read()) == pending.pop(member.name),
                    f'Packaged source differs for {member.name}')
    require(not pending, f'Missing proof sources {sorted(pending)}')


def run():
    snapshot = sources()
    source = fingerprint(snapshot)
    tools = check_tools()
    results = []
    with TemporaryDirectory() as temp:
        root = Path(temp).resolve()
        def verify(folder, cmd, expected):
            files = [p.name for p in folder.iterdir()]
            results.append(prove(folder, tools['forge'], cmd, files, expected, source))

        k = root / 'kani'
        k.mkdir()
        shutil.copyfile(MESH / 'resource_grant.rs', k / 'resource_grant.rs')
        shutil.copyfile(APP / 'service/decision.rs', k / 'decision.rs')
        shutil.copyfile(MESH / 'storage_capacity.rs', k / 'storage_capacity.rs')
        parts = ['mod resource_grant;', 'mod storage_capacity;', 'mod decision;', function(APP / 'playback.rs', 'ticks'),
                 function(APP / 'playback.rs', 'relay_budget'),
                 function(APP / 'playback.rs', 'direct_video_budget'),
                 function(MESH / 'account/download_capacity.rs', 'fits_capacity'),
                 (HERE / 'grant.in').read_text()]
        (k / 'lib.rs').write_text('\n'.join(parts))
        os.environ['RUSTFLAGS'] = '--edition=2024'
        verify(k, [tools['kani-driver'], 'lib.rs', '--solver', 'cadical'],
               dict(kind='kani', harnesses=dict(disk_and_alias_limits=3, exact_admission=2, media_read_needs_current_owner_approval=2,
                                                 no_stale_completion=5, relay_ceiling=3, reserve_for_all_grants=2, ticks_fit_server=3)))

        v = root / 'verus'
        v.mkdir()
        spans = re.findall(r'\.filter\(\|\(a, b\)\| \*a < length && a <= b\)\s*'
                           r'\.map\(\|\(a, b\)\| (\(a, .*?, true\))\)', (APP / 'peer_audio.rs').read_text())
        expr, = spans
        (v / 'span.rs').write_text((HERE / 'span.in').read_text().replace('EXPR', expr))
        verus = [tools['verus'], '--crate-type', 'lib', 'span.rs']
        verify(v, verus, dict(kind='verus', verified=1))
        reject(v, verus, 'span.rs', 'b.min(length - 1) + 1', 'b.min(length - 1)', 'postcondition not satisfied')

        t = root / 'tlc'
        t.mkdir()
        for file in ('Playback.cfg', 'Playback.tla'):
            shutil.copyfile(HERE / file, t / file)
        shutil.copyfile(tools['tla2tools.jar'], t / 'tla2tools.jar')
        tlc = [tools['java'], '-cp', 'tla2tools.jar', 'tlc2.TLC', '-workers', '1', '-cleanup',
               '-metadir', 'meta', '-config', 'Playback.cfg', 'Playback.tla']
        verify(t, tlc, dict(kind='tlc', states=144))
        for guard, defect in [(r'/\ t = gen THEN', 'THEN'), ("room' = room", "room' = FALSE"),
                              (r'/\ free > 0', '')]:
            reject(t, tlc, 'Playback.tla', guard, defect, 'Invariant Safe is violated', 12)
    require(sources() == snapshot and check_tools() == tools, 'Inputs changed while proving')
    return dict(sources=snapshot, proofs=results)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True, help='New JSON receipt file outside the checkout')
    parser.add_argument('--source-archive', type=Path, help='Match proof inputs to a web release source.tar.gz')
    args = parser.parse_args()
    out = args.out.resolve()
    require(ROOT not in out.parents and not out.exists(), 'Expected a new external receipt file')
    proof = run()
    if args.source_archive:
        archive = args.source_archive
        before = digest(archive.read_bytes())
        verify_archive(archive, proof['sources'])
        require(digest(archive.read_bytes()) == before, 'Source archive changed during verification')
        proof['source_archive_sha256'] = before
    with out.open('x') as file:
        json.dump(proof, file, indent=2)
