// The local app of `pulsar open`: its start page changes the code for a session and then builds the app. The program is
// a stand-in here, and so is the document: tests/contract/found/app.rs holds the answers of the real one.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {test} from 'node:test';
import vm from 'node:vm';

const read = name => readFileSync(new URL(`../../crates/app/web/${name}`, import.meta.url), 'utf8');
const SCREENS = ['needs', 'repositories', 'phones', 'places', 'accounts', 'pulsar'];
const SCRIPT = [read('app.js'), ...SCREENS.map(name => read(`screens/${name}.js`)), 'start();\n'].join('');

function element(tag, run) {
  return {
    tag, children: [], textContent: '', attributes: {},
    append(...more) {
      this.children.push(...more);
      if (tag === 'head') more.filter(one => one.tag === 'script').forEach(one => run(one.textContent));
    },
    replaceChildren(...more) { this.children = more; },
    addEventListener(_, act) { this.click = act; },
    setAttribute(name, value) { this.attributes[name] = value; },
  };
}
const words = node => [node.textContent, ...node.children.map(words)].join(' ').replace(/\s+/g, ' ').trim();

// One tab: the address it opens with, what its `sessionStorage` holds, and what it asked.
async function tab(hash, stored = {}) {
  const asked = [], left = [];
  let context;
  const run = text => vm.runInContext(text, context);
  const app = element('main', run), head = element('head', run);
  app.textContent = 'Open this page again with its icon.';
  context = vm.createContext({
    document: {currentScript: {nonce: 'n'}, head, title: 'Local page', createElement: tag => element(tag, run), getElementById: () => app},
    location: {hash}, history: {replaceState: (_, __, address) => left.push(address)},
    sessionStorage: {getItem: key => stored[key] ?? null, setItem: (key, value) => { stored[key] = value; }, removeItem: key => delete stored[key]},
    fetch: async (address, {method = 'GET', headers} = {}) => {
      asked.push([method, address]);
      const ok = address === '/session' ? headers['X-Code'] === 'code' : headers['X-Session'] === 'session';
      const body = {'/app.js': SCRIPT, '/app.css': 'body{}', '/state': '{"version":"<b>9.9.9</b>"}'}[address];
      return {ok, text: async () => body, json: async () => ({session: 'session'})};
    },
  });
  run('globalThis.window = globalThis');
  run(/<script nonce="NONCE">([\s\S]*)<\/script>/.exec(read('start.html'))[1]);
  await new Promise(done => setTimeout(done, 50));
  return {app, head, asked, left, stored, title: () => context.document.title};
}

test('a code opens the app, with its version and a place for each screen', async () => {
  const page = await tab('#code');
  assert.deepEqual(page.left, ['/'], 'the code stays in the address bar');
  const [top, menu, place] = page.app.children;
  assert.equal(page.title(), 'Pulsar');
  assert.equal(words(top), 'Pulsar version <b>9.9.9</b>', 'what the computer says is text');
  assert.deepEqual(menu.children.map(one => one.textContent), ['Needs you', 'Repositories', 'Phones', 'Places', 'Accounts', 'Pulsar']);
  menu.children[3].click();
  assert.match(words(place), /^Places This screen comes later\. .*`pulsar place`/);
});

test('a tab that is loaded again keeps its session, and one with none asks nothing', async () => {
  const again = await tab('', {session: 'session'});
  assert.ok(!again.asked.some(([method]) => method === 'POST') && again.app.children.length === 3);
  const none = await tab('');
  assert.deepEqual(none.asked, []);
  const gone = await tab('', {session: 'of an app that stopped'});
  assert.equal(gone.stored.session, undefined);
  assert.equal(words(gone.app), 'Open this page again with its icon.');
});

// The screen Accounts against answers of the form that the program gives. What it looks like needs a real browser.
const REPO = {
  repo: 'demo', word: 'Claude account', folder: '/home/a/.claude', usual: true, logged_in: false,
  login_step: 'Run in a terminal, and log in: claude', others: ['/home/a/.claude-two', '/home/a/<img src=x>'],
  meaning: 'On a subscription it is no bill.',
  spending: {rows: [{name: 'All of it', today: 'not known', week: '$2.00'}], budget: null},
  wait: {until: '27 December, 19:00', repos: ['demo', 'other']},
};
const all = node => [node, ...node.children.flatMap(all)];

test('the screen of the accounts names each control, and sends what the person chose', async () => {
  const sent = [], screen = element('section');
  const context = vm.createContext({});
  context.window = {
    get: async () => JSON.stringify({repos: [REPO, {repo: 'broken', fault: 'it cannot be read'}]}),
    send: async act => (sent.push(JSON.parse(JSON.stringify(act))), {ok: false, lines: ['no']}),
  };
  context.document = {createElement: tag => Object.assign(element(tag), {focus() {}})};
  vm.runInContext(read('app.js') + read('screens/accounts.js') + 'screens[0].show', context)(screen);
  await new Promise(done => setTimeout(done, 20));
  const shown = words(screen);
  for (const part of ['demo', 'Not logged in.', 'log in: claude', '<img src=x>', 'not known today, $2.00 in the last 7 days',
    'waits until 27 December, 19:00', 'demo, other', 'End the wait only when', 'it cannot be read']) {
    assert.ok(shown.includes(part), part);
  }
  assert.ok(!all(screen).some(one => one.type === 'password'), 'the app asks for a password');
  for (const tag of ['button', 'select']) {
    assert.ok(all(screen).filter(one => one.tag === tag).every(one => one.attributes['aria-label']), `${tag} with no name`);
  }
  const press = async name => {
    all(screen).find(one => one.attributes['aria-label'] === name).click();
    await new Promise(done => setTimeout(done, 20));
    return sent.at(-1);
  };
  assert.deepEqual(await press('Move to it of demo'), {act: 'account', repo: 'demo', folder: '/home/a/.claude-two'});
  assert.deepEqual(await press('End the wait of demo'), {act: 'wait', repo: 'demo'});
});

// The app stops after a time with no request, and an open tab does not see it: each request can find nobody there.
const GONE = /The app does not answer\..*`pulsar open`/;
const closed = async () => { throw new TypeError('Failed to fetch'); };

async function accounts(program) {
  const screen = element('section'), context = vm.createContext({});
  context.window = program;
  context.document = {createElement: tag => Object.assign(element(tag), {focus() {}})};
  vm.runInContext(read('app.js') + read('screens/accounts.js') + 'screens[0].show', context)(screen);
  const wait = () => new Promise(done => setTimeout(done, 20));
  await wait();
  const press = async name => { all(screen).find(one => one.attributes['aria-label'] === name).click(); await wait(); };
  return {press, shown: () => words(screen)};
}
const listed = async () => JSON.stringify({repos: [REPO]});

test('the screen of the accounts says that the app does not answer when it opens', async () => {
  const page = await accounts({get: closed, send: closed});
  assert.match(page.shown(), GONE);
});

test('an act on an account says that the app does not answer', async () => {
  for (const name of ['Move to it of demo', 'End the wait of demo']) {
    const page = await accounts({get: listed, send: closed});
    await page.press(name);
    assert.match(page.shown(), GONE);
    assert.match(page.shown(), /not known whether it was done/);
  }
});

test('an answer stays when the app stops before the accounts are drawn again', async () => {
  const program = {get: listed, send: async () => ({ok: true, lines: ['demo moved.']})};
  const page = await accounts(program);
  program.get = closed;
  await page.press('Move to it of demo');
  assert.match(page.shown(), /Done demo moved\./);
  assert.match(page.shown(), GONE);
});
