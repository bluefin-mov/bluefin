"""Inventory production resource and action sites without inferring proof coverage."""
import argparse
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[2]
PATTERNS = {
    'explicit_cleanup': re.compile(r'\bimpl(?:<[^\n]*>)?\s+Drop\s+for\b|\b(?:deinit|dispose|disconnect|cancel|shutdown|abort|revoke|stop|release)\s*\('),
    'asynchronous_task': re.compile(r'\b(?:spawn|spawn_local|spawn_blocking|setTimeout|setInterval|requestAnimationFrame)\s*\('),
    'synchronization_or_channel': re.compile(r'\b(?:Mutex|RwLock|Semaphore|Condvar|AtomicU\w*|oneshot|mpsc|broadcast|watch)::|\b(?:lock|acquire|try_acquire)\s*\('),
    'io_or_storage': re.compile(r'\b(?:File|OpenOptions|TcpStream|TcpListener|UdpSocket|WebSocket|EventSource|WebTransport|SocketAddr|AudioContext|RTCPeerConnection)\b|\b(?:fetch|read_to_end|read_to_string|write_all|remove_file|open_database)\s*\('),
    'external_runtime_or_unsafe': re.compile(r'\bunsafe\b|\bextern\s+"|\b(?:WebView|WKWebView|AVPlayer|MediaCodec|SurfaceTexture|GpuDevice|GPUDevice)\b'),
    'action_or_authorization': re.compile(r'\b(?:authorize|authorized|permission|permitted|grant|entitlement|dispatch|execute|command|action)\b'),
}
# A file entry means only these named obligations are present in a separate gate.
# These names do not certify every function or caller in the file.
SCOPED = {
    'apps/bluefin-gpui/src/games/resources.rs': ['gates/games/verify.py: action admission, single completion, revocation, counter exhaustion'],
    'apps/bluefin-universal/src/service/decision.rs': ['gates/playback/verify.py: exact admission predicate'],
    'apps/bluefin-universal/src/playback.rs': ['gates/playback/verify.py: ticks and relay_budget extracted functions'],
    'apps/bluefin-universal/src/peer_audio.rs': ['gates/playback/verify.py: inclusive span conversion'],
    'crates/mesh-connect/src/resource_grant.rs': ['gates/playback/verify.py: grant authorization predicate'],
    'crates/mesh-connect/src/storage_capacity.rs': ['gates/playback/verify.py: reservation arithmetic'],
    'crates/mesh-connect/src/account/download_capacity.rs': ['gates/playback/verify.py: capacity predicate'],
    'apps/bluefin-gpui/src/music_policy.rs': ['gates/music/verify.py when present: rank and favorites predicates'],
    'crates/bluefin-contract/src/music_services/decision.rs': ['gates/music/verify.py when present: matching evidence'],
    'crates/bluefin-contract/src/unified_music/identity.rs': ['gates/music/verify.py when present: bounded component updates'],
}
EXCLUDED = {'vendor', 'target', 'build', 'node_modules', '.git', 'assets', 'tests', 'test', 'testdata', 'fixtures', 'src/test', 'ThirdParty'}
EXTENSIONS = {'.rs', '.swift', '.kt', '.java', '.js', '.mjs', '.c', '.cpp', '.h', '.cs'}

def inventory(root=ROOT):
    rows, totals = [], Counter()
    examined = 0
    def paths(prefix):
        for directory, subdirs, names in os.walk(root / prefix):
            subdirs[:] = sorted(name for name in subdirs if name not in EXCLUDED)
            for name in sorted(names):
                yield Path(directory) / name
    for prefix in ('apps', 'crates'):
        for path in paths(prefix):
            relative = path.relative_to(root)
            if path.suffix not in EXTENSIONS or set(relative.parts) & EXCLUDED or path.is_symlink() or not path.is_file():
                continue
            if any(word in path.stem for word in ('_test', '.test', 'Tests', '_bench')):
                continue
            data = path.read_bytes()
            examined += 1
            matches = {}
            for line, text in enumerate(data.decode('utf-8', errors='replace').splitlines(), 1):
                for category, expression in PATTERNS.items():
                    if expression.search(text):
                        matches.setdefault(category, []).append(line)
                        totals[category] += 1
            if matches:
                rows.append(dict(path=relative.as_posix(), sha256=hashlib.sha256(data).hexdigest(),
                                 sites=matches, scoped_obligations=SCOPED.get(relative.as_posix(), []),
                                 whole_file_formally_verified=False))
    return dict(schema='bluefin-resource-sites/v1',
                method='Lexical source inventory with line locations, not semantic analysis or an exhaustive resource audit.',
                exclusions=sorted(EXCLUDED), examined_source_files=examined, files_with_sites=len(rows),
                site_counts=dict(sorted(totals.items())), files=rows,
                open_obligations=['Prove correct ownership and cleanup for every admitted resource at each platform boundary.',
                                  'Prove current authorization and stale-action rejection for every caller and async callback.',
                                  'Model queue bounds, cancellation, timeout and error recovery for each transport and decoder.',
                                  'Establish refinement from platform implementations to the modeled protocols.',
                                  'Verify UI, network, filesystem and external-runtime assumptions independently.'])

if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', required=True, type=Path)
    args = parser.parse_args()
    out = args.out.resolve()
    if ROOT in out.parents or out.exists():
        raise ValueError('Use a new output path outside the source checkout')
    result = inventory()
    with out.open('x') as destination:
        json.dump(result, destination, indent=2)
    print('Inspected', result['examined_source_files'], 'production source files;', result['files_with_sites'], 'files have resource or action sites')
    print(json.dumps(result['site_counts'], sort_keys=True))
