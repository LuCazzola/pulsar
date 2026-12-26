"""Gives each try a key that says nothing about its way. `zz` and `zy` are for trying the reader itself."""
import json, random, sys
random.seed(400)
cells = [(f't{i}', w) for i in range(1, 11) for w in ('today', 'today2', 'page', 'where')]
random.shuffle(cells)
keys = {f'k{n:02}': dict(task=t, way=w) for n, (t, w) in enumerate(cells, 1)}
keys |= {'zz': dict(task='t1', way='where'), 'zy': dict(task='t1', way='page')}
json.dump(keys, open(sys.argv[1], 'w'), indent=0)
