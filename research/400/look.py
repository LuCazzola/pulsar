"""One reader for every try of #400. It reads one tree only, and logs each call and what it gave.

    look.py <key> grep <regex> [path...] [-i] [-l] [-w] [-C n]     as `grep -rnE`
    look.py <key> find [part of a path]                            lists files
    look.py <key> read <file> [from-to]
    look.py <key> answer <file...>
    look.py <key> start          the question, the commands, and for the way "page" also `map 1` and `map 2`
way "short":  the same commands as today, with at most 4,000 characters for each result
way "where":  look.py <key> where <words...> | outline <file> | uses <name>
"""
import json, math, os, re, sys, time
HOME = os.path.dirname(os.path.realpath(sys.argv[0]))
CAP, SHORT, CALLS = 30000, 4000, 40
CODE = ('.rs', '.js', '.mjs', '.py', '.sh')
TEXT = CODE + ('.md', '.toml', '.yml', '.css', '.html', '.json', '.txt')
ITEM = re.compile(r'^(\s*)((?:pub(?:\([^)]*\))?\s+|export\s+|default\s+)*(?:async\s+|const\s+|unsafe\s+)*(?:fn|struct|enum|trait|type|mod|static|const|function|class|macro_rules!)\s+(\w+)[^{;]*)')

def files(root, sub=''):
    out = []
    for d, ds, fs in os.walk(os.path.join(root, sub)):
        ds[:] = sorted(x for x in ds if x not in ('.git', 'target', 'node_modules'))
        out += [os.path.relpath(os.path.join(d, f), root) for f in sorted(fs)]
    return out

def text(root, f):
    try: return open(os.path.join(root, f), encoding='utf-8').read()
    except (UnicodeDecodeError, OSError): return ''

def about(f, body):
    """The first sentence that a file says about itself."""
    if f.endswith('.rs'): got = re.findall(r'^//! ?(.*)', body, re.M)
    elif f.endswith(('.js', '.mjs')): got = [re.sub(r'^// ?', '', c, flags=re.M) for c in re.findall(r'\A(?:#!.*\n)?((?://.*\n)+)', body)]
    elif f.endswith('.md'): got = re.findall(r'^(?:description:|#) +(.*)', body, re.M)[:1]
    else: got = re.findall(r'\A(?:#!.*\n)?(?:#|/\*|<!--) ?(.*)', body)
    s = ' '.join(' '.join(got).split())
    return re.split(r'(?<=[.:]) ', s)[0][:110]

def page(root):
    """The map: one line for each file, by folder. The same code gives the same page."""
    out, folder, quiet = [], None, {}
    for f in files(root):
        if not f.endswith(TEXT): continue
        d, name = os.path.split(f)
        if '/fixed' in f or f.endswith(('.json', '.txt')):
            quiet[d] = quiet.get(d, 0) + 1
            continue
        if d != folder:
            out.append(f'{d or "."}/')
            folder = d
        out.append(f'  {name}: {about(f, text(root, f))[:80]}'.rstrip(': '))
    return '\n'.join(out + [f'{d}/ ({n} data files)' for d, n in quiet.items()])

def words(s):
    s = re.sub(r'([a-z0-9])([A-Z])', r'\1 \2', s)
    return [re.sub(r'(ies|es|s|ed|ing)$', '', w) or w for w in re.findall(r'[a-z0-9]{2,}', s.lower())]

def where(root, ask):
    """The 20 files that fit the words best (BM25). A word in the path, the first line or an item's name counts more."""
    ask, docs = set(words(ask)), {}
    for f in files(root):
        if not f.endswith(TEXT): continue
        body, n = text(root, f), {}
        for w in words(body): n[w] = n.get(w, 0) + 1
        size = sum(n.values())
        named = [w for m in ITEM.finditer(body) for w in words(m[3])]
        for w in words(f) * 8 + words(about(f, body)) * 5 + named * 3: n[w] = n.get(w, 0) + 1
        docs[f] = (n, size, body)
    if not docs: return 'no files'
    mean = sum(s for _, s, _ in docs.values()) / len(docs)
    rare = {w: math.log(1 + len(docs) / (1 + sum(w in n for n, _, _ in docs.values()))) for w in ask}
    score = {f: sum(rare[w] * n[w] * 2.2 / (n[w] + 1.2 * (.25 + .75 * s / mean)) for w in sorted(ask) if w in n) for f, (n, s, _) in docs.items()}
    out = []
    for f in sorted(score, key=lambda f: (-score[f], f))[:20]:
        if not score[f]: break
        out.append(f'{f}: {about(f, docs[f][2])}')
        lines = [(sum(rare[w] for w in sorted(ask & set(words(l)))), -i, l.strip()) for i, l in enumerate(docs[f][2].split('\n'), 1)]
        out += [f'  {-i}: {l[:110]}' for v, i, l in sorted(lines, reverse=True)[:2] if v]
    return '\n'.join(out) or 'nothing fits'

def outline(root, f):
    got = list(enumerate(text(root, f).split('\n'), 1))
    if f.endswith('.md'): return '\n'.join(f'{i}: {l}' for i, l in got if l.startswith('#'))
    return '\n'.join(f'{i}: {m[1]}{m[2].strip()[:130]}' for i, l in got if (m := ITEM.match(l)))

def uses(root, name):
    """Each file that has the name, with its lines. `=` marks a line that defines it."""
    out = []
    for f in files(root):
        if not f.endswith(TEXT): continue
        hit = []
        for i, l in enumerate(text(root, f).split('\n'), 1):
            if re.search(rf'\b{re.escape(name)}\b', l):
                m = ITEM.match(l)
                hit.append(f'{i}=' if m and m[3] == name else str(i))
        if hit: out.append(f'{f}: {" ".join(hit[:12])}{" ..." if len(hit) > 12 else ""}')
    return '\n'.join(out) or 'nobody'

def inside(root, p):
    full = os.path.realpath(os.path.join(root, p))
    if full != root and not full.startswith(root + os.sep): sys.exit('outside the tree')
    return os.path.relpath(full, root)

def grep(root, args):
    flags, names, whole, ctx, pos, it = 0, False, False, 0, [], iter(args)
    for a in it:
        if a == '-i': flags = re.I
        elif a == '-l': names = True
        elif a == '-w': whole = True
        elif a in ('-n', '-r', '-E', '-rn', '-rnE'): pass
        elif a == '-C': ctx = int(next(it))
        elif re.fullmatch(r'-C\d+', a): ctx = int(a[2:])
        else: pos.append(a)
    rx = pos[0].replace(r'\|', '|')
    rx, out = re.compile(rf'\b(?:{rx})\b' if whole else rx, flags), []
    for p in pos[1:] or ['.']:
        p = inside(root, p)
        for f in ([p] if os.path.isfile(os.path.join(root, p)) else files(root, '' if p == '.' else p)):
            ls = text(root, f).split('\n')
            hit = [i for i, l in enumerate(ls) if rx.search(l)]
            if hit and names: out.append(f)
            elif hit: out += [f'{f}:{i + 1}:{ls[i]}' for i in sorted({j for h in hit for j in range(max(0, h - ctx), min(len(ls), h + ctx + 1))})]
    return '\n'.join(out) or 'no match'

def short(cmd, out):
    """At most SHORT characters of a result, whole lines, and what was left out. A search first shortens its lines."""
    if len(out) <= SHORT: return out
    ls = [l if cmd == 'read' else l[:160] for l in out.split('\n')]
    kept, size = 0, 0
    while kept < len(ls) and size + len(ls[kept]) + 1 <= SHORT - 600:
        size += len(ls[kept]) + 1
        kept += 1
    if kept == len(ls): return '\n'.join(ls)
    rest = ls[kept:]
    if cmd == 'read': note = f'[cut: {len(rest)} more lines, from {rest[0].split(chr(9))[0]}. Name the lines that you need]'
    else:
        n = {}
        for l in rest: n[l.split(':')[0]] = n.get(l.split(':')[0], 0) + 1
        top = sorted(n.items(), key=lambda x: (-x[1], x[0]))
        note = f'[cut: {len(rest)} more lines in {len(n)} files. Search narrower, or with -l. Most are in: ' + ', '.join(f'{f} {c}' for f, c in top[:8]) + ']'
    return '\n'.join(ls[:kept] + [note[:600]])

def run(root, way, cmd, a):
    if cmd == 'grep': return grep(root, a)
    if cmd == 'find': return '\n'.join(f for f in files(root) if not a or a[0].strip('*') in f) or 'no file'
    if cmd == 'read':
        ls = text(root, inside(root, a[0])).split('\n')
        lo, hi = map(int, a[1].split('-')) if len(a) > 1 else (1, len(ls))
        return '\n'.join(f'{i}\t{l}' for i, l in enumerate(ls[lo - 1:hi], lo))
    if way == 'page' and cmd == 'map': return half(root, a[0])
    if way == 'where' and cmd == 'where': return where(root, ' '.join(a))
    if way == 'where' and cmd == 'outline': return outline(root, inside(root, a[0]))
    if way == 'where' and cmd == 'uses': return uses(root, a[0])
    return 'no such command here'

START = """TASK (names of files, functions and crates were taken out: [name])

{q}

QUESTION: which files of this repository must change to finish this task? Name each existing file that the finished pull request changes: code, tests, docs, the page, templates. Leave out CHANGELOG.md and files that would be new. Name a file when you hold it for more likely than not.

COMMANDS (`L` stands for the command that you just ran, without `start`; {calls} calls at most):
  L grep <regex> [path...] [-i] [-l] [-w] [-C n]   lines that match, in all files or in these paths
  L find [part of a path]                          paths of files
  L read <file> [from-to]                          a file, or its lines from-to
{more}  L answer <file> <file> ...                       your answer, once, at the end
"""
MORE = """  L where <words...>                               the 20 files that fit these words best, each with its subject and best lines
  L outline <file>                                 the items of a file with their lines, without the bodies
  L uses <name>                                    each file and line that has this name; = marks where it is defined
"""

def start(t, root):
    out = START.format(q=open(f'{HOME}/q/{t["task"]}.md').read(), calls=CALLS, more=MORE if t['way'] == 'where' else '')
    # The shell shows no result over 30,000 characters, so the map comes in two parts.
    return out + ('\nFIRST run `L map 1` and `L map 2`: together they are a map of the repository, one line for each file.\n' if t['way'] == 'page' else '')

def half(root, part):
    ls = page(root).split('\n')
    cut = next(i for i in range(len(ls) // 2, len(ls)) if not ls[i].startswith('  '))
    return '\n'.join(ls[:cut] if part == '1' else ls[cut:])

def main():
    key, cmd, a = sys.argv[1], sys.argv[2], sys.argv[3:]
    t = json.load(open(f'{HOME}/keys.json'))[key]
    root = os.path.realpath(f'{HOME}/trees/{t["task"]}')
    log = f'{HOME}/log/{key}.jsonl'
    done = sum(1 for _ in open(log)) if os.path.exists(log) else 0
    t0 = time.time()
    if cmd == 'answer': out = 'noted'
    elif cmd == 'start': out = start(t, root)
    elif done >= CALLS: out = f'{CALLS} calls are used up: give your answer now'
    else:
        try: out = run(root, t['way'], cmd, a)
        except (re.error, ValueError, IndexError, StopIteration) as e: out = f'error: {e}'
    if t['way'].startswith('short') and cmd != 'start': out = short(cmd, out)
    if len(out) > CAP and cmd != 'start': out = out[:CAP] + f'\n[cut: {len(out)} characters in all]'
    with open(log, 'a') as f:
        f.write(json.dumps(dict(at=t0, took=round(time.time() - t0, 3), cmd=cmd, args=a, sent=len(' '.join([cmd, *a])), got=len(out), out=out)) + '\n')
    print(out)

if __name__ == '__main__': main()
