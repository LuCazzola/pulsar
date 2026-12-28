// The screen Phones of the local app in a headless Chrome, with a stand-in for the program: what it looks like, and the
// keyboard. It needs Chrome, as page.test.mjs does: CHROME=<path> names one.
import assert from 'node:assert/strict';
import {mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {after, before, describe, it} from 'node:test';
import {Browser, Page, serve} from './browser.mjs';

const read = name => readFile(new URL(`../../crates/app/web/${name}`, import.meta.url), 'utf8');
// As the program puts them together: the style of the page with no font, then the layout of the app.
const style = async () => (await read('../../../web/page.css')).split('\n').filter(line => !line.startsWith('@font-face')).join('\n') + await read('app.css');
const SCREENS = ['needs', 'repositories', 'phones', 'board', 'places', 'accounts', 'pulsar'];
const LONG = 'x'.repeat(28);
const ANSWERS = {
  '/state': {version: '9.9.9'},
  '/phones': {
    devices: [{name: LONG, ends: '2027-01-01', standing: 'signed-in', last: '2026-12-01 10:00 UTC'}],
    unnamed: {ends: '2027-01-01', standing: 'again'},
  },
  '/phones/computers': {computers: [{name: 'W'.repeat(40), seen: '2026-12-01 10:00 UTC'}]},
  '/phones/page': {set_up: true, secret: false, repos: [{repo: LONG.repeat(3), on: true}, {repo: 'demo', on: false}], name: 'W'.repeat(40)},
  '/phones/page/on': {needs: 'code', why: `${'o'.repeat(39)}/${'r'.repeat(60)}`},
  '/phones/what-follows': {others: [LONG, 'laptop'], token: `pulsar-page-${LONG}`},
  '/phones/form': {form: 'https://github.com/settings/personal-access-tokens/new', repository: `${'o'.repeat(39)}/${'r'.repeat(60)}`},
  '/phones/add': {code: Array.from({length: 57}, (_, y) => Array.from({length: 57}, (_, x) => (x + y) % 2).join(''))},
  '/pulsar': {
    running: '9.9.9', installed: '10.0.0', back: '9.9.8', account: `/home/${LONG}${LONG}${LONG}/.claude`,
    found: {there: '10.0.0', newer: '11.0.0', news: ['new since 10.0.0:', `- ${'word'.repeat(60)}`]},
    work: {title: 'Update', lines: [`$ ${'x'.repeat(200)}`], ok: false},
    health: {running: false, items: [{repo: `${'o'.repeat(39)}/${'r'.repeat(60)}`, name: 'n'.repeat(80), found: 'wrong', words: 'w'.repeat(120), repair: 'labels'}]},
  },
};
const CONTROLS = `[...document.querySelectorAll('a[href], button, input')].filter(e => !e.disabled && e.getBoundingClientRect().width && e.checkVisibility())`;

// Nothing is wider than the screen, and the Tab key reaches each control.
async function reads(page) {
  const key = async (name, number) => {
    for (const type of ['keyDown', 'keyUp']) await page.call('Input.dispatchKeyEvent', {type, key: name, code: name, windowsVirtualKeyCode: number});
  };
  for (const width of [320, 1440]) {
    for (const scheme of ['light', 'dark']) {
      await page.call('Emulation.setDeviceMetricsOverride', {width, height: 900, deviceScaleFactor: 1, mobile: width < 700});
      await page.call('Emulation.setEmulatedMedia', {features: [{name: 'prefers-color-scheme', value: scheme}]});
      const wide = await page.js(`[...document.querySelectorAll('body *')].filter(e => { const r = e.getBoundingClientRect(); return r.width && (r.left < -0.5 || r.right > ${width}.5); }).map(e => e.outerHTML.slice(0, 120))`);
      assert.deepEqual(wide, [], `wider than the screen at ${width}, ${scheme}`);
      assert.ok(await page.js(`document.documentElement.scrollWidth <= ${width}`), `the page scrolls sideways at ${width}, ${scheme}`);
    }
  }

  await page.js(`document.activeElement.blur(); window.focused = new Set(); document.addEventListener('focusin', e => window.focused.add(e.target))`);
  const count = await page.js(`${CONTROLS}.length`);
  for (let n = 0; n < 3 * count; n++) await key('Tab', 9);
  const missed = await page.js(`${CONTROLS}.filter(e => !window.focused.has(e)).map(e => e.outerHTML.slice(0, 120))`);
  assert.deepEqual(missed, [], 'the Tab key does not reach these');
}

describe('the screen Phones of the local app', () => {
  let chrome, site, folder;
  before(async () => {
    folder = await mkdtemp(join(tmpdir(), 'pulsar-app-'));
    const parts = await Promise.all(['app.js', ...SCREENS.map(name => `screens/${name}.js`)].map(read));
    const stand = `window.get = window.post = async address => JSON.stringify(${JSON.stringify(ANSWERS)}[address]);\n`;
    await writeFile(join(folder, 'app.js'), [stand, ...parts, 'start();\n'].join(''));
    await writeFile(join(folder, 'index.html'), `<!DOCTYPE html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><style>${await style()}</style><main id="app"></main><script src="app.js"></script>`);
    site = await serve(folder);
    chrome = new Browser();
  });
  after(async () => {
    await chrome?.close();
    site?.close();
    if (folder) await rm(folder, {recursive: true, force: true});
  });

  it('reads at 320 and 1440 pixels, by day and by night, and by keyboard alone', async t => {
    const page = await Page.open(chrome, `${site.address}/index.html`);
    t.after(() => page.close());
    const key = async (name, number, text) => {
      for (const type of ['keyDown', 'keyUp']) await page.call('Input.dispatchKeyEvent', {type, key: name, code: name, windowsVirtualKeyCode: number, ...(type === 'keyDown' && text && {text})});
    };
    // Enter on the button or input that `find` gives, which has the focus first.
    const enter = async find => { await page.wait(`!!(${find})`); await page.js(`(${find}).focus()`); await key('Enter', 13, '\r'); };
    const button = text => `[...document.querySelectorAll('button')].find(e => (e.getAttribute('aria-label') || e.textContent) === ${JSON.stringify(text)})`;

    await enter(button('Phones'));
    await page.says('Computers on the page');
    await enter(button(`Lock out ${LONG}`));
    await page.says('Yes, lock out');
    assert.equal(await page.js(`document.activeElement.getAttribute('aria-label')`), `No, keep ${LONG}`, 'the focus is not on the safe answer');
    await page.js(`{const [name, token] = document.querySelectorAll('input'); name.value = 'my-phone'; token.value = 'github_pat_abc';}`);
    await enter(button('Make the token on GitHub'));
    await page.says('Only select repositories');
    await enter(button('Show the code'));
    await page.says('Done, hide the code');
    await enter(button('Put demo on the page'));
    await page.says('Use this code');
    await enter(button('Save the name'));
    await page.says('Use this code');
    await enter(button('Type the code'));
    await page.says('Use this code');
    await enter(button(`Take ${LONG.repeat(3)} off the page`));
    await page.says('Yes, take it off');
    assert.equal(await page.js(`document.activeElement.textContent`), 'No, keep it', 'the focus is not on the safe answer');

    await reads(page);
    assert.deepEqual(page.errors, []);
  });

  it('shows the screen Pulsar at both widths, by day and by night, and by keyboard alone', async t => {
    const page = await Page.open(chrome, `${site.address}/index.html`);
    t.after(() => page.close());
    const pulsar = `[...document.querySelectorAll('nav button')].find(e => e.textContent === 'Pulsar')`;
    await page.wait(`!!(${pulsar})`);
    await page.js(`(${pulsar}).click()`);
    await page.says('Health check');
    await reads(page);
    assert.deepEqual(page.errors, []);
  });
});

const PATH = `/home/${'a'.repeat(40)}/${'b'.repeat(60)}`;
const REPOSITORIES = {
  '/link/found': {projects: [{repo: `acme/${LONG.repeat(3)}`, folder: `/home/${LONG.repeat(3)}`, shown: `/home/${LONG.repeat(3)}`}], stopped: true},
  '/link/from-github': {repos: [`acme/${LONG.repeat(3)}`, 'acme/site']},
  '/link/where': {folder: `/home/${LONG.repeat(3)}`, shown: `/home/${LONG.repeat(3)}`, there: false, same: false},
  '/state': {version: '9.9.9'},
  '/repositories/list': {repos: [{repo: LONG.repeat(3), paused: true, reason: PATH, waits: true, squads: [LONG, LONG],
    account: {word: 'Claude account', folder: PATH, logged_in: false}, supervisor: {on: false, until: null, started: null, failed: PATH}}]},
  '/link': {running: false, folder: PATH, fault: PATH, question: {kind: 'plan', number: '0123456789', text: `${PATH}\n${'word '.repeat(60)}`},
    steps: [{kind: 'gate', name: 'tools', state: 'you', words: PATH, command: PATH}, {kind: 'command', words: PATH, command: PATH}]},
  '/repositories/look': {look: 'n', repo: LONG, commit: '0123456789', changes: [`environment.${LONG}`], branch: LONG, old_branch: 'main'},
  '/repositories/open': {name: LONG, sentence: PATH, before: null, after: PATH},
  '/repositories/what-goes': {text: `Goes:\n  ${PATH}`, seen: 'hash'},
};

describe('the screen Repositories of the local app', () => {
  let chrome, site, folder;
  before(async () => {
    folder = await mkdtemp(join(tmpdir(), 'pulsar-app-'));
    const parts = await Promise.all(['app.js', ...SCREENS.map(name => `screens/${name}.js`)].map(read));
    const stand = `window.get = window.post = async address => JSON.stringify(${JSON.stringify(REPOSITORIES)}[address]);\n`;
    await writeFile(join(folder, 'app.js'), [stand, ...parts, 'start();\n'].join(''));
    await writeFile(join(folder, 'index.html'), `<!DOCTYPE html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><style>${await style()}</style><main id="app"></main><script src="app.js"></script>`);
    site = await serve(folder);
    chrome = new Browser();
  });
  after(async () => {
    await chrome?.close();
    site?.close();
    if (folder) await rm(folder, {recursive: true, force: true});
  });

  it('reads at 320 and 1440 pixels, by day and by night, and by keyboard alone', async t => {
    const page = await Page.open(chrome, `${site.address}/index.html`);
    t.after(() => page.close());
    const key = async (name, number, text) => {
      for (const type of ['keyDown', 'keyUp']) await page.call('Input.dispatchKeyEvent', {type, key: name, code: name, windowsVirtualKeyCode: number, ...(type === 'keyDown' && text && {text})});
    };
    const enter = async find => { await page.wait(`!!(${find})`); await page.js(`(${find}).focus()`); await key('Enter', 13, '\r'); };
    const button = text => `[...document.querySelectorAll('button')].find(e => (e.getAttribute('aria-label') || e.textContent) === ${JSON.stringify(text)})`;

    await enter(button('Repositories'));
    await page.says('Start with this plan?');
    await enter(button(`Changed settings of ${LONG.repeat(3)}`));
    await page.says('Open each one before you say yes');
    await enter(button(`Open environment.${LONG} of ${LONG}`));
    await page.says('not set');
    await enter(button('Link a repository'));
    await page.says('The search stopped at its limit');
    await enter(button('From GitHub'));
    await enter(button('Pick of acme/site'));
    await page.says('into the new folder');
    // The four lengths of the supervisor open by keyboard, and are measured with the rest.
    await enter(button(`Supervisor: ${LONG.repeat(3)}`));
    await page.says('24 hours');

    const fits = async () => {
      for (const width of [320, 1440]) {
        for (const scheme of ['light', 'dark']) {
          await page.call('Emulation.setDeviceMetricsOverride', {width, height: 900, deviceScaleFactor: 1, mobile: width < 700});
          await page.call('Emulation.setEmulatedMedia', {features: [{name: 'prefers-color-scheme', value: scheme}]});
          const wide = await page.js(`[...document.querySelectorAll('body *')].filter(e => { const r = e.getBoundingClientRect(); return r.width && (r.left < -0.5 || r.right > ${width}.5); }).map(e => e.outerHTML.slice(0, 120))`);
          assert.deepEqual(wide, [], `wider than the screen at ${width}, ${scheme}`);
          assert.ok(await page.js(`document.documentElement.scrollWidth <= ${width}`), `the page scrolls sideways at ${width}, ${scheme}`);
        }
      }
    };
    await fits();
    await page.js(`document.activeElement.blur(); window.focused = new Set(); document.addEventListener('focusin', e => window.focused.add(e.target))`);
    const count = await page.js(`${CONTROLS}.length`);
    for (let n = 0; n < 3 * count; n++) await key('Tab', 9);
    const missed = await page.js(`${CONTROLS}.filter(e => !window.focused.has(e)).map(e => e.outerHTML.slice(0, 120))`);
    assert.deepEqual(missed, [], 'the Tab key does not reach these');

    await enter(`document.querySelector('.repos summary')`);
    await enter(button(`Take it off this computer of ${LONG.repeat(3)}`));
    await page.says('Yes, take it off');
    await fits();
    assert.deepEqual(page.errors, []);
  });
});

// The screen Board, with a task that can be handed over.
const BOARD = {
  '/state': {version: '9.9.9'},
  '/start': {needs: [], news: [], repos: [], repairs: [], unread: []},
  '/repositories': [[`acme/${LONG}`, LONG], ['acme/demo', 'demo']],
  '/board': {when: '2026-12-28T07:00:00Z', struggling: [`#5: ${'w'.repeat(120)}. More hands: can help.`], repeating: [],
    builders: [{squad: LONG, agent: 'gardener'}], squads: [LONG], most: 500,
    board: {missing: [], unseen: [], left_out: [], agents: [{name: 'builder', squads: [LONG], tasks: [5], changes: [8]}],
      goals: [{title: LONG.repeat(3), tasks: [{number: 5, state: 'changes-requested', title: 't'.repeat(90)}, {number: 6, state: 'ready-for-agent', title: LONG.repeat(4)}]}],
      changes: [{number: 8, author: 'builder', branch: 'agents/pulsar/builder/issue-5', into: 'agents/pulsar/main', draft: false, title: 'x'},
        {number: 10, author: 'gardener', branch: 'agents/pulsar/gardener/issue-6', into: 'agents/pulsar/main', draft: false, title: 'y'}],
      questions: [], waits: [], shared: [{first: 8, second: 10, why: 'it is the older one', files: ['a.rs']}]}},
};

describe('the screen Board of the local app', () => {
  let chrome, site, folder;
  before(async () => {
    folder = await mkdtemp(join(tmpdir(), 'pulsar-app-'));
    const parts = await Promise.all(['app.js', ...SCREENS.map(name => `screens/${name}.js`)].map(read));
    const stand = `window.get = async address => JSON.stringify(${JSON.stringify(BOARD)}[address.split('?')[0]]);
window.call = async address => ({json: async () => address.startsWith('/handover') ? {ok: true, lines: ['#5 is with gardener now']} : address.startsWith('/tell') ? {ok: true, lines: ['t1: it hears it']} : address.startsWith('/order') ? {ok: false, lines: ['that makes a circle']} : address.startsWith('/refresh') ? {} : JSON.parse(await window.get(address))});\n`;
    await writeFile(join(folder, 'app.js'), [stand, ...parts, 'start();\n'].join(''));
    await writeFile(join(folder, 'index.html'), `<!DOCTYPE html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><style>${await style()}</style><main id="app"></main><script src="app.js"></script>`);
    site = await serve(folder);
    chrome = new Browser();
  });
  after(async () => {
    await chrome?.close();
    site?.close();
    if (folder) await rm(folder, {recursive: true, force: true});
  });

  it('reads at both widths, by day and by night, and hands a task over by keyboard alone', async t => {
    const page = await Page.open(chrome, `${site.address}/index.html`);
    t.after(() => page.close());
    const key = async (name, number, text) => {
      for (const type of ['keyDown', 'keyUp']) await page.call('Input.dispatchKeyEvent', {type, key: name, code: name, windowsVirtualKeyCode: number, ...(type === 'keyDown' && text && {text})});
    };
    const enter = async find => { await page.wait(`!!(${find})`); await page.js(`(${find}).focus()`); await key('Enter', 13, '\r'); };
    const button = text => `[...document.querySelectorAll('button')].find(e => (e.getAttribute('aria-label') || e.textContent) === ${JSON.stringify(text)})`;

    const board = `[...document.querySelectorAll('nav button')].find(e => e.textContent === 'Board')`;
    await page.wait(`!!(${board})`);
    await page.js(`(${board}).click()`);
    await page.says('Who struggles');
    await reads(page);
    await enter(button('Tell the squad about #5'));
    await page.says('500 signs left');
    await reads(page);
    await page.js(`document.querySelector('.handover textarea').value = 'keep the name'`);
    await enter(button('Yes, tell the squad about #5'));
    await page.says('t1: it hears it');
    const under = `document.querySelector('[aria-label="More for #5"]')`;
    await enter(under);
    await enter(button('#5 goes first'));
    await page.says('is done.');
    await reads(page);
    await enter(button('Yes, #5 goes first'));
    await page.says('that makes a circle');
    await enter(button('Keep the order of #5'));
    await enter(under);
    await enter(button('Hand over #5'));
    await page.says('What moves: #5 goes from builder to gardener');
    await reads(page);
    await page.js(`document.querySelector('.handover input').value = 'it is stuck'`);
    await enter(button('Yes, hand over #5'));
    await page.says('#5 is with gardener now');
    assert.deepEqual(page.errors, []);
  });
});
