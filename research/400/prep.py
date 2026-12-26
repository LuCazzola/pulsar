"""Makes the ten questions: the tree before each pull request, its task without names, and the right files."""
import json, os, re, subprocess, sys, tarfile, io
OUT, ISS = sys.argv[1], sys.argv[2]
# The ten newest squash merges on agents/pulsar/main that changed two crates or more: PR, commit, issue.
TASKS = [(396,'5786f07',391),(385,'847ad56',277),(382,'14a7142',274),(380,'e159ced',377),(375,'c66beb9',312),
         (369,'1325067',283),(376,'fcd42be',370),(371,'e06b9c3',361),(356,'f0baffc',295),(363,'1cee893',294)]
git = lambda *a: subprocess.run(['git',*a],check=True,capture_output=True).stdout
DEF = re.compile(r'^\s*(?:pub(?:\([^)]*\))?\s+|export\s+|default\s+)*(?:async\s+|const\s+|unsafe\s+)*(?:fn|struct|enum|trait|type|mod|static|const|function|class|let)\s+(\w+)',re.M)
PATHLIKE = re.compile(r'[\w.{}<>*-]*(?:/[\w.{}<>*-]+)+/?|\b[\w-]+\.(?:rs|js|mjs|md|toml|yml|json|sh|css|html|py|txt)\b')
gold = {}
for i,(pr,c,iss) in enumerate(TASKS,1):
    tree = f'{OUT}/trees/t{i}'; os.makedirs(tree,exist_ok=True)
    tarfile.open(fileobj=io.BytesIO(git('archive',c+'~1'))).extractall(tree,filter='data')
    rows = [l.split('\t') for l in git('diff-tree','-r','--no-commit-id','--name-status','--no-renames',c).decode().splitlines()]
    gold[f't{i}'] = dict(pr=pr,commit=c,issue=iss,files=sorted(p for s,p in rows if s!='A' and p!='CHANGELOG.md'))
    names=set()
    for d,_,fs in os.walk(tree):
        for f in fs:
            names.add(f.split('.')[0])
            if f.endswith(('.rs','.js','.mjs')): names.update(DEF.findall(open(f'{d}/{f}',errors='replace').read()))
        if d.endswith('/crates'): names.update(os.listdir(d))
    body = re.split(r'^--- comment|^=== The human',open(f'{ISS}/{iss}.txt').read(),flags=re.M)[0].split('\n')
    text = '\n'.join([re.sub(r'^#\d+ ','',body[0])]+body[2:])
    def span(m):
        s=m[1]; bare=re.sub(r'\(.*\)$','',s.strip())
        gone = '::' in s or '_' in s or bare in names or PATHLIKE.fullmatch(s) or re.fullmatch(r'\w+\.\w+',bare)
        return '[name]' if gone else m[0]
    text = PATHLIKE.sub('[name]',re.sub(r'`([^`\n]+)`',span,text))
    os.makedirs(f'{OUT}/q',exist_ok=True); open(f'{OUT}/q/t{i}.md','w').write(text)
    print(f't{i} PR {pr} issue {iss}: {len(gold[f"t{i}"]["files"])} right files, text {len(text)} chars, {text.count("[name]")} names out')
json.dump(gold,open(f'{OUT}/gold.json','w'),indent=1)
