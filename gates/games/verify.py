"""Prove current-session admission for asynchronous game-library mutations."""
import argparse
import json
import os
from pathlib import Path
import re
import sys
from tempfile import TemporaryDirectory

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE.parent))
from playback import verify as forge

GAME = ROOT / 'apps/bluefin-gpui/src/games'
PRODUCTION = [GAME / name for name in ('resources.rs', 'mod.rs', 'import.rs', 'network.rs', 'source_sync.rs')] + [GAME.parent / 'lib.rs']
FILES = PRODUCTION + [HERE / name for name in ('verify.py', 'actions.in', 'budgets.in')] + [
    HERE.parent / 'playback/verify.py', HERE.parent / 'playback/tools.sha256']
COVERS = {'resources::' + name: count for name, count in sorted(dict(
    source_read_needs_current_grant=5, authorization_is_current=4, completion_is_consumed=1,
    superseded_action_is_rejected=1, revoked_session_cannot_return=1,
    counter_exhaustion_cannot_reuse_ticket=1, idle_tracks_pending_work=2, every_gate_transition_preserves_ownership=8).items())}
FAULTS = (
    ('source_read_needs_current_grant', '&& browsing && permitted', '&& browsing', 'automatic reads require current grant and owner'),
    ('source_read_needs_current_grant', '&& browsing && permitted', '&& permitted', 'automatic reads require current grant and owner'),
    ('every_gate_transition_preserves_ownership', 'self.pending = None;\n        self.active = true;', 'self.active = true;', 'pending ownership follows the transition'),
    ('every_gate_transition_preserves_ownership', 'self.serial = serial;', 'self.serial = self.serial;', 'serial changes only on successful admission'),
    ('authorization_is_current', '!self.active || !authorized', '!self.active', 'completion requires current authority'),
    ('completion_is_consumed', 'self.pending = None;\n        true', 'true', 'completion cannot repeat'),
    ('superseded_action_is_rejected', 'self.pending != Some(ticket)', 'false', 'old action cannot complete'),
    ('response_chunk_stays_bounded', 'chunk > limit - used', 'false', 'response length stays within limit'),
    ('native_source_budget_step', 'remaining.min(per_item)', 'per_item', 'source budget cannot underflow'),
    ('native_source_count_step', 'source_count > 128', 'false', 'source count cannot exceed manifest'),
    ('revoked_session_cannot_return', 'self.active = false;\n        self.pending = None;', 'self.active = true;', 'revocation removes pending action'),
)

def inputs():
    return {str(p.relative_to(ROOT)): p.read_bytes() for p in FILES}

def callers(snapshot):
    """Require real callers. This is structural evidence, not a refinement proof."""
    model = snapshot[str((GAME / 'mod.rs').relative_to(ROOT))].decode()
    sync = snapshot[str((GAME / 'source_sync.rs').relative_to(ROOT))].decode()
    importer = snapshot[str((GAME / 'import.rs').relative_to(ROOT))].decode()
    app = snapshot[str((GAME.parent / 'lib.rs').relative_to(ROOT))].decode()
    for pattern, source in ((r'mod resources;', model),
                            (r'\.access\.finish_read\(ticket, browsing, read\)', sync),
                            (r'bookmarks\.automatic\.contains\(url\)', sync), (r'access:\s*resources::Gate', model),
                            (r'\.access\.begin\(', importer), (r'\.access\.complete\(', importer),
                            (r'\.access\.revoke\(', model),
                            (r'\.access\.activate\(', model),
                            (r'self\.games\.release_controller\(\);', app),
                            (r'if shelf == Shelf::Games\s*\{\s*self\.games\.enter_library\(\);', app)):
        forge.require(re.search(pattern, source), 'Missing game lifecycle call ' + pattern)

def budget_harness(snapshot):
    source = snapshot[str((GAME / 'network.rs').relative_to(ROOT))].decode()
    guard = re.findall(r'if (chunk\.len\(\) > limit - bytes\.len\(\))\s*\{\s*return Err\(SIZE\);', source)
    select = re.findall(r'read\(&client, entry\.url, (remaining\.min\(entry\.limit\))\)', source)
    count = re.findall(r'\|\| (games\.len\(\) > 128)', source)
    total = re.findall(r'const LIMIT: usize = (64 \* 1024 \* 1024);', source)
    forge.require(all(len(x) == 1 for x in (guard, select, count, total)), 'Native source arithmetic changed')
    forge.require('remaining -= bytes.len();' in source, 'Source budget decrement changed')
    template = snapshot[str((HERE / 'budgets.in').relative_to(ROOT))].decode()
    return (template.replace('CHUNK_GUARD', guard[0].replace('chunk.len()', 'chunk').replace('bytes.len()', 'used'))
            .replace('SELECT_LIMIT', select[0].replace('entry.limit', 'per_item'))
            .replace('COUNT_REJECT', count[0].replace('games.len()', 'source_count'))
            .replace('TOTAL_LIMIT', total[0]))

def run(out, archive=None):
    before = inputs()
    callers(before)
    sources = {name: forge.digest(value) for name, value in sorted(before.items())}
    tools = forge.check_tools()
    report = dict(sources=sources, proofs=[], counterexamples=[],
                  coverage='Entire production Gate implementation with symbolic u64 serial and authorization flags',
                  limits=['Caller wiring is structurally checked, not formally refined.',
                          'Authorization inputs must represent the current source permission.',
                          'No proof of external emulator, filesystem, network, codec or GPU behavior.',
                          'Gate prevents obsolete mutations. It does not cancel work or release external handles.'])
    if archive:
        report['source_archive_sha256'] = forge.digest(archive.read_bytes())
        forge.verify_archive(archive, sources)
    with TemporaryDirectory(dir=out.parent) as temporary:
        folder = Path(temporary)
        # Preserve the module's real visibility and exact source bytes.
        code = before[str((GAME / 'resources.rs').relative_to(ROOT))].decode()
        harness = before[str((HERE / 'actions.in').relative_to(ROOT))].decode()
        (folder / 'lib.rs').write_text('mod resources {\n' + code + '\n' + harness + '\n}\n' + budget_harness(before))
        os.environ['RUSTFLAGS'] = '--edition=2024'
        command = [tools['kani-driver'], 'lib.rs', '--solver', 'cadical']
        report['proofs'].append(forge.prove(folder, tools['forge'], command, ['lib.rs'],
                                          dict(kind='kani', harnesses=dict(sorted({**COVERS, 'response_chunk_stays_bounded': 2, 'native_source_budget_step': 3, 'native_source_count_step': 2}.items()))),
                                          forge.fingerprint(sources)))
        for name, before_text, after, reason in FAULTS:
            # The authority guard intentionally exists in both admission and completion.
            # Change the completion occurrence only, maintaining a valid Rust program.
            source = (folder / 'lib.rs').read_text()
            if source.count(before_text) > 1:
                index = source.index(before_text, source.index('fn complete('))
                alternate = source[:index] + source[index:].replace(before_text, after, 1)
                marker = source[source.index('fn complete('):]
                replacement = alternate[alternate.index('fn complete('):]
            else:
                marker, replacement = before_text, after
            forge.reject(folder, command + ['--harness', name], 'lib.rs', marker, replacement,
                         'Failed Checks: "' + reason + '"', 1)
            report['counterexamples'].append(name)
    forge.require(inputs() == before and forge.check_tools() == tools, 'Game proof inputs changed while verifying')
    if archive:
        forge.require(report['source_archive_sha256'] == forge.digest(archive.read_bytes()), 'Archive changed')
    with out.open('x') as destination:
        json.dump(report, destination, indent=2)

if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--source-archive', type=Path)
    args = parser.parse_args()
    output = args.out.resolve()
    forge.require(ROOT not in output.parents and not output.exists(), 'Use a new receipt outside the checkout')
    run(output, args.source_archive)
