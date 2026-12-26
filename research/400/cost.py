"""The exact medians, and an estimate of the price: what is new is written to the cache (1.25), all before is read from it (0.1), what the model writes costs 5.
The fixed text of a session (36,000 tokens) and 2.6 characters for a token come from a fit to the harness's own token number of 49 tries. Thinking is not in the logs, so it is not counted."""
import json, os, statistics as st, sys
X = sys.argv[1]; K = json.load(open(X + '/keys.json')); R = {}
for k, t in K.items():
    p = f'{X}/log/{k}.jsonl'
    if k[0] == 'z' or not os.path.exists(p): continue
    for per, kind in ((4, 'tokens'), (4, 'again'), (2.6, 'price'), (2.6, 'price, no fixed text')):
        fixed = 0 if 'no' in kind else 36000; total = 0; ctx = fixed
        L = [json.loads(l) for l in open(p)]
        for i, r in enumerate(L):
            got = 2000 if r['got'] > 30000 else r['got']; new = (r['sent'] + got) / per
            if kind == 'tokens': total += new
            elif kind == 'again': total += new * (len(L) - i)
            else: total += ctx * .1 + r['sent'] / per * 5 + new * 1.25; ctx += new
        R[t['task'], t['way'], kind] = total
T = [f't{i}' for i in range(1, 11)]
for kind in ('tokens', 'again', 'price', 'price, no fixed text'):
    base = lambda t: (R[t, 'today', kind] + R[t, 'today2', kind]) / 2
    out = {w: st.median(R[t, w, kind] / base(t) - 1 for t in T) for w in ('page', 'where', 'short', 'short2')}
    both = [(R[t, 'short', kind] + R[t, 'short2', kind]) / 2 / base(t) - 1 for t in T]
    print(f'{kind:22}', {w: f'{v:+.1%}' for w, v in out.items()}, 'short, mean of two:', f'{st.median(both):+.2%}', 'cheaper in', sum(b < 0 for b in both), 'of 10; all together', f"{sum((R[t, 'short', kind] + R[t, 'short2', kind]) / 2 for t in T) / sum(map(base, T)) - 1:+.1%}")
