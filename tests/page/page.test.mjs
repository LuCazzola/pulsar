// The control page (web/) in a headless Chrome, against an invented GitHub: node --test tests/page/
// It needs Node 18 or newer and Chrome or Chromium: CHROME=<path> names one. There is no package to install.
import assert from 'node:assert/strict';
import {cp, mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {after, before, describe, it} from 'node:test';
import {fileURLToPath} from 'node:url';
import {Browser, Page, serve} from './browser.mjs';
import {CODE, full, GitHub, question, seal, state, TOKEN} from './github.mjs';

const WEB = fileURLToPath(new URL('../../web', import.meta.url)), PASSWORD = 'tide pool 47 Lamp';
const KEYS = JSON.parse(await readFile(new URL('requests.json', import.meta.url)));  // test_page_to_computer.py compares it with the runner
const KEPT = `Object.entries(localStorage).concat(Object.entries(sessionStorage)).join()`;
let chrome, site, sealed;

// --- What more than one case does.
async function open(t, {at = site, path = '/', github = new GitHub()} = {}) {
  const page = await Page.open(chrome, at.address + path, github);
  t.after(() => page.close());
  return page;
}
async function code(page, typed = CODE) {
  await page.type('input[name=code]', typed);
  await page.press('Go on');
}
async function choose(page) {
  await page.wait(`!!document.querySelector('input[name=again]')`);
  for (const name of ['password', 'again']) await page.type(`input[name=${name}]`, PASSWORD);
  await page.press('Save');
  await page.wait(`!!document.querySelector('nav')`);
}
async function signed(t, more) {
  const page = await open(t, {...more, path: `/#s=${sealed}`});
  await code(page);
  await choose(page);
  return page;
}
async function unlock(page, password) {
  await page.wait(`!!document.querySelector('input[name=password]') && !document.querySelector('.sign .go').disabled`);
  await page.type('input[name=password]', password);
  await page.press('Unlock');
}
async function nowhere(page) {
  const seen = await page.js(`[document.documentElement.outerHTML, ...[...document.querySelectorAll('input, textarea')].map(e => e.value), location.href, document.title, JSON.stringify(history.state), window.name,
    ${KEPT}, ...performance.getEntries().map(e => e.name)].join()`);
  assert.ok(!seen.includes(TOKEN), 'the token is in the clear');
  assert.deepEqual(page.asked.filter(x => x.includes(TOKEN) || !x.includes(' https://api.github.com/')), []);
}
// Waits until GitHub holds a request, then until a second one had its time. Gives what the page asked for.
async function sent(page) {
  const {github} = page;
  for (const end = Date.now() + 10e3; !github.requests.length && Date.now() < end;) await page.js('new Promise(done => setTimeout(done, 500))');
  await page.js('new Promise(done => setTimeout(done, 10e3))');
  assert.equal(github.requests.length, 1, 'one request, and no second one');
  const {v, id, made, ...asked} = github.requests[0];
  assert.deepEqual(Object.keys(asked).sort(), ['do', ...KEYS[asked.do]].sort());
  assert.equal(v, 1);
  assert.match(made, /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d/);
  assert.deepEqual([github.wrong, page.errors], [[], []]);
  return asked;
}
async function tab(page, name) {
  await page.js(`location.hash = ${JSON.stringify(name)}`);
  await page.wait(`!!document.querySelector('main section.${name.split('/')[0]}')`);
}

// --- The cases on the three locks. Each also runs on a page without its lock, where it must fail.
async function tenTries(t, at) {
  const page = await signed(t, {at}), {address} = at;
  await page.go(`${address}/`);
  await page.says('Welcome back');
  const asked = () => page.asked.filter(x => !x.includes('/repos/LuCazzola/pulsar')).length, first = asked();  // but pulsar's public numbers, which need no token
  for (let n = 1; n <= 10; n++) {
    await unlock(page, `9999${String(n).padStart(4, '0')}`);
    const said = await page.wait(`document.body.innerText.match(/Ten wrong passwords|\\w+ (tries are|try is) left/)?.[0]`);
    assert.equal(said, n === 10 ? 'Ten wrong passwords' : n === 9 ? 'One try is left' : `${10 - n} tries are left`, `the words after wrong password ${n}`);
    assert.equal(await page.js(`!!document.querySelector('nav') || document.body.textContent.includes('May we?')`), false, 'a wrong password opened the page');
    if (n === 5) await page.go(`${address}/`);  // a new load is no new start
  }
  assert.equal(asked(), first, 'nothing goes out with a wrong password');
  assert.equal(await page.js(KEPT), '', 'the tenth wrong password erases the token');
  await page.go(`${address}/`);
  await page.says('Scan the code to sign in');
}

const MARKUP = '<img src=x onerror="window.hacked=1"><script>window.hacked=1</script><svg onload=window.hacked=1>';
const LINKS = ['https://evil.example/x', 'javascript:window.hacked=1', 'https://github.com@evil.example/', 'https://github.com.evil.example/', 'http://github.com/'];
// Each text of the state becomes markup, and each address a bad one. The kind and the status stay: they choose what is drawn.
function poison(value, key = '', turn = {n: 0}) {
  if (Array.isArray(value)) return value.map(x => poison(x, '', turn));
  if (value && typeof value === 'object') return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, poison(v, k, turn)]));
  return typeof value !== 'string' || ['kind', 'status', 'type'].includes(key) ? value : key === 'url' ? LINKS[turn.n++ % LINKS.length] : MARKUP;
}
async function everywhere(t, at, check) {
  const page = await signed(t, {at, github: new GitHub(poison(full()))});
  for (const name of ['now', 'stars', 'report', 'work', 'work/7', 'work/jobs']) {
    await tab(page, name);
    await check(page, name);
    await page.js(`document.querySelectorAll('details').forEach(d => { d.open = true; }); document.querySelectorAll('.map g[role], .dots button').forEach(e => e.dispatchEvent(new MouseEvent('click', {bubbles: true})))`);
    await page.js('new Promise(done => setTimeout(done, 1000))');
    await check(page, name);
  }
  assert.equal(await page.js('window.hacked ?? null'), null, 'a script of the data ran');
  assert.deepEqual(page.errors, []);
}
const hostileText = (t, at) => everywhere(t, at, async (page, name) => {
  assert.equal(await page.js(`document.querySelectorAll('#page img, #page script, #page iframe, #page [onerror], #page [onload]').length`), 0, `markup became an element on ${name}`);
  assert.ok((await page.js('document.body.textContent')).includes('<img src=x'), `the text is not shown on ${name}`);
});
// Reading the state leaves out most addresses already. So what draws a link gets them directly too, beside a good one.
const DRAWN = `Promise.all([import('/js/dom.js'), import('/js/parts.js')]).then(([{h, show}, {link}]) => {
  const at = document.createElement('div');
  show(at, ${JSON.stringify([...LINKS, 'https://github.com/me/app/pull/5'])}.flatMap(url => [h('a', {href: url}, 'x'), link(url, 'x')]));
  return [...at.querySelectorAll('a[href]')].map(a => a.href);
})`;
const hostileLinks = (t, at) => everywhere(t, at, async (page, name) => {
  assert.deepEqual(await page.js(DRAWN), Array(2).fill('https://github.com/me/app/pull/5'), 'a link leads away from GitHub when it is drawn');
  const away = await page.js(`[...document.links].map(a => a.href).filter(u => !u.startsWith('https://github.com/') && !u.startsWith(location.origin + '/'))`);
  assert.deepEqual(away, [], `a link leads away from GitHub on ${name}`);
});

// Runs `lock` on a copy of the page with `changes`, each [file, old text, new text]. It must fail with `words`.
async function without(t, changes, lock, words) {
  const copy = await mkdtemp(join(tmpdir(), 'pulsar-web-'));
  t.after(() => rm(copy, {recursive: true, force: true}));
  await cp(WEB, copy, {recursive: true});
  for (const [file, old, now] of changes) {
    const text = await readFile(join(copy, file), 'utf8');
    assert.equal(text.split(old).length, 2, `${file} has this text once: ${old}`);
    await writeFile(join(copy, file), text.replace(old, () => now));
  }
  const at = await serve(copy);
  t.after(() => at.close());
  await assert.rejects(lock(t, at), error => {
    assert.match(error.message, words);
    t.diagnostic(`fails without the lock: ${error.message.split('\n')[0]}`);
    return true;
  });
}

describe('the control page', {concurrency: 4, timeout: 120e3}, () => {
  before(async () => { chrome = new Browser(); [site, sealed] = await Promise.all([serve(WEB), seal(`${TOKEN} 2099-01-01`)]); });
  after(async () => { site?.close(); await chrome?.close(); });

  // The longest one starts first: the others then run beside it.
  it('a wrong password opens nothing, and the tenth one erases the token', t => tenTries(t, site));

  it('a link from the computer signs in, and the token is nowhere in the clear', async t => {
    const page = await open(t, {path: `/#s=${sealed}`});
    await page.says('Type the 12 characters');
    assert.equal(await page.js('location.hash'), '', 'the sign-in is out of the address');
    await code(page, 'ABCD2345EFGJ');
    await page.says('Those are not the characters');
    assert.deepEqual(page.asked, [], 'nothing goes out before the right characters');
    await code(page, 'abcd 2345 efgh');
    await page.says('You sign in as me.');
    await nowhere(page);
    await choose(page);
    await page.says('May we?');
    await nowhere(page);
    assert.deepEqual(Object.keys(JSON.parse(await page.js(`localStorage['pulsar.box']`))).sort(), ['data', 'iv', 'rounds', 'salt', 'v']);
    assert.ok(!(await page.js(KEPT)).includes(PASSWORD));
    assert.deepEqual([page.github.wrong, page.errors], [[], []]);
  });

  it('after a new load, the right password opens the page and starts the count again', async t => {
    const page = await signed(t);
    await page.go(`${site.address}/`);
    await unlock(page, '99990001');
    await page.says('9 tries are left');
    await unlock(page, PASSWORD);
    await page.says('May we?');
    assert.equal(await page.js(`localStorage.getItem('pulsar.tries')`), null);
    await nowhere(page);
  });

  it('an answer leaves as one request, with the id of its question', async t => {
    const second = {...question, id: 'issue-13', title: 'And this?', head: 'b'.repeat(40)}, page = await signed(t, {github: new GitHub(state({asks: [question, second]}))});
    await page.press('Question 2 of 2');
    await page.says('And this?');
    await page.press('No');
    assert.deepEqual(page.github.requests, [], 'a choice alone sends nothing');
    await page.press('Confirm');
    assert.deepEqual(await sent(page), {do: 'answer', ask: 'issue-13', value: 'no', head: second.head});
  });

  it('a question about a merge opens GitHub, and the page sends no merge', async t => {
    const merge = {...question, id: 'merge-3', kind: 'merge', title: 'Merge it?', url: 'https://github.com/login/oauth/authorize?client_id=evil'}, page = await signed(t, {github: new GitHub(state({asks: [merge]}))});
    await page.says('You merge it there, not here.');
    assert.deepEqual(await page.js(`(a => [a.href, a.target, a.rel])([...document.links].find(a => a.textContent.startsWith('OK')))`), ['https://github.com/me/app/pull/3', '_blank', 'noopener noreferrer']);
    await page.js(`document.addEventListener('click', e => { if (e.target.closest('a')) e.preventDefault(); })`);
    await page.press('OK');
    await page.says('#3 waits for your merge on GitHub.');
    await page.js('new Promise(done => setTimeout(done, 15e3))');
    assert.deepEqual(page.asked.filter(x => !/^(GET|OPTIONS) /.test(x)), []);
    assert.equal(await page.js(`import('/js/logic.js').then(l => { try { l.request('answer', {ask: 'merge-3', value: 'yes'}); return 'made'; } catch { return 'refused'; } })`), 'refused');
    assert.deepEqual([page.github.requests, page.github.wrong, page.errors], [[], [], []]);
  });

  it('a pause is one request with no key too many', async t => {
    const page = await signed(t);
    await page.press('Pause');
    assert.deepEqual(await sent(page), {do: 'pause'});
    page.github.result(true, 'Paused.', {paused: true});
    await page.says('Nothing starts until you resume.');
  });

  it('a setting is one request with the constellation, the agent, the key and the value', async t => {
    const page = await signed(t);
    await tab(page, 'stars');
    await page.js(`document.querySelector('.map g[role=button]').dispatchEvent(new MouseEvent('click', {bubbles: true}))`);
    await page.says('Builder in Nightly');
    await page.js(`{const e = document.querySelectorAll('.pan select')[1]; e.value = 'low'; e.dispatchEvent(new Event('change', {bubbles: true}));}`);
    assert.deepEqual(await sent(page), {do: 'set', constellation: 'nightly', agent: 'builder', key: 'effort', value: 'low'});
  });

  it('a refused request shows its reason, and the question is back', async t => {
    const page = await signed(t);
    await page.press('Yes');
    await page.press('Confirm');
    await sent(page);
    await page.says('You are done.');
    page.github.result(false, 'The issue is closed.');
    await page.says('The issue is closed.');
    await page.says('May we?');
  });

  it('markup in the fields of the state stays text, and no script of it runs', t => hostileText(t, site));
  it('a link to another host than GitHub is no link', t => hostileLinks(t, site));

  // The page's policy would stop the markup too (Trusted Types), so that copy has neither.
  it('without the text nodes of h(), the case on markup fails', t => without(t, [
    ['js/dom.js', `if (typeof v !== 'object') return document.createTextNode(String(v));`, `if (typeof v !== 'object') { const t = document.createElement('template'); t.innerHTML = String(v); return t.content.firstChild ?? document.createTextNode(''); }`],
    ['index.html', `; require-trusted-types-for 'script'; trusted-types 'none'`, ''],
  ], hostileText, /markup became an element/));
  it('without the check in safe(), the case on links fails', t => without(t, [['js/dom.js', `return u.protocol === 'https:' && u.hostname === 'github.com' && !u.username && !u.port ? u.href : '';`, 'return u.href;']], hostileLinks, /a link leads away from GitHub/));
  it('without the count of wrong passwords, the case on ten tries fails', t => without(t, [['js/vault.js', 'localStorage.setItem(COUNT, String(n));', '']], tenTries, /the words after wrong password 2/));
});
