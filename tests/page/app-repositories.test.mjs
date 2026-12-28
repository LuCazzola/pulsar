// The screen Repositories of the local app, with a stand-in for the program and for the document.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {test} from 'node:test';
import vm from 'node:vm';

const read = name => readFileSync(new URL(`../../crates/app/web/${name}`, import.meta.url), 'utf8');

class Element {
  constructor(tag) { Object.assign(this, {tag, children: [], textContent: '', attributes: {}, heard: {}, value: ''}); }
  append(...more) { this.children.push(...more); }
  replaceChildren(...more) { this.children = more; this.textContent = ''; }
  setAttribute(name, value) { this.attributes[name] = value; }
  addEventListener(type, act) { this.heard[type] = act; }
  focus() {}
  *all() { for (const child of this.children) { yield child; yield* child.all(); } }
}
const words = node => [node.textContent, ...node.children.map(words)].join(' ').replace(/\s+/g, ' ').trim();
const settle = () => new Promise(done => setTimeout(done, 20));
const HOSTILE = '<img src=x onerror=alert(1)>';
const REPO = {repo: 'demo', paused: true, reason: HOSTILE, squads: ['dream-team'], waits: true, account: {word: 'Claude account', folder: '/a', logged_in: true}, supervisor: {on: false, until: null, started: null, failed: null}};

async function screen(answers) {
  const asked = [], made = new Element('section');
  const context = vm.createContext({document: {createElement: tag => new Element(tag)}, setTimeout: () => {}});
  const ask = method => async (address, headers = {}) => {
    asked.push({method, address, headers: {...headers}});
    return JSON.stringify(answers[address] ?? {});
  };
  context.window = {get: ask('GET'), post: ask('POST')};
  vm.runInContext(`${read('app.js')}${read('screens/repositories.js')}`, context);
  vm.runInContext('(place) => screens[0].show(place)', context)(made);
  await settle();
  const buttons = () => [...made.all()].filter(one => one.tag === 'button');
  const press = async name => {
    const found = buttons().find(one => (one.attributes['aria-label'] ?? one.textContent) === name);
    assert.ok(found, `no button ${name}`);
    found.heard.click();
    await settle();
    return asked.filter(one => one.method === 'POST').at(-1);
  };
  return {made, buttons, press, shown: () => words(made)};
}
const answers = (more = {}) => ({'/repositories/list': {repos: [REPO]}, '/link': {running: false, steps: [], question: null, fault: null}, ...more});

test('each repository shows its state, its squads and its account, and each button has a name', async () => {
  const page = await screen(answers());
  for (const part of ['demo', `Stopped by pulsar: ${HOSTILE}`, 'Squads: dream-team', 'Claude account: /a']) assert.ok(page.shown().includes(part), part);
  assert.ok(page.buttons().every(one => one.attributes['aria-label'] || one.textContent));
  const resumed = await page.press('Active: demo');
  assert.deepEqual(resumed.headers, {'X-repo': 'demo', 'X-reason': encodeURIComponent(HOSTILE)});
});

test('the yes to changed settings waits until each change was opened', async () => {
  const page = await screen(answers({
    '/repositories/look': {look: 'n', repo: 'demo', commit: 'abc', changes: ['one', 'two'], branch: '', old_branch: 'main'},
    '/repositories/open': {name: 'one', sentence: 'It runs this.', before: null, after: HOSTILE},
  }));
  await page.press('Changed settings of demo');
  const yes = () => page.buttons().find(one => one.textContent === 'Use these settings');
  assert.equal(yes().disabled, true);
  assert.ok(page.shown().includes('Open 2 more first.'), page.shown());
  await page.press('Open one of demo');
  assert.equal(yes().disabled, true);
  assert.ok(page.shown().includes(`Before not set After ${HOSTILE}`), page.shown());
  await page.press('Open two of demo');
  assert.equal(yes().disabled, false);
  const sent = await page.press('Use these settings of demo');
  assert.deepEqual(sent.headers, {'X-look': 'n', 'X-branch': ''});
});

test('changed settings has a button only when a setting waits', async () => {
  const page = await screen(answers({'/repositories/list': {repos: [{...REPO, waits: false}]}}));
  assert.ok(!page.buttons().some(one => one.textContent === 'Changed settings'));
});

test('a removal shows what goes before its yes, and sends what was shown', async () => {
  const page = await screen(answers({'/repositories/what-goes': {text: 'Goes: its timers', seen: 'hash'}}));
  await page.press('Take it off this computer of demo');
  assert.ok(page.shown().includes('Goes: its timers'));
  const sent = await page.press('Yes, take it off of demo');
  assert.deepEqual(sent.headers, {'X-repo': 'demo', 'X-seen': 'hash'});
});

const found = {projects: [{repo: 'ada/tool', folder: '/h/one/tool', shown: '/h/one/tool'}, {repo: 'ada/tool', folder: `/h/${HOSTILE}`, shown: `/h/${HOSTILE}`}], stopped: false};

test('Link a repository shows each project of this computer, and one press starts its link', async () => {
  const page = await screen(answers({'/link/found': found}));
  await page.press('Link a repository');
  for (const part of ['ada/tool', '/h/one/tool', `/h/${HOSTILE}`, 'From GitHub', 'Folder of your project']) assert.ok(page.shown().includes(part), part);
  assert.ok(!page.shown().includes('stopped at its limit'));
  assert.ok(page.buttons().every(one => one.attributes['aria-label'] || one.textContent));
  assert.ok([...page.made.all()].every(one => one.tag !== 'img'));
  const sent = await page.press(`Link it of ada/tool in /h/${HOSTILE}`);
  assert.equal(sent.address, '/link/start');
  assert.deepEqual(sent.headers, {'X-folder': encodeURIComponent(`/h/${HOSTILE}`)});
});

test('a search that stopped at a limit says so', async () => {
  const page = await screen(answers({'/link/found': {projects: [], stopped: true}}));
  await page.press('Link a repository');
  assert.ok(page.shown().includes('No project that can be linked was found'));
  assert.ok(page.shown().includes('The search stopped at its limit'));
});

test('a pick from GitHub names the new folder, and clones only after the yes', async () => {
  const page = await screen(answers({
    '/link/found': found,
    '/link/from-github': {repos: ['ada/site', `ada/${HOSTILE}`]},
    '/link/where': {folder: '/h/site', shown: '/h/site', there: false, same: false},
  }));
  await page.press('Link a repository');
  await page.press('From GitHub');
  assert.ok(page.shown().includes(`ada/${HOSTILE}`));
  const filter = [...page.made.all()].find(one => one.type === 'search');
  filter.value = ' SIT';
  filter.heard.input();
  const items = [...page.made.all()].filter(one => one.tag === 'li' && one.children.some(child => child.textContent === 'ada/site' || child.textContent === `ada/${HOSTILE}`));
  assert.deepEqual(items.map(one => !!one.hidden), [false, true]);
  assert.equal((await page.press('Pick of ada/site')).address, '/link/where');
  assert.ok(page.shown().includes('into the new folder /h/site'));
  const sent = await page.press('Clone and link of ada/site');
  assert.equal(sent.address, '/link/clone');
  assert.deepEqual(sent.headers, {'X-repo': encodeURIComponent('ada/site')});
});

test('a folder that is there is offered as a link only when it is the same repository', async () => {
  for (const same of [true, false]) {
    const page = await screen(answers({
      '/link/found': {projects: [], stopped: false},
      '/link/from-github': {repos: ['ada/site']},
      '/link/where': {folder: '/h/site', shown: '/h/site', there: true, same},
    }));
    await page.press('Link a repository');
    await page.press('From GitHub');
    await page.press('Pick of ada/site');
    assert.ok(page.shown().includes(same ? 'a copy of this repository already' : 'it is something else'));
    assert.ok(!page.buttons().some(one => one.textContent === 'Clone and link'));
    assert.equal(page.buttons().some(one => one.attributes['aria-label'] === 'Link it of ada/site in /h/site'), same);
  }
});

test('with no login the screen shows the command for it, and the projects of this computer still show', async () => {
  const page = await screen(answers({'/link/found': found, '/link/from-github': {login: 'the-login-command'}}));
  await page.press('Link a repository');
  await page.press('From GitHub');
  for (const part of ['Log in to GitHub first', 'the-login-command', '/h/one/tool']) assert.ok(page.shown().includes(part), part);
});

test('a link shows its steps and its question, and the answer names the question', async () => {
  const link = {running: true, folder: '/p', fault: null, question: {kind: 'plan', number: '0123456789', text: HOSTILE},
    steps: [{kind: 'gate', name: 'merge', state: 'you', words: 'merge it', command: ''}, {kind: 'command', words: 'it is missing', command: 'sudo apt install x'}]};
  const page = await screen(answers({'/link': link}));
  for (const part of ['→ Your turn: merge', 'sudo apt install x', 'Start with this plan?', HOSTILE]) assert.ok(page.shown().includes(part), part);
  const sent = await page.press('Start the link of the link');
  assert.deepEqual(sent.headers, {'X-question': '0123456789', 'X-yes': 'yes'});
});

test('the switch of the supervisor offers the four lengths, and starts the one that was pressed', async () => {
  const page = await screen(answers());
  assert.ok(page.shown().includes('Supervisor: off'), page.shown());
  await page.press('Supervisor: demo');
  for (const hours of [4, 8, 12, 24]) assert.ok(page.buttons().some(one => one.attributes['aria-label'] === `${hours} hours of the supervisor of demo`), `${hours}`);
  const sent = await page.press('12 hours of the supervisor of demo');
  assert.deepEqual([sent.address, sent.headers], ['/repositories/supervise', {'X-repo': 'demo', 'X-hours': '12'}]);
});

test('a supervisor whose last time still ends says when it can be switched on again', async () => {
  const supervisor = {on: false, ending: true, until: null, started: null, failed: null};
  const page = await screen(answers({'/repositories/list': {repos: [{...REPO, supervisor}]}}));
  assert.ok(page.shown().includes('switch it on again in 2 minutes at most'), page.shown());
});

test('a supervisor that is on says until when, and its switch ends that time', async () => {
  const supervisor = {on: true, until: '18:00', started: '2026-12-28T06:00:00Z', failed: null};
  const page = await screen(answers({'/repositories/list': {repos: [{...REPO, supervisor}]}}));
  assert.ok(page.shown().includes('Supervisor: on until 18:00'), page.shown());
  const sent = await page.press('Supervisor: demo');
  assert.deepEqual([sent.address, sent.headers], ['/repositories/supervise-off', {'X-repo': 'demo', 'X-started': encodeURIComponent(supervisor.started)}]);
});

test('a start that did not work says why, as text', async () => {
  const supervisor = {on: false, until: null, started: null, failed: HOSTILE};
  const page = await screen(answers({'/repositories/list': {repos: [{...REPO, supervisor}]}}));
  assert.ok(page.shown().includes(`The last start failed: ${HOSTILE}`), page.shown());
});
