// The page of the Pulsar client's window in a headless Chrome, with a stand-in for the program behind it: what it shows, what
// each control asks, and that a word from outside stays a word. PICTURES=<folder> keeps a picture of each screen.
import assert from 'node:assert/strict';
import {copyFile, mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {after, before, describe, it} from 'node:test';
import {fileURLToPath} from 'node:url';
import {Browser, Page, serve} from './browser.mjs';

const at = name => fileURLToPath(new URL(`../../${name}`, import.meta.url));
const LONG = 'Zusammenarbeitsbereitschaft'.repeat(3), BAD = '<img src=x onerror="window.hit=1">';
const ANSWERS = {
  version: {version: '9.9.9'},
  repositories: {repos: [{repo: 'tidepool', paused: false, reason: '', squads: [LONG, BAD], account: {word: 'claude', folder: `/home/${LONG}`, logged_in: false}, waits: true},
    {repo: 'lighthouse', paused: true, reason: `the budget is spent ${BAD}`, squads: [], account: {fault: 'not read'}, waits: false}]},
  linking: {running: false, folder: '', steps: [], question: null, fault: null},
  found: {projects: [{repo: 'sam/harbour', folder: '/home/sam/harbour', shown: `/home/sam/${LONG} ${BAD}`}], stopped: true},
  accounts: {repos: [
    {repo: 'tidepool', folder: '/home/sam/.claude', logged_in: true, login_step: '', others: ['/home/sam/.claude-work'], meaning: 'A subscription pays the sessions.',
      spending: {rows: [{name: 'All of it', today: '$4.20', week: '$61.75'}]}, wait: {until: '18:40', repos: ['tidepool']}},
    {repo: LONG, folder: `/home/${LONG}`, logged_in: false, login_step: `Run in a terminal, and log in: CLAUDE_CONFIG_DIR=/home/${LONG} claude`, others: [], meaning: '',
      spending: {rows: []}, wait: null},
    {repo: 'harbour', fault: `${BAD} cannot be read`}]},
  page: {set_up: true, secret: true, name: 'desk', repos: [{repo: 'tidepool', on: true}, {repo: LONG, on: false}]},
  phones: {devices: [{name: 'my-phone', ends: '2027-03-01', standing: 'signed-in', last: BAD}, {name: LONG, ends: '2027-01-01', standing: 'again', last: 'not known'}], unnamed: {ends: '2027-01-01', standing: 'ended'}},
  versions: {running: '9.9.9', installed: '9.9.9', again: null, back: '9.9.8', account: '/home/sam/.claude', found: {there: '9.9.9', newer: '9.9.10', news: [`${LONG} ${BAD}`]}, work: {title: 'Look for an update', lines: [LONG], ok: true}, health: null},
  places: {faults: [{name: LONG, why: `no kind in /home/${LONG} ${BAD}`}], damaged: [], work: {title: `Test ${LONG}`, lines: [`FAIL  ${LONG} ${BAD}`], ok: false},
    list: [{name: 'gpu-1', kind: 'ssh', engine: 'podman', network: true, about: `${LONG} ${BAD}`, state: 'needs a login', why: LONG, login: 'pulsar place login gpu-1', used: 12.5, active: 1, tested: 'failed',
      verdict: [[true, 'the job ran'], [false, LONG]], limits: [{name: 'hours', meaning: 'the most hours for one job', value: 24, missing: false}, {name: 'gpu_hours_week', meaning: 'GPU hours in 7 days', value: null, missing: true}],
      shares: [{project: `sam/${LONG}`, jobs: 1, gpu_hours_week: 60, used: 2}], unallowed: ['sam/harbour'],
      jobs: [{id: 'j1', name: LONG, state: 'running', repo: 'tidepool', issue: 5, note: BAD, active: true, stopping: false}, {id: 'j2', name: 'old', state: 'done', repo: 'tidepool', issue: null, note: '', active: false, stopping: false}]}]},
  health: {running: false, items: [{repo: 'sam/tidepool', name: 'GitHub login', found: 'good', words: '', repair: null},
    {repo: 'sam/tidepool', name: 'labels', found: 'wrong', words: `2 labels are missing: ${BAD}`, repair: 'labels'},
    {repo: `sam/${LONG}`, name: LONG, found: 'note', words: LONG, repair: null}]},
};
// The program: it keeps what the page says, and answers each question with `ANSWERS`, or with the fault in `window.faults`.
const PROGRAM = `window.said = []; window.faults = {}; window.answers = ${JSON.stringify(ANSWERS).replaceAll('<', '\\u003c')};
window.ipc = {postMessage(word) {
  if (word[0] !== '{') return void said.push(word);
  const {id, ask} = JSON.parse(word), name = typeof ask === 'string' ? ask : Object.keys(ask)[0];
  if (typeof ask !== 'string' || !(ask in answers)) said.push(ask);
  setTimeout(() => heard(faults[name] ? {id, fault: faults[name]} : {id, answer: answers[name] ?? {done: 'ok'}}));
}};`;

let browser, server, folder;
before(async () => {
  folder = await mkdtemp(join(tmpdir(), 'pulsar-client-'));
  const page = await readFile(at('crates/client/ui/index.html'), 'utf8');
  await writeFile(join(folder, 'index.html'), page.replace('<header>', '<script src="program.js"></script><header>'));
  await writeFile(join(folder, 'program.js'), PROGRAM);
  for (const name of ['client.js', 'client.css']) await copyFile(at(`crates/client/ui/${name}`), join(folder, name));
  for (const name of ['text', 'display']) await copyFile(at(`web/fonts/red-hat-${name}-latin.woff2`), join(folder, `${name}.woff2`));
  server = await serve(folder);
  browser = new Browser();
});
after(async () => {
  await browser?.close();
  server?.close();
  await rm(folder, {recursive: true, force: true});
});

async function opened(run) {
  const page = await Page.open(browser, server.address);
  await page.call('Emulation.setDeviceMetricsOverride', {width: 380, height: 640, deviceScaleFactor: 1, mobile: false});
  await page.says('Version 9.9.9');
  try {
    await run(page);
    assert.deepEqual(page.errors, []);
  } finally { await page.close(); }
}
const said = page => page.js('said.splice(0)');
const press = async (page, key) => assert.ok(await page.js(`{const one = [...document.querySelectorAll('[data-key]')].find(one => one.dataset.key === ${JSON.stringify(key)}); one?.click(); !!one}`), key);
const picture = async (page, name) => {
  if (process.env.PICTURES) await writeFile(join(process.env.PICTURES, `${name}.png`), Buffer.from((await page.call('Page.captureScreenshot')).data, 'base64'));
};
const TO = {home: 'Repositories', accounts: 'A subscription pays', health: '1 wrong', link: 'The search stopped', 'repo tidepool': 'Take it off this computer', places: 'It did not work', versions: 'Update to 9.9.10', phones: 'Repositories on the page'};

describe('the window of the client', () => {
  for (const [name, words] of Object.entries(TO)) {
    it(`shows ${name} with nothing too wide, a name for each control, and hostile words as text`, () => opened(async page => {
      if (name === 'versions') await page.js(`document.getElementById('updates').click()`);
      else if (name !== 'home') await press(page, name);
      await page.says(words);
      await picture(page, name);
      assert.deepEqual(await page.js(`[...document.querySelectorAll('main *')].filter(e => e.getBoundingClientRect().right > 380.5 || e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).display !== 'inline').map(e => e.outerHTML.slice(0, 120))`), []);
      assert.deepEqual(await page.js(`[...document.querySelectorAll('button, select')].filter(e => !(e.getAttribute('aria-label') || e.textContent).trim()).length`), 0);
      assert.ok(await page.js(`document.body.innerText.includes(${JSON.stringify(BAD)}) && !document.querySelector('img') && !window.hit`));
    }));
  }

  it('asks to pause, and lets go on with the reason that it showed', () => opened(async page => {
    await press(page, 'turn tidepool');
    await page.wait('said.length');
    assert.deepEqual(await said(page), [{pause: {repo: 'tidepool'}}]);
    await press(page, 'turn lighthouse');
    await page.wait('said.length');
    assert.deepEqual(await said(page), [{resume: {repo: 'lighthouse', reason: ANSWERS.repositories.repos[1].reason}}]);
  }));

  it('moves a repository to an account, ends a wait, checks and repairs', () => opened(async page => {
    await press(page, 'accounts');
    await page.says('A subscription pays');
    await page.js(`{const pick = document.querySelector('select'); pick.value = '/home/sam/.claude-work'; pick.onchange();}`);
    await page.wait('said.length');
    assert.deepEqual(await said(page), [{account: {repo: 'tidepool', folder: '/home/sam/.claude-work'}}]);
    await press(page, 'wait tidepool');
    await page.wait('said.length');
    assert.deepEqual(await said(page), [{wait: {repo: 'tidepool'}}]);
    await press(page, 'back');
    await page.says('This computer');
    await press(page, 'health');
    await page.says('1 wrong');
    await press(page, 'check');
    await page.wait('said.length');
    assert.deepEqual(await said(page), ['check']);
    await press(page, 'repair sam/tidepool labels');
    await page.wait('said.length');
    assert.deepEqual(await said(page), [{repair: {repo: 'sam/tidepool', act: 'labels'}}]);
  }));

  it('shows one place, and each change of it goes out as one act', () => opened(async page => {
    const wide = `[...document.querySelectorAll('main *')].filter(e => e.getBoundingClientRect().right > 380.5 || e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).display !== 'inline').map(e => e.outerHTML.slice(0, 120))`;
    const gone = async act => { await page.wait('said.length'); assert.deepEqual(await said(page), [{place: act}]); await page.says('Change the limits'); };
    await press(page, 'places');
    await page.says('gpu-1');
    await press(page, 'place gpu-1');
    await page.says('Change the limits');
    await picture(page, 'place');
    assert.deepEqual(await page.js(wide), []);
    assert.ok(await page.js(`document.body.innerText.includes('pulsar place login gpu-1') && !document.querySelector('img') && !window.hit`));
    assert.equal(await page.js(`!!document.querySelector('[data-key="stop j2"]')`), false, 'an ended job has no stop');

    await press(page, 'test');
    await page.says('to allow the network');
    await page.type('[data-key=typed]', 'gpu-1');
    await page.type('[data-key=gpus]', '1');
    assert.deepEqual(await said(page), [], 'nothing goes out before the last press');
    await press(page, 'yes');
    await gone({act: 'test', name: 'gpu-1', gpus: '1', typed: 'gpu-1'});
    await press(page, 'limits');
    await page.type('[data-key=gpu_hours_week]', '60');
    await press(page, 'yes');
    await gone({act: 'limit', name: 'gpu-1', limits: ['gpu_hours_week=60']});
    await press(page, 'share sam/harbour');
    await page.type('[data-key=hours]', '5');
    await page.type('[data-key=jobs]', '1');
    await press(page, 'yes');
    await gone({act: 'share', name: 'gpu-1', project: 'sam/harbour', jobs: '1', gpu_hours_week: '5'});
    for (const [key, act] of [['stop j1', {act: 'stop', job: 'j1'}], ['remove', {act: 'remove', name: 'gpu-1'}]]) {
      await press(page, key);
      await page.says('Yes, ');
      await press(page, 'back');
      await page.says('Change the limits');
      assert.deepEqual(await said(page), [], `${key}: the way back changes nothing`);
      await press(page, key);
      await page.says('Yes, ');
      await press(page, 'yes');
      await page.wait('said.length');
      assert.deepEqual(await said(page), [{place: act}]);
    }
    await page.says('Add a place');
  }));

  it('adds a place with its usual values, keeps the form after a fault, and follows the test', () => opened(async page => {
    await press(page, 'places');
    await page.says('Add a place');
    await press(page, 'add');
    await page.type('[data-key=name]', 'cluster');
    await page.type('[data-key=projects]', ' sam/a  sam/b ');
    await page.js(`document.querySelector('[data-key=slurm]').click(); faults.place = 'no such host'`);
    await picture(page, 'add-place');
    await press(page, 'yes');
    await page.says('no such host');
    assert.equal(await page.js(`document.querySelector('[data-key=name]').value`), 'cluster');
    await page.js(`said.splice(0); faults = {}; answers.places.work = {title: 'Add cluster', lines: ['pass  the box'], ok: null}`);
    await press(page, 'yes');
    await page.says('It runs.');
    const text = {ssh: '', folder: '', account: '', partition: '', qos: '', engine: '', about: '', typed: ''};
    assert.deepEqual(await said(page), [{place: {act: 'add', name: 'cluster', slurm: true, network: false, hide: [], images: [], data: [], programs: [], projects: ['sam/a', 'sam/b'], jobs: '1', hours: '24', gpus: '0', ...text}}]);
    assert.ok(await page.js(`document.querySelector('[data-key=add]').disabled`));
    await page.js(`answers.places.work = {title: 'Add cluster', lines: ['pass  the box', 'cluster is ready'], ok: true}`);
    await page.says('cluster is ready');
  }));

  it('takes a repository off only after what goes was shown', () => opened(async page => {
    await page.js(`answers['what-goes'] = {text: 'Goes:\\n  2 timers\\nStays:\\n  your code', seen: 'abc'}; answers.remove = {done: 'demo is off'}`);
    await press(page, 'repo tidepool');
    await page.says('Take it off this computer');
    await press(page, 'off');
    await page.says('your code');
    assert.deepEqual(await said(page), [{'what-goes': {repo: 'tidepool'}}]);
    await press(page, 'yes');
    await page.says('demo is off');
    assert.deepEqual(await said(page), [{remove: {repo: 'tidepool', seen: 'abc'}}]);
  }));

  it('takes a yes to settings only after each change was opened', () => opened(async page => {
    await page.js(`answers.look = {look: 'n1', repo: 'tidepool', commit: 'abc1234', changes: ['setup', ${JSON.stringify(LONG)}], branch: '', old_branch: 'main'};
      answers.open = {name: 'setup', sentence: 'What runs before a session', before: 'npm ci', after: ${JSON.stringify(`npm ci\n${LONG} ${BAD}`)}}`);
    await press(page, 'repo tidepool');
    await page.says('Look at the changed settings');
    await press(page, 'settings');
    await page.says('Open 2 more first.');
    const off = () => page.js(`document.querySelector('[data-key=yes]').disabled`);
    assert.equal(await off(), true);
    await press(page, 'open 0');
    await page.says('Open 1 more first.');
    assert.equal(await off(), true);
    await press(page, 'open 1');
    await page.wait(`!document.querySelector('[data-key=yes]').disabled`);
    await picture(page, 'settings');
    assert.ok(await page.js(`document.querySelector('mark').textContent.includes(${JSON.stringify(LONG)}) && !document.querySelector('img') && !window.hit`));
    await said(page);
    await press(page, 'yes');
    await page.wait('said.length');
    assert.deepEqual(await said(page), [{accept: {look: 'n1', branch: ''}}]);
  }));

  it('links a project found here, and one from GitHub after a yes to its folder', () => opened(async page => {
    await page.js(`answers.where = {folder: '/home/sam/site', shown: '/home/sam/site', there: false, same: false}; answers['from-github'] = {repos: ['sam/site', 'sam/other']}`);
    const running = {running: true, folder: '/home/sam/harbour', fault: null, question: null, steps: [{kind: 'gate', name: 'GitHub login', state: 'pass', words: ''}, {kind: 'gate', name: 'sandbox', state: 'you', words: BAD, command: `sudo ${LONG}`}]};
    const now = more => page.js(`answers.linking = ${JSON.stringify({...running, ...more}).replaceAll('<', '\\u003c')}`);
    await press(page, 'link');
    await page.says('sam/harbour');
    await now({question: {kind: 'plan', number: '7', text: `It adds files ${BAD}`}});
    await press(page, 'link /home/sam/harbour');
    await page.says('Start with this plan?');
    await picture(page, 'linking');
    assert.deepEqual(await said(page), [{link: {folder: '/home/sam/harbour'}}]);
    // What stands there stays the same element while nothing changes, so a marked command stays marked.
    await page.js(`window.kept = document.querySelector('code'); new Promise(done => setTimeout(done, 15000))`);
    assert.ok(await page.js(`kept.isConnected`));
    // A look that comes while another one is on its way: the newer one draws.
    await now({});
    await page.js(`shown(); shown()`);
    await page.says('The link runs');
    await now({question: {kind: 'plan', number: '7', text: 'It adds files'}});
    await page.says('Start with this plan?');
    await press(page, 'yes');
    await now({});
    await page.says('The link runs');
    assert.deepEqual(await said(page), [{answer: {question: '7', yes: true}}]);
    await now({question: {kind: 'control-page', number: '8', text: 'sam/pulsar-state'}});
    await page.says('Set up the control page?');
    await press(page, 'no');
    await page.wait('said.length');
    assert.deepEqual(await said(page), [{answer: {question: '8', yes: false}}]);
    await now({steps: [{kind: 'merge', address: 'https://github.com/sam/harbour/pull/1'}]});
    await page.says('Merge the pull request');
    await press(page, 'merge');
    await page.wait('said.length');
    assert.deepEqual(await said(page), ['open-merge']);
    await now({running: false, steps: [{kind: 'end', passed: 9, of: 9, yours: []}]});
    await page.says('All gates pass');
    await press(page, 'done');
    await page.says('How the last link ended');
    await press(page, 'link');
    await page.says('Get one from GitHub');
    await press(page, 'github');
    await page.says('sam/other');
    await page.type('[data-key=filter]', 'SITE');
    assert.equal(await page.js(`[...document.querySelectorAll('main li')].filter(e => e.getBoundingClientRect().height).length`), 1);
    await press(page, 'pick sam/site');
    await page.says('/home/sam/site');
    assert.deepEqual(await said(page), [{where: {repo: 'sam/site'}}], 'no clone before the yes');
    await press(page, 'yes');
    await page.says('All gates pass');
    assert.deepEqual(await said(page), [{clone: {repo: 'sam/site'}}]);
  }));

  it('updates in two presses, and then speaks with the new program', () => opened(async page => {
    const set = more => page.js(`Object.assign(answers.versions, ${JSON.stringify(more)})`);
    await set({found: null, work: null});
    await page.js(`document.getElementById('updates').click()`);
    await page.says('Look for an update');
    await set({work: {title: 'Look for an update', lines: ['$ claude plugin update'], ok: null}});
    await press(page, 'next');
    await page.says('It runs.');
    assert.ok(await page.js(`document.querySelector('[data-key=next]').disabled && document.querySelector('[data-key=before]').disabled`));
    await set({work: {title: 'Look for an update', lines: ['the plugin is up to date'], ok: true}, found: {there: '9.9.9', newer: '9.9.10', news: ['Faster.']}});
    await page.says('Faster.');
    assert.deepEqual(await said(page), [{change: {act: 'look-for-update'}}]);
    // The old program answers once more. The new one knows nothing of the act.
    await page.js(`{const old = ipc.postMessage; ipc.postMessage = word => { if (word === 'again') Object.assign(answers.versions, {running: '9.9.10', back: '9.9.9', work: null, found: null}); old(word); }}`);
    await set({installed: '9.9.10', work: {title: 'Update', lines: ['version 9.9.10 is installed'], ok: true}});
    await press(page, 'next');
    await page.says('Go back to 9.9.9');
    await page.says('version 9.9.10 is installed');
    await page.js('new Promise(done => setTimeout(done, 4000))');
    assert.deepEqual(await said(page), [{change: {act: 'update'}}, 'again'], 'the new version opens its window once');
    assert.equal(await page.js(`document.getElementById('version').textContent`), 'Version 9.9.10');
    await press(page, 'before');
    await page.says('Go back to 9.9.9?');
    assert.deepEqual(await said(page), []);
    await press(page, 'yes');
    await page.wait('said.length');
    assert.deepEqual(await said(page), [{change: {act: 'go-back'}}]);
  }));

  it('locks a device out only after a yes, and names the token to delete', () => opened(async page => {
    await page.js(`answers['what-follows'] = {others: ['tablet'], token: 'pulsar-page-my-phone'}; answers['lock-out'] = {token: 'pulsar-page-my-phone', tokens: 'https://github.com/x', notes: []}`);
    await press(page, 'phones');
    await page.says('my-phone');
    await press(page, 'out my-phone');
    await page.says('must scan a new code: tablet');
    await picture(page, 'lock-out');
    assert.equal(await page.js('document.activeElement.dataset.key'), 'back');
    assert.deepEqual(await said(page), [{'what-follows': {name: 'my-phone'}}]);
    await press(page, 'back');
    await page.says('Repositories on the page');
    assert.deepEqual(await said(page), []);
    await press(page, 'out my-phone');
    await page.says('must scan a new code: tablet');
    await press(page, 'yes');
    await page.says('is locked out');
    assert.deepEqual(await said(page), [{'what-follows': {name: 'my-phone'}}, {'lock-out': {name: 'my-phone'}}]);
  }));

  it('puts a repository on the page: the new repository and the code are asked for', () => opened(async page => {
    await page.js(`answers['put-on'] = {needs: 'repository', repository: 'sam/pulsar-state'}`);
    await press(page, 'phones');
    await page.says('Repositories on the page');
    await press(page, `page ${LONG}`);
    await page.says('sam/pulsar-state');
    await page.js(`answers['put-on'] = {needs: 'code', why: 'That code is wrong.'}`);
    await press(page, 'yes');
    await page.says('That code is wrong.');
    await page.js(`answers['put-on'] = {done: 'ok'}`);
    await page.type('input', ' a-code ');
    await press(page, 'yes');
    await page.says('Repositories on the page');
    const put = (create, code) => ({'put-on': {repo: LONG, create, code}});
    assert.deepEqual(await said(page), [put('', ''), put('sam/pulsar-state', ''), put('sam/pulsar-state', 'a-code')]);
    await press(page, 'page tidepool');
    await page.says('off the page?');
    await press(page, 'yes');
    await page.wait('said.length');
    assert.deepEqual(await said(page), [{'take-off': {repo: 'tidepool'}}]);
  }));

  it('draws the code of a phone with 12 characters made here, and keeps no token', () => opened(async page => {
    const token = 'github_pat_' + 'd'.repeat(40);
    await page.js(`answers.form = {form: 'https://github.com/x', repository: 'pulsar-state'}; faults['add-phone'] = 'GitHub does not know this token'; answers['add-phone'] = {code: Array(45).fill('10'.repeat(22) + '1'), ends: '2027-03-01'}`);
    await press(page, 'phones');
    await page.says('Repositories on the page');
    await press(page, 'add');
    await page.type('[data-key=name]', 'my-phone');
    await press(page, 'form');
    await page.says('choose only pulsar-state');
    await page.type('[data-key=token]', token);
    await picture(page, 'add');
    await press(page, 'yes');
    await page.says('GitHub does not know this token');
    assert.equal(await page.js(`document.querySelector('[data-key=token]').value + document.querySelector('[data-key=name]').value`), 'my-phone');
    await page.js(`faults = {}`);
    await page.type('[data-key=token]', token);
    await press(page, 'yes');
    await page.says('Show them to nobody else');
    await picture(page, 'code');
    const asked = (await said(page)).filter(one => one['add-phone']).map(one => one['add-phone']), shown = await page.js(`document.querySelector('.letters').textContent`);
    assert.match(shown, /^([2-9A-HJ-NP-Z]{4}-){2}[2-9A-HJ-NP-Z]{4}$/);
    assert.deepEqual(asked[1], {name: 'my-phone', token, letters: shown.replaceAll('-', '')});
    assert.notEqual(asked[0].letters, asked[1].letters);
    assert.ok(await page.js(`!document.documentElement.outerHTML.includes('github_pat_') && !!document.querySelector('svg.code path')`));
    await press(page, 'yes');
    await page.says('Repositories on the page');
    assert.ok(await page.js(`!document.querySelector('.letters')`));
  }));

  it('says a fault and stays, and says when pulsar is gone', () => opened(async page => {
    await page.js(`faults.pause = 'not now ' + ${JSON.stringify(BAD)}`);
    await press(page, 'turn tidepool');
    await page.wait(`!document.getElementById('fault').hidden`);
    assert.equal(await page.js(`document.getElementById('fault').textContent`), `not now ${BAD}`);
    assert.ok(await page.js(`document.querySelectorAll('.switch').length === 2 && !window.hit`));
    await page.js(`ipc.postMessage = () => heard(null); shown()`);
    await page.says('pulsar doctor');
  }));

  it('hides by its two buttons and by Escape, which leads back first', () => opened(async page => {
    await page.js(`document.getElementById('minimize').click(); document.getElementById('close').click()`);
    assert.deepEqual(await said(page), ['hide', 'hide']);
    await press(page, 'accounts');
    await page.says('A subscription pays');
    const escape = `document.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape'}))`;
    await page.js(escape);
    await page.says('This computer');
    assert.deepEqual(await said(page), []);
    await page.js(escape);
    assert.deepEqual(await said(page), ['hide']);
  }));
});
