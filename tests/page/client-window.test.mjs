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
  repositories: {repos: [{repo: 'tidepool', paused: false, reason: ''}, {repo: 'lighthouse', paused: true, reason: `the budget is spent ${BAD}`}]},
  accounts: {repos: [
    {repo: 'tidepool', folder: '/home/sam/.claude', logged_in: true, login_step: '', others: ['/home/sam/.claude-work'], meaning: 'A subscription pays the sessions.',
      spending: {rows: [{name: 'All of it', today: '$4.20', week: '$61.75'}]}, wait: {until: '18:40', repos: ['tidepool']}},
    {repo: LONG, folder: `/home/${LONG}`, logged_in: false, login_step: `Run in a terminal, and log in: CLAUDE_CONFIG_DIR=/home/${LONG} claude`, others: [], meaning: '',
      spending: {rows: []}, wait: null},
    {repo: 'harbour', fault: `${BAD} cannot be read`}]},
  health: {running: false, items: [{repo: 'sam/tidepool', name: 'GitHub login', found: 'good', words: '', repair: null},
    {repo: 'sam/tidepool', name: 'labels', found: 'wrong', words: `2 labels are missing: ${BAD}`, repair: 'labels'},
    {repo: `sam/${LONG}`, name: LONG, found: 'note', words: LONG, repair: null}]},
};
// The program: it keeps what the page says, and answers each question with `ANSWERS`, or with the fault in `window.faults`.
const PROGRAM = `window.said = []; window.faults = {}; window.answers = ${JSON.stringify(ANSWERS).replaceAll('<', '\\u003c')};
window.ipc = {postMessage(word) {
  if (word[0] !== '{') return void said.push(word);
  const {id, ...asked} = JSON.parse(word);
  if (!(asked.ask in answers)) said.push(asked);
  setTimeout(() => heard(faults[asked.ask] ? {id, fault: faults[asked.ask]} : {id, answer: answers[asked.ask] ?? {done: 'ok'}}));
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
const TO = {home: 'Repositories', accounts: 'A subscription pays', health: '1 wrong'};

describe('the window of the client', () => {
  for (const [name, words] of Object.entries(TO)) {
    it(`shows ${name} with nothing too wide, a name for each control, and hostile words as text`, () => opened(async page => {
      if (name !== 'home') await press(page, name);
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
    assert.deepEqual(await said(page), [{ask: 'pause', repo: 'tidepool'}]);
    await press(page, 'turn lighthouse');
    await page.wait('said.length');
    assert.deepEqual(await said(page), [{ask: 'resume', repo: 'lighthouse', reason: ANSWERS.repositories.repos[1].reason}]);
  }));

  it('moves a repository to an account, ends a wait, checks and repairs', () => opened(async page => {
    await press(page, 'accounts');
    await page.says('A subscription pays');
    await page.js(`{const pick = document.querySelector('select'); pick.value = '/home/sam/.claude-work'; pick.onchange();}`);
    await page.wait('said.length');
    assert.deepEqual(await said(page), [{ask: 'account', repo: 'tidepool', folder: '/home/sam/.claude-work'}]);
    await press(page, 'wait tidepool');
    await page.wait('said.length');
    assert.deepEqual(await said(page), [{ask: 'wait', repo: 'tidepool'}]);
    await press(page, 'back');
    await page.says('This computer');
    await press(page, 'health');
    await page.says('1 wrong');
    await press(page, 'check');
    await page.wait('said.length');
    assert.deepEqual(await said(page), [{ask: 'check'}]);
    await press(page, 'repair sam/tidepool labels');
    await page.wait('said.length');
    assert.deepEqual(await said(page), [{ask: 'repair', repo: 'sam/tidepool', act: 'labels'}]);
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
