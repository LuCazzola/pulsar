"""Gives each try a key that says nothing about its way. `zz` and `zy` are for trying the reader itself."""
import json, random, sys
random.seed(400)
cells = [(f't{i}', w) for i in range(1, 11) for w in ('today', 'today2', 'page', 'where')]
random.shuffle(cells)
keys = {f'k{n:02}': dict(task=t, way=w) for n, (t, w) in enumerate(cells, 1)}
keys |= {'zz': dict(task='t1', way='where'), 'zy': dict(task='t1', way='page')}
# The first ten tries of `page` never saw the map: the shell cut it. These take their place.
keys = {k: dict(t, way='page_cut') if t['way'] == 'page' and k[0] == 'k' else t for k, t in keys.items()}
keys |= {f'p{i:02}': dict(task=f't{i}', way='page') for i in range(1, 11)}
# The second experiment: two runs of `short` for each question.
keys |= {f's{i + 10 * n:02}': dict(task=f't{i}', way=w) for n, w in enumerate(('short', 'short2')) for i in range(1, 11)}
json.dump(keys, open(sys.argv[1], 'w'), indent=0)
