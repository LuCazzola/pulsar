"""Five commits in a row on a copy: after each one, does a way still say what is gone, or miss what is new?"""
import importlib.util, os, subprocess, sys, tempfile, time
spec = importlib.util.spec_from_file_location('look', os.path.join(os.path.dirname(os.path.abspath(__file__)), 'look.py'))
look = importlib.util.module_from_spec(spec); spec.loader.exec_module(look)
src = sys.argv[1]; root = tempfile.mkdtemp(dir=sys.argv[2]); subprocess.run(['cp', '-r', src + '/.', root], check=True)
git = lambda *a: subprocess.run(['git', '-C', root, '-c', 'user.name=t', '-c', 'user.email=t@example.invalid', *a], check=True, capture_output=True, text=True).stdout
git('init', '-q'); git('add', '-A', '-f'); git('commit', '-qm', '0')
def edit(f, a, b):
    s = open(f'{root}/{f}').read(); assert a in s, (f, a); open(f'{root}/{f}', 'w').write(s.replace(a, b))
U = 'crates/github/src/unblock.rs'
def delete():
    s = open(f'{root}/{U}').read(); i = s.index('fn all_closed('); j = s.index('\n}\n', i) + 3; open(f'{root}/{U}', 'w').write(s[:i] + s[j:])
def grow():
    open(f'{root}/crates/github/src/zebra.rs', 'w').write('//! Zebra crossings of the queue.\npub fn zebra_crossing() {}\n')
steps = [('adds a file', grow, 'zebra_crossing', None), ('deletes a function', delete, None, 'all_closed'),
    ('renames a function', lambda: edit(U, 'last_word', 'newest_word'), 'newest_word', 'last_word'),
    ('moves a file', lambda: git('mv', 'crates/github/src/chores.rs', 'crates/github/src/errands.rs'), 'crates/github/src/errands.rs', 'crates/github/src/chores.rs'),
    ('changes a subject', lambda: edit(U, '//! Each blocked issue whose blockers are closed goes back into the queue.', '//! Giraffes return.'), 'Giraffes', 'goes back into the queue')]
stored, old = look.page(root), 0
for name, act, new, gone in steps:
    act(); git('add', '-A'); git('commit', '-qm', name)
    t = time.time(); page = look.page(root); tp = time.time() - t
    t = time.time(); found = look.where(root, 'blocked issue queue zebra giraffes chores'); tw = time.time() - t
    live = found + look.outline(root, U) + (look.uses(root, new) if new and '/' not in new else '')
    in_u = look.outline(root, U) + ''.join(l for l in found.split('\n') if l.startswith(U))
    bad = [w for w, t_ in (('page', page), ('where', live)) if new and '/' in new and gone + ':' in t_] + ([] if not gone or '/' in gone or gone not in in_u else ['where'])
    bad += ['where misses new'] if new and new not in live else []
    old += len(bad); print(f'{name}: old or missing {bad or 0}; page made in {tp:.2f} s, where in {tw:.2f} s; page same twice {page == look.page(root)}; page changed {page != stored}'); stored = page
print('old answers in all:', old, '| page characters:', len(page))
