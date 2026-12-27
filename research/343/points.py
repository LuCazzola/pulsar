"""The reviewer's points 1 and 2 on #343, again: which cases pass when the stand-in may not invent an answer, and with three planted faults.

python3 research/343/points.py [commit]     Copies of web/ and tests/page/ go to .pulsar-run/points/. All runs go at the same time.
"""
import os, re, subprocess, sys, tarfile, time, io
from pathlib import Path

COMMIT = sys.argv[1] if len(sys.argv) > 1 else '9b19044'
ROOT = Path('.pulsar-run/points').resolve() / time.strftime('%H%M%S')
DOM, VIEWS = 'tests/page/standin-dom.mjs', 'web/js/views.js'
WAYS = {  # name: file, the text before, the text after
    'as it is': None,
    'as it is, again': None,
    'no answer on what covers a button': (DOM, 'elementFromPoint(x) { return this.points[x] ?? null; }', "elementFromPoint() { throw new Error('no layout'); }"),
    'covered button (.moves)': (VIEWS, "class: 'move'", "class: 'moves'"),
    'pattern on the code': (VIEWS, "name: 'code'", "name: 'code', pattern: '[A-Z0-9]{12}'"),
    'readonly on the code': (VIEWS, "name: 'code'", "name: 'code', readonly: !app.busy"),
}
tar = subprocess.run(['git', 'archive', COMMIT, 'web', 'tests/page'], check=True, capture_output=True).stdout
runs = {}
for i, (name, edit) in enumerate(WAYS.items()):
    at = ROOT / str(i)
    at.mkdir(parents=True)
    tarfile.open(fileobj=io.BytesIO(tar)).extractall(at)
    if edit:
        file, old, new = edit
        text = (at / file).read_text()
        assert old in text, f'{name}: not found in {file}'
        (at / file).write_text(text.replace(old, new))
    log = open(at / 'log', 'w')
    env = {**os.environ, 'CHROME': str(at / 'tests/page/standin.mjs')}
    runs[name] = at, time.time(), subprocess.Popen(['node', '--test', '--test-reporter=tap', 'tests/page/page.test.mjs'], cwd=at, env=env, stdout=log, stderr=log)
usual = None
for name, (at, start, run) in runs.items():
    run.wait(timeout=300)
    cases = dict((m[2], not m[1]) for m in re.finditer(r'^ +(not )?ok \d+ - (.*?)(?: # .*)?$', (at / 'log').read_text(), re.M))
    good = {x for x, ok in cases.items() if ok}
    usual = good if usual is None else usual
    print(f'{name}: {len(good)} of {len(cases)} pass; fail and did not before: {sorted(usual - good) if len(usual - good) < 6 else len(usual - good)}')
    if name.startswith('no answer'): print('   still passes:', sorted(good))
