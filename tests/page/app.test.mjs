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
  menu.children[4].click();
  assert.match(words(place), /^Accounts This screen comes later\. .*`pulsar account/);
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
