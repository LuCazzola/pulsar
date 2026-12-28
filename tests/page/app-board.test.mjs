// The screen Board of the local app, with a stand-in for the program and for the document.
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
  getAttribute(name) { return this.attributes[name] ?? null; }
  removeAttribute(name) { delete this.attributes[name]; }
  addEventListener(type, act) { this.heard[type] = act; }
  focus() {}
  contains(other) { return this === other || this.children.some(one => one.contains?.(other)); }
  *all() { for (const child of this.children) { yield child; yield* child.all(); } }
}
const words = node => [node.textContent, ...node.children.map(words)].join(' ').replace(/\s+/g, ' ').trim();
const settle = () => new Promise(done => setTimeout(done, 20));
const HOSTILE = '<img src=x onerror=alert(1)>';
const VIEW = {
  when: '2026-12-28T07:00:00Z', struggling: ['#5: sent back 3 times. More hands: can help.'], repeating: ['3 times: no login (day)'],
  builders: [{squad: 'night', agent: 'builder'}, {squad: 'day', agent: 'gardener'}], squads: ['day', 'night'], most: 500,
  board: {
    missing: [], unseen: ['Only the runs of this computer are counted.'], left_out: [9],
    agents: [{name: 'builder', squads: ['night'], tasks: [5], changes: [8]}],
    goals: [{title: 'Ship', tasks: [{number: 5, state: 'changes-requested', title: HOSTILE}, {number: 6, state: 'ready-for-human', title: 'Which name?'}]}],
    changes: [{number: 8, author: 'app[bot]', branch: 'agents/pulsar/builder/issue-5', into: 'agents/pulsar/main', draft: false, title: 'fix'}],
    questions: [{number: 6, title: 'Which name?'}], waits: [{task: 7, says: '#7 waits for #5'}],
    shared: [{first: 8, second: 10, why: 'it is the older one', files: ['a.rs']}],
  },
};

// `look` gives the answer of each request for the board.
async function screen(look = async () => VIEW, handover = {ok: true, lines: ['#5 is with gardener of day now']}) {
  const asked = [], made = new Element('section');
  const context = vm.createContext({document: {createElement: tag => new Element(tag)}, setTimeout: () => {}});
  context.window = {call: async (address, how = {}) => {
    asked.push({method: how.method ?? 'GET', address, headers: {...how.headers}, ...(how.body !== undefined && {body: how.body})});
    const answer = address === '/repositories' ? [['acme/demo', 'demo'], ['acme/other', 'other']]
      : address.startsWith('/board') ? await look(address) : handover;
    return {json: async () => answer};
  }};
  vm.runInContext(`${read('app.js')}${read('screens/needs.js')}${read('screens/board.js')}`, context);
  vm.runInContext('(place) => screens.find(one => one.title === "Board").show(place)', context)(made);
  await settle();
  const all = tag => [...made.all()].filter(one => one.tag === tag);
  const named = name => [...made.all()].find(one => (one.attributes['aria-label'] ?? one.textContent) === name);
  const press = async name => {
    assert.ok(named(name), `no control ${name}`);
    named(name).heard.click();
    await settle();
  };
  return {made, asked, all, named, press, shown: () => words(made)};
}

test('what struggles stands first, then questions, goals with holders, waits and shared files', async () => {
  const page = await screen();
  const text = page.shown();
  const order = ['Who struggles', '#5: sent back 3 times. More hands: can help.', 'What repeats', 'Questions that wait for you', 'Goals', 'Ship',
    'Held by builder (night)', 'Who works on what', 'What waits', '#7 waits for #5', 'Changes that share files', 'Merge #8 before #10', 'Open changes',
    'Only the runs', 'Left out, by people who are not trusted: #9'];
  const at = order.map(part => text.indexOf(part));
  assert.ok(at.every((one, i) => one >= 0 && (!i || one > at[i - 1])), `${at} in ${text}`);
  assert.ok(text.includes(HOSTILE) && !page.all('img').length, 'a title is plain text');
  assert.match(text, /As of .*2026/);
  const links = page.all('a').map(one => one.href);
  for (const end of ['issues/5', 'issues/6', 'issues/7', 'pull/8', 'pull/10']) assert.ok(links.includes(`https://github.com/acme/demo/${end}`), end);
  assert.ok([...page.all('button'), ...page.all('select')].every(one => one.attributes['aria-label']), 'a control with no name');
});

test('the screen asks GitHub when it opens and when the person says so, and never by itself', async () => {
  const page = await screen();
  const looks = () => page.asked.filter(one => one.address.startsWith('/board'));
  assert.equal(looks().length, 1);
  await page.press('Look again at GitHub');
  assert.equal(looks().length, 2);
  assert.ok(!read('screens/board.js').match(/setTimeout|setInterval/), 'no timer asks again');
});

test('while GitHub is slow the screen says so, and a late answer for another repository is dropped', async () => {
  let answer;
  const page = await screen(address => address.endsWith('demo') ? new Promise(done => { answer = done; }) : Promise.resolve(VIEW));
  assert.ok(page.shown().includes('Asking GitHub'));
  const repos = page.named('Repository of the board');
  repos.value = 'other';
  repos.heard.change();
  await settle();
  const before = page.shown();
  answer({...VIEW, struggling: ['a late line']});
  await settle();
  assert.equal(page.shown(), before);
});

test('what GitHub did not give is named, and no empty part says that there is nothing', async () => {
  const none = {missing: ['GitHub did not answer: the tasks are not known.'], unseen: [], left_out: [], agents: [], goals: [], changes: [], questions: [], waits: [], shared: []};
  const page = await screen(async () => ({when: VIEW.when, struggling: [], repeating: [], builders: [], board: none}));
  assert.ok(page.shown().includes('the tasks are not known'));
  assert.ok(!/No question|Nothing|No open|No agent|None\.|No goal/.test(page.shown()), page.shown());
  const fault = await screen(async () => ({fault: 'gh is not logged in'}));
  assert.ok(fault.shown().includes('No new look: gh is not logged in'), fault.shown());
});

test('a handover says what moves before the yes, needs a reason, and shows the lines of the command', async () => {
  const page = await screen();
  assert.ok(!page.named('Hand over #6'), 'nobody holds #6');
  await page.press('Hand over #5');
  const squads = page.named('Squad that gets #5');
  assert.deepEqual(squads.children.map(one => one.value), ['day'], 'the squad that has it is not offered');
  assert.ok(page.shown().includes('What moves: #5 goes from builder to gardener of the squad day, with its branch, the open change #8'), page.shown());
  await page.press('Yes, hand over #5');
  assert.ok(page.shown().includes('Give the reason in one line.'));
  assert.ok(!page.asked.some(one => one.method === 'POST'));
  page.named('Reason to hand over #5').value = 'stuck & tired';
  const yes = page.named('Yes, hand over #5');
  yes.heard.click();
  yes.heard.click();
  await settle();
  const posted = page.asked.filter(one => one.method === 'POST');
  assert.deepEqual(posted, [{method: 'POST', address: '/handover?repo=demo', headers: {'X-Task': 5, 'X-Squad': 'day', 'X-Why': 'stuck%20%26%20tired'}}]);
  assert.ok(page.shown().includes('Done #5 is with gardener of day now'), page.shown());
});

test('a refused handover stands there in the words of the command', async () => {
  const why = 'nothing was moved, because a session works on it: #5';
  const page = await screen(undefined, {ok: false, lines: [why]});
  await page.press('Hand over #5');
  page.named('Reason to hand over #5').value = 'stuck';
  await page.press('Yes, hand over #5');
  assert.ok(page.shown().includes(`Not done ${why}`), page.shown());
});

const posts = page => page.asked.filter(one => one.method === 'POST');
// Two tasks, each with a change, and the two changes share a file.
const PAIR = {...VIEW, board: {...VIEW.board,
  changes: [...VIEW.board.changes, {number: 10, author: 'app[bot]', branch: 'agents/pulsar/gardener/issue-6', into: 'agents/pulsar/main', draft: false, title: 'more'}]}};

test('each open task takes a line for a squad, the one that holds it first, with a count of the signs', async () => {
  const page = await screen(undefined, {ok: true, lines: ['t1: night hears it']});
  assert.ok(page.named('Tell the squad about #6'), 'also a task that nobody holds');
  await page.press('Tell the squad about #5');
  const squads = page.named('Squad that hears about #5');
  assert.deepEqual(squads.children.map(one => one.value), ['night', 'day'], 'the squad that holds it is first');
  assert.ok(page.shown().includes('500 signs left'), page.shown());
  const text = page.named('What to tell about #5');
  text.value = 'keep  the <b>name</b> \u{1f600}';
  text.heard.input();
  assert.ok(page.shown().includes('478 signs left'), page.shown());
  text.value = 'x'.repeat(503);
  text.heard.input();
  assert.ok(page.shown().includes('3 signs too many'), page.shown());
  text.value = 'use the old name';
  const yes = page.named('Yes, tell the squad about #5');
  yes.heard.click();
  yes.heard.click();
  await settle();
  assert.deepEqual(posts(page), [{method: 'POST', address: '/tell?repo=demo', headers: {'X-Task': 5, 'X-Squad': 'night'}, body: 'use the old name'}]);
  assert.ok(page.shown().includes('Done t1: night hears it'), page.shown());
  assert.equal(page.asked.filter(one => one.address.startsWith('/board')).length, 1, 'nothing changed on GitHub');
});

test('a task that goes first is named with both titles before the yes, and the list is read again', async () => {
  const page = await screen(undefined, {ok: true, lines: ['#6 waits for #5']});
  await page.press('#5 goes first');
  const waiting = page.named('Task that waits for #5');
  assert.deepEqual(waiting.children.map(one => one.value), ['6'], 'not the task itself');
  assert.ok(page.shown().includes(`#6 “Which name?” waits until #5 “${HOSTILE}” is done.`), page.shown());
  assert.equal(posts(page).length, 0);
  await page.press('Yes, #5 goes first');
  assert.deepEqual(posts(page).map(one => [one.address, one.headers]), [['/order?repo=demo', {'X-Task': 6, 'X-First': 5}], ['/refresh?repo=demo', {}]]);
  assert.equal(page.asked.filter(one => one.address.startsWith('/board')).length, 2);
  assert.ok(page.shown().includes('Done #6 waits for #5'), page.shown());
});

test('a refused order stands there in the words of the command, and nothing is read again', async () => {
  const why = 'that makes a circle, so none of them would ever start: #6 waits for #5 waits for #6. Nothing changed';
  const page = await screen(undefined, {ok: false, lines: [why]});
  await page.press('#5 goes first');
  await page.press('Yes, #5 goes first');
  assert.ok(page.shown().includes(`Not done ${why}`), page.shown());
  assert.equal(posts(page).length, 1);
});

test('two changes that share files offer the order of the board as one button', async () => {
  const page = await screen(async () => ({...PAIR, board: {...PAIR.board, shared: [{first: 8, second: 10, why: 'it is the older one', files: ['a.rs']}]}}));
  assert.ok(page.shown().includes(`#6 “Which name?” waits until #5 “${HOSTILE}” is done.`), page.shown());
  await page.press('Put #5 before #6');
  assert.deepEqual(posts(page)[0].headers, {'X-Task': 6, 'X-First': 5});
  // A change that names no open task offers none.
  const none = await screen();
  assert.ok(!none.named('Put #5 before #6'), none.shown());
});
