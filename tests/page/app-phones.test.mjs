// The screen of the phones in the local app, with a stand-in for the program and for the document.
import assert from 'node:assert/strict';
import {webcrypto} from 'node:crypto';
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

// The `window` that the real start page makes, for a tab of an app that answers `later` by now.
async function started(later) {
  let now = async () => ({ok: true, text: async () => ''});
  const context = vm.createContext({
    fetch: (...asked) => now(...asked), location: {hash: ''}, history: {replaceState() {}},
    sessionStorage: {getItem: () => 'session', removeItem() {}},
    document: {currentScript: {nonce: 'n'}, createElement: tag => new Element(tag), head: {append() {}}},
  });
  vm.runInContext('globalThis.window = globalThis', context);
  vm.runInContext(/<script nonce="NONCE">([\s\S]*)<\/script>/.exec(read('start.html'))[1], context);
  await settle();
  now = later;
  return context.window;
}

async function screen(answers, window) {
  const asked = [], made = new Element('section');
  const context = vm.createContext({
    crypto: webcrypto,
    document: {createElement: tag => new Element(tag), createElementNS: (_, tag) => new Element(tag)},
  });
  const ask = method => async (address, headers = {}) => {
    asked.push({method, address, headers});
    return JSON.stringify(answers[address]);
  };
  context.window = window ?? {get: ask('GET'), post: ask('POST')};
  vm.runInContext(`${read('app.js')}${read('screens/phones.js')}`, context);
  vm.runInContext('(place) => screens[0].show(place)', context)(made);
  await settle();
  const find = (tag, text) => [...made.all()].find(one => one.tag === tag && words(one).includes(text));
  return {made, asked, find};
}

const HOSTILE = '<img src=x onerror=alert(1)>';
const LISTED = {
  devices: [{name: HOSTILE, ends: HOSTILE, standing: 'signed-in', last: HOSTILE}],
  unnamed: {ends: '2027-01-01', standing: 'again'},
};

test('each device and computer shows, and what the files say is text', async () => {
  const page = await screen({'/phones': LISTED, '/phones/computers': {computers: [{name: HOSTILE, seen: null}]}});
  const said = words(page.made);
  assert.ok(![...page.made.all()].some(one => one.tag === 'img'), 'text became an element');
  assert.ok(said.includes(`${HOSTILE} token ends ${HOSTILE} · signed in last sign of life: ${HOSTILE}`), said);
  assert.ok(said.includes('not known signed in before pulsar kept this list · token ends 2027-01-01 · must sign in again last sign of life: not known'), said);
  assert.ok(said.includes(`${HOSTILE} last sign of life: not known`), said);
  assert.ok([...page.made.all()].some(one => one.attributes['aria-label'] === `Lock out ${HOSTILE}`), 'the button names its device');
  for (const button of [...page.made.all()].filter(one => one.tag === 'button')) assert.ok(words(button), 'a button has no name');
});

test('a lock-out says first what follows, and asks only after the yes', async () => {
  const page = await screen({
    '/phones': {devices: [{name: 'lost', ends: '2027-01-01', standing: 'signed-in', last: 'no request yet'}], unnamed: null},
    '/phones/computers': {fault: 'GitHub does not answer'},
    '/phones/what-follows': {others: ['laptop'], token: 'pulsar-page-lost'},
    '/phones/lock-out': {token: 'pulsar-page-lost', tokens: 'https://github.com/settings/personal-access-tokens', notes: []},
  });
  assert.match(words(page.made), /The computers on the page are not known: GitHub does not answer/);
  page.find('button', 'Lock out').heard.click();
  await settle();
  const said = words(page.made);
  for (const part of [/a new secret/, /must scan a new code: laptop\./, /delete the token pulsar-page-lost/]) assert.match(said, part);
  assert.ok(!page.asked.some(one => one.method === 'POST'), 'it was locked out before the yes');
  page.find('button', 'Yes, lock out').heard.click();
  await settle();
  const done = page.asked.find(one => one.method === 'POST');
  assert.deepEqual([done.address, done.headers['X-Name']], ['/phones/lock-out', 'lost']);
  assert.equal(page.find('a', 'Open the tokens on GitHub').href, 'https://github.com/settings/personal-access-tokens');
});

test('the browser makes the 12 characters, and the token leaves its field', async () => {
  const token = `github_pat_${'a'.repeat(40)}`;
  const page = await screen({
    '/phones': {devices: [], unnamed: null}, '/phones/computers': {computers: []},
    '/phones/add': {code: ['10', '01'], ends: '2027-01-01'},
  });
  const form = [...page.made.all()].find(one => one.tag === 'form');
  const [name, pasted] = [...form.all()].filter(one => one.tag === 'input');
  name.value = '../x';
  await form.heard.submit({preventDefault() {}});
  assert.ok(!page.asked.some(one => one.method === 'POST'), 'a path went as a nickname');
  name.value = 'my-phone';
  pasted.value = `${token}\n`;
  await form.heard.submit({preventDefault() {}});
  await settle();
  const sent = page.asked.find(one => one.address === '/phones/add').headers;
  assert.match(sent['X-Letters'], /^[2-9A-HJ-NP-Z]{12}$/);
  assert.deepEqual([sent['X-Name'], sent['X-Token'], pasted.value], ['my-phone', token, '']);
  const said = words(page.made);
  assert.ok(said.includes(sent['X-Letters'].replace(/(.{4})(?=.)/g, '$1-')) && !said.includes(token), said);
  assert.ok([...page.made.all()].some(one => one.tag === 'path'), 'no code is drawn');
});

for (const [state, later, words_] of [
  ['stopped', async () => { throw new TypeError('Failed to fetch'); }, /The app does not answer\. Open it again with its icon\./],
  ['was started again', async () => ({ok: false}), /The app does not know this tab\. Open it again with its icon\./],
]) {
  test(`an app that ${state} is named, with what to do`, async () => {
    const page = await screen({}, await started(later));
    assert.match(words(page.made), words_);
    assert.doesNotMatch(words(page.made), /Failed to fetch|\/phones/);
  });
}
