"""Counts each try from its log: tokens (characters / 4) of all calls and results, the right files and the wrong ones."""
import json, os, statistics as st, sys
X = sys.argv[1]; keys = json.load(open(X + '/keys.json')); gold = json.load(open(X + '/gold.json'))
rows = {}
for k, t in keys.items():
    p = f'{X}/log/{k}.jsonl'
    if k[0] == 'z' or not os.path.exists(p): continue
    log = [json.loads(l) for l in open(p)]
    # `seen`: the shell shows about 2,000 characters of a result over 30,000, and puts the rest into a file.
    if 'seen' in sys.argv:
        for r in log: r['got'] = 2000 if r['got'] > 30000 else r['got']
    if log[-1]['cmd'] != 'answer': print('no answer yet:', k, len(log)); continue
    right, said = set(gold[t['task']]['files']), set(log[-1]['args'])
    n = len(log)
    rows[t['task'], t['way']] = dict(tok=sum(r['sent'] + r['got'] for r in log) / 4,
        again=sum((r['sent'] + r['got']) * (n - i) for i, r in enumerate(log)) / 4,
        calls=n, sec=log[-1]['at'] - log[0]['at'], right=len(right & said), wrong=len(said - right), of=len(right))
if '-v' in sys.argv:
    for (t, w), r in sorted(rows.items(), key=lambda x: (int(x[0][0][1:]), x[0][1])): print(f"{t:4}{w:8}", *(f'{a}={b:.0f}' for a, b in r.items()))
tasks = [f't{i}' for i in range(1, 11)]
def base(t, f): return (rows[t, 'today'][f] + rows[t, 'today2'][f]) / 2
print(f"{'way':8}{'tasks':>6}{'median tokens':>14}{'against today':>14}{'re-read':>9}{'right':>7}{'today':>7}{'wrong':>7}{'today':>7}{'calls':>6}{'sec':>5}")
for w in sorted({w for _, w in rows}):
    ts = [t for t in tasks if (t, w) in rows and (t, 'today') in rows and (t, 'today2') in rows]
    if not ts: continue
    g = lambda f: [rows[t, w][f] for t in ts]
    # the two runs of today are compared with each other, every other way with their mean
    ref = (lambda t, f: rows[t, 'today2' if w == 'today' else 'today'][f]) if w.startswith('today') else base
    ch = lambda f: st.median(rows[t, w][f] / ref(t, f) - 1 for t in ts)
    print(f"{w:8}{len(ts):6}{st.median(g('tok')):14.0f}{ch('tok'):14.0%}{ch('again'):9.0%}{sum(g('right')):7}{sum(ref(t, 'right') for t in ts):7.1f}{sum(g('wrong')):7}{sum(ref(t, 'wrong') for t in ts):7.1f}{st.median(g('calls')):6.0f}{st.median(g('sec')):5.0f}")
if any(w == 'short2' for _, w in rows):
    both = lambda t, f: (rows[t, 'short'][f] + rows[t, 'short2'][f]) / 2
    ts = [t for t in tasks if (t, 'short') in rows and (t, 'short2') in rows]
    for f in ('tok', 'again'): print(f'short, mean of two, {f}:', f"{st.median(both(t, f) / base(t, f) - 1 for t in ts):.0%}", [f'{both(t, f) / base(t, f) - 1:.0%}' for t in ts])
    for f in ('right', 'wrong', 'calls', 'sec'): print(f'short, mean of two, {f}:', sum(both(t, f) for t in ts), 'today', sum(base(t, f) for t in ts))
