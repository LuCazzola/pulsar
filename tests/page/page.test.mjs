// The control page (web/) in a headless Chrome, against an invented GitHub: node --test tests/page/
// It needs Node 18 or newer and Chrome or Chromium: CHROME=<path> names one. There is no package to install.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {cp, mkdtemp, readdir, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {after, before, describe, it} from 'node:test';
import {fileURLToPath} from 'node:url';
import {Browser, Page, serve} from './browser.mjs';
import {named, walk} from './keys.mjs';
import {CODE, full, GitHub, question, seal, sealFile, sealLink, SECRET, state, TOKEN} from './github.mjs';
const stamp = () => new Date().toISOString().replace(/\.\d+/, '');

const WEB = fileURLToPath(new URL('../../web', import.meta.url)), PASSWORD = 'tide pool 47 Lamp';
const KEYS = JSON.parse(await readFile(new URL('requests.json', import.meta.url)));  // a test of crates/requests compares it with the program's list
const KEPT = `Object.entries(localStorage).concat(Object.entries(sessionStorage)).join()`;
let chrome, site, sealed;

// --- What more than one case does.
async function open(t, {at = site, path = '/', github = new GitHub(), beside, speed} = {}) {
  const page = await Page.open(chrome, at.address + path, github, beside, speed);
  t.after(() => page.close());
  page.patience = at.patience;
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
async function sent(page) { return (await sentAll(page, 1))[0]; }
async function sentAll(page, n) {
  const {github} = page;
  for (const end = Date.now() + 10e3; github.requests.length < n && Date.now() < end;) await page.js('new Promise(done => setTimeout(done, 500))');
  await page.js('new Promise(done => setTimeout(done, 10e3))');
  assert.equal(github.requests.length, n, `${n} requests, and no one more`);
  assert.deepEqual([github.wrong, page.errors], [[], []]);
  return github.requests.map(({v, id, made, device, ...asked}) => {
    // Only a computer whose state says `marks` takes the mark of the device.
    assert.equal(device, github.state.marks ? createHash('sha256').update(`pulsar device ${TOKEN}`).digest('hex').slice(0, 16) : undefined);
    assert.deepEqual(Object.keys(asked).sort(), ['do', ...KEYS[asked.do]].sort());
    assert.equal(v, 1);
    assert.match(made, /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d/);
    return asked;
  });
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
// Opens each fold that fits. A list makes its rows only then, and a fold among them comes with them: so it goes on until none is closed.
async function openAll(page, fits) {
  const closed = `[...document.querySelectorAll(${JSON.stringify(fits)})].filter(d => !d.open)`;
  for (let turn = 0; turn < 3; turn++) await page.js(`${closed}.forEach(d => { d.open = true; }); new Promise(done => setTimeout(done, 100))`);
  assert.equal(await page.js(`${closed}.length`), 0, `a fold stayed closed: ${fits}`);
}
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
    await openAll(page, 'details');
    await page.js(`document.querySelectorAll('.map g[role], .dots button').forEach(e => e.dispatchEvent(new MouseEvent('click', {bubbles: true})))`);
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
  const at = {...await serve(copy), patience: 3};  // what never comes on this copy is not waited for so long
  t.after(() => at.close());
  await assert.rejects(lock(t, at), error => {
    assert.match(error.message, words);
    t.diagnostic(`fails without the lock: ${error.message.split('\n')[0]}`);
    return true;
  });
}

// --- More locks. Those that belong together share a case.
const EVIL = TOKEN.replaceAll('x1', 'ev');
const pause = (page, ms) => page.js(`new Promise(done => setTimeout(done, ${ms}))`);
const later = (page, minutes) => page.js(`window.skip += ${minutes * 60e3}; 1`);
const hide = (page, away) => page.js(`window.away = ${away}; document.dispatchEvent(new Event('visibilitychange')); 1`);
const inPage = (page, module, code) => page.js(`import('/js/${module}.js').then(async m => { ${code} })`);
const shown = page => page.js('document.documentElement.outerHTML');
const kept = page => page.js(KEPT);
const own = page => page.asked.filter(x => !x.includes('/repos/LuCazzola/pulsar'));  // without pulsar's public numbers
const signedOut = async page => { await page.says('Scan the code to sign in'); assert.equal(await kept(page), ''); };
const IPHONE_APP = `Object.defineProperty(navigator, 'standalone', {value: true}); dispatchEvent(new Event('resize')); 1`;

async function wideToken(t, at) {
  const github = new GitHub();
  github.private.push('me/diary');
  const page = await open(t, {at, github, path: `/#s=${sealed}`});
  await code(page);
  await page.says('opens other private repositories too');
  assert.equal(await kept(page), '');
  assert.ok(!(await page.js(`!!document.querySelector('nav')`)) && !(await page.text()).includes(TOKEN));
}

async function idleLock(t, at) {
  const page = await signed(t, {at}), {github} = page;
  await page.press('Yes');
  await later(page, 14);
  await page.js(`dispatchEvent(new Event('pointerdown'))`);  // a use starts the time again
  await later(page, 14);
  await pause(page, 20e3);
  assert.ok(await page.js(`!!document.querySelector('nav')`));
  await later(page, 17);
  await page.says('Welcome back');
  assert.ok(!(await shown(page)).includes('May we?'));
  const reads = github.reads;
  await pause(page, 45e3);
  assert.equal(github.reads, reads, 'a locked page reads nothing');
  await nowhere(page);
  // A device that slept shows nothing when it wakes, and the first touch after the time locks too.
  await unlock(page, PASSWORD);
  await page.says('May we?');
  await hide(page, true);
  await later(page, 16);
  await hide(page, false);
  await page.js('new Promise(done => requestAnimationFrame(done))');
  assert.ok(!(await page.text()).includes('May we?'));
  await page.says('Welcome back');
  await unlock(page, PASSWORD);
  await page.says('May we?');
  await later(page, 16);
  await page.js(`dispatchEvent(new Event('pointerdown'))`);
  await page.says('Welcome back');
}

const merge = {...question, id: 'merge-3', kind: 'merge', title: 'Merge it?'};
async function notNow(t, at) {
  const page = await signed(t, {at, github: new GitHub(state({asks: [merge]}))});
  await page.press('Not now');
  assert.deepEqual(await sent(page), {do: 'answer', ask: 'merge-3', value: 'no', head: merge.head});
  // Also with another kind in the data, and from the code itself.
  const other = await signed(t, {at, github: new GitHub(state({asks: [{...merge, kind: 'yes-no'}]}))});
  await other.says('Not now');
  assert.ok(!(await other.text()).includes('Confirm'));
  for (const value of [merge.head, 'yes', '']) {
    assert.equal(await inPage(other, 'logic', `try { m.request('answer', {ask: 'merge-3', value: '${value}'}); return 'made'; } catch { return 'refused'; }`), 'refused', `the page made "${value}" to a merge`);
  }
}

function moreLocks() {
  it('a token that is too wide, unknown or ended is not kept', async t => {
    await wideToken(t, site);
    const unknown = new GitHub();
    unknown.token = 'another';
    const page = await open(t, {github: unknown, path: `/#s=${sealed}`});
    await code(page);
    await page.says('it has ended');
    await signedOut(page);
    assert.deepEqual(page.asked.filter(x => !/^(GET|OPTIONS) /.test(x)), []);
    const ended = await signed(t);
    ended.github.token = 'another';
    await ended.says('it has ended');
    assert.equal(await kept(ended), '');
  });

  it('an address that is no sign-in is taken out, and a token is never typed into the page', async t => {
    for (const hash of [`#t=${TOKEN}`, `#x${TOKEN}`, '#s=<img src=x onerror=window.hacked=1>', '#s=']) {
      const page = await open(t, {path: `/${hash}`});
      await page.says('Scan the code to sign in');
      assert.equal(await page.js('location.hash'), '', hash);
      assert.ok(!(await shown(page) + await kept(page)).includes(TOKEN), hash);
      assert.deepEqual(own(page), []);
    }
    const index = await readFile(join(WEB, 'index.html'), 'utf8');
    assert.equal(index.match(/<script[^>]*>/)[0], '<script src="js/fragment.js">', 'the file that takes the sign-in out runs first');
    assert.ok(index.indexOf('fragment.js') < index.indexOf('<link'));

    const page = await open(t);
    // The vector of the computer's seal, then other characters, then one changed letter.
    const good = 'AAECAwQFBgcICQoLDA0OD1W8lKiTomcZTUGMClsmdpbA_QCZzmZimlPVFhbiabtGxlA';
    const opened = await inPage(page, 'vault', `return [await m.unwrap('${good}', 'ABCD2345'), await m.unwrap('${good}', 'ABCD2346'), await m.unwrap('${good.replace('omcZ', 'omAZ')}', 'ABCD2345')];`);
    assert.deepEqual(opened, [{token: 'a', ends: 'token'}, null, null]);
    for (const end = Date.now() + 10e3; !page.github.publicHeads.length && Date.now() < end;) await pause(page, 1e3);
    assert.ok(page.github.publicHeads.length, 'the public numbers were asked');
    for (const heads of page.github.publicHeads) assert.deepEqual(Object.keys(heads).filter(k => ['authorization', 'cookie', 'referer'].includes(k)), []);

    // The app on the home screen of an iPhone alone has a field for the address.
    assert.equal(await page.js(`document.querySelector('form')`), null);
    await page.js(IPHONE_APP);
    await page.wait(`!!document.querySelector('form')`);
    for (const [text, words] of [['', 'Paste the address first.'], [TOKEN, 'never to a web page'], [`ghp_${'a'.repeat(36)}`, 'never to a web page'],
      [`https://evil.example/?t=${TOKEN}`, 'never to a web page'], ['hello', 'not a complete sign-in address']]) {
      await page.js(`document.querySelector('input[name=address]').value = ''; 1`);
      if (text) await page.type('input[name=address]', text);
      await page.press('Sign in');
      await page.says(words);
    }
    assert.deepEqual([own(page), await kept(page)], [[], '']);
  });

  it('a link that arrives while the page is signed in changes nothing before a new password', async t => {
    // Somebody sends a link with a token of his own, to read what the person answers.
    const page = await signed(t), {github} = page, box = await page.js(`localStorage['pulsar.box']`);
    await hide(page, true);
    await page.wait('!window.asking');
    Object.assign(github, {token: EVIL, login: 'mallory', private: ['mallory/pulsar-state']});
    await page.js(`window.away = false; location.hash = 's=${await seal(`${EVIL} 2099-01-01`)}'; 1`);
    await page.wait(`!!document.querySelector('input[name=code]')`);
    assert.equal(await page.js('location.hash'), '');
    await page.says('It takes the place of the sign-in on this device.');
    await code(page);
    await page.says('You sign in as mallory. If that is not you, stop here.');
    assert.equal(await page.js(`localStorage['pulsar.box']`), box);
    Object.assign(github, {token: TOKEN, login: 'me', private: ['me/pulsar-state']});
    await page.press('Keep the old one');
    await unlock(page, PASSWORD);
    await page.says('Signed in as me');
    assert.ok(!(await shown(page)).includes(EVIL));
  });

  it('a password that is short, easy or typed once wrong keeps nothing', async t => {
    const page = await open(t, {path: `/#s=${sealed}`});
    await code(page);
    for (const [password, again, words] of [['tide lamp 4', '', 'Use 12 characters or more.'], ['407193528164', '', 'Use letters too'], [PASSWORD, `${PASSWORD}x`, 'are not the same'],
      ['aaaaaaaaaaaaaa', '', 'easy to guess'], ['abcdefghijklmn', '', 'easy to guess'], ['moonmoonmoonmoon', '', 'easy to guess'], ['Password2027!', '', 'easy to guess']]) {
      await page.wait(`!!document.querySelector('input[name=again]')`);
      await page.js(`document.querySelectorAll('input').forEach(e => { e.value = ''; }); 1`);
      await page.type('input[name=password]', password);
      await page.type('input[name=again]', again || password);
      await page.press('Save');
      await page.says(words);
      assert.equal(await kept(page), '', password);
    }
  });

  it('before the password nothing is shown or sent, what waits is encrypted, and Forget erases all', async t => {
    const page = await signed(t), {github} = page;
    await page.says('May we?');
    // The newest release is asked for without the token too.
    for (const end = Date.now() + 10e3; !github.publicHeads.length && Date.now() < end;) await pause(page, 1e3);
    assert.ok(github.publicHeads.length, 'the public releases were asked');
    for (const heads of github.publicHeads) assert.deepEqual(Object.keys(heads).filter(k => ['authorization', 'cookie', 'referer'].includes(k)), []);
    await page.press('Lock');
    await page.says('Welcome back');
    await nowhere(page);
    await page.go(`${site.address}/`);
    await page.says('Welcome back');
    const asked = own(page).length;
    await pause(page, 60e3);
    assert.ok(!(await shown(page)).includes('May we?'));
    assert.equal(own(page).length, asked, 'nothing goes out before the password');
    // Another page of the same origin cannot plant a request.
    await page.js(`localStorage['pulsar.waiting'] = localStorage['pulsar.kept'] = JSON.stringify([{repo: 'me/app', at: 'me/app', label: 'x', phase: 'held', body: {v: 1, id: crypto.randomUUID(), made: '', do: 'answer', ask: 'issue-12', value: 'yes'}}]); 1`);
    await unlock(page, PASSWORD);
    await page.says('May we?');
    await pause(page, 8e3);
    assert.deepEqual(github.requests, []);
    await page.js(`localStorage.removeItem('pulsar.waiting'); 1`);  // the plant itself names the project
    github.readOnly = true;
    await page.press('Write instead');
    await page.type('#answer', 'a very secret answer');
    await page.press('Send');
    await page.says('Not sent');
    await page.wait(`'pulsar.kept' in localStorage`);
    const stored = await kept(page);
    assert.ok(!stored.includes('secret') && !stored.includes('me/app') && !stored.includes(TOKEN));
    await page.press('Lock');
    await page.press('Forget this device');
    assert.ok((await kept(page)).includes('pulsar.box'), 'one tap does not erase');
    await page.press('Tap again to forget');
    await signedOut(page);
    assert.ok(!(await shown(page)).includes('May we?'));
  });

  it('after 15 minutes without use the page locks, also when the device slept', t => idleLock(t, site));

  it('a sign-in that has no password yet goes after 15 minutes too', async t => {
    const page = await open(t, {path: `/#s=${sealed}`});
    await code(page);
    await page.says('You sign in as me.');
    await later(page, 16);
    await signedOut(page);
  });

  it('a try counts before it is made, and two tabs together have ten', async t => {
    const one = await signed(t);
    await one.press('Lock');
    await one.says('Welcome back');
    // A reload in the middle of a try cannot save it.
    assert.equal(await inPage(one, 'vault', `let over = false; const first = m.open('99990001').then(() => { over = true; }); while (!over && !localStorage['pulsar.tries']) await new Promise(r => setTimeout(r)); const now = !over && localStorage['pulsar.tries']; await first; localStorage.removeItem('pulsar.tries'); return now;`), '1');
    const two = await open(t, {beside: one});
    await two.says('Welcome back');
    for (const [page, first] of [[one, 0], [two, 8]]) {
      await page.js(`window.got = null; import('/js/vault.js').then(m => Promise.all(Array.from({length: 8}, (_, i) => m.open(String(99990002 + ${first} + i))))).then(all => { window.got = all.map(x => x.left); }); 1`);
    }
    for (const page of [one, two]) await page.wait('!!window.got', 40);
    assert.deepEqual([...await one.js('window.got'), ...await two.js('window.got')].sort(), [0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
    assert.equal(await kept(one), '');
    // A count that somebody broke is no new start.
    const broken = await signed(t);
    await broken.js(`localStorage['pulsar.tries'] = '-5'; 1`);
    assert.deepEqual(await inPage(broken, 'vault', `return m.open('${PASSWORD}');`), {left: 0});
  });

  it('an address that other pages can share keeps nothing, and a frame gets no sign-in', async t => {
    const page = await open(t, {path: `/sub/path/#s=${sealed}`});
    await code(page);
    await page.says('May we?');
    await page.press('Pause');
    assert.equal(await kept(page), '');
    await page.press('Sign out');
    await page.says('nothing is kept');
    const framed = await open(t, {path: '/frame'});
    await framed.js(`document.querySelector('iframe').src = '/index.html#s=${sealed}'; 1`);
    await framed.wait(`document.querySelector('iframe').contentDocument.body?.innerText.includes('Open this page alone')`);
    await pause(framed, 20e3);
    const inside = `document.querySelector('iframe')`;
    assert.deepEqual(await framed.js(`[${inside}.contentWindow.location.hash, !!${inside}.contentDocument.querySelector('input')]`), ['', false]);
    assert.deepEqual([own(framed), await kept(framed)], [[], '']);
  });

  it('a sign out right after a pause signs out, and the pause still goes out', async t => {
    const page = await open(t, {path: `/sub/path/#s=${sealed}`});
    await code(page);
    await page.says('May we?');
    await page.press('Pause');
    await page.press('Sign out');
    await page.says('nothing is kept');
    assert.deepEqual(await sent(page), {do: 'pause'});
  });

  it('the app of an iPhone gets a copy of the sign-in that is encrypted', async t => {
    const page = await open(t, {path: `/#s=${sealed}`});
    await page.says('Type the 12 characters');
    await page.js(`Object.defineProperty(navigator, 'standalone', {value: false}); Object.defineProperty(navigator, 'clipboard', {value: {writeText: async t => { window.clip = t; }}}); dispatchEvent(new Event('resize')); 1`);
    await page.press('Copy the sign-in');
    await page.says('Copied. Now open the app');
    assert.equal(await page.js('window.clip'), `${site.address}/#s=${sealed}`);
  });

  it('the policy blocks all other ways out, and no file makes markup or names another host', async t => {
    const page = await open(t);
    assert.equal(await page.js(`fetch('https://example.com/').then(() => 'out', () => 'blocked')`), 'blocked');
    assert.equal(await page.js(`new Promise(done => { const i = new Image(); i.onload = () => done('out'); i.onerror = () => done('blocked'); i.src = 'https://example.com/a.png'; })`), 'blocked');
    assert.equal(await page.js(`new Promise(done => { const v = document.createElement('video'); document.addEventListener('securitypolicyviolation', e => done(e.effectiveDirective)); v.src = 'https://example.com/a.mp4'; v.load(); setTimeout(() => done('out'), 9000); })`), 'media-src');
    assert.deepEqual(page.asked.filter(x => x.includes('example.com')), []);
    const policy = await page.js(`document.querySelector('meta[http-equiv]').content`);
    assert.deepEqual(policy.split(';').filter(d => d.includes('blob:')).map(d => d.trim().split(' ')[0]), ['img-src', 'media-src']);
    assert.doesNotMatch(policy, /unsafe|\*|data:/);
    assert.equal(await page.js(`try { document.body.innerHTML = '<b>x</b>'; 'made' } catch (e) { e.name }`), 'TypeError');
    assert.equal(await page.js(`{const s = document.createElement('script'); try { s.textContent = 'window.hacked = 1' } catch {} document.head.append(s)} window.hacked ?? null`), null);
    for (const name of [...await readdir(WEB), ...(await readdir(join(WEB, 'js'))).map(x => `js/${x}`)].filter(x => x.includes('.'))) {
      const text = await readFile(join(WEB, name), 'utf8');
      assert.deepEqual([...text.matchAll(/https?:\/\/([\w.-]+)/g)].map(m => m[1]).filter(host => !['github.com', 'api.github.com', 'www.w3.org'].includes(host)), [], name);
      assert.doesNotMatch(text, /innerHTML|insertAdjacentHTML|document\.write|\beval\(|new Function/, name);
    }
  });

  it('the only request about a merge is "not now"', t => notNow(t, site));
  it('a merge that can wait for its goal has a button for it', async t => {
    const options = [{text: 'OK', effect: 'You merge it.'}, {text: 'Not now', effect: 'It waits.'}, {text: 'Not until the goal is done', effect: 'Pulsar asks then.'}];
    const page = await signed(t, {at: site, github: new GitHub(state({asks: [{...merge, options}]}))});
    await page.press('Not until the goal is done');
    assert.deepEqual(await sent(page), {do: 'answer', ask: 'merge-3', value: 'later', head: merge.head});
  });

  it('a new computer shows nothing and gets nothing before the yes', async t => {
    const page = await signed(t), {github} = page, at = `me.${'b'.repeat(32)}/app`;
    github.others[at] = state({computers: [{id: 'b', name: 'Rigel', serves: true}], asks: [{...question, id: 'issue-99', title: 'Theirs?'}]});
    github.edition++;
    await later(page, 11);  // the page looks for new places every 10 minutes
    await page.says('A new computer, “Rigel”, writes here.');
    assert.ok(!(await shown(page)).includes('Theirs?'));
    await page.press('Pause');
    await sent(page);
    assert.deepEqual(github.to, ['me/app']);
  });

  it('a request that waits for a computer whose state no longer opens is told as not done, and stays here', async t => {
    const page = await signed(t), {github} = page, online = `dispatchEvent(new Event('online')); 1`;
    github.offline = true;
    await page.press('Pause');
    await page.says('Not sent: no connection');
    github.raw['me/app'] = sealFile('state', 'me/app', '', JSON.stringify(github.state), '2'.repeat(30));
    github.edition++;
    await page.js(online);
    await page.says('Your request was not done');
    // The state opens again: what only waited for the connection would go out now.
    delete github.raw['me/app'];
    github.offline = false;
    github.edition++;
    const {reads} = github;
    await page.js(online);
    for (const end = Date.now() + 10e3; github.reads === reads && Date.now() < end;) await pause(page, 500);
    await pause(page, 3e3);
    assert.ok(github.reads > reads, 'the page read the state again');
    assert.deepEqual([github.requests, github.wrong, page.errors], [[], [], []]);
    assert.ok((await page.text()).includes('Your request was not done'), 'it stays until the person closes it');
  });

  it('a new code on a locked device says how many requests were not sent', async t => {
    const page = await signed(t), {github} = page;
    github.offline = true;
    await page.press('Pause');
    await page.says('Not sent: no connection');
    await page.wait(`localStorage['pulsar.unsent'] === '1'`);
    await page.press('Lock');
    await page.says('Welcome back');
    github.offline = false;
    await page.go(`${site.address}/#s=${sealed}`);
    await code(page);
    await choose(page);
    await page.says('1 request that waited here was not sent.');
    await pause(page, 8e3);
    assert.deepEqual([github.requests, github.wrong, page.errors], [[], [], []]);
  });

  it('a request that was replaced is told, and one from elsewhere is marked', async t => {
    const when = new Date().toISOString(), others = [{id: 'o1', ok: true, text: 'Resumed.', when, do: 'resume', by: 'me'}, {id: 'o2', ok: false, text: 'No.', when, do: '', by: 'mallory'}];
    const page = await signed(t, {github: new GitHub(state({results: others}))}), {github} = page;
    await page.press('Pause');
    await sent(page);
    // The result is of this id, and of another file than the one that this device sent.
    github.change({results: [...others, {id: github.requests[0].id, ok: true, text: 'Resumed.', when, do: 'resume', by: 'me', sum: '0'.repeat(40)}]});
    await page.says('somebody put another one in its place');
    await tab(page, 'work');
    await page.press('Last requests (3)');
    await page.wait(`!!document.querySelector('.rest .row')`);
    const marks = await page.js(`[...document.querySelectorAll('.rest .row')].filter(r => r.textContent.includes('Resumed.')).map(r => r.lastChild.textContent)`);
    assert.ok(marks.includes('Not this device'), `the request from elsewhere is not marked: ${marks}`);
  });

  it('a merged change is taken back with two taps, and what stands on it is read before the second', async t => {
    const item = (id, number, title) => ({id, title, text: 'x', state: 'merged', number, url: `https://github.com/me/app/pull/${number}`, media: null, say: []});
    const merged = (number, back) => ({number, title: 'x', when: '2026-12-27T05:00:00Z', url: '', back});
    const github = new GitHub(state({report: [{constellation: 'nightly', line: 'x', items: [item('pull-30', 30, 'The list'), item('pull-28', 28, 'In main')]}],
      merged: [merged(30, {conflict: true, later: [{number: 31, title: 'Later one'}]}), merged(28, {shipped: true})]}));
    const page = await signed(t, {github});
    await tab(page, 'report');
    await page.js(`document.querySelectorAll('.report details').forEach(d => { d.open = true; }); 1`);
    // One that is in the default branch leads to GitHub, and has no button.
    assert.equal(await page.js(`document.querySelectorAll('button[aria-label^="Take it back"]').length`), 1);
    await page.says('Take it back on GitHub');
    await page.press('Take it back: The list');
    await page.says('Later work stands on this change');
    await page.says('#31 Later one');
    await page.type('#answer', 'It is too slow.');
    assert.equal(page.github.requests.length, 0, 'the first tap sends nothing');
    await page.press('Take it back');
    assert.deepEqual(await sent(page), {do: 'take-back', number: 30, reason: 'It is too slow.'});
  });

  it('what the squads were told stands in one list, and one line is taken back with two taps', async t => {
    const line = (id, kind, text, more) => ({id, kind, by: kind === 'order' ? 'you' : '', when: '2026-12-27T05:00:00Z', squad: 'nightly', task: 5, text, heard: false, merged: [], end: null, ...more});
    const github = new GitHub(state({standing: [
      line('t2', 'tell', 'Keep the old name', {heard: true, merged: [{number: 30, url: 'https://github.com/me/app/pull/30'}]}),
      line('o5-4', 'order', '#5 waits for #4'),
      line('t1', 'tell', 'Look at the log', {end: {when: '2026-12-27T06:00:00Z', how: 'back'}})]}));
    const page = await signed(t, {github});
    await tab(page, 'work');
    await page.press('Told to the squads (2)');
    for (const words of ['You told Nightly about #5', 'you set this order', 'A session has it already.', 'Merged since: #30', 'Taking it back undoes no code.', 'Taken back']) await page.says(words);
    // One button for each line that holds, with its own name, and none for one that ended.
    const names = () => page.js(`[...document.querySelectorAll('.told button')].map(b => b.getAttribute('aria-label'))`);
    assert.deepEqual(await names(), ['Take it back: Keep the old name', 'Take it back: #5 waits for #4']);
    await page.press('Take it back: #5 waits for #4');
    assert.deepEqual(await names(), ['Take it back: Keep the old name', 'Yes, take it back: #5 waits for #4', 'Keep it: #5 waits for #4']);
    assert.equal(page.github.requests.length, 0, 'the first tap sends nothing');
    // The keyboard keeps its place: back to the button, or to the line whose buttons are gone.
    const at = () => page.js(`(e => e.getAttribute('aria-label') ?? e.closest('.told')?.querySelector('b').textContent ?? e.tagName)(document.activeElement)`);
    await page.press('Keep it: #5 waits for #4');
    assert.equal(await at(), 'Take it back: #5 waits for #4');
    await page.press('Take it back: #5 waits for #4');
    assert.equal(await at(), 'Yes, take it back: #5 waits for #4');
    await page.press('Yes, take it back: #5 waits for #4');
    assert.deepEqual(await sent(page), {do: 'line-back', line: 'o5-4'});
    assert.equal(await at(), '#5 waits for #4');
  });

  it('with nothing told one line says so, and an older computer has no such list', async t => {
    for (const [more, wanted] of [[{standing: []}, true], [{}, false]]) {
      const page = await signed(t, {github: new GitHub(state(more))});
      await tab(page, 'work');
      // A closed list makes no line: it is opened first, where there is one.
      if (wanted) {
        await page.press('Told to the squads');
        await page.wait(`document.body.textContent.includes('Nothing is told to a squad, and no order holds.')`);
      }
      assert.equal((await page.js('document.body.textContent')).includes('Nothing is told to a squad, and no order holds.'), wanted);
      assert.deepEqual(page.errors, []);
    }
  });

  it('the list of what the squads were told reads at 320 and at 1440 pixels, by day and by night', async t => {
    const long = 'longword'.repeat(40), url = 'https://github.com/me/app/pull/30';
    const line = (id, more) => ({id, kind: 'tell', by: '', when: '2026-12-27T05:00:00Z', squad: 'nightly', task: 5, text: long, heard: true, merged: [{number: 30, url}], end: null, ...more});
    const page = await signed(t, {github: new GitHub(state({standing: [line('t2'), line('t1', {end: {when: '2026-12-27T06:00:00Z', how: 'back'}})]}))});
    await tab(page, 'work');
    await page.press('Told to the squads (1)');
    await page.press(`Take it back: ${long}`);  // the two buttons of the second tap are measured too
    for (const width of [320, 1440]) {
      await page.call('Emulation.setDeviceMetricsOverride', {width, height: 800, deviceScaleFactor: 1, mobile: width < 500});
      for (const scheme of ['light', 'dark']) {
        await page.call('Emulation.setEmulatedMedia', {features: [{name: 'prefers-color-scheme', value: scheme}]});
        // On the screen, not cut, and with the contrast that WCAG asks for against the colour behind it.
        const [count, wrong] = await page.js(`{const light = rgb => rgb.match(/[0-9.]+/g).slice(0, 3).map(v => v / 255).map(v => v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4).reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i], 0);
          const ratio = (a, b) => (Math.max(light(a), light(b)) + 0.05) / (Math.min(light(a), light(b)) + 0.05);
          const behind = e => { while (e && getComputedStyle(e).backgroundColor === 'rgba(0, 0, 0, 0)') e = e.parentElement; return getComputedStyle(e ?? document.body).backgroundColor; };
          const all = [...document.querySelectorAll('.told b, .told small, .told a, .told button')];
          [all.length, all.filter(e => { const r = e.getBoundingClientRect();
            return !(r.width > 0 && r.height > 0 && r.left >= -0.5 && r.right <= ${width}.5 && e.scrollWidth <= e.clientWidth + 1 && ratio(getComputedStyle(e).color, behind(e)) >= 4.5); })
            .map(e => e.textContent.trim().slice(0, 40))];}`);
        assert.ok(count > 6, `the list is not there: ${count}`);
        assert.deepEqual(wrong, [], `not to read at ${width} pixels, ${scheme}`);
      }
    }
    assert.deepEqual(page.errors, []);
  });

  it('a picture that is not what its name says, or too large, is not shown', async t => {
    const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64');
    const large = Buffer.concat([png, Buffer.alloc(9 << 20)]), named = data => `${createHash('sha256').update(data).digest('hex')}.png`;
    const item = (id, file) => ({id, title: `Title ${id}`, text: 'x', state: 'merged', number: 5, url: '', media: {kind: 'image', alt: id, file}, say: []});
    const other = named(Buffer.from('another'));
    const github = new GitHub(state({report: [{constellation: 'nightly', line: 'x', items: [item('good', named(png)), item('swapped', other), item('large', named(large))]}]}));
    github.files = {[named(png)]: png, [other]: png, [named(large)]: large};
    const page = await signed(t, {github});
    await tab(page, 'report');
    await page.js(`document.querySelectorAll('.report details').forEach(d => { d.open = true; }); 1`);
    for (const [name, wanted] of [['good', 'here'], ['swapped', 'failed'], ['large', 'failed']]) {
      await page.wait(`!!document.querySelector('img[alt=${name}]')`);
      await page.js(`document.querySelector('img[alt=${name}]').scrollIntoView(); 1`);
      await page.wait(`document.querySelector('img[alt=${name}]').parentElement.dataset.state === '${wanted}'`, 20);
    }
    // And only a picture or a video with a hash for a name is asked for at all.
    const good = '0'.repeat(64);
    const read = media => inPage(page, 'logic', `return m.read({v: 1, report: [{items: [{id: 'a', media: ${JSON.stringify(media)}}]}]}).report[0].items[0].media;`);
    assert.equal((await read({kind: 'image', file: `${good}.png`})).file, `${good}.png`);
    for (const file of [...['svg', 'html', 'mp4', 'constructor'].map(x => `${good}.${x}`), `../${good}.png`, 'a.png', `${good}.png?x`, good, 5, null]) {
      assert.equal(await read({kind: 'image', file}), null, String(file));
    }
  });

  it('the report has the last week beside the 24 hours, and each goal says about when it is done', async t => {
    const goal = more => ({...state().milestones[0], ...more});
    const milestones = [goal({ends: {waits: 1, few: false, low: 1, high: 3}}), goal({number: 8, short: 'Young', ends: {waits: 0, few: true, low: null, high: null}}), goal({number: 9, short: 'Done', done: 2})];
    const of = (number, more) => ({number, count: 0, merged: [], sent_back: 0, uncounted: 0, cost_usd: null, cost_partial: false, questions: 0, waited_hours: 0, ...more});
    const week = {partial: false, other_usd: 7, other_partial: false, goals: [of(7, {count: 150, merged: [{number: 41, url: 'https://github.com/me/app/pull/41'}], sent_back: 3, cost_usd: 12.5, questions: 2, waited_hours: 5}), of(8)]};
    const page = await signed(t, {github: new GitHub(state({milestones, week}))}), {github} = page;
    await tab(page, 'report');
    for (const said of ['Last 24 hours', 'Last week', '150 changes merged', 'Sent back 3 times', 'Cost $12.50', '2 questions waited 5 hours for you', '#41', 'and 149 more', 'Cost not known', 'Costs are of the sessions of this project’s computer only.', 'Other sessions, such as reviews and plans, cost $7.00.']) await page.says(said);
    assert.ok(!(await page.text()).includes('$0'), 'a cost that is not known is told as 0');
    await tab(page, 'work');
    await page.says('Done in 1 to 3 days. 1 task waits for you');
    await page.says('Too little to say when it is done');
    assert.equal((await page.text()).match(/Done in|Too little/g).length, 2, 'a finished goal has a span');
    // Each computer knows its own costs: those of two are added up, and one that knows none takes nothing away.
    const two = [12.5, 2, null].map((cost, n) => ({at: `c${n}`, state: state({milestones, week: {partial: false, other_usd: cost, other_partial: cost === null, goals: [of(7, {cost_usd: cost})]}})}));
    assert.equal(await inPage(page, 'logic', `return m.join(${JSON.stringify(two)}.map(p => ({at: p.at, state: m.read(p.state, 'me/app')}))).week.goals[0].cost;`), 14.5);
    assert.deepEqual(await inPage(page, 'logic', `const w = m.join(${JSON.stringify(two)}.map(p => ({at: p.at, state: m.read(p.state, 'me/app')}))).week; return [w.other, w.other_partial, m.otherCost(w)];`),
      [14.5, true, 'Other sessions, such as reviews and plans, cost at least $14.50, some told no cost.']);
    // A state of an older pulsar has neither, and the page shows no fault.
    github.change({week: undefined, milestones: [goal()]});
    await later(page, 1);
    await page.wait(`!document.body.textContent.includes('Done in')`);
    await tab(page, 'report');
    await page.says('Last 24 hours');
    assert.ok(!(await page.text()).includes('Last week'));
    assert.deepEqual(page.errors, []);
  });

  it('500 merged changes and 10 repositories stay cheap to draw on a slow phone', async t => {
    const url = 'https://github.com/me/app/pull/5', title = 'A change with a title as long as most are, of one line';
    const numbers = Array.from({length: 500}, (_, n) => ({number: n + 1, title, when: stamp(), url}));
    const goals = Array.from({length: 10}, (_, n) => ({...state().milestones[0], number: n + 1, short: `Goal ${n + 1}`, ends: {waits: 1, few: false, low: 2, high: 9}}));
    const week = {partial: false, goals: goals.map(g => ({number: g.number, count: 50, merged: numbers.slice(0, 30), sent_back: 4, uncounted: 0, cost_usd: 3, cost_partial: false, questions: 1, waited_hours: 2}))};
    const large = state({milestones: goals, merged: numbers, week}), github = new GitHub(large);
    for (let n = 1; n < 10; n++) github.others[`o${n}/app`] = {...large, repo: `o${n}/app`};
    const page = await signed(t, {github});
    await page.wait(`document.querySelector('.which select')?.querySelectorAll('option').length === 10`);
    await page.call('Emulation.setCPUThrottlingRate', {rate: 4});
    const read = await inPage(page, 'logic', `const start = performance.now(); m.join([{at: 'a', state: m.read(${JSON.stringify(large)}, 'me/app')}]); return performance.now() - start;`);
    assert.ok(read <= 1000, `${Math.round(read)} ms to read`);
    // A time on the wall measures the machine too (#584), so the draw is held by what it makes: each element and text. That is the same
    // everywhere. The page's policy lets it make markup in no other way. The times are printed, beside that of a fixed piece of work.
    const fixed = await page.js(`(start => { for (let i = 0, x = 0; i < 1e7; i++) x = (x + i) % 1009; return performance.now() - start; })(performance.now())`);
    t.diagnostic(`${Math.round(read)} ms to read, ${Math.round(fixed)} ms for the fixed work, 4 times slower than here`);
    await page.js(`for (const name of ['createElement', 'createElementNS', 'createTextNode']) { const make = document[name].bind(document); document[name] = (...a) => { window.made++; return make(...a); }; }`);
    for (const [name, drawn, most] of [['report', '.week', 2100], ['work', '.mrow', 1000]]) {
      const [draw, made] = await page.js(`new Promise((done, fail) => { window.made = 0; const start = performance.now(); location.hash = '${name}';
        const look = () => { if (performance.now() - start > 10e3) return fail(new Error('never drawn')); if (!document.querySelector('${drawn}')) return setTimeout(look, 0); void document.body.offsetHeight; done([performance.now() - start, window.made]); }; look(); })`);
      t.diagnostic(`${name}: ${made} elements and texts, ${Math.round(draw)} ms to draw`);
      assert.ok(made > 0 && made <= most, `${name}: ${made} elements and texts made, ${most} at most`);
    }
    assert.deepEqual(page.errors, []);
  });

  it('a list on the work view makes its rows only while it is open, and then it shows those of now', async t => {
    const url = 'https://github.com/me/app/pull/5', when = stamp();
    const merged = n => Array.from({length: n}, (_, i) => ({number: n - i, title: `Change ${n - i}`, when, url}));
    const task = {number: 1, title: 'A task', state: 'in-progress', url}, run = {constellation: 'nightly', started: when, ended: when, outcome: 'ok', line: 'It ran.', cost_usd: 1, sessions: [{agent: 'builder', line: 'It built.', cost_usd: 1}]};
    const results = [{id: 'o1', ok: true, text: 'Resumed.', when, do: 'resume', by: 'me'}];
    const page = await signed(t, {github: new GitHub(state({tasks: [task], merged: merged(500), runs: [run], results}))}), {github} = page;
    await tab(page, 'work');
    const LISTS = ['Tasks in progress', 'Merged', 'Last requests', 'Runs'];
    const list = name => `[...document.querySelectorAll('.rest > details')].find(d => d.firstChild.textContent.startsWith('${name}'))`;
    const rows = (name, n) => page.wait(`[...${list(name)}.children].filter(e => e.className === 'row').length === ${n}`);
    const said = () => page.js(`[...document.querySelectorAll('.rest > details > summary')].map(s => s.textContent)`);
    assert.deepEqual(await said(), ['Tasks in progress (1)', 'Merged (500)', 'Last requests (1)', 'Runs (1)']);
    assert.equal(await page.js(`document.querySelectorAll('.rest .row').length`), 0, 'a closed list has rows');
    await page.press('Merged (500)');
    await rows('Merged', 500);
    // The rows of a list move the lists below down: the next press waits for them.
    for (const name of ['Tasks in progress', 'Last requests', 'Runs']) {
      await page.press(`${name} (1)`);
      await rows(name, 1);
    }
    // A new state while the list is open: it stays open, with the focus, and its first row is the new one. A state holds 500 at most.
    const first = change => page.wait(`${list('Merged')}.querySelector('.row b')?.textContent === '${change}'`);
    await page.js(`${list('Merged')}.firstChild.focus()`);
    github.change({merged: merged(501)});
    await later(page, 1);
    await first('Change 501');
    await rows('Merged', 500);
    assert.deepEqual(await page.js(`[${list('Merged')}.open, document.activeElement === ${list('Merged')}.firstChild]`), [true, true]);
    for (const name of LISTS) await page.js(`${list(name)}.firstChild.click()`);
    await page.wait(`!document.querySelector('.rest .row')`);
    github.change({merged: merged(502), tasks: [], runs: [], results: []});
    await later(page, 1);
    await page.wait(`${list('Runs')}.firstChild.textContent === 'Runs'`);
    await page.press('Merged (500)');
    await first('Change 502');
    await page.press('Runs');
    await page.says('No runs yet.');
    // Another view and back: each list is closed again, and makes nothing.
    await tab(page, 'report');
    await tab(page, 'work');
    assert.equal(await page.js(`document.querySelectorAll('.rest > details[open], .rest .row').length`), 0);
    assert.deepEqual(page.errors, []);
  });

  it('a press waits until its button stands still, and names a button that never does', async t => {
    const page = await signed(t);
    // From the first look on, a button goes down one step at each frame. Its first step comes before a click can, so a click on the place of the first look misses.
    const moving = (name, steps) => page.js(`{const b = document.createElement('button'), at = Element.prototype.getClientRects; let step = 0;
      b.textContent = '${name}'; b.style.cssText = 'position: fixed; left: 0; top: 0; z-index: 9999';
      const go = () => { b.style.top = 100 * (++step % 7) + 'px'; if (step < ${steps}) requestAnimationFrame(go); };
      b.getClientRects = () => { const seen = at.call(b); if (!step) queueMicrotask(go); return seen; };
      b.onclick = () => { window.pressed = '${name}'; }; document.body.append(b);}`);
    await moving('Run away', 6);
    await page.press('Run away');
    await page.wait(`window.pressed === 'Run away'`);
    await page.js(`document.querySelectorAll('body > button').forEach(b => b.remove())`);
    await moving('Never still', Infinity);
    page.patience = 1;
    await assert.rejects(page.press('Never still'), /“Never still” never stood still/);
    assert.equal(await page.js(`window.pressed`), 'Run away');
    assert.deepEqual(page.errors, []);
  });

  it('the Enter key opens a list on the work view, which has its rows then', async t => {
    const merged = [{number: 1, title: 'A change', when: stamp(), url: 'https://github.com/me/app/pull/1'}];
    const page = await signed(t, {github: new GitHub(state({merged}))});
    await tab(page, 'work');
    await page.wait(`!!document.querySelector('.rest summary')`);
    await page.js(`[...document.querySelectorAll('.rest summary')].find(s => s.textContent === 'Merged (1)').focus()`);
    for (const type of ['keyDown', 'keyUp']) await page.call('Input.dispatchKeyEvent', {type, key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, ...(type === 'keyDown' && {text: '\r'})});
    await page.wait(`document.querySelectorAll('.rest .row').length === 1`);
    assert.deepEqual(page.errors, []);
  });

  it('what is read from the state has no hidden direction, no other version and no handler', async t => {
    const page = await open(t);
    assert.equal(await inPage(page, 'logic', `return m.read({v: 1, repo: 'a\\u202eb\\u0000c\\u2066d'}).repo;`), 'abcd');
    for (const bad of ['null', '[]', '{v: 2}', `'x'`]) assert.equal(await inPage(page, 'logic', `try { m.read(${bad}); return 'read'; } catch (e) { return e.kind; }`), 'version', bad);
    // What a runner says of its version: only one that is new enough gets the commit with an answer. 0.4.0-dev is one.
    assert.deepEqual(await inPage(page, 'logic', `return ['0.4.0-dev', '0.3.17', '0.3.16', '<b>9.9.9', ''].map(v => 'head' in m.reply({id: 'x', head: 'h'}, 'no', v));`), [true, true, false, false, false]);
    assert.deepEqual(await inPage(page, 'logic', `return ['__proto__', 'constructor', 'toString', 'a'].map(k => m.word({a: 1}, k) ?? null);`), [null, null, null, 1]);
    assert.deepEqual(await inPage(page, 'dom', `const at = document.createElement('div'); m.show(at, m.h('a', {href: 'javascript:alert(1)'}, 'x'), m.h('a', {href: '#work/7'}, 'x'), m.h('b', {onclick: 'alert(1)'}, '<i>x</i>')); return [...at.children].map(e => e.outerHTML);`),
      ['<a>x</a>', '<a href="#work/7">x</a>', '<b>&lt;i&gt;x&lt;/i&gt;</b>']);
  });

  it('a goal shows its branches as plain text, says when a count is not known, and sends a change of them', async t => {
    const way = {branch: 'agents/pulsar/<b>x</b>', next: 'agents/pulsar/main', main: 'main', ask: 'goal done', set_branch: '', set_next: '', ahead: null, changes: [], fault: ''};
    const one = state().milestones[0], page = await signed(t, {github: new GitHub(state({milestones: [{...one, way}]}))});
    await tab(page, 'work/7');
    await page.says('agents/pulsar/<b>x</b>');
    await page.says('is not known');
    assert.equal(await page.js(`document.querySelectorAll('.way-of b').length`), 0, 'markup in a name is text');
    await page.press('Change the branch');
    await page.type('#way-branch', `agents/pulsar/${'n'.repeat(107)}`);
    await page.says('A branch name has at most 120 signs.');
    assert.equal(await page.js(`document.querySelector('#way-branch').value.length`), 121, 'the field cut the name');
    assert.equal(await page.js(`[...document.querySelectorAll('.way-of button')].find(b => b.textContent === 'Save').disabled`), true);
    await page.type('#way-branch', 'agents/pulsar/night');
    await page.says('Tasks at work keep their branch.');
    await page.press('Save');
    assert.deepEqual(await sent(page), {do: 'milestone-way', number: 7, branch: 'agents/pulsar/night', next: '', ask: 'goal done'});
  });

  it('nothing goes out before the last yes: an undo, a removal, a new order, a stop of a job', async t => {
    const one = state().milestones[0], crew = [{id: 'builder', can: 'code', does: 'Build.'}, {id: 'reviewer', can: 'review', does: 'Decide.'}];
    const job = {id: 'j0000000a', name: 'Train', issue: 5, place: 'attic', state: 'running', progress: [4, 10], hours: 4, most: 6, say: []};
    const milestones = [[7, 'A'], [8, 'B'], [9, 'C']].map(([number, short]) => ({...one, number, short}));
    // Slower than the other cases: the 5 seconds for an Undo must be long enough to press it.
    const page = await signed(t, {speed: 5, github: new GitHub(state({crew, removed: [], jobs: [job], milestones}))}), {github} = page;
    await page.press('Pause');
    await page.press('Undo');
    await tab(page, 'stars/edit');
    await page.press('Remove Nightly');
    await page.press('Cancel');
    await tab(page, 'work');
    await page.press('Change order');
    await page.press('C: higher');
    await page.press('Save the order');
    await page.says('Use this order from now on?');
    await tab(page, 'work/jobs');
    await page.press('Stop Train');
    await pause(page, 15e3);
    assert.deepEqual(github.requests, []);
    await page.press('Yes, stop it');
    assert.deepEqual(await sent(page), {do: 'job-stop', job: job.id});
  });
}

// --- One switch for each constellation, what its card says, and the rows of buttons.
const later_on = () => new Date(Date.now() + 48 * 36e5).toISOString();
const busy = more => ({agent: 'builder', since: stamp(), does: 'Works.', url: '', restless_until: '', stops: '', branch: 'main', run: '2026-12-27T05:00:00Z', prefer: '', ...more});
const night = more => ({...state().constellations[0], most: 4, copies: [], ...more});
const hand = more => night({by_hand: true, on: false, schedule: '', ...more});
const cards = async (t, constellation, more, how) => {
  const page = await signed(t, {...how, github: new GitHub(state({asks: [], constellations: [constellation], ...more}))});
  await tab(page, 'stars');
  return page;
};
const switched = (page, name) => page.js(`(e => e && [e.getAttribute('aria-checked'), e.getAttribute('aria-busy'), e.disabled])(document.querySelector('[role=switch][aria-label="${name}"]'))`);
const card = page => page.js(`document.querySelector('.map').textContent`);
const set = value => ({do: 'set', constellation: 'nightly', agent: null, key: 'on', value});

function cardCases() {
  it('the switch of a timer starts and stops it, and off ends the run that goes on', async t => {
    const on = await cards(t, night());
    assert.deepEqual(await switched(on, 'Nightly timer'), ['true', 'false', false]);
    await on.press('Nightly timer');
    assert.deepEqual(await sent(on), set(false));
    const off = await cards(t, night({on: false}));
    assert.deepEqual(await switched(off, 'Nightly timer'), ['false', 'false', false]);
    for (const words of ['Off', 'When you switch it on']) assert.ok((await card(off)).includes(words), words);
    await off.press('Nightly timer');
    assert.deepEqual(await sent(off), set(true));
    const running = await cards(t, night({running: busy()}));
    await running.press('Nightly timer');
    assert.deepEqual(await sentAll(running, 2), [set(false), {do: 'stop', constellation: 'nightly'}]);
    for (const words of ['Stops after', 'Undo']) assert.ok((await card(running)).includes(words), words);
    assert.ok(!(await running.text()).includes('Run once'));
    const paused = await cards(t, night(), {paused: true});
    await paused.press('Nightly timer');
    assert.deepEqual(await sent(paused), set(false));
  });

  it('a supervisor that is on says until when, and only its end can be asked here', async t => {
    const supervisor = {on: true, started: '2026-12-28T06:00:00Z', until: later_on()};
    const on = await cards(t, night(), {supervisor});
    await on.says('On until');
    await on.press('Turn off the supervisor');
    assert.deepEqual(await sent(on), {do: 'supervisor-off', started: supervisor.started});
    await on.says('It ends when that computer has your request.');
    const off = await cards(t, night(), {supervisor: {...supervisor, on: false}});
    await off.says('You switch it on at that computer');
    assert.equal(await off.js(`[...document.querySelectorAll('button')].filter(b => /supervisor/i.test(b.getAttribute('aria-label') || b.textContent)).length`), 0);
    const older = await cards(t, night());
    assert.ok(!(await older.text()).includes('Supervisor'), 'a state of an older pulsar says nothing of one');
  });

  it('the row of a supervisor that is on reads at 320 and at 1440 pixels, by day and by night', async t => {
    const supervisor = {on: true, started: '2026-12-28T06:00:00Z', until: later_on()};
    const page = await cards(t, night(), {supervisor});
    await page.says('On until');
    for (const width of [320, 1440]) {
      await page.call('Emulation.setDeviceMetricsOverride', {width, height: 800, deviceScaleFactor: 1, mobile: width < 500});
      for (const scheme of ['light', 'dark']) {
        await page.call('Emulation.setEmulatedMedia', {features: [{name: 'prefers-color-scheme', value: scheme}]});
        // On the screen, not cut, and with the contrast that WCAG asks for against the colour behind it.
        const faults = await page.js(`{const light = rgb => rgb.match(/[0-9.]+/g).slice(0, 3).map(v => v / 255).map(v => v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4).reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i], 0);
          const row = [...document.querySelectorAll('.mrow')].find(e => e.textContent.includes('On until'));
          [...row.querySelectorAll('b, small, button')].map(e => {
            const r = e.getBoundingClientRect();
            let under = e;
            while (under && getComputedStyle(under).backgroundColor === 'rgba(0, 0, 0, 0)') under = under.parentElement;
            const [one, other] = [getComputedStyle(e).color, getComputedStyle(under ?? document.body).backgroundColor].map(light);
            return {text: e.textContent.slice(0, 40), inside: r.width > 0 && r.left >= -0.5 && r.right <= ${width}.5 && e.scrollWidth <= e.clientWidth + 1, ratio: (Math.max(one, other) + 0.05) / (Math.min(one, other) + 0.05)};
          }).filter(x => !x.inside && x.text !== '' || !(x.ratio >= 4.5));}`);
        assert.deepEqual(faults, [], `not to read at ${width} pixels, ${scheme}`);
      }
    }
    assert.deepEqual(page.errors, []);
  });

  it('with two computers, "off" is shown on the one where the supervisor runs', async t => {
    const page = await cards(t, night()), started = '2026-12-28T06:00:00Z';
    const shown = await inPage(page, 'logic', `const view = m.join([{at: 'a', state: m.read({v: 1, written: new Date().toISOString(), repo: 'me/app', supervisor: {on: true, started: '${started}'}}, 'me/app')}, {at: 'b', state: m.read({v: 1, written: new Date().toISOString(), repo: 'me/app'}, 'me/app')}]);
      const waits = phase => m.ahead(view, [{at: 'a', phase, body: m.request('supervisor-off', {started: '${started}'})}]).computers.map(c => c.supervisor && [c.supervisor.on, c.supervisor.asked === true]);
      return [waits('sent'), waits('silent')];`);
    assert.deepEqual(shown, [[[true, true], null], [[true, false], null]]);
  });

  it('the switch of one that starts by hand starts a run, goes back when it ends, and ends it', async t => {
    const off = await cards(t, hand());
    assert.deepEqual(await switched(off, 'Nightly run'), ['false', 'false', false]);
    await off.press('Nightly run');
    assert.deepEqual(await sent(off), {do: 'run-once', constellation: 'nightly'});
    const running = await cards(t, hand({running: busy()}));
    assert.deepEqual(await switched(running, 'Nightly run'), ['true', 'false', false]);
    running.github.change({constellations: [hand()]});
    await running.wait(`document.querySelector('[aria-label="Nightly run"]').getAttribute('aria-checked') === 'false'`, 30);
    running.github.change({constellations: [hand({running: busy()})]});
    await running.wait(`document.querySelector('[aria-label="Nightly run"]').getAttribute('aria-checked') === 'true'`, 30);
    await running.press('Nightly run');
    assert.deepEqual(await sent(running), {do: 'stop', constellation: 'nightly'});
    assert.ok((await card(running)).includes('Stops after'));
    const paused = await cards(t, hand(), {paused: true});
    assert.deepEqual(await switched(paused, 'Nightly run'), ['false', 'false', true]);
    assert.ok((await card(paused)).includes('Resume Pulsar first'));
    const still = await cards(t, hand({running: busy()}), {paused: true});
    await still.press('Nightly run');
    assert.deepEqual(await sent(still), {do: 'stop', constellation: 'nightly'});
  });

  it('a switch whose request is on the way says so, and says why when it takes long, until the computer answers', async t => {
    const page = await cards(t, night()), {github} = page, at = 'Nightly timer';
    await page.press(at);
    assert.deepEqual(await switched(page, at), ['true', 'true', false]);
    assert.ok(await page.js(`!!document.querySelector('.sw i')`), 'no ring');
    assert.ok((await card(page)).includes('Turning off'));
    await sent(page);
    await later(page, 2);
    await page.says('Your computer was last seen');
    github.result(true, 'nightly is off.', {constellations: [night({on: false})]});
    await page.wait(`document.querySelector('.sw').getAttribute('aria-busy') === 'false'`, 30);
    assert.deepEqual(await switched(page, at), ['false', 'false', false]);
  });

  it('a switch that the computer refuses goes back, and the page says why', async t => {
    const page = await cards(t, night());
    await page.press('Nightly timer');
    await sent(page);
    page.github.result(false, 'The computer may not do this.');
    await page.says('The computer may not do this.');
    assert.deepEqual(await switched(page, 'Nightly timer'), ['true', 'false', false]);
  });

  it('a tap on a switch in the middle takes the request back', async t => {
    // Slower than the other cases: the 5 seconds for an Undo must be long enough for the second tap.
    const early = await cards(t, night({running: busy()}), {}, {speed: 3});
    await early.press('Nightly timer');
    await early.press('Nightly timer');
    assert.deepEqual(await switched(early, 'Nightly timer'), ['true', 'false', false]);
    await pause(early, 15e3);
    assert.deepEqual(early.github.requests, []);
    const undone = await cards(t, night({running: busy()}), {}, {speed: 3});
    await undone.press('Nightly timer');
    await undone.press('Undo');
    await pause(undone, 15e3);
    assert.deepEqual(undone.github.requests, [], 'one Undo takes both requests');
    const late = await cards(t, night());
    await late.press('Nightly timer');
    await sent(late);
    await late.press('Nightly timer');
    assert.deepEqual(await sentAll(late, 2), [set(false), set(true)]);
    assert.ok((await card(late)).includes('Turning on'));
  });

  it('the restless switch waits in the same way', async t => {
    const page = await cards(t, night());
    await page.press('Nightly restless');
    await page.press('Start restless run');
    assert.deepEqual(await switched(page, 'Nightly restless'), ['false', 'true', false]);
    assert.deepEqual(await switched(page, 'Nightly timer'), ['false', 'true', false]);
    assert.ok((await card(page)).includes('Turning on'));
    const asked = await sent(page);
    assert.equal(asked.do, 'restless');
  });

  const open_tasks = [{number: 5, title: 'The list', state: 'ready-for-agent', url: ''}, {number: 6, title: 'The map', state: 'blocked', url: ''}];
  const squad = [{id: 'builder', can: 'code', does: 'Build.'}, {id: 'reviewer', can: 'review', does: 'Decide.'}];
  const form = async (page, label, value) => page.js(`{const e = [...document.querySelectorAll('.pan label')].find(l => l.textContent.startsWith(${JSON.stringify(label)})).querySelector('select, input');
    if (e.type === 'checkbox') e.checked = ${JSON.stringify(value)}; else e.value = ${JSON.stringify(value)}; e.dispatchEvent(new Event('change', {bubbles: true}));}`);
  const forms = page => page.js(`[...document.querySelectorAll('.pan')].map(p => p.textContent).join()`);

  it('the form of restless sends a squad to one task, or lets it stay', async t => {
    const one = await cards(t, night(), {teams: [], tasks: open_tasks});
    await one.press('Nightly restless');
    assert.ok((await forms(one)).includes('#5 The list') && !(await forms(one)).includes('The map'), 'only a task that can be taken');
    await form(one, 'What it works on', '5');
    assert.ok(!(await forms(one)).includes('What goes first'));
    await one.press('Start restless run');
    const {until, ...asked} = await sent(one);
    assert.ok(Date.parse(until) > Date.now());
    assert.deepEqual(asked, {do: 'restless-task', constellation: 'nightly', task: 5});
    const stays = await cards(t, night(), {teams: [], tasks: open_tasks});
    await stays.press('Nightly restless');
    await form(stays, 'Stay until', true);
    await stays.press('Start restless run');
    const {until: end, ...stay} = await sent(stays);
    assert.deepEqual(stay, {do: 'restless-stay', constellation: 'nightly', prefer: null});
  });

  it('a computer with an older pulsar is offered no new way to start, and the page says to update', async t => {
    const page = await cards(t, night(), {tasks: open_tasks, crew: squad});
    await page.press('Nightly restless');
    assert.ok((await forms(page)).includes('Update Pulsar'));
    assert.ok(!(await forms(page)).includes('What it works on'));
    assert.ok(!(await page.text()).includes('Put a team together'));
  });

  it('a team is put together for one task, says when it has no reviewer, and has its own stop', async t => {
    const page = await cards(t, night(), {teams: [], tasks: open_tasks, crew: squad});
    await page.press('Put a team together');
    await form(page, 'Builder', true);
    assert.ok((await forms(page)).includes('no reviewer'));
    await form(page, 'Task', '5');
    await page.press('Start the team');
    const {until, ...asked} = await sent(page);
    assert.deepEqual(asked, {do: 'team', agents: ['builder'], task: 5});
    const running = await cards(t, night(), {teams: [{id: 'team-b', agents: ['builder', 'reviewer'], running: busy({task: 5, restless_until: later_on()})}], crew: squad});
    for (const words of ['Team-B', 'Builder, Reviewer', 'For task #5 alone']) await running.says(words);
    await running.press('Stop Team-B');
    assert.deepEqual(await sent(running), {do: 'copy-stop', constellation: 'team-b', started: '2026-12-27T05:00:00Z', undo: false});
    await running.wait(`(c => c.textContent.includes('Stops after') && !c.querySelector('button.halt'))(document.querySelector('.team'))`);
  });

  it('one form is open at a time, so that the task of a team never becomes the task of a squad', async t => {
    const page = await cards(t, night(), {teams: [], tasks: open_tasks, crew: squad});
    await page.press('Nightly restless');
    await page.press('Put a team together');
    assert.ok(!(await forms(page)).includes('What it works on'), 'the form of restless is closed');
    await page.press('Nightly restless');
    assert.ok(!(await forms(page)).includes('Choose one task'), 'the form of a team is closed');
    await page.press('Put a team together');
    await form(page, 'Builder', true);
    await form(page, 'Task', '5');
    await page.press('Start the team');
    await page.press('Nightly restless');
    await page.press('Start restless run');
    const [, second] = await sentAll(page, 2);
    assert.equal(second.do, 'restless');
  });

  it('a card says when it runs, and leaves out what an older state does not have', async t => {
    const task = {number: 1, title: 'x', state: 'ready-for-agent', url: ''}, crew = [{id: 'builder', can: 'code', does: 'Build.'}];
    const full = night({next: '2027-01-02T22:30:00Z', last: {ended: '2026-12-26T12:00:00Z', outcome: 'failed', line: 'The login had ended.'}, today: {sessions: 4, merged: 1}});
    const page = await cards(t, full, {tasks: [task, {...task, number: 2}, {...task, number: 3, state: 'blocked'}], crew});
    const rows = () => page.js(`[...document.querySelectorAll('.map .facts > div')].map(r => [r.querySelector('dt').textContent, r.querySelector('dd').textContent])`);
    const all = await rows();
    assert.deepEqual(all.map(r => r[0]), ['Next', 'Last', 'Waiting', 'Today']);
    assert.match(all[0][1], /January, \d\d:\d\d/);
    assert.match(all[1][1], /December, \d\d:\d\d, it failed: The login had ended\./);
    assert.deepEqual(all.slice(2).map(r => r[1]), ['2 tasks ready for it', '4 sessions, 1 change merged']);
    const old = await cards(t, night({next: ''}), {runner: '0.4.0'});
    assert.equal(await old.js(`document.querySelector('.facts')`), null);
    assert.deepEqual(old.errors, []);
  });

  it('the count of copies goes down by the newest one, and the card says which stops', async t => {
    const copy = {id: 'nightly-b', letter: 'b', running: busy({run: '2026-12-27T06:00:00Z'})};
    const page = await cards(t, night({running: busy({restless_until: later_on()}), copies: [copy]}));
    await page.press('One copy of Nightly less');
    assert.deepEqual(await sent(page), {do: 'copy-stop', constellation: 'nightly-b', started: '2026-12-27T06:00:00Z', undo: false});
    assert.ok((await card(page)).includes('Nightly B stops after this session'));
    assert.equal(await page.js(`document.querySelector('[aria-label="One copy of Nightly less"]').disabled`), true);
  });

  it('a button to GitHub and a link to GitHub have its mark', async t => {
    const merge = {...question, id: 'merge-3', kind: 'merge', title: 'Merge it?'}, page = await signed(t, {github: new GitHub(state({asks: [merge]}))});
    const bare = () => page.js(`[...document.querySelectorAll('a[href^="https://github.com/"]')].filter(a => !a.querySelector('svg')).map(a => a.textContent)`);
    for (const name of ['now', 'work/7']) {
      await tab(page, name);
      assert.deepEqual(await bare(), [], name);
    }
    assert.deepEqual(await page.js(`[...document.querySelectorAll('main a.btn')].map(a => a.textContent)`), ['GitHub']);
    await tab(page, 'now');
    assert.equal(await page.js(`document.querySelectorAll('.pick a.btn').length`), 1);
  });

  it('a milestone has two buttons in a row, closes from More after a second tap, and changes its date in its row', async t => {
    const page = await signed(t);
    await tab(page, 'work/7');
    assert.equal(await page.js(`document.querySelector('.mile > .act').children.length`), 2);
    await page.press('More about Fast');
    await page.press('Close it');
    await page.press('Tap again to close');
    assert.deepEqual(await sent(page), {do: 'milestone-close', number: 7});
    const due = await signed(t);
    await tab(due, 'work/7');
    await due.press('Change the due date');
    await due.js(`{const e = document.querySelector('input[type=date]'); e.value = '2027-03-01'; e.dispatchEvent(new Event('change', {bubbles: true}));}`);
    assert.deepEqual(await sent(due), {do: 'milestone-due', number: 7, due: '2027-03-01'});
  });

  it('the end of the page has the person, then the actions, and a narrow page puts the last ones in More', async t => {
    const page = await signed(t);
    const actions = () => page.js(`[...document.querySelector('.ways').children].map(e => e.tagName === 'DETAILS' ? 'More' : e.textContent.trim())`);
    assert.deepEqual(await actions(), ['Lock', 'Forget this device', 'Your tokens', 'GitHub']);
    await page.call('Emulation.setDeviceMetricsOverride', {width: 320, height: 800, deviceScaleFactor: 1, mobile: true});
    await page.wait(`!!document.querySelector('.ways .more')`);
    assert.deepEqual(await actions(), ['Lock', 'Forget this device', 'More']);
    assert.deepEqual(await page.js(`[...document.querySelectorAll('.ways .more a')].map(a => a.textContent)`), ['Your tokens', 'GitHub']);
  });

  // The line at the bottom goes by itself, after 5 seconds. A button that moves then is missed by a finger that is on its way.
  it('the actions at the end of the page stay where they are when the line at the bottom goes', async t => {
    const page = await signed(t, {speed: 1});
    await page.says('May we?');
    await page.press('Pause');
    await page.wait(`!!document.querySelector('#toast>div')`);
    await page.js(`scrollTo(0, document.body.scrollHeight)`);
    const at = () => page.js(`{const line = document.querySelector('#toast>div'), button = [...document.querySelectorAll('.ways button')].find(e => e.textContent.trim() === 'Lock').getBoundingClientRect();
      ({line: !!line, covered: !!line && button.bottom > line.getBoundingClientRect().top, top: Math.round(button.top)});}`);
    const before = await at();
    assert.deepEqual([before.line, before.covered], [true, false], 'the line is there, and does not cover the actions');
    await page.wait(`!document.querySelector('#toast>div')`);
    assert.equal((await at()).top, before.top, 'the actions moved when the line went');
  });

  // The next two need a layout and colours, so only a real Chrome can run them.
  const SCREENS = ['now', 'stars', 'report', 'work', 'work/2', 'work/jobs', 'stars/edit', 'stars/new'];
  const demo = async (t, width, check) => {
    const page = await open(t, {path: '/?demo'});
    await page.call('Emulation.setDeviceMetricsOverride', {width, height: 900, deviceScaleFactor: 1, mobile: width < 700});
    await page.wait(`!!document.querySelector('nav')`);
    for (const name of SCREENS) {
      await tab(page, name);
      await openAll(page, 'main details:not(.more)');
      await page.js('new Promise(done => setTimeout(done, 1000))');
      await check(page, `${name} at ${width}`);
    }
    assert.deepEqual(page.errors, []);
  };
  // What is wrong with the actions at the end of the page: one that breaks, is lower than a finger, or leaves the screen.
  const ends = (page, width) => page.js(`[...document.querySelectorAll('.ways > button, .ways > a, .ways summary')].map(e => [e, e.getBoundingClientRect()])
    .filter(([e, r]) => r.right > ${width}.5 || r.left < -0.5 || r.height < 44 || r.height > 46 || e.scrollWidth > e.clientWidth + 1)
    .map(([e, r]) => [e.textContent, Math.round(r.left), Math.round(r.width), Math.round(r.height), e.scrollWidth, e.clientWidth].join(' '))`);
  it('the buttons of each group stand on one line, at 320, 390 and 1200 pixels', async t => {
    // The demo's end of the page has two actions only, so the one of a signed page, with four, is measured here.
    const signedIn = await signed(t);
    for (const width of [320, 390, 1200]) {
      await signedIn.call('Emulation.setDeviceMetricsOverride', {width, height: 900, deviceScaleFactor: 1, mobile: width < 700});
      await signedIn.wait(`!!document.querySelector('.ways .more') === ${width < 340}`);
      assert.deepEqual(await ends(signedIn, width), [], `the end of a signed page at ${width}`);
    }
    await signedIn.call('Emulation.setDeviceMetricsOverride', {width: 390, height: 900, deviceScaleFactor: 1, mobile: true});
    await signedIn.press('Forget this device');
    await signedIn.says('Tap again to forget');
    assert.deepEqual(await ends(signedIn, 390), [], 'the end of a signed page at 390, after one tap on forget');
    for (const width of [320, 390, 1200]) await demo(t, width, async (page, where) => {
      const broken = await page.js(`[...document.querySelectorAll('.act, .hd, .count, .ways')].filter(group => {
        const boxes = [...group.children].map(e => e.getBoundingClientRect()).filter(r => r.width);
        return boxes.length && Math.max(...boxes.map(r => r.top)) >= Math.min(...boxes.map(r => r.bottom));
      }).map(e => e.outerHTML.slice(0, 160))`);
      assert.deepEqual(broken, [], `more than one row: ${where}`);
      // A label of a button group is one line, and it fits its button. The count of copies keeps off the edge of its card.
      const cut = await page.js(`[...document.querySelectorAll('.act > *')].filter(e => e.getBoundingClientRect().width && e.scrollWidth > e.clientWidth + 1).map(e => e.textContent)`);
      assert.deepEqual(cut, [], `a label does not fit: ${where}`);
      const tight = await page.js(`[...document.querySelectorAll('.count > *')].filter(e => { const r = e.getBoundingClientRect(), card = e.closest('.map').getBoundingClientRect(); return r.left - card.left < 12 || card.right - r.right < 12; }).map(e => e.textContent)`);
      assert.deepEqual(tight, [], `at the edge of its card: ${where}`);
      assert.deepEqual(await ends(page, width), [], `the end of the page: ${where}`);
    });
  });
  it('text and buttons have a contrast of 4.5 to 1, by day and by night, and switches and More work with the keyboard', async t => {
    for (const scheme of ['light', 'dark']) await demo(t, 390, async (page, where) => {
      await page.call('Emulation.setEmulatedMedia', {features: [{name: 'prefers-color-scheme', value: scheme}]});
      const faint = await page.js(`{const light = rgb => rgb.match(/[0-9.]+/g).slice(0, 3).map(v => v / 255).map(v => v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4).reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i], 0);
        const ratio = (a, b) => (Math.max(light(a), light(b)) + 0.05) / (Math.min(light(a), light(b)) + 0.05);
        const behind = e => { while (e && getComputedStyle(e).backgroundColor === 'rgba(0, 0, 0, 0)') e = e.parentElement; return getComputedStyle(e ?? document.body).backgroundColor; };
        [...document.querySelectorAll('button:not(:disabled), a.btn, summary, .state, .facts dt, .facts dd, .count span, .count small')].filter(e => e.textContent.trim() && e.getBoundingClientRect().width)
          .map(e => [e.textContent.trim().slice(0, 40), ratio(getComputedStyle(e).color, behind(e))]).filter(x => !(x[1] >= 4.5));}`);
      assert.deepEqual(faint, [], `too faint, ${scheme}: ${where}`);
    });
    const page = await open(t, {path: '/?demo'});
    await page.wait(`!!document.querySelector('nav')`);
    // A switch that is off is quiet: its track is dark, and that of one that is on is bright.
    await tab(page, 'stars');
    const bright = on => page.js(`(rgb => (rgb.match(/[0-9.]+/g).slice(0, 3).reduce((sum, v, i) => sum + v / 255 * [0.2126, 0.7152, 0.0722][i], 0)))(getComputedStyle(document.querySelector('.sw[aria-checked="${on}"]')).backgroundColor)`);
    assert.ok(await bright(false) < 0.3, 'a switch that is off is bright');
    assert.ok(await bright(true) > 0.6, 'a switch that is on is dim');
    const enter = async (selector) => {
      await page.js(`document.querySelector(${JSON.stringify(selector)}).focus()`);
      for (const type of ['keyDown', 'keyUp']) await page.call('Input.dispatchKeyEvent', {type, key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, ...(type === 'keyDown' && {text: '\r'})});
    };
    await tab(page, 'stars');
    await enter('.sw[aria-label="Dream-Team timer"]');
    await page.wait(`document.querySelector('.sw[aria-label="Dream-Team timer"]').getAttribute('aria-busy') === 'true'`);
    await tab(page, 'work/2');
    await enter('.mile .more summary');
    await page.wait(`document.querySelector('.mile .more').open`);
  });
  // What is wrong with an open form: a part that leaves the screen, has no name or is faint, and buttons on two lines.
  const unread = (page, width) => page.js(`{const light = rgb => rgb.match(/[0-9.]+/g).slice(0, 3).map(v => v / 255).map(v => v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4).reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i], 0);
    const ratio = (a, b) => (Math.max(light(a), light(b)) + 0.05) / (Math.min(light(a), light(b)) + 0.05);
    const behind = e => { while (e && getComputedStyle(e).backgroundColor === 'rgba(0, 0, 0, 0)') e = e.parentElement; return getComputedStyle(e ?? document.body).backgroundColor; };
    const name = e => (e.getAttribute('aria-label') || e.closest('label')?.textContent || e.textContent).trim();
    const all = [...document.querySelectorAll('.pan, .pan *')].filter(e => e.getBoundingClientRect().width);
    [...all.filter(e => e.getBoundingClientRect().left < -0.5 || e.getBoundingClientRect().right > ${width}.5).map(e => 'leaves the screen: ' + e.outerHTML.slice(0, 80)),
     ...all.filter(e => e.matches('button, input, select') && !name(e)).map(e => 'no name: ' + e.outerHTML.slice(0, 80)),
     ...all.filter(e => e.matches('button:not(:disabled), label, small, b, p') && !(ratio(getComputedStyle(e).color, behind(e)) >= 4.5)).map(e => 'too faint: ' + name(e).slice(0, 40)),
     ...[...document.querySelectorAll('.pan .act')].filter(a => new Set([...a.children].map(e => Math.round(e.getBoundingClientRect().top))).size > 1).map(a => 'two lines: ' + a.textContent)];}`);
  const key = async (page, name, code, text) => {
    for (const type of ['keyDown', 'keyUp']) await page.call('Input.dispatchKeyEvent', {type, key: name, code: name === ' ' ? 'Space' : name, windowsVirtualKeyCode: code, ...(type === 'keyDown' && text && {text})});
  };
  // Go on with the Tab key to the control whose name starts like this.
  const reach = async (page, words) => {
    for (let i = 0; i < 80; i++) {
      // The focus can be there already, as on the first box of a form that just opened.
      if (await page.js(`(e => !!e && e !== document.body && (e.getAttribute('aria-label') || e.closest('label')?.textContent || e.textContent).trim().startsWith(${JSON.stringify(words)}))(document.activeElement)`)) return;
      await key(page, 'Tab', 9);
    }
    assert.fail(`the Tab key never reaches “${words}”`);
  };
  it('the forms of restless and of a team read at 320 and at 1440 pixels, by day and by night, and start with the keyboard alone', async t => {
    for (const width of [320, 1440]) for (const scheme of ['light', 'dark']) {
      const page = await cards(t, night(), {teams: [], tasks: open_tasks, crew: squad}), where = `${scheme} at ${width}`;
      await page.call('Emulation.setDeviceMetricsOverride', {width, height: 900, deviceScaleFactor: 1, mobile: width < 700});
      await page.call('Emulation.setEmulatedMedia', {features: [{name: 'prefers-color-scheme', value: scheme}]});
      await reach(page, 'Nightly restless');
      await key(page, ' ', 32, ' ');
      await page.wait(`!!document.querySelector('.pan')`);
      assert.deepEqual(await unread(page, width), [], `the form of restless, ${where}`);
      await reach(page, 'Put a team together');
      await key(page, 'Enter', 13, '\r');
      await page.wait(`document.body.innerText.includes('Choose one task')`);
      assert.deepEqual(await unread(page, width), [], `the form of a team, ${where}`);
      const onBox = `document.activeElement?.type === 'checkbox' && document.activeElement.closest('label').textContent === 'Builder'`;
      assert.ok(await page.js(onBox), `the keyboard goes into the form of a team, ${where}`);
      await reach(page, 'Cancel');
      await key(page, 'Enter', 13, '\r');
      await page.wait(`document.activeElement?.textContent === 'Put a team together'`);
      await key(page, 'Enter', 13, '\r');
      await page.wait(onBox);
      await reach(page, 'Builder');
      await key(page, ' ', 32, ' ');
      await page.wait(`document.activeElement?.type === 'checkbox' ? document.activeElement.checked : !!document.querySelector('.pan input[type=checkbox]:checked')`);
      // A closed list takes the option whose first letter is typed.
      await reach(page, 'Task');
      await key(page, '#', 51, '#');
      await page.wait(`[...document.querySelectorAll('.pan select')].some(e => e.value === '5' && e.closest('label').textContent.startsWith('Task'))`);
      await reach(page, 'Start the team');
      await key(page, 'Enter', 13, '\r');
      const {until, ...asked} = await sent(page);
      assert.deepEqual(asked, {do: 'team', agents: ['builder'], task: 5}, where);
    }
  });
}

describe('the control page', {concurrency: 6, timeout: 120e3}, () => {
  before(async () => { chrome = new Browser(); [site, sealed] = await Promise.all([serve(WEB), sealLink(`${TOKEN} 2099-01-01 ${SECRET}`)]); });
  after(async () => { site?.close(); await chrome?.close(); });

  // The longest one starts first: the others then run beside it.
  it('a wrong password opens nothing, and the tenth one erases the token', t => tenTries(t, site));

  it('a link from the computer signs in, and the token is nowhere in the clear', async t => {
    const page = await open(t, {path: `/#s=${sealed}`});
    await page.says('Type the 12 characters');
    assert.equal(await page.js('location.hash'), '', 'the sign-in is out of the address');
    assert.deepEqual((await page.call('Page.getNavigationHistory')).entries.filter(e => e.url.includes('#')), [], 'the sign-in is still in the history of the tab');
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
    assert.ok(JSON.parse(await page.js(`localStorage['pulsar.box']`)).rounds >= 600_000, 'one guess of the password costs too little work');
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

  it('the top says until when the account waits for its usage limit, and nothing after that moment', async t => {
    const github = new GitHub(), at = hours => new Date(Date.now() + hours * 36e5).toISOString().replace(/\.\d+/, '');
    github.change({waits_until: at(3)});
    const page = await signed(t, {github});
    await page.says('The agents wait until ');
    await page.says('the usage limit is reached');
    github.change({waits_until: at(-1)});
    await page.wait(`!document.body.innerText.includes('the usage limit is reached')`, 30);
    assert.deepEqual(page.errors, []);
  });
  it('the first screen says what holds the first goal back, and one tap leads to it', async t => {
    const goal = {cause: 'you', text: 'Fast waits for your answer on #12.', since: '2026-12-24T07:00:00Z', url: 'https://github.com/me/app/issues/12', old: false};
    const github = new GitHub(state({goal})), page = await signed(t, {github});
    await page.says('Fast waits for your answer on #12. Since 24 December');
    assert.deepEqual(await page.js(`[...document.querySelectorAll('.goal a')].map(a => a.href)`), [goal.url]);
    github.change({goal: {...goal, old: true, url: 'https://evil.example/'}});
    await page.says('GitHub does not answer, so this is old.');
    assert.equal(await page.js(`document.querySelectorAll('.goal a').length`), 0);
    assert.deepEqual(page.errors, []);
  });

  it('the sentence on the first goal reads at 320 pixels, by day and by night', async t => {
    const long = `${'Longname'.repeat(8)} waits in a circle: #1003 waits for #1005, #1005 waits for #1007, and #1007 waits for #1003.`;
    const goal = {cause: 'circle', text: long, since: '2026-12-24T07:00:00Z', url: 'https://github.com/me/app/issues/12', old: true};
    const page = await signed(t, {github: new GitHub(state({goal}))});
    await page.call('Emulation.setDeviceMetricsOverride', {width: 320, height: 800, deviceScaleFactor: 1, mobile: true});
    await page.says('Open it');
    for (const scheme of ['light', 'dark']) {
      await page.call('Emulation.setEmulatedMedia', {features: [{name: 'prefers-color-scheme', value: scheme}]});
      assert.ok(await page.js(`matchMedia('(prefers-color-scheme: ${scheme})').matches`));
      // The line of the milestones scrolls on purpose, and what a drawing holds is cut at its edge.
      const wide = await page.js(`[...document.querySelectorAll('body *')].filter(e => !e.closest('#trace') && !e.ownerSVGElement)
        .filter(e => { const r = e.getBoundingClientRect(); return r.width && (r.left < -0.5 || r.right > 320.5 || e.closest('.goal') && e.scrollWidth > e.clientWidth + 1); })
        .map(e => e.outerHTML.slice(0, 120))`);
      assert.deepEqual(wide, [], `wider than the screen, ${scheme}`);
      // The contrast of each text of the sentence against the colour behind it: WCAG asks for 4.5.
      const faint = await page.js(`{const light = rgb => rgb.match(/[0-9.]+/g).slice(0, 3).map(v => v / 255).map(v => v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4).reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i], 0);
        const ratio = (a, b) => (Math.max(light(a), light(b)) + 0.05) / (Math.min(light(a), light(b)) + 0.05);
        let under = document.querySelector('.goal');
        while (under && getComputedStyle(under).backgroundColor === 'rgba(0, 0, 0, 0)' && getComputedStyle(under).backgroundImage === 'none') under = under.parentElement;
        const behind = getComputedStyle(under ?? document.body).backgroundColor;
        const texts = [...document.querySelectorAll('.goal p, .goal span, .goal a')];
        [texts.length, texts.map(e => ({text: e.textContent.slice(0, 40), ratio: ratio(getComputedStyle(e).color, behind)})).filter(x => !(x.ratio >= 4.5))];}`);
      assert.ok(faint[0] >= 5, `only ${faint[0]} texts of the sentence were looked at`);
      assert.deepEqual(faint[1], [], `too faint, ${scheme}`);
    }
    assert.deepEqual(page.errors, []);
  });

  it('what a question is about reads at 320 and at 1440 pixels, by day and by night', async t => {
    const page = await signed(t, {github: new GitHub(state({asks: [{...question, matter: 'protected'}]}))});
    await page.says('Needs a file that only you change');
    for (const width of [320, 1440]) {
      await page.call('Emulation.setDeviceMetricsOverride', {width, height: 800, deviceScaleFactor: 1, mobile: width < 500});
      for (const scheme of ['light', 'dark']) {
        await page.call('Emulation.setEmulatedMedia', {features: [{name: 'prefers-color-scheme', value: scheme}]});
        assert.ok(await page.js(`matchMedia('(prefers-color-scheme: ${scheme})').matches`));
        // On the screen, not cut, and with the contrast that WCAG asks for against the colour behind it.
        const [shown, inside, ratio] = await page.js(`{const light = rgb => rgb.match(/[0-9.]+/g).slice(0, 3).map(v => v / 255).map(v => v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4).reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i], 0);
          const tag = document.querySelector('article.one .tag'), r = tag.getBoundingClientRect();
          let under = tag;
          while (under && getComputedStyle(under).backgroundColor === 'rgba(0, 0, 0, 0)') under = under.parentElement;
          const [one, other] = [getComputedStyle(tag).color, getComputedStyle(under ?? document.body).backgroundColor].map(light);
          [r.width > 0 && r.height > 0, r.left >= -0.5 && r.right <= ${width}.5 && tag.scrollWidth <= tag.clientWidth + 1, (Math.max(one, other) + 0.05) / (Math.min(one, other) + 0.05)];}`);
        assert.ok(shown && inside, `not to read at ${width} pixels, ${scheme}`);
        assert.ok(ratio >= 4.5, `too faint at ${width} pixels, ${scheme}: ${ratio}`);
      }
    }
    assert.deepEqual(page.errors, []);
  });

  it('the advice of the supervisor and what is written to it read at 320 and 1440 pixels, by day and by night, with the keyboard alone', async t => {
    const advice = {text: 'I found that the two tasks share one file.\n\n    I would choose Yes. I do not know <b>how long</b> the second one takes.', when: stamp()};
    const supervisor = {on: true, messages: [{text: 'How is it going?', when: stamp(), reply: 'Two tasks wait for you.'}]};
    const page = await signed(t, {github: new GitHub(state({asks: [{...question, advice}], supervisor}))});
    await page.says('The supervisor advises');
    await page.says('<b>how long</b>');  // the words as they were written, and no markup
    const key = async name => {
      for (const type of ['keyDown', 'keyUp']) await page.call('Input.dispatchKeyEvent', {type, key: name, code: name, windowsVirtualKeyCode: name === 'Tab' ? 9 : 13, ...(type === 'keyDown' && name === 'Enter' && {text: '\r'})});
    };
    const narrow = async () => {
      for (const width of [320, 1440]) {
        await page.call('Emulation.setDeviceMetricsOverride', {width, height: 800, deviceScaleFactor: 1, mobile: width < 500});
        for (const scheme of ['light', 'dark']) {
          await page.call('Emulation.setEmulatedMedia', {features: [{name: 'prefers-color-scheme', value: scheme}]});
          const wide = await page.js(`[...document.querySelectorAll('.advice *, .said, .said *')]
            .filter(e => { const r = e.getBoundingClientRect(); return r.width && (r.left < -0.5 || r.right > ${width}.5); }).map(e => e.outerHTML.slice(0, 120))`);
          assert.deepEqual(wide, [], `wider than the screen at ${width} pixels, ${scheme}`);
        }
      }
    };
    await narrow();
    await tab(page, 'stars');
    await page.says('Two tasks wait for you.');
    await narrow();
    // Send by the keyboard: from the field one Tab reaches the button.
    await page.type('.mrow textarea', 'Which goes first?');
    await page.js(`document.querySelector('.mrow textarea').focus()`);
    await key('Tab');
    await key('Enter');
    const file = await sent(page);
    assert.deepEqual([file.do, file.text], ['write-to-watch', 'Which goes first?']);
    assert.deepEqual(page.errors, []);
  });

  it('with no supervisor on the page takes no message for it, and advice is taken back with one tap', async t => {
    const github = new GitHub(state({asks: [{...question, advice: {text: 'I would choose Yes.', when: stamp()}}], supervisor: {on: false, messages: []}}));
    const page = await signed(t, {github});
    await tab(page, 'stars');
    await page.says('No supervisor is on');
    assert.equal(await page.js(`!!document.querySelector('.mrow textarea')`), false);
    await tab(page, 'now');
    await page.press('Take it back');
    await page.wait(`!document.body.innerText.includes('I would choose Yes.')`);
    const file = await sent(page);
    assert.deepEqual([file.do, file.number, file.head], ['advice-back', Number(question.id.slice('issue-'.length)), question.head]);
    assert.deepEqual(page.errors, []);
  });

  it('a goal with long branch names reads at 320 pixels, in the list and on its page with the form open', async t => {
    const long = `agents/pulsar/${'longbranch'.repeat(9)}`, url = 'https://github.com/me/app/pull/1';
    const way = {branch: long, next: 'agents/pulsar/main', main: 'main', usual: 'agents/pulsar/main', ask: 'goal done', set_branch: long, set_next: '', ahead: 2, changes: [{number: 1, title: 'x'.repeat(90), url}], fault: ''};
    const one = state().milestones[0], task = {number: 5, title: 'A task', state: 'in-progress', url, branch: long};
    const page = await signed(t, {github: new GitHub(state({milestones: [{...one, way}], tasks: [task]}))});
    await page.call('Emulation.setDeviceMetricsOverride', {width: 320, height: 800, deviceScaleFactor: 1, mobile: true});
    const wide = () => page.js(`[...document.querySelectorAll('main *')].filter(e => !e.ownerSVGElement)
      .filter(e => { const r = e.getBoundingClientRect(); return r.width && (r.left < -0.5 || r.right > 320.5); }).map(e => e.outerHTML.slice(0, 120))`);
    await tab(page, 'work');
    await page.says('2 changes ahead');
    assert.deepEqual(await wide(), [], 'the list of goals is wider than the screen');
    await tab(page, 'work/7');
    await page.press('Change the branch');
    await page.wait(`!!document.querySelector('#way-next')`);
    await page.js(`document.querySelector('.way-of details').open = true`);
    assert.deepEqual(await wide(), [], 'the page of the goal is wider than the screen');
    assert.deepEqual(page.errors, []);
  });

  it('a goal on the usual branch offers no next branch, and a saved one shows the way that the computer takes', async t => {
    const way = {branch: 'agents/pulsar/main', next: 'main', main: 'main', usual: 'agents/pulsar/main', ask: 'goal done', set_branch: '', set_next: '', ahead: 0, changes: [], fault: ''};
    const one = state().milestones[0], page = await signed(t, {github: new GitHub(state({milestones: [{...one, way}]}))});
    await tab(page, 'work/7');
    await page.press('Change the branch');
    const next = () => page.js(`!!document.querySelector('#way-next')`);
    assert.equal(await next(), false);
    await page.type('#way-branch', 'agents/pulsar/night');
    assert.equal(await next(), true);
    await page.type('#way-branch', 'agents/pulsar/main');
    assert.equal(await next(), false);
    const read = await inPage(page, 'logic', `const way = ${JSON.stringify({...way, branch: 'agents/pulsar/night', next: 'agents/pulsar/main', set_branch: 'agents/pulsar/night'})};
      return m.ahead({milestones: [{number: 7, way}], asks: [], constellations: [], computers: [], talks: [], jobs: []}, [{phase: 'sent', body: {do: 'milestone-way', number: 7, branch: '', next: '', ask: 'goal done'}}]).milestones[0].way;`);
    assert.deepEqual([read.branch, read.next], ['agents/pulsar/main', 'main']);
  });

  it('each question says in words what it is about, and one of an older pulsar says nothing', async t => {
    const words = {work: 'A choice about the work', protected: 'Needs a file that only you change', fact: 'Asks for what you know', danger: 'Only you can decide'};
    const said = `document.querySelector('article.one .tag')?.textContent ?? ''`;
    for (const [matter, expected] of [...Object.entries(words), [undefined, ''], ['constructor', ''], ['<b>work</b>', '']]) {
      const page = await signed(t, {github: new GitHub(state({asks: [{...question, matter}]}))});
      await page.says('May we?');
      assert.equal(await page.js(said), expected, `${matter}`);
    }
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

  it('a computer that takes the mark of the device gets it with each request', async t => {
    const page = await signed(t, {github: new GitHub(state({marks: true}))});
    await page.press('Pause');
    assert.deepEqual(await sent(page), {do: 'pause'});  // `sent` compares the mark
  });

  it('a setting is one request with the constellation, the agent, the key and the value', async t => {
    const page = await signed(t);
    await tab(page, 'stars');
    await page.js(`document.querySelector('.map g[role=button]').dispatchEvent(new MouseEvent('click', {bubbles: true}))`);
    await page.says('Builder in Nightly');
    await page.js(`{const e = document.querySelectorAll('.pan select')[1]; e.value = 'low'; e.dispatchEvent(new Event('change', {bubbles: true}));}`);
    assert.deepEqual(await sent(page), {do: 'set', constellation: 'nightly', agent: 'builder', key: 'effort', value: 'low'});
  });

  // Two copies, A and B, each with its own task.
  const copies = more => {
    const run = (number, task) => ({agent: 'builder', since: stamp(), does: `Works on #${number}: ${task}`, url: `https://github.com/me/app/issues/${number}`, restless_until: '2027-01-01T08:00:00Z',
      stops: '', branch: 'agents/pulsar/main', run: `2026-12-27T0${number}:00:00Z`, prefer: ''});
    const [one] = state().constellations;
    return state({asks: [], constellations: [{...one, running: run(5, 'The list'), most: 4, copies: [{id: 'nightly-b', letter: 'b', running: run(6, 'The map')}], ...more}]});
  };
  it('two copies each show their own task, and one of them stops alone', async t => {
    const page = await signed(t, {github: new GitHub(copies())});
    await tab(page, 'stars');
    for (const words of ['Nightly A', 'Works on #5: The list', 'Nightly B', 'Works on #6: The map', 'Copies at work']) await page.wait(`document.querySelector('.map').textContent.toLowerCase().includes(${JSON.stringify(words.toLowerCase())})`);
    await page.press('Stop Nightly B');
    assert.deepEqual(await sent(page), {do: 'copy-stop', constellation: 'nightly-b', started: '2026-12-27T06:00:00Z', undo: false});
  });

  it('one more copy is started with an end and what goes first, and two taps start one', async t => {
    const page = await signed(t, {github: new GitHub(copies({copies: []}))});
    await tab(page, 'stars');
    assert.equal(await page.js(`document.querySelectorAll('.copy').length`), 0, 'one copy has no row of its own');
    const plus = `document.querySelector('[aria-label="One more copy of Nightly"]')`;
    await page.press('One more copy of Nightly');
    await page.wait(`${plus}.disabled`);
    const {until, ...asked} = await sent(page);
    assert.ok(Date.parse(until) > Date.now());
    assert.deepEqual(asked, {do: 'another', constellation: 'nightly', prefer: null, after: '2026-12-27T05:00:00Z'});
  });

  it('news stands apart from what stopped, and only news can be closed', async t => {
    const since = '2026-12-01T00:00:00Z', troubles = [{text: 'No state.', since}, {text: 'This computer took your settings.', since, news: 'settings-taken'}];
    const page = await signed(t, {github: new GitHub(state({troubles}))});
    await page.says('Something needs a look');
    assert.deepEqual(await page.js(`[...document.querySelectorAll('main .note')].map(n => [n.textContent.includes('No state.'), n.textContent.includes('your settings'), [...n.querySelectorAll('button')].map(b => b.textContent)]).filter(n => n[0] || n[1])`),
      [[true, false, []], [false, true, ['Close']]]);
    await page.press('Close');
    assert.deepEqual(await sent(page), {do: 'news-close', news: 'settings-taken', since});
    assert.equal(await page.js(`document.querySelector('main').textContent.includes('your settings')`), false);
    page.github.result(true, 'It is closed.', {troubles: [troubles[0]]});
    await page.says('Something needs a look');
    assert.equal(await page.js(`document.querySelector('main').textContent.includes('your settings')`), false);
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

  // A press can take its own button away. The views and their buttons are found on the way, so a new one is in the case by itself.
  it('no press of a button in the views of the demo leaves the keyboard nowhere', async t => {
    // Several tabs press at once, each on a page of its own: one after the other, the suite would take too long.
    const tabs = await Promise.all([1, 2, 3, 4].map(() => open(t, {path: '/?demo'})));
    const BUTTONS = `[...document.querySelectorAll('button')].filter(e => !e.disabled && e.getClientRects().length)`;
    const NAMES = `${BUTTONS}.map(e => e.getAttribute('aria-label') || e.textContent)`;
    const queue = [], seen = new Set(), lost = [], views = new Set();
    const view = name => { if (!views.has(name)) { views.add(name); queue.push({view: name, path: []}); } };
    ['now', 'stars', 'report', 'work'].forEach(view);
    const tried = async (page, {view: start, path}, turn) => {
      await page.go(`${site.address}/?demo&turn=${turn}#${start}`);
      await page.wait(`!!document.querySelector('main section')`);
      await openAll(page, 'main details:not(.more)');
      for (const name of path) {
        await page.wait(`${NAMES}.includes(${JSON.stringify(name)})`);
        await page.js(`{const e = ${BUTTONS}.find(e => (e.getAttribute('aria-label') || e.textContent) === ${JSON.stringify(name)}); e.focus(); e.click();}
          new Promise(done => setTimeout(done, 100))`);
      }
      if (path.length && await page.js(`document.activeElement === document.body`)) lost.push(`${start}: ${path.join(' → ')}`);
      // A view that a press leads to is tried from its own address. On the same view, a button can show another one.
      const at = await page.js(`location.hash.slice(1)`);
      if (at !== start) return view(at);
      if (path.length > 1) return;
      await openAll(page, 'main details:not(.more)');
      (await page.js(`[...document.querySelectorAll('main a[href^="#"]')].map(a => a.getAttribute('href').slice(1))`)).forEach(view);
      for (const name of await page.js(NAMES)) {
        if (!seen.has(`${at} ${name}`)) { seen.add(`${at} ${name}`); queue.push({view: start, path: [...path, name]}); }
      }
    };
    for (let turn = 0; turn < queue.length;) {
      const wave = queue.slice(turn, turn + tabs.length);
      await Promise.all(wave.map((item, k) => tried(tabs[k], item, turn + k)));
      turn += wave.length;
    }
    assert.deepEqual(lost.sort(), []);
    for (const name of ['now', 'stars', 'stars/edit', 'stars/new', 'report', 'work', 'work/2', 'work/new']) assert.ok(views.has(name), `never seen: ${name}, only ${[...views]}`);
    assert.ok(seen.has('now Question 2 of 4') && seen.has('stars/edit Cancel'), [...seen].join('\n'));
    for (const page of tabs) assert.deepEqual(page.errors, []);
  });

  // Where the keyboard goes when the pressed button is gone: to what took its place, the next thing of the list, or the heading.
  it('after a press that takes its button away, the keyboard stands at what took its place', async t => {
    const HERE = `(e => e.getAttribute('aria-label') || (e.matches('input') ? e.id : e.textContent))(document.activeElement)`;
    const rows = [['now', 'Question 2 of 4', 'Question 2 of 4'], ['stars', 'Stop Code-Gardeners A', 'Undo the stop of Code-Gardeners A'], ['stars', 'Stop Team-B', 'See it'],
      ['stars/edit', 'Remove Task-Radar', 'Keep Task-Radar'], ['stars/edit', 'Cancel', 'Constellations'], ['work', 'Change order', 'Change the order'],
      ['work/2', 'Change the branch', 'way-branch'], ['work/2', 'Change the branch', 'Cancel', 'Change the branch'], ['stars', 'Task-Radar restless', 'Cancel', 'Task-Radar restless']];
    for (const [n, [view, ...names]] of rows.entries()) {
      const want = names.pop(), page = await open(t, {path: `/?demo&row=${n}#${view}`});
      for (const name of names) {
        const find = `[...document.querySelectorAll('main button')].find(e => (e.getAttribute('aria-label') || e.textContent) === ${JSON.stringify(name)})`;
        await page.wait(`!!${find}`);
        await page.js(`{const e = ${find}; e.focus(); e.click();}`);
      }
      await page.wait(`${HERE}.startsWith(${JSON.stringify(want)})`);
    }
  });

  // New data removes a button too, here a question that is answered elsewhere: nothing moves the keyboard for that.
  it('new data that arrives by itself never moves the keyboard', async t => {
    const page = await signed(t);
    await page.says('May we?');
    // A tap on a choice selects it, and the button stays. The news that takes it away comes later.
    await page.js(`{const e = document.querySelector('main .pick button'); e.focus(); e.click();}`);
    page.github.change({asks: []});
    await later(page, 1);
    await page.says('You are done.');
    assert.equal(await page.js(`document.activeElement === document.body`), true);
  });

  // The next needs a real Chrome: its Tab key, its layout, its colours and its tree of names.
  it('each view of the demo works by keyboard alone and reads, at 320 and 1440 pixels, by day and by night', async t => {
    const page = await open(t, {path: '/?demo'});
    await page.wait(`!!document.querySelector('nav')`);
    const views = ['now', 'stars', 'report', 'work', 'work/2', 'work/jobs', 'work/new', 'stars/edit', 'stars/new'];
    const wrong = [];
    for (const width of [320, 1440]) {
      await page.call('Emulation.setDeviceMetricsOverride', {width, height: 900, deviceScaleFactor: 1, mobile: width < 700});
      for (const view of views) {
        const at = `${view} at ${width}`;
        await tab(page, view);
        await openAll(page, 'main details:not(.more)');
        await page.js('new Promise(done => setTimeout(done, 1000))');
        await walk(page, at).catch(error => wrong.push(error.message));
        await named(page, at).catch(error => wrong.push(error.message));
        for (const scheme of ['light', 'dark']) {
          await page.call('Emulation.setEmulatedMedia', {features: [{name: 'prefers-color-scheme', value: scheme}]});
          // Nothing leaves the screen, but what stands in a part that scrolls by itself. Text has 4.5 to 1 against what lies under it.
          const faults = await page.js(`{const light = rgb => rgb.match(/[0-9.]+/g).slice(0, 3).map(v => v / 255).map(v => v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4).reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i], 0);
            const ratio = (a, b) => (Math.max(light(a), light(b)) + 0.05) / (Math.min(light(a), light(b)) + 0.05);
            const behind = e => { while (e && getComputedStyle(e).backgroundColor === 'rgba(0, 0, 0, 0)') e = e.parentElement; return getComputedStyle(e ?? document.body).backgroundColor; };
            const scrolls = e => { for (e = e.parentElement; e && e !== document.body; e = e.parentElement) if (getComputedStyle(e).overflowX !== 'visible') return true; return false; };
            const shown = [...document.querySelectorAll('#page *')].filter(e => e.getBoundingClientRect().width && getComputedStyle(e).visibility !== 'hidden');
            [...shown.filter(e => (e.getBoundingClientRect().left < -0.5 || e.getBoundingClientRect().right > ${width}.5) && !scrolls(e) && !e.closest('svg, .sr, .beam')).map(e => 'leaves the screen: ' + e.outerHTML.slice(0, 80)),
             ...shown.filter(e => e.matches('button:not(:disabled), a.btn, summary, h1, h2, h3, h4, p, small, dt, dd, label, li') && !e.closest('.sky, .hello') && e.textContent.trim())
               .filter(e => !(ratio(getComputedStyle(e).color, behind(e)) >= 4.5)).map(e => 'too faint: ' + e.textContent.trim().slice(0, 40))];}`);
          wrong.push(...faults.map(fault => `${fault}: ${scheme}, ${at}`));
        }
        await page.call('Emulation.setEmulatedMedia', {features: []});
      }
    }
    assert.equal(wrong.join('\n\n'), '');
    assert.deepEqual(page.errors, []);
  });

  moreLocks();
  cardCases();

  it('markup in the fields of the state stays text, and no script of it runs', t => hostileText(t, site));
  it('a link to another host than GitHub is no link', t => hostileLinks(t, site));

  // The page's policy would stop the markup too (Trusted Types), so that copy has neither.
  it('without the text nodes of h(), the case on markup fails', t => without(t, [
    ['js/dom.js', `if (typeof v !== 'object') return document.createTextNode(String(v));`, `if (typeof v !== 'object') { const t = document.createElement('template'); t.innerHTML = String(v); return t.content.firstChild ?? document.createTextNode(''); }`],
    ['index.html', `; require-trusted-types-for 'script'; trusted-types 'none'`, ''],
  ], hostileText, /markup became an element/));
  it('without the check in safe(), the case on links fails', t => without(t, [['js/dom.js', `return u.protocol === 'https:' && u.hostname === 'github.com' && !u.username && !u.port ? u.href : '';`, 'return u.href;']], hostileLinks, /a link leads away from GitHub/));
  it('without the count of wrong passwords, the case on ten tries fails', t => without(t, [['js/vault.js', 'localStorage.setItem(COUNT, String(n));', '']], tenTries, /the words after wrong password 2/));
  it('without the check of what a token opens, the case on a wide token fails', t => without(t, [['js/github.js', `throw new Problem('wide');`, ';']], wideToken, /never came: .*opens other private/));
  it('without the lock after 15 minutes, the case on it fails', t => without(t, [['js/main.js', 'Date.now() - used > IDLE &&', 'false &&']], idleLock, /never came: .*Welcome back/));
  it('without the refusal of a merge, the case on it fails', t => without(t, [['js/logic.js', `throw new Error('a merge happens on GitHub');`, ';']], notNow, /the page made .* to a merge/));
});
