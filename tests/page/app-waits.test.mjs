// A button of the local app that waits for an answer: it keeps the keyboard, takes no second press, and says that it
// waits. It needs Chrome, as page.test.mjs does, and the stand-in for it runs these cases too: CHROME=tests/page/standin.mjs
import assert from 'node:assert/strict';
import {mkdtemp, readdir, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {after, before, describe, it} from 'node:test';
import {Browser, Page, serve} from './browser.mjs';

const read = name => readFile(new URL(`../../crates/app/web/${name}`, import.meta.url), 'utf8');
const standin = !!process.env.CHROME?.endsWith('standin.mjs');
const SCREENS = ['needs', 'repositories', 'phones', 'board', 'places', 'accounts', 'pulsar'];

const ANSWERS = {
  '/state': {version: '9.9.9'},
  '/start': {needs: [{repo: 'demo', text: 'A key is refused: run `pulsar app --key <file>`', next: '', screens: [], commands: [], terminal: true}],
    news: [], repos: [], repairs: [], unread: []},
  '/repositories': [['acme/demo', 'demo']],
  '/board': {when: '2026-12-28T07:00:00Z', struggling: [], repeating: [], builders: [{squad: 'day', agent: 'gardener'}], squads: ['night', 'day'], most: 500,
    board: {missing: [], unseen: [], left_out: [], agents: [{name: 'builder', squads: ['night'], tasks: [5], changes: [8]}],
      goals: [{title: 'Ship', tasks: [{number: 5, state: 'changes-requested', title: 'one'}, {number: 6, state: 'ready-for-agent', title: 'two'}]}],
      changes: [{number: 8, author: 'a', branch: 'agents/pulsar/builder/issue-5', into: 'main', draft: false, title: 'x'},
        {number: 10, author: 'b', branch: 'agents/pulsar/gardener/issue-6', into: 'main', draft: false, title: 'y'}],
      questions: [], waits: [], shared: [{first: 8, second: 10, why: 'it is the older one', files: ['a.rs']}]}},
  '/phones': {devices: [{name: 'old', ends: '2027-01-01', standing: 'signed-in', last: 'today'}]},
  '/phones/computers': {computers: []},
  '/phones/page': {set_up: true, secret: false, name: 'desk', repos: [{repo: 'acme/site', on: true}, {repo: 'demo', on: false}]},
  '/phones/what-follows': {others: [], token: 'pulsar-page-old'},
  '/pulsar': {running: '9.9.9', installed: '9.9.9', back: '9.9.8', account: '/a', found: {there: '10.0.0', newer: '10.0.0', news: ['new']}, work: null, health: null},
};
// The program of the cases: a request whose address starts with `window.HOLD` gets its answer only when a case gives it.
const STAND = `window.ANSWERS = ${JSON.stringify(ANSWERS)};
window.sent = []; window.held = []; window.HOLD = null;
const program = (address) => {
  window.sent.push(address);
  const now = () => window.ANSWERS[address.split('?')[0]] ?? {};
  if (window.HOLD === null || !address.startsWith(window.HOLD)) return Promise.resolve(JSON.parse(JSON.stringify(now())));
  return new Promise((done, fail) => window.held.push({done, fail}));
};
window.get = window.post = async address => JSON.stringify(await program(address));
window.send = body => program('/send ' + body.act);
window.call = async address => { const answer = await program(address); return {json: async () => answer}; };\n`;

const find = name => `[...document.querySelectorAll('button, summary, a')].find(e => (e.getAttribute('aria-label') || e.textContent) === ${JSON.stringify(name)})`;
const ON = `(document.activeElement.getAttribute('aria-label') || document.activeElement.textContent)`;
// Where the keyboard is: never on the page as a whole, and on no element that is gone or switched off.
const SOMEWHERE = `document.activeElement !== document.body && document.activeElement.isConnected && !document.activeElement.disabled`;

describe('a button of the local app that waits', () => {
  let chrome, site, folder;
  before(async () => {
    folder = await mkdtemp(join(tmpdir(), 'pulsar-app-'));
    const parts = await Promise.all(['app.js', ...SCREENS.map(name => `screens/${name}.js`)].map(read));
    await writeFile(join(folder, 'app.js'), [STAND, ...parts, 'start();\n'].join(''));
    await writeFile(join(folder, 'index.html'), '<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><title>Local page</title></head><body><main id="app"></main><script src="app.js"></script></body>');
    site = await serve(folder);
    chrome = new Browser();
  });
  after(async () => {
    await chrome?.close();
    site?.close();
    if (folder) await rm(folder, {recursive: true, force: true});
  });

  async function open(t, screen) {
    const page = await Page.open(chrome, `${site.address}/index.html`);
    t.after(() => page.close());
    // The stand-in has no keys: there Enter on a button is its click, as in a browser.
    const key = async () => {
      if (standin) return page.js(`document.activeElement.click()`);
      for (const type of ['keyDown', 'keyUp']) await page.call('Input.dispatchKeyEvent', {type, key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, ...(type === 'keyDown' && {text: '\r'})});
    };
    // Enter on the control with this name, which has the focus first.
    page.enter = async name => { await page.wait(`!!(${find(name)})`); await page.js(`(${find(name)}).focus()`); await key(); };
    page.again = key;
    await page.wait(`!!(${find(screen)})`);
    await page.js(`(${find(screen)}).click()`);
    return page;
  }

  // The ways to each button: what opens it, its name, and the request that it waits for.
  const board = (name, hold, before = [], refusal = {ok: false, lines: ['refused by the command']}, done = {ok: true, lines: ['it is done']}) =>
    ({screen: 'Board', before, name, hold, done, refusal, says: 'refused by the command'});
  const phones = (name, hold, before = [], done = {done: 'it is done', note: ''}) =>
    ({screen: 'Phones', before, name, hold, done, refusal: {fault: 'refused by pulsar'}, says: 'refused by pulsar'});
  const pulsar = (name, act) =>
    ({screen: 'Pulsar', before: [], name, hold: `/send ${act}`, done: {ok: true, lines: []}, refusal: {ok: false, lines: ['refused by pulsar']}, says: 'refused by pulsar'});
  const BUTTONS = [
    {...board('Look again at GitHub', '/board', [], {fault: 'refused by the command'}, ANSWERS['/board']), shown: 'Who struggles'},
    board('Put #5 before #6', '/order'),
    board('Yes, tell the squad about #5', '/tell', ['Tell the squad about #5']),
    board('Yes, #5 goes first', '/order', ['More for #5', '#5 goes first']),
    {...board('Yes, hand over #5', '/handover', ['More for #5', 'Hand over #5']), fill: `document.querySelector('[aria-label="Reason to hand over #5"]').value = 'stuck'`},
    phones('Put demo on the page', '/phones/page/on'),
    phones('Save the name', '/phones/page/on'),
    phones('Type the code', '/phones/page/on'),
    phones('Yes, take it off', '/phones/page/off', ['Take acme/site off the page']),
    {...phones('Show the code', '/phones/add', [], {code: ['1']}), fill: `{const [name, token] = document.querySelectorAll('.cards input'); name.value = 'my-phone'; token.value = 'github_pat_abc';}`},
    phones('Yes, lock out old', '/phones/lock-out', ['Lock out old'], {token: 'pulsar-page-old', tokens: 'https://github.com/settings/tokens', notes: []}),
    pulsar('Look for an update', 'look-for-update'),
    pulsar('Update to 10.0.0', 'update'),
    pulsar('Go back to version 9.9.8', 'go-back'),
    pulsar('Run the health check', 'health'),
  ];
  const sent = (page, one) => page.js(`window.sent.filter(a => a.startsWith(${JSON.stringify(one.hold)})).length`);

  // The button is pressed with Enter, and the app waits for its answer.
  async function press(t, one) {
    const page = await open(t, one.screen);
    for (const name of one.before) await page.enter(name);
    await page.wait(`!!(${find(one.name)})`);
    if (one.fill) await page.js(one.fill);
    const before = await sent(page, one);
    await page.js(`window.HOLD = ${JSON.stringify(one.hold)}`);
    await page.enter(one.name);
    await page.wait(`window.held.length === 1`);
    page.before = before;
    return page;
  }
  const answer = async (page, how) => {
    await page.js(how === null ? `window.held.shift().fail(new Error('nothing answered'))` : `window.held.shift().done(${JSON.stringify(how)})`);
    await page.js(`new Promise(done => setTimeout(done, 100))`);
  };

  for (const one of BUTTONS) {
    it(`${one.name}: keeps the keyboard, says that it waits, and sends once`, async t => {
      const page = await press(t, one);
      assert.ok(await page.js(SOMEWHERE), 'the keyboard is nowhere while the app waits');
      // The button says that it waits, or it is gone and the keyboard is on what the app said.
      const state = await page.js(`(() => { const b = ${find(one.name)}; return b ? [b.getAttribute('aria-disabled'), b.disabled] : null; })()`);
      if (state) assert.deepEqual(state, ['true', false]);
      await page.again();
      await page.js(`(${find(one.name)})?.click()`);
      assert.equal(await sent(page, one), page.before + 1, 'a second press sent again');
      await answer(page, one.done);
      assert.ok(await page.js(SOMEWHERE), 'the keyboard is nowhere after the answer');
      assert.deepEqual(page.errors, []);
    });

    for (const [what, how] of [['a refusal', one.refusal], ['no answer', null]]) {
      it(`${one.name}: keeps the keyboard after ${what}, and can be pressed again`, async t => {
        const page = await press(t, one);
        await answer(page, how);
        assert.ok(await page.js(SOMEWHERE), 'the keyboard is nowhere');
        if (how) await page.says(one.says);
        assert.equal(await page.js(`(${find(one.name)})?.getAttribute('aria-disabled') ?? null`), null, 'it still says that it waits');
        assert.deepEqual(page.errors, []);
      });
    }

    it(`${one.name}: an answer leaves the keyboard where the person moved it`, async t => {
      const page = await press(t, one);
      await page.js(`(${find('Accounts')}).focus()`);
      await answer(page, one.done);
      assert.equal(await page.js(ON), 'Accounts');
    });
  }

  it('a question of the phone page keeps the keyboard while the answer to its "yes" is out', async t => {
    const page = await open(t, 'Phones');
    await page.js(`window.HOLD = '/phones/page/on'`);
    await page.enter('Put demo on the page');
    await page.wait(`window.held.length === 1`);
    await answer(page, {needs: 'repository', repository: 'me/pulsar-page'});
    assert.equal(await page.js(ON), 'No, make nothing', 'the safe answer');
    await page.enter('Yes, make it');
    await page.wait(`window.held.length === 1`);
    assert.ok(await page.js(SOMEWHERE), 'the keyboard is nowhere while the app waits');
    await answer(page, {fault: 'refused by pulsar'});
    assert.ok(await page.js(SOMEWHERE), 'the keyboard is nowhere after the answer');
    assert.match(await page.js(`document.activeElement.textContent`), /refused by pulsar/);
  });

  it('a new look at the board keeps the keyboard on the control of the same name', async t => {
    const page = await press(t, BUTTONS[0]);
    await page.js(`(${find('Tell the squad about #6')}).focus()`);
    await answer(page, ANSWERS['/board']);
    assert.equal(await page.js(ON), 'Tell the squad about #6');
    assert.ok(await page.js(SOMEWHERE));
  });

  it('an update that goes on, and ends, never leaves the keyboard on the page as a whole', async t => {
    const page = await press(t, BUTTONS.find(one => one.name === 'Update to 10.0.0'));
    await page.js(`window.ANSWERS['/pulsar'].work = {title: 'Update', lines: ['$ one'], ok: null}`);
    await answer(page, {ok: true, lines: []});
    await page.says('You can leave this screen');
    assert.equal(await page.js(ON), 'Update to 10.0.0');
    assert.equal(await page.js(`document.activeElement.getAttribute('aria-disabled')`), 'true');
    // The offer is gone when the update is done.
    await page.js(`Object.assign(window.ANSWERS['/pulsar'], {found: null, work: {title: 'Update', lines: ['$ one'], ok: true}})`);
    await page.says('Done.');
    assert.ok(await page.js(SOMEWHERE), 'the keyboard is nowhere');
    assert.match(await page.js(`document.activeElement.textContent`), /Done\./);
  });

  it('a row that names `pulsar app --key` says that it needs a terminal', async t => {
    const page = await open(t, 'Needs you');
    await page.says('This needs a terminal');
    assert.equal(await page.js(`!!(${find('Repositories for demo: open the screen')})`), false);
  });
});

// One function makes a button wait. A button that is switched off loses the keyboard.
it('no screen switches a button off while it waits', async () => {
  const folder = new URL('../../crates/app/web/', import.meta.url);
  const files = ['app.js', ...(await readdir(new URL('screens/', folder))).map(name => `screens/${name}`)];
  const off = [];
  for (const file of files) {
    for (const line of (await read(file)).split('\n')) {
      if (/(?<!aria-)\bdisabled\b/.test(line.replace(/\/\/.*/, '')) || /aria-disabled|aria-busy/.test(line)) off.push(`${file}: ${line.trim()}`);
    }
  }
  assert.deepEqual(off, [
    'app.js: if (on) button.setAttribute("aria-disabled", "true");',
    'app.js: else button.removeAttribute("aria-disabled");',
    'app.js: const waiting = (button) => button.getAttribute("aria-disabled") === "true";',
    // Something is missing here, so this one stays switched off.
    'screens/repositories.js: yes.disabled = waiting.size > 0;',
  ]);
});
