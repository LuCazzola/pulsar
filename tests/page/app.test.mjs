// The local app of `pulsar open`: its start page changes the code for a session and then builds the app. The program is
// a stand-in here, and so is the document: tests/contract/found/app.rs holds the answers of the real one.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {test} from 'node:test';
import vm from 'node:vm';
import {webcrypto as crypto} from 'node:crypto';

const read = name => readFileSync(new URL(`../../crates/app/web/${name}`, import.meta.url), 'utf8');
const SCREENS = ['needs', 'repositories', 'phones', 'board', 'places', 'accounts', 'pulsar'];
const SCRIPT = [read('app.js'), ...SCREENS.map(name => read(`screens/${name}.js`)), 'start();\n'].join('');

const START = {
  needs: [{repo: 'demo', text: 'Which <b>name</b>?', since: null, next: 'https://github.com/acme/demo/issues/7'}],
  news: [{repo: 'demo', text: 'A request was refused', news: 'refused', since: '2026-12-27T10:00:00Z'}],
  repos: [{name: 'demo', on: 1, constellations: 2, at_work: [], paused: false, waits_until: null, faults: []}],
  repairs: [{repo: 'demo', act: 'page-timer', words: 'run `pulsar page`'}], unread: [],
};

function element(tag, run) {
  return {
    tag, children: [], textContent: '', attributes: {},
    append(...more) {
      this.children.push(...more);
      if (tag === 'head') more.filter(one => one.tag === 'script').forEach(one => {
        if (one.src) queueMicrotask(one.onload); // a file that the browser loads: what it asked for is looked at
        else run(one.textContent);
      });
    },
    replaceChildren(...more) { this.children = more; },
    replaceWith(other) { this.replaced = other; },
    contains(other) { return this === other || this.children.some(one => one.contains(other)); },
    addEventListener(_, act) { this.click = act; },
    // Only names of elements, as the app asks for them.
    querySelectorAll(words) {
      const tags = words.split(', '), under = one => (one.children ?? []).flatMap(child => [...tags.includes(child.tag) ? [child] : [], ...under(child)]);
      return under(this);
    },
    setAttribute(name, value) { this.attributes[name] = value; },
    getAttribute(name) { return this.attributes[name] ?? null; },
    removeAttribute(name) { delete this.attributes[name]; },
    // As in a browser, the value of an input is always text.
    set value(given) { this.held = String(given); },
    get value() { return this.held; },
  };
}
const words = node => [node.textContent, ...node.children.map(words)].join(' ').replace(/\s+/g, ' ').trim();

// One tab: the address it opens with, what its `sessionStorage` holds, and what it asked.
// `net`: the addresses that never answer, and whether the app has stopped.
async function tab(hash, stored = {}, net = {hang: [], down: false}) {
  const page = {};
  const timers = [];
  const asked = [], left = [], posted = [], made = [], data = structuredClone(START), style = element('style');
  const blobs = {createObjectURL: blob => `blob:${made.push(blob) - 1}`};
  let context;
  const run = text => vm.runInContext(text, context);
  const app = element('main', run), head = element('head', run);
  app.textContent = 'Open this page again with its icon.';
  let reloads = 0;
  context = vm.createContext({
    // The screen asks again after a while: a case does not wait for that.
    setTimeout: (act, ms) => ms > 1000 ? timers.push(act) : setTimeout(act, ms), crypto, URL: blobs, Blob, TextEncoder, TextDecoder, btoa, atob,
    document: {currentScript: {nonce: 'n'}, head, title: 'Local page', createElement: tag => element(tag, run), getElementById: () => app, querySelector: of => of === 'style' ? style : {nonce: 'n'}},
    location: {hash, reload: () => reloads++}, history: {replaceState: (_, __, address) => left.push(address)},
    sessionStorage: {getItem: key => stored[key] ?? null, setItem: (key, value) => { stored[key] = value; }, removeItem: key => delete stored[key]},
    fetch: async (address, {method = 'GET', headers, body: sent} = {}) => {
      asked.push([method, address]);
      if (net.down) throw new TypeError('Failed to fetch');
      if (net.hang.includes(address)) return new Promise(() => {});
      const ok = address === '/session' ? headers['X-Code'] === 'code' : headers['X-Session'] === 'session';
      if (method === 'POST' && address !== '/session') posted.push([address, sent]);
      if (address.startsWith('/repair?')) data.repairs = [];
      if (address.startsWith('/web?file=')) {
        const file = readFileSync(new URL(`../../web/${decodeURIComponent(address.slice(10))}`, import.meta.url), 'utf8');
        return {ok, text: async () => file};
      }
      const body = {'/runs?repo=demo&squad=demo-builder': JSON.stringify(page.runs ?? {runs: []}), '/app.js': SCRIPT, '/app.css': 'body{}', '/state': '{"version":"<b>9.9.9</b>"}', '/start': JSON.stringify(data),
        '/start?fresh=1': JSON.stringify(data), '/repositories': '[["acme/demo","demo"]]', '/look?repo=demo': '{"results":[{"id":"old","sum":"-"}]}'}[address]
        ?? '{"ok":true,"text":"done"}';
      return {ok, text: async () => body, json: async () => address === '/session' ? {session: 'session'} : JSON.parse(body)};
    },
  });
  run('globalThis.window = globalThis');
  run(/<script nonce="NONCE">([\s\S]*)<\/script>/.exec(read('start.html'))[1]);
  await new Promise(done => setTimeout(done, 50));
  return Object.assign(page, {app, head, asked, data, net, timers, left, stored, posted, made, style, context, run, reloads: () => reloads, title: () => context.document.title});
}

test('a code opens the app, with its version and a place for each screen', async () => {
  // The screen that the menu opens below gets no answer: only that it shows is checked here.
  const page = await tab('#code', {}, {hang: ['/repositories/list', '/link'], down: false});
  assert.deepEqual(page.left, ['/'], 'the code stays in the address bar');
  const [top, menu, place] = page.app.children;
  assert.equal(page.title(), 'Pulsar');
  assert.equal(words(top), 'Pulsar version <b>9.9.9</b>', 'what the computer says is text');
  assert.deepEqual(menu.children.map(one => one.textContent), ['Needs you', 'Squads', 'Repositories', 'Phones', 'More', 'Board', 'Places', 'Accounts', 'Pulsar'], '"More" stands before what it opens');
  assert.deepEqual(menu.children.map(one => one.className === 'later'), [false, false, false, false, false, true, true, true, true], 'four places and More');
  menu.children[2].click();
  assert.match(words(place), /^Repositories Link a repository /);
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
  for (const part of ['demo', 'Not logged in', 'log in: claude', '<img src=x>', 'All of it not known $2.00',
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
const GONE = /The app does not answer\..*pulsar open/;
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

// The screen Places against answers of the form that the program gives. What it looks like needs a real browser.
const PLACE = {
  name: 'gpu-1', kind: 'ssh', engine: 'podman', network: true, about: '<img src=x>', state: 'needs a login', why: 'not tested',
  login: 'pulsar place login gpu-1', used: 0, active: 1, tested: 'failed', verdict: [[false, 'a job has no network']],
  limits: [{name: 'jobs', meaning: 'at once', value: 1, missing: false}, {name: 'hours', meaning: 'for one', value: null, missing: true},
    {name: 'gpu_hours_week', meaning: 'in 7 days', value: 60, missing: false}],
  shares: [{project: 'acme/demo', jobs: 1, gpu_hours_week: 60, used: 2}], unallowed: [],
  jobs: [{id: 'j1', name: 'train', state: 'running', repo: 'demo', issue: 5, note: '', active: true, stopping: false}],
};

async function places(work) {
  const sent = [], screen = element('section');
  const context = vm.createContext({setTimeout: () => 0, clearTimeout: () => {}});
  context.window = {
    get: async () => JSON.stringify({list: [PLACE], faults: [{name: 'bad', why: 'no kind'}], damaged: [], work}),
    send: async act => (sent.push(JSON.parse(JSON.stringify(act))), {ok: false, lines: ['no']}),
  };
  let focused;
  context.document = {createElement: tag => Object.assign(element(tag), {focus() { focused = this; }, isConnected: true})};
  vm.runInContext(read('app.js') + read('screens/places.js') + 'screens[0].show', context)(screen);
  await new Promise(done => setTimeout(done, 20));
  return {screen, sent, nodes: () => all(screen), focused: () => focused};
}

test('the screen of the places names each control, and sends what the person chose', async () => {
  const page = await places(null);
  const shown = words(page.screen);
  for (const part of ['gpu-1', '<img src=x>', 'needs a login', 'pulsar place login gpu-1', 'FAIL: a job has no network', 'bad is not used: no kind', 'j1 · train · running']) {
    assert.ok(shown.includes(part), part);
  }
  assert.ok(!page.nodes().some(one => one.type === 'password'), 'the app asks for a passphrase');
  // A button or an input has a name that no other one of its kind has.
  for (const tag of ['button', 'input']) {
    const named = page.nodes().filter(one => one.tag === tag).map(one => one.attributes['aria-label'] ?? one.textContent);
    assert.ok(named.every(Boolean), `${tag} with no name: ${named}`);
    assert.equal(new Set(named).size, named.length, `${tag}: ${named}`);
  }
  const press = async name => {
    page.nodes().find(one => one.tag === 'button' && (one.attributes['aria-label'] ?? one.textContent) === name).click();
    await new Promise(done => setTimeout(done, 20));
    return page.sent.at(-1);
  };
  page.nodes().find(one => one.attributes['aria-label']?.startsWith('For one')).value = ' 12 ';
  assert.deepEqual(await press('Save limits gpu-1'), {act: 'limit', name: 'gpu-1', limits: ['hours=12']});
  assert.deepEqual(await press('Stop j1'), {act: 'stop', job: 'j1'});
  assert.deepEqual(await press('Save share acme/demo at gpu-1'), {act: 'share', name: 'gpu-1', project: 'acme/demo', jobs: '1', gpu_hours_week: '60'});
  const count = page.sent.length;
  await press('Remove gpu-1');
  assert.equal(page.sent.length, count, 'it was removed before the yes');
  assert.deepEqual(await press('Yes, remove gpu-1'), {act: 'remove', name: 'gpu-1'});
});

test('Test of a place with the network leads to the field that allows it', async () => {
  const page = await places(null);
  const named = name => page.nodes().find(one => one.attributes['aria-label'] === name);
  const settings = page.nodes().find(one => one.className === 'apart' && one.hidden);
  assert.ok(settings, 'the settings are not closed at first');
  named('Test gpu-1').click();
  await later();
  assert.deepEqual(page.sent, [], 'a test with no nickname goes out, and the program can only refuse it');
  assert.equal(settings.hidden, false);
  assert.equal(named('Change gpu-1').attributes['aria-expanded'], 'true');
  const typed = named('To allow the network, type the nickname of gpu-1');
  assert.equal(page.focused(), typed);
  typed.value = 'gpu-1';
  named('Test gpu-1').click();
  await later();
  assert.deepEqual(page.sent, [{act: 'test', name: 'gpu-1', gpus: '0', typed: 'gpu-1'}]);
});

test('the places show while a test runs', async () => {
  const page = await places({title: 'Test gpu-1', lines: ['the test is on its way'], ok: null});
  assert.match(words(page.screen), /Test gpu-1 the test is on its way It runs\..*gpu-1/);
});

// The app stops after some idle time, and an open tab meets a `fetch` that rejects.
const later = () => new Promise(done => setTimeout(done, 20));

// The screen with a program that each case steers, and a timer that the case fires by hand.
async function steered(program) {
  const screen = element('section'), timers = [];
  const context = vm.createContext({setTimeout: act => timers.push(act), clearTimeout: () => {}});
  context.window = program;
  context.document = {createElement: tag => Object.assign(element(tag), {focus() {}, isConnected: true})};
  vm.runInContext(read('app.js') + read('screens/places.js') + 'screens[0].show', context)(screen);
  await later();
  const press = async name => {
    all(screen).find(one => one.tag === 'button' && (one.attributes['aria-label'] ?? one.textContent) === name).click();
    await later();
  };
  const tick = async () => { timers.shift()(); await later(); };
  return {screen, press, tick, shown: () => words(screen)};
}
const answer = work => async () => JSON.stringify({list: [PLACE], faults: [], damaged: [], work});

test('an act says that the app does not answer', async () => {
  const page = await steered({get: answer(null), send: closed});
  await page.press('Stop j1');
  assert.match(page.shown(), GONE);
  assert.match(page.shown(), /not known whether it was done/);
});

test('the screen says that the app does not answer when it opens', async () => {
  const page = await steered({get: closed, send: closed});
  assert.match(page.shown(), GONE);
});

test('a test that ran is not shown as ended when the app stops answering', async () => {
  const program = {get: answer({title: 'Test gpu-1', lines: ['on its way'], ok: null}), send: closed};
  const page = await steered(program);
  program.get = closed;
  await page.tick();
  assert.match(page.shown(), GONE);
  assert.match(page.shown(), /Test gpu-1 on its way/);
  assert.doesNotMatch(page.shown(), /Done\.|It did not work|It runs\./);
});

test('the answer to an act stays while a test runs', async () => {
  const program = {get: answer({title: 'Test gpu-1', lines: ['on its way'], ok: null}),
    send: async () => ({ok: false, lines: ['`jobs` needs a number above 0']})};
  const page = await steered(program);
  await page.press('Save limits gpu-1');
  await page.tick();
  assert.match(page.shown(), /Not done `jobs` needs a number above 0/);
  assert.match(page.shown(), /on its way/);
});

// The screen with a test on its way, and a document that knows where the keyboard is.
async function typing(send = async () => ({ok: false, lines: ['no']})) {
  const screen = element('section'), timers = [], body = element('body');
  const context = vm.createContext({setTimeout: act => timers.push(act), clearTimeout: () => {}});
  const running = {title: 'Test gpu-1', lines: ['on its way'], ok: null};
  const program = {get: answer(running), send};
  context.window = program;
  const document = {body, activeElement: body,
    createElement: tag => Object.assign(element(tag), {focus() { document.activeElement = this; }, isConnected: true})};
  context.document = document;
  vm.runInContext(read('app.js') + read('screens/places.js') + 'screens[0].show', context)(screen);
  await later();
  const named = name => all(screen).find(one => (one.attributes['aria-label'] ?? '').startsWith(name));
  return {screen, document, named,
    press: async name => { named(name).click(); await later(); },
    ends: async () => { program.get = answer({...running, ok: true}); timers.shift()(); await later(); }};
}

test('the end of a test keeps what the person typed, and leaves them in their field', async () => {
  for (const field of ['Nickname', 'Jobs at the same time of acme/demo']) {
    const page = await typing();
    page.named('For one').value = '12';
    page.named(field).value = 'half';
    page.named(field).focus();
    await page.ends();
    assert.equal(page.named('For one').value, '12');
    assert.equal(page.named(field).value, 'half');
    assert.equal(page.document.activeElement, page.named(field), `the keyboard left ${field}`);
  }
});

test('the end of a test takes the keyboard only from nowhere', async () => {
  const page = await typing();
  await page.ends();
  assert.match(words(page.document.activeElement), /Test gpu-1 on its way Done\./);
});

test('a refused act keeps what was typed, and a taken one shows what is saved', async () => {
  let ok = false;
  const page = await typing(async () => ({ok, lines: ['said']}));
  for (const [taken, shown] of [[false, '-3'], [true, '1']]) {
    ok = taken;
    page.named('At once').value = '-3';
    await page.press('Save limits gpu-1');
    assert.equal(page.named('At once').value, shown);
  }
});

const buttons = node => [...node.tag === 'button' ? [node] : [], ...node.children.flatMap(buttons)];
const named = (page, label) => buttons(page.app).find(one => (one.attributes['aria-label'] ?? '').startsWith(label));
const soon = () => new Promise(done => setTimeout(done, 30));

test('the start screen shows what waits, and what works below it, as text', async () => {
  const page = await tab('#code'), shown = words(page.app.children[2]);
  assert.match(shown, /Which <b>name<\/b>\?.*News .*A request was refused.*What works demo 1 of 2 squads on/);
  assert.doesNotMatch(shown, /Needs you now/, 'the title of the screen says it already');
  assert.ok(buttons(page.app).every(one => one.textContent), 'a button with no name');
});

test('a repair is a button, and the trouble is gone after it', async () => {
  const page = await tab('#code');
  named(page, 'Repair in demo').click();
  await soon();
  assert.equal(page.posted[0][0], '/repair?repo=demo&act=page-timer');
  assert.equal(named(page, 'Repair in demo'), undefined);
});

test('news is closed by the request of the phone page', async () => {
  const page = await tab('#code');
  named(page, 'Close the news of demo').click();
  await soon();
  const [address, body] = page.posted[0], sent = JSON.parse(body);
  assert.deepEqual([address, sent.do, sent.news, sent.since, sent.v], ['/request?repo=demo', 'news-close', 'refused', '2026-12-27T10:00:00Z', 1]);
});

test('the squads of a repository take the window', async () => {
  const page = await tab('#code');
  named(page, 'Open the squads of demo').click();
  assert.deepEqual([page.stored.squads, page.reloads()], ['demo', 1]);
});

test('the client of the phone page sends each request of the list as it is', async () => {
  const page = await tab('#code'), client = page.run("localClient([['acme/demo', 'demo']], 'demo')");
  assert.equal(client.wanted, 'acme/demo');
  const list = JSON.parse(readFileSync(new URL('requests.json', import.meta.url), 'utf8'));
  for (const [kind, keys] of Object.entries(list)) {
    const body = {v: 1, id: `id of ${kind}`, do: kind, ...Object.fromEntries(keys.map(key => [key, 'ä']))};
    page.posted.length = 0;
    await client.send('acme/demo', body.id, await client.seal('acme/demo', body));
    assert.deepEqual([page.posted[0][0], JSON.parse(page.posted[0][1])], ['/request?repo=demo', JSON.parse(JSON.stringify(body))], kind);
  }
  // What came of each stands in the results, with no hash that the page would compare.
  const {raw} = await client.read('acme/demo');
  assert.equal(raw.results.length, Object.keys(list).length + 1);
  assert.ok(raw.results.every(one => one.sum === '' && (one.id === 'old' || one.ok)));
});

test('the squads are the files of the phone page, each import with the one before it', async () => {
  const page = await tab('', {session: 'session', squads: 'demo'});
  await soon();
  const files = await Promise.all(page.made.map(blob => blob.text()));
  assert.equal(page.app.replaced.id, 'page');
  assert.equal(page.context.pulsarLocal.wanted, 'acme/demo');
  assert.ok(files.some(text => text.includes('window.pulsarLocal')), 'main.js was not loaded');
  assert.ok(files.every(text => !/from '\.\//.test(text)), 'an import that nothing in the app answers');
  assert.equal(page.style.textContent, readFileSync(new URL('../../web/page.css', import.meta.url), 'utf8'));
});

const STOPPED = 'The app does not answer. Open it again with its icon.';
// The time of the next look has come.
const tick = async page => { page.timers.splice(0).forEach(act => act()); await soon(); };

test('a GitHub that does not answer holds up nothing of what this computer knows', async () => {
  const page = await tab('#code', {}, {hang: ['/start?fresh=1', '/repairs'], down: false});
  page.data.needs = [{repo: 'demo', text: 'A new question', since: null, next: 'pulsar status'}];
  await tick(page);
  await tick(page);
  assert.match(words(page.app.children[2]), /A new question/);
});

test('the start screen says that the app has stopped, and no more once it answers', async () => {
  const page = await tab('#code');
  page.net.down = true;
  await tick(page);
  assert.ok(words(page.app.children[2]).includes(STOPPED), words(page.app.children[2]));
  page.net.down = false;
  await tick(page);
  assert.ok(!words(page.app.children[2]).includes(STOPPED));
});

test('the screen of the squads says that the app has stopped', async () => {
  const page = await tab('#code');
  page.net.down = true;
  page.app.children[1].children[1].click();
  await soon();
  assert.equal(words(page.app.children[2]), `Squads ${STOPPED}`);
});

test('the squads of a repository blame the app, not GitHub, and say what to do', async () => {
  const page = await tab('#code'), client = page.run("localClient([['acme/demo', 'demo']], 'demo')");
  page.net.down = true;
  const stopped = {kind: 'app', message: STOPPED};
  await assert.rejects(client.read('acme/demo'), stopped);
  await assert.rejects(client.send('acme/demo', 'id', await client.seal('acme/demo', {do: 'pause'})), stopped);
  const views = readFileSync(new URL('../../web/js/views.js', import.meta.url), 'utf8');
  for (const words of ["app: 'The app does not answer'", "app: 'Open it again with its icon.'", "app: 'Not sent: the app does not answer. Open it again with its icon.'"]) {
    assert.ok(views.includes(words), words);
  }
});

// The screen Pulsar against answers of the form that the program gives.
const VERSIONS = {
  running: '1.0.0', installed: '1.0.0', back: '0.9.0', account: '/home/a/.claude',
  found: {there: '1.0.0', newer: '1.1.0', news: ['new since 1.0.0:', '- <script>alert(1)</script> [more](javascript:alert(2))']},
  work: {title: 'Update', lines: ['<img src=x onerror=alert(3)>'], ok: false},
  health: {running: false, items: [
    {repo: 'acme/demo', name: 'git', found: 'good', words: '', repair: null},
    {repo: 'acme/demo', name: 'the labels', found: 'wrong', words: 'make them', repair: 'labels'},
    {repo: 'acme/demo', name: 'the login', found: 'wrong', words: 'run `claude`', repair: null},
  ]},
};

async function versions(shown) {
  const screen = element('section'), sent = [];
  const context = vm.createContext({setTimeout: () => 1, clearTimeout: () => {}});
  context.window = {get: async () => JSON.stringify(shown), send: async act => (sent.push(act.act), {ok: true, started: true})};
  context.document = {createElement: tag => Object.assign(element(tag), {focus() {}, isConnected: true})};
  vm.runInContext(read('app.js') + read('screens/pulsar.js') + 'screens[0].show', context)(screen);
  await later();
  return {screen, sent, shown: () => words(screen), buttons: () => all(screen).filter(one => one.tag === 'button')};
}

test('the screen Pulsar shows the text of a stranger as text, and what is wrong first', async () => {
  const page = await versions(VERSIONS);
  const shown = page.shown();
  for (const part of ['<script>alert(1)</script>', '[more](javascript:alert(2))', '<img src=x onerror=alert(3)>', 'It did not work.']) {
    assert.ok(shown.includes(part), part);
  }
  assert.ok(!all(page.screen).some(one => ['a', 'script', 'img'].includes(one.tag)), 'a text became markup');
  assert.ok(shown.indexOf('Wrong: the labels') < shown.indexOf('Wrong: the login'));
  assert.ok(shown.indexOf('Wrong: the login') < shown.indexOf('Good: git'), 'a good item stands before a wrong one');
  assert.ok(page.buttons().every(one => one.attributes['aria-label']), 'a button with no name');
  assert.deepEqual(page.buttons().map(one => one.textContent),
    ['Look for an update', 'Update to 1.1.0', 'Go back to 0.9.0', 'Run the health check', 'Repair']);
  page.buttons()[1].click();
  await later();
  assert.deepEqual(page.sent, ['update']);
});

test('the screen Pulsar has the look of the others: buttons in a group, a command with Copy, no raw signs', async () => {
  const page = await versions({...VERSIONS, installed: '0.9.0', again: '/home/a/bin/pulsar update --back'});
  const nodes = all(page.screen);
  const grouped = nodes.filter(one => one.className === 'act').flatMap(one => one.children);
  for (const one of page.buttons().filter(one => one.textContent !== 'Copy')) assert.ok(grouped.includes(one), one.textContent);
  const boxed = nodes.filter(one => one.className === 'cmd').map(words);
  assert.deepEqual(boxed, ['/home/a/bin/pulsar update --back Copy']);
  assert.match(page.shown(), /run claude/);
  assert.ok(!nodes.some(one => !['pre', 'code'].includes(one.tag) && one.textContent.includes('`')), 'a raw sign shows');
  const newer = await versions({...VERSIONS, installed: '1.1.0'});
  assert.match(newer.shown(), /run pulsar open to use it/);
});

test('with no version before, there is no button to go back, and a line says why', async () => {
  const page = await versions({...VERSIONS, back: null, installed: '1.1.0', found: null, work: null, health: null});
  assert.ok(!page.buttons().some(one => one.textContent.startsWith('Go back')));
  assert.match(page.shown(), /there is no way back/);
  assert.match(page.shown(), /This app runs version 1\.0\.0\. Version 1\.1\.0 is installed\./);
});

test('the news of a version are a list in the usual type, and the update is the one main button', async () => {
  const news = ['new since 1.0.0:', '- A `pulsar` thing.', '- Another thing.', 'and 2 more lines in /a/CHANGELOG.md'];
  const page = await versions({...VERSIONS, work: null, found: {...VERSIONS.found, news}});
  const nodes = all(page.screen);
  assert.deepEqual(nodes.filter(one => one.tag === 'li').map(words).slice(0, 2), ['A pulsar thing.', 'Another thing.']);
  assert.ok(nodes.some(one => one.tag === 'p' && words(one) === 'new since 1.0.0:'));
  assert.ok(nodes.some(one => one.tag === 'p' && words(one) === 'and 2 more lines in /a/CHANGELOG.md'));
  assert.ok(!nodes.some(one => one.tag === 'pre'), 'news in the type of a terminal');
  assert.deepEqual(page.buttons().filter(one => one.className === 'go').map(one => one.textContent), ['Update to 1.1.0']);
});

// The screen Pulsar with a document that knows where the keyboard is: a removed or a disabled control does not have it.
async function acting(after) {
  const body = element('body'), document = {body, activeElement: body}, timers = [];
  const make = tag => {
    const made = Object.assign(element(tag), {isConnected: true});
    made.focus = () => { if (!made.disabled) document.activeElement = made; };
    made.replaceChildren = (...more) => {
      if (made.children.some(one => one.contains(document.activeElement))) document.activeElement = body;
      made.children = more;
    };
    return made;
  };
  document.createElement = make;
  let shown = {...VERSIONS, work: null, health: null};
  const context = vm.createContext({setTimeout: act => timers.push(act), clearTimeout: () => {}, document});
  context.window = {get: async () => JSON.stringify(shown), send: async () => { shown = {...shown, ...after}; return {ok: true, started: true}; }};
  const screen = make('section');
  vm.runInContext(read('app.js') + read('screens/pulsar.js') + 'screens[0].show', context)(screen);
  await later();
  const named = label => all(screen).find(one => one.tag === 'button' && one.attributes['aria-label'] === label);
  return {
    document, named,
    press: async label => { named(label).focus(); named(label).click(); await later(); },
    ends: async done => { shown = {...shown, ...done}; timers.shift()(); await later(); },
    region: () => all(screen).find(one => one === document.activeElement && one.attributes['aria-live'] === 'polite'),
  };
}
const RUNS = {work: {title: 'Look for an update', lines: ['on its way'], ok: null}};
const DONE = {work: {...RUNS.work, ok: true}};

test('the end of an act of the screen Pulsar takes the keyboard from nowhere to what the act said', async () => {
  const page = await acting(RUNS);
  await page.press('Look for an update');
  await page.ends(DONE);
  assert.match(words(page.region()), /Look for an update on its way Done\./);
});

test('the end of an act of the screen Pulsar leaves the keyboard where the person put it', async () => {
  const page = await acting(RUNS);
  await page.press('Look for an update');
  page.named('Run the health check').focus();
  await page.ends(DONE);
  assert.equal(page.document.activeElement, page.named('Run the health check'));
});

test('the end of the health check takes the keyboard from nowhere to its count', async () => {
  const page = await acting({health: {running: true, items: []}});
  await page.press('Run the health check');
  await page.ends({health: {running: false, items: []}});
  assert.match(words(page.region()), /No repository is linked/);
});

const nodes = node => [node, ...node.children.flatMap(nodes)];
const rowOf = (page, text) => nodes(page.app.children[2]).filter(one => one.tag === 'li' && words(one).includes(text));
const SQUAD = {id: 'demo-builder', name: 'builder'};
const stopped = {repo: 'demo', text: 'Builder stopped: run `pulsar sync`', since: null, next: 'pulsar logs demo-builder', squad: SQUAD, screens: ['Phones'], commands: []};

test('one trouble of a repository is one row: what is wrong first, then its buttons, with no raw signs', async () => {
  const page = await tab('#code');
  page.data.needs = [{repo: 'demo', text: 'pulsar paused it: a test', since: null, next: 'pulsar resume demo', squad: null, screens: ['Repositories'], commands: []}, stopped];
  await tick(page);
  const trouble = rowOf(page, 'pulsar paused it');
  assert.equal(trouble.length, 1);
  const said = words(trouble[0]);
  assert.match(said, /^demo This computer does not look for the requests of the page\. pulsar paused it: a test Builder stopped/);
  assert.doesNotMatch(said, /`|pulsar resume|pulsar page|pulsar logs|Copy/, 'a command that a button does is shown');
  const act = nodes(trouble[0]).find(one => one.className === 'act');
  assert.equal(act.children.length, 2, 'two buttons at most');
  assert.ok(buttons(trouble[0]).every(one => one.attributes['aria-label']), 'a button with no name');
  assert.deepEqual(buttons(trouble[0]).map(one => one.textContent), ['Repair', 'What happened', 'Repositories', 'Phones', 'Open squads']);
});

test('a command of the terminal stands with Copy, and the row says that it needs one', async () => {
  const page = await tab('#code');
  page.data.repairs = [];
  page.data.needs = [{repo: 'demo', text: 'The token ends: `pulsar place login gpu-1`', since: null, next: 'pulsar status demo',
    squad: null, screens: [], commands: ['pulsar place login gpu-1']}];
  page.data.news = [{repo: 'demo', text: 'Run `pulsar page`', news: 'x', since: 'y', screens: ['Phones', 'Squads'], commands: []}];
  page.data.repos[0].screens = ['Accounts'];
  await tick(page);
  assert.match(words(rowOf(page, 'The token ends')[0]), /In a terminal: pulsar place login gpu-1 Copy/);
  assert.deepEqual(buttons(rowOf(page, 'Run ')[0]).map(one => one.textContent), ['Close', 'Phones', 'Open squads']);
  assert.deepEqual(buttons(rowOf(page, 'squads on')[0]).map(one => one.textContent), ['Accounts', 'Open squads']);
});

test('a button of a screen only opens that screen', async () => {
  const page = await tab('#code', {}, {hang: ['/phones', '/phones/page', '/phones/computers'], down: false});
  page.data.repairs = [];
  page.data.needs = [stopped];
  await tick(page);
  named(page, 'Phones for demo').click();
  await soon();
  assert.match(words(page.app.children[2]), /^Phones\b/);
  assert.deepEqual(page.posted.filter(([address]) => !address.startsWith('/refresh')), []);
});

test('What happened shows each run of the squad as plain text, and Back shows the rows again', async () => {
  const page = await tab('#code');
  page.data.needs = [stopped];
  page.runs = {runs: [
    {started: '2026-12-27T10:00:00', outcome: 'error', summary: 'it broke\n<img src=x> http://evil.example\nrun `pulsar sync`'},
    {started: '2026-12-26T10:00:00', outcome: 'success', summary: ''},
  ]};
  await tick(page);
  named(page, 'What happened with the builder squad of demo').click();
  await soon();
  assert.ok(page.asked.some(([, address]) => address === '/runs?repo=demo&squad=demo-builder'));
  const place = page.app.children[2], shown = words(place);
  for (const part of ['The builder squad of demo', 'It stopped on an error', '<img src=x> http://evil.example run `pulsar sync`', 'It worked', 'It left no summary.', '2026']) {
    assert.ok(shown.includes(part), part);
  }
  assert.ok(!nodes(place).some(one => ['a', 'img', 'code'].includes(one.tag)), 'a summary became markup');
  assert.deepEqual(buttons(place).map(one => one.textContent), ['Back']);
  buttons(place)[0].click();
  await soon();
  assert.match(words(page.app.children[2]), /^Needs you /);
  assert.equal(rowOf(page, 'Builder stopped').length, 1);
});

test('What happened says that the app does not answer', async () => {
  const page = await tab('#code');
  page.data.needs = [stopped];
  await tick(page);
  page.net.down = true;
  named(page, 'What happened with').click();
  await soon();
  assert.match(words(page.app.children[2]), /The app does not answer/);
});

test('the app takes each colour from the style of the page', () => {
  const layout = read('app.css').replace(/\/\*[^]*?\*\//g, '');
  const values = [...layout.matchAll(/[{;]\s*[\w-]+\s*:([^;{}]+)/g)].map(found => found[1]);
  const colour = /#[0-9a-f]{3,8}\b|\b(rgba?|hsla?|hwb|lab|lch|color)\(|\b(white|black|red|green|blue|gray|grey|orange|yellow|purple)\b(?!\))/i;
  assert.deepEqual(values.filter(value => colour.test(value.replace(/var\(--[\w-]+\)/g, ''))), []);
});

test('the mark of GitHub in the app is that of the page', () => {
  const sky = readFileSync(new URL('../../web/js/sky.js', import.meta.url), 'utf8');
  assert.equal(/GITHUB_MARK = "([^"]+)"/.exec(read('app.js'))[1], /cat: '([^']+)'/.exec(sky)[1]);
});
