"""Bind controller proof obligations to the shipped Connect implementation."""
import argparse
import json
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE.parent))
from playback import verify as forge

CORE = ROOT / 'apps/bluefin-universal/src/connect/controller.rs'
HARNESS = HERE.parent / 'games/controller.rs'
INPUTS = [CORE, HARNESS, Path(__file__).resolve(), HERE.parent / 'playback/verify.py',
          HERE.parent / 'playback/tools.sha256']
COVERS = {
    'a_received_chunk_never_overflows_or_crosses_the_declared_size': 2,
    'controller_authority_expires': 2,
    'pause_revokes_pending_input': 1,
    'ports_have_unique_owners': 2,
    'only_an_authorized_compatible_worker_can_execute': 2,
    'revoked_save_writer_cannot_commit_or_restart': 2,
}
FAULTS = [
    ('only_an_authorized_compatible_worker_can_execute', '|| !self.granted', '|| false', 'a worker must be authorized'),
    ('revoked_save_writer_cannot_commit_or_restart', 'self.revoked = true;', 'self.revoked = false;', 'a revoked writer cannot start again'),
    ('controller_authority_expires', '1..=32767', '0..=32767', 'a duplicate cannot extend a hold'),
    ('pause_revokes_pending_input', 'if !paused {', 'if true {', 'paused input stays revoked'),
    ('a_received_chunk_never_overflows_or_crosses_the_declared_size', 'len <= 2047',
     'len <= 2048', 'payload fits the transport frame'),
]


def snapshot():
    return {str(path.relative_to(ROOT)): forge.digest(path.read_bytes()) for path in sorted(INPUTS)}


def run(out, archive):
    forge.require(ROOT not in out.parents and not out.exists(), 'Use a fresh external receipt')
    sources = snapshot()
    tools = forge.check_tools()
    report = dict(sources=sources, counterexamples=[], proofs=[])
    if archive:
        report['source_archive_sha256'] = forge.digest(archive.read_bytes())
        forge.verify_archive(archive, sources)
    with TemporaryDirectory(dir=out.parent) as temporary:
        folder = Path(temporary) / 'proof'
        folder.mkdir()
        binding = '#[path = "../../apps/bluefin-universal/src/connect/controller.rs"]'
        checks = HARNESS.read_text()
        forge.require(checks.count(binding) == 1, 'Review the controller module binding')
        (folder / 'lib.rs').write_text(checks.replace(binding, ''))
        (folder / 'protocol.rs').write_bytes(CORE.read_bytes())
        forge.require(forge.digest((folder / 'protocol.rs').read_bytes()) ==
                      sources[str(CORE.relative_to(ROOT))], 'Controller changed during staging')
        os.environ['RUSTFLAGS'] = '--edition=2024'
        command = [tools['kani-driver'], 'lib.rs', '--solver', 'cadical']
        report['proofs'].append(forge.prove(
            folder, tools['forge'], command, ['lib.rs', 'protocol.rs'],
            dict(kind='kani', harnesses=dict(sorted(COVERS.items()))), forge.fingerprint(sources),
            name='bluefin-game-controllers'))
        for name, before, after, reason in FAULTS:
            forge.reject(folder, command + ['--harness', name], 'protocol.rs', before, after,
                         'Failed Checks: "' + reason + '"', 1)
            report['counterexamples'].append(name)
    forge.require(snapshot() == sources and forge.check_tools() == tools, 'Proof inputs changed')
    if archive:
        forge.require(report['source_archive_sha256'] == forge.digest(archive.read_bytes()),
                      'Archive changed')
    with out.open('x') as destination:
        json.dump(report, destination, indent=2)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--source-archive', type=Path)
    args = parser.parse_args()
    run(args.out.resolve(), args.source_archive)
