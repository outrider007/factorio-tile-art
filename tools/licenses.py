#!/usr/bin/env python3
"""Collects the licenses of the libraries that are inside the page into crates/web/public/licenses.txt.
With --check only says whether the file is up to date."""
import glob, json, os, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FILE = f'{ROOT}/crates/web/public/licenses.txt'
TARGET = ['--target', 'wasm32-unknown-unknown']


def cargo(*args):
    return subprocess.run(['cargo', *args], cwd=ROOT, capture_output=True, text=True, check=True).stdout


used = {tuple(line.split()[:2]) for line in cargo('tree', '-q', '-p', 'tile-art-web', *TARGET, '-e', 'normal', '--prefix', 'none', '-f', '{p}').splitlines() if line}
packages = json.loads(cargo('metadata', '--format-version', '1', '--filter-platform', TARGET[1]))['packages']
texts, missing = {}, []
for p in sorted(packages, key=lambda p: (p['name'], p['version'])):
    if (p['name'], 'v' + p['version']) not in used or p['source'] is None:
        continue
    folder = os.path.dirname(p['manifest_path'])
    files = sorted(f for f in glob.glob(folder + '/*') if os.path.isfile(f) and os.path.basename(f).upper().startswith(('LICEN', 'COPYING', 'UNLICENSE', 'NOTICE')))
    # of several licenses to choose from, MIT is enough
    mit = [f for f in files if 'MIT' in os.path.basename(f).upper()]
    choice = ' OR ' in (p['license'] or '') or '/' in (p['license'] or '')
    label = f"{p['name']} {p['version']} ({p['license']})"
    if not files:
        missing.append(f"{label}, {', '.join(a.split(' <')[0] for a in p['authors']) or 'see its repository'}, {p['repository']}")
    for f in mit if mit and choice and ' AND ' not in p['license'] else files:
        with open(f, encoding='utf-8', errors='replace') as t:
            texts.setdefault('\n'.join(line.rstrip() for line in t.read().strip().splitlines()), []).append(label)
out = ['factorio-tile-art is under the MIT license. The page contains these libraries by other people.',
       'The font Titillium Web has its license in fonts/OFL.txt.', '']
for text, names in sorted(texts.items(), key=lambda t: t[1][0]):
    out += ['=' * 80, *names, '', text, '']
if missing:
    # they all offer MIT, so its text belongs to them
    with open(f'{ROOT}/LICENSE', encoding='utf-8') as f:
        mit = f.read().split('\n\n', 2)[2].strip()
    out += ['=' * 80, 'MIT license, copyright by the authors:', *missing, '', mit, '']
out = '\n'.join(out)
if '--check' in sys.argv:
    with open(FILE, encoding='utf-8') as f:
        sys.exit(0 if f.read() == out else 'licenses.txt is old, run tools/licenses.py')
with open(FILE, 'w', encoding='utf-8') as f:
    f.write(out)
print(len(texts), 'texts;', len(missing), 'packages without one:', [m[:60] for m in missing])
