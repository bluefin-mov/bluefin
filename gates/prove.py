"""Run the release proofs and bind their receipts to one set of reviewed inputs."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent
CLIENTS = ("playback", "music", "remote", "screen", "games", "game-controllers", "connect")
SERVER = ("server-actions",)
CONNECT_MODELS = ("Connect", "Membership", "Receiver", "Enrollment")
# Require every backend expected for this suite, even if a child returns
# successfully after writing only the first of its receipts.
BACKENDS = {
    "playback": ("kani", "verus", "tlc"),
    "music": ("kani", "verus"),
    "remote": ("kani", "verus"),
    "screen": ("kani",),
    "games": ("kani",),
    "server-actions": ("kani",),
    "game-controllers": ("kani",),
    "connect": ("kani",) + ("tlc",) * len(CONNECT_MODELS),
}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def fingerprint(obj):
    return sha(json.dumps(obj, ensure_ascii=False, separators=(',', ':')).encode())


def check(ok, reason):
    if not ok:
        raise ValueError(reason)


def digest(path):
    check(path.is_file() and not path.is_symlink(), f"Expected regular file {path}")
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def verify_receipt(name, data, archive_hash):
    sources = data['sources']
    check(sources and data['proofs'], f'Empty {name} receipt')
    check(f'gates/{name}/verify.py' in sources, f'Missing {name} verifier input')
    check(data.get('source_archive_sha256') == archive_hash, f'{name} archive mismatch')
    for rel, expected in sources.items():
        path = ROOT / rel
        check(ROOT in path.parents and path.resolve() == path and not Path(rel).is_absolute(),
              f'Invalid {name} input path')
        check(digest(path) == expected, f'{name} input changed: {rel}')
    # Each pinned Forge proof includes the digest of the source map as an input.
    binding = sha(fingerprint(sources).encode())
    for proof in data['proofs']:
        contract = proof['contract']
        check(contract['inputs']['source.sha256'] == binding, f'{name} source binding mismatch')
        check(proof['receipt']['contract_sha256'] == fingerprint(contract),
              f'{name} contract mismatch')
    obligations = [p['contract']['obligation'] for p in data['proofs']]
    check(tuple(o['kind'] for o in obligations) == BACKENDS[name],
          f'Incomplete or unexpected {name} proof set')
    if name == 'connect':
        # Check model identity separately. Backend counts alone allow replay.
        for proof, model in zip(data['proofs'][1:], CONNECT_MODELS, strict=True):
            files = proof['contract']['inputs']
            model_files = {key for key in files if key.endswith(('.tla', '.cfg'))}
            check(model_files == {f'{model}.tla', f'{model}.cfg'},
                  f'Missing or ambiguous {model} model proof')
    return obligations


def run(out, archive=None):
    out = out.resolve()
    check(ROOT != out and ROOT not in out.parents, 'Use a private directory outside the checkout')
    out.mkdir(mode=0o700, parents=True, exist_ok=True)
    gates = CLIENTS if archive else CLIENTS + SERVER
    target = out / 'proofs.json'
    paths = {name: out / (name + '-proofs.json') for name in gates}
    check(not any(os.path.lexists(p) for p in (*paths.values(), target)), 'Use fresh receipt paths')
    drivers = {name: ROOT / 'gates' / name / 'verify.py' for name in gates}
    pins = {name: digest(driver) for name, driver in drivers.items()}
    script = digest(Path(__file__))
    archive_hash = digest(archive) if archive else None
    results = {}
    for name, path in paths.items():
        print(f'Verifying {name}', flush=True)
        command = [sys.executable, '-B', str(drivers[name]), '--out', str(path)]
        if archive:
            command += ['--source-archive', str(archive)]
        subprocess.run(command, cwd=ROOT, check=True)
        raw = path.read_bytes()
        report = json.loads(raw)
        obligations = verify_receipt(name, report, archive_hash)
        results[name] = dict(receipt_sha256=sha(raw), obligations=obligations,
                             driver_sha256=pins[name])
    # No earlier success survives replacement of its covered sources or receipt
    # while a later tool is running.
    for name, path in paths.items():
        check(digest(drivers[name]) == pins[name], f'{name} verifier changed')
        raw = path.read_bytes()
        check(sha(raw) == results[name]['receipt_sha256'], f'{name} receipt changed')
        verify_receipt(name, json.loads(raw), archive_hash)
    check(digest(Path(__file__)) == script, 'Coordinator changed')
    if archive:
        check(digest(archive) == archive_hash, 'Source archive changed')
    with target.open('x') as file:
        json.dump(dict(scope='web' if archive else 'checkout', runner_sha256=script,
                       source_archive_sha256=archive_hash, gates=results), file, indent=2)
        file.write('\n')
    print(f'Verified {len(gates)} proof suites in {target}')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', required=True, type=Path, help='Directory for fresh receipts')
    parser.add_argument('--source-archive', type=Path, help='Verify client proofs against the web source')
    args = parser.parse_args()
    os.umask(0o077)
    run(args.out, args.source_archive.absolute() if args.source_archive else None)
