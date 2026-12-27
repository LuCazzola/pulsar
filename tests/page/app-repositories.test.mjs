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
const REPO = {repo: 'demo', paused: true, reason: HOSTILE, squads: ['dream-team'], waits: true, account: {word: 'Claude account', folder: '/a', logged_in: true}};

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

test('a link shows its steps and its question, and the answer names the question', async () => {
  const link = {running: true, folder: '/p', fault: null, question: {kind: 'plan', number: '0123456789', text: HOSTILE},
    steps: [{kind: 'gate', name: 'merge', state: 'you', words: 'merge it', command: ''}, {kind: 'command', words: 'it is missing', command: 'sudo apt install x'}]};
  const page = await screen(answers({'/link': link}));
  for (const part of ['→ Your turn: merge', 'sudo apt install x', 'Start with this plan?', HOSTILE]) assert.ok(page.shown().includes(part), part);
  const sent = await page.press('Start the link of the link');
  assert.deepEqual(sent.headers, {'X-question': '0123456789', 'X-yes': 'yes'});
});
