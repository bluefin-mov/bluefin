"""Reconcile emulator dependency notices for packaged Apple, Android and desktop clients."""
import argparse
from collections import defaultdict
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tomllib

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
LEGAL = ROOT / 'docs/legal/bluefin-clients'
MANIFEST = 'apps/bluefin-gpui/Cargo.toml'
LOCK = ROOT / 'apps/bluefin-gpui/Cargo.lock'
ROOTS = {'tetanes-core', 'vibe-emu-core', 'bluefin-vibe-web', 'smsgg-core', 'pce-core'}
JGENESIS = 'apps/bluefin-gpui/vendor/jgenesis'
JGENESIS_REV = '0c8b052428efc1567d902694ca8e70481edf4bf8'
JGENESIS_LICENSE = '3972dc9744f6499f0f9b2dbf76696f2ae7ad8af9b23dde66d6af86c9dfb36986'
JGENESIS_FOLDERS = {
    'cdrom': 'common', 'dsp': 'common', 'jgenesis-common': 'common',
    'jgenesis-proc-macros': 'common', 'huc6280-emu': 'cpu', 'z80-emu': 'cpu',
    'pce-config': 'config', 'smsgg-config': 'config', 'pce-core': 'backend',
    'smsgg-core': 'backend', 'ti-sn76489': 'backend', 'ym-opll': 'backend',
}

def vendored_notices(reader, name, version, license_id, pin):
    if (name not in JGENESIS_FOLDERS or pin != f'{JGENESIS}/{name}' or
            version != '0.15.1' or license_id != 'GPL-3.0-only'):
        raise ValueError('Review jgenesis crate provenance for ' + name)
    files = dict(reader.local_files(pin))
    meta = tomllib.loads(files['Cargo.toml'].decode())['package']
    if (meta['name'], meta['version'], meta['license']) != (name, version, license_id):
        raise ValueError('Vendored jgenesis manifest differs for ' + name)
    license_data = (ROOT / JGENESIS / 'LICENSE').read_bytes()
    if sha(license_data) != JGENESIS_LICENSE:
        raise ValueError('Vendored jgenesis GPL text changed')
    yield f'https://github.com/jsgroth/jgenesis/blob/{JGENESIS_REV}/LICENSE', license_data
    seen = set()
    for path, data in sorted(files.items()):
        if reader.NOTICE.search(path.rsplit('/', 1)[-1]):
            yield pin + '/' + path, data
        if path.endswith(reader.SOURCE):
            for match in reader.COMMENT.finditer(data):
                block = match[0].removesuffix(b'*/').rstrip(b'\r\n')
                if reader.COPYRIGHT.search(block) and block not in seen:
                    seen.add(block)
                    yield pin + '/' + path + ' (source comment)', block
# This release omits the workspace-root license from its published archive.
VALUABLE = ('ba73ea9cf16a25df0c8caa16c51acb937d5712a8429db78a3ee29d5dcacd3a65',
            '9efc29b6e58cef28f6566a47aa7e142a55fead77',
            'ed60d479b8fd1f64e9cbc3de449a16a53ac1b3d1b6aeb9bf9d190a8e93061b44')

CRC_CATALOG = (
    '217698eaf96b4a3f0bc4f3662aaa55bdf913cd54d7204591faa790070c6d0853', 'ed4ad631f22b05055c21a3a4127eb7cf6d75bb62',
    {'Apache-2.0.txt': 'd3cdb764b98283ee7c3a3cea8d374e2a2957322374378d1f3263f4d512741fc3',
     'MIT.txt': '5ef8fcfb6cccec8fcae043c834099a60c8b7406408db576e026d2b7e67dc5cf5'},
)

def crc_catalog_notices(reader, license_id, pin):
    checksum, revision, texts = CRC_CATALOG
    files = dict(reader.registry_files('crc-catalog-2.5.0', pin))
    vcs = json.loads(files['.cargo_vcs_info.json'])
    if pin != checksum or license_id != 'MIT OR Apache-2.0' or vcs['git']['sha1'] != revision:
        raise ValueError('Review crc-catalog license provenance')
    for name, digest in sorted(texts.items()):
        data = (LEGAL / f'third-party/texts/{digest}.txt').read_bytes()
        if sha(data) != digest:
            raise ValueError('Upstream crc-catalog license text changed')
        yield f'https://github.com/akhilles/crc-catalog/blob/{revision}/LICENSES/{name}', data

def sha(data):
    return hashlib.sha256(data).hexdigest()

def metadata():
    return json.loads(subprocess.check_output(['cargo', 'metadata', '--format-version', '1', '--locked', '--offline', '--manifest-path', MANIFEST], cwd=ROOT))

def generate(meta):
    spec = importlib.util.spec_from_file_location('bluefin_notice_reader', ROOT / 'apps/bluefin-gpui/site/rust-notices.py')
    reader = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(reader)
    packages = {p['id']: p for p in meta['packages']}
    nodes = {p['id']: p for p in meta['resolve']['nodes']}
    pending = [p['id'] for p in meta['packages'] if p['name'] in ROOTS]
    if {packages[k]['name'] for k in pending} != ROOTS:
        raise ValueError('All emulator roots must be resolved')
    visited = set()
    while pending:
        key = pending.pop()
        if key in visited:
            continue
        visited.add(key)
        for edge in nodes[key]['deps']:
            if any(kind['kind'] is None for kind in edge['dep_kinds']):
                pending.append(edge['pkg'])
    locks = {(p['name'], p['version']): p for p in tomllib.loads(LOCK.read_text())['package']}
    cached = {}
    report = (ROOT / 'apps/bluefin-gpui/site/rust-notices.txt').read_bytes()
    for section in report.split(reader.SEPARATOR)[1:]:
        data = section.partition(b'\n\n')[2].removesuffix(b'\n')
        cached[sha(data)] = data
    if (LEGAL / 'GAME-RUNTIME-NOTICES.txt').is_file():
        for section in (LEGAL / 'GAME-RUNTIME-NOTICES.txt').read_bytes().split(b'\n===== Game runtime notice =====\n')[1:]:
            data = section.partition(b'\n\n')[2].removesuffix(b'\n')
            cached[sha(data)] = data
    texts, entries, evidence, grouped = {}, [], [], defaultdict(list)
    for key in sorted(visited, key=lambda k: (packages[k]['name'], packages[k]['version'])):
        package = packages[key]
        name, version, license_id = package['name'], package['version'], package['license']
        pin = locks[name, version].get('checksum') or str(Path(package['manifest_path']).parent.relative_to(ROOT))
        if pin.startswith(JGENESIS + '/'):
            parts = list(vendored_notices(reader, name, version, license_id, pin))
        elif (name, version) == ('crc-catalog', '2.5.0'):
            parts = list(crc_catalog_notices(reader, license_id, pin))
        elif (name, version) == ('valuable', '0.1.1'):
            checksum, revision, digest = VALUABLE
            files = dict(reader.registry_files('valuable-0.1.1', pin))
            vcs = json.loads(files['.cargo_vcs_info.json'])
            if pin != checksum or license_id != 'MIT' or vcs['git']['sha1'] != revision:
                raise ValueError('Valuable upstream license pin changed')
            data = cached.get(digest)
            if data is None:
                data = (LEGAL / f'third-party/texts/{digest}.txt').read_bytes()
            if sha(data) != digest:
                raise ValueError('Valuable upstream license text changed')
            parts = [(f'https://github.com/tokio-rs/valuable/blob/{revision}/LICENSE', data)]
        else:
            parts = list(reader.collect(f'{name} v{version}', license_id, pin, cached, False))
        if not parts:
            raise ValueError('No notices for ' + name)
        refs = []
        origins = []
        for origin, data in parts:
            if not data.strip() or b'\x00' in data:
                raise ValueError('Invalid notice text')
            data.decode('utf-8')
            digest = sha(data)
            relative = f'third-party/texts/{digest}.txt'
            texts[relative] = data
            refs.append('../' + relative)
            origins.append(dict(path=origin, sha256=digest))
            grouped[data].append(f'{name} v{version} | {origin}')
        reference = (f'https://github.com/jsgroth/jgenesis/tree/{JGENESIS_REV}/{JGENESIS_FOLDERS[name]}/{name}'
                     if pin.startswith(JGENESIS + '/') else package.get('repository')
                     if not package.get('source') else f'https://crates.io/crates/{name}/{version}')
        entries.append(dict(package=name, version=version, texts=sorted(set(refs)), reference=reference))
        record = dict(package=name, version=version, license=license_id, checksum=pin, texts=origins)
        if pin.startswith(JGENESIS + '/'):
            record['upstream'] = dict(repository='https://github.com/jsgroth/jgenesis', revision=JGENESIS_REV,
                                     path=f'{JGENESIS_FOLDERS[name]}/{name}', license_sha256=JGENESIS_LICENSE)
            record['source_files'] = {str(file.relative_to(ROOT)): sha(file.read_bytes())
                                     for file in sorted(Path(package['manifest_path']).parent.rglob('*'))
                                     if file.is_file()}
        evidence.append(record)
    scope = 'Conservative all-target normal-edge emulator dependency closure, including procedural macros and their normal dependencies. Build-only edges are excluded. Final linkage and complete client graphs are not certified.'
    audit = dict(schema='bluefin-game-runtime-notices/v1', scope=scope, manifest=MANIFEST,
                 roots=sorted(ROOTS), packages=evidence)
    output = {}
    lines = ['Bluefin game runtime copyright and license notices', scope, '', f'{len(entries)} dependency candidates. Identical texts are grouped below.',
             'Original files and source copyright blocks are identified by package and path.',
             'No third-party game ROM, external boot firmware or proprietary content is supplied.', '']
    combined = '\n'.join(lines).encode()
    for data, origins in sorted(grouped.items(), key=lambda item: item[1][0]):
        combined += b'\n===== Game runtime notice =====\n' + '\n'.join(origins).encode() + b'\n\n' + data + b'\n'
    output['GAME-RUNTIME-NOTICES.txt'] = combined
    combined_path = f'third-party/texts/{sha(combined)}.txt'
    output[combined_path] = combined
    audit['combined_notice'] = dict(path=combined_path, sha256=sha(combined))
    output['third-party/game-runtime-20261227.json'] = (json.dumps(audit, indent=2)+'\n').encode()
    for entry in entries:
        entry['texts'] = ['../' + combined_path]
    for index in sorted((LEGAL / 'indexes').glob('*.json')):
        value = json.loads(index.read_text())
        previous = value.get('game_runtime_supplement', {}).get('combined_notice')
        if previous:
            for package in value['packages']:
                package['texts'] = [path for path in package['texts'] if path != previous]
        by_pair = {(p['package'], p['version']): p for p in value['packages']}
        for entry in entries:
            pair = entry['package'], entry['version']
            if pair in by_pair:
                existing = by_pair[pair]
                existing['texts'] = sorted(set(existing['texts']) | set(entry['texts']))
            else:
                value['packages'].append(entry)
        value['game_runtime_supplement'] = dict(scope=scope, roots=sorted(ROOTS),
                                              notice='../GAME-RUNTIME-NOTICES.txt', combined_notice='../' + combined_path, evidence='../third-party/game-runtime-20261227.json')
        output['indexes/' + index.name] = (json.dumps(value, indent=2) + '\n').encode()
    return output, len(entries)

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument('--check', action='store_true')
    mode.add_argument('--write', action='store_true')
    args = parser.parse_args()
    output, count = generate(metadata())
    asset = ROOT / 'apps/bluefin-universal/assets/legal/game-runtime-notices.txt'
    if args.write:
        asset.parent.mkdir(parents=True, exist_ok=True)
        asset.write_bytes(output['GAME-RUNTIME-NOTICES.txt'])
    elif not asset.is_file() or asset.read_bytes() != output['GAME-RUNTIME-NOTICES.txt']:
        raise ValueError('Desktop game notices differ')
    if args.write:
        for name, data in output.items():
            path = LEGAL / name
            path.parent.mkdir(exist_ok=True, parents=True)
            path.write_bytes(data)
    else:
        changed = [name for name, data in output.items() if not (LEGAL / name).is_file() or (LEGAL / name).read_bytes() != data]
        if changed:
            raise ValueError('Game runtime notices differ: ' + ', '.join(changed[:5]))
    print('Verified game runtime notices for', count, 'dependency candidates across', len(list((LEGAL / 'indexes').glob('*.json'))), 'native indexes')

if __name__ == '__main__':
    main()
