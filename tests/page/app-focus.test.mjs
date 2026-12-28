// Where the keyboard is in the local app when a screen is drawn anew, with a stand-in for the program. It needs Chrome, as
// page.test.mjs does, and the stand-in for it runs these cases too: CHROME=tests/page/standin.mjs
import assert from 'node:assert/strict';
import {mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {after, before, describe, it} from 'node:test';
import {Browser, Page, serve} from './browser.mjs';

const read = name => readFile(new URL(`../../crates/app/web/${name}`, import.meta.url), 'utf8');
const SCREENS = ['needs', 'repositories', 'phones', 'board', 'places', 'accounts', 'pulsar'];
const START = {
  needs: [{repo: 'demo', text: 'Which name?', next: 'https://github.com/acme/demo/issues/7'},
    {repo: 'demo', text: 'pulsar paused it: a test', next: 'pulsar resume demo', screens: ['Repositories']}],
  news: [{repo: 'demo', text: 'A request was refused', news: 'refused', since: '2026-12-27T10:00:00Z'},
    {repo: 'tool', text: 'A run stopped', news: 'stopped', since: '2026-12-27T11:00:00Z'}],
  repos: [{name: 'demo', on: 1, constellations: 2, at_work: [], paused: false, waits_until: null, faults: []}],
  repairs: [{repo: 'demo', act: 'page-timer', words: 'run `pulsar page`'}], unread: [],
};
// The program of the cases: a case changes `ANSWERS`, and the next look of the screen reads it. A "Close" takes its news away.
const STAND = `window.ANSWERS = ${JSON.stringify({'/state': {version: '9.9.9'}, '/start': START, '/repositories': [['acme/demo', 'demo']],
  '/repositories/list': {repos: []}, '/link': {running: false, steps: []}})};
window.looks = 0;
window.get = window.post = async address => { if (address === '/start') window.looks++; return JSON.stringify(window.ANSWERS[address] ?? {}); };
window.call = async (address, how = {}) => {
  if (address.startsWith('/request')) {
    const {news} = JSON.parse(how.body), start = window.ANSWERS['/start'];
    start.news = start.news.filter(one => one.news !== news);
  }
  return {json: async () => address.startsWith('/repositories') ? window.ANSWERS['/repositories']
    : address.startsWith('/start') ? JSON.parse(await window.get(address.split('?')[0])) : {ok: true, text: 'done'}};
};\n`;

const button = name => `[...document.querySelectorAll('button, summary, a')].find(e => (e.getAttribute('aria-label') || e.textContent) === ${JSON.stringify(name)})`;
const ON = `(document.activeElement.getAttribute('aria-label') || document.activeElement.textContent)`;
const CLOSE = 'Close the news of demo: A request was refused';

describe('the keyboard of the local app', () => {
  let chrome, site, folder;
  before(async () => {
    folder = await mkdtemp(join(tmpdir(), 'pulsar-app-'));
    const parts = await Promise.all(['app.js', ...SCREENS.map(name => `screens/${name}.js`)].map(read));
    await writeFile(join(folder, 'app.js'), [STAND, ...parts, 'start();\n'].join(''));
    await writeFile(join(folder, 'index.html'), '<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><title>Local page</title></head><body><main id="app"></main><script src="app.js"></script></body>');
    site = await serve(folder);
    chrome = new Browser();
  });
  after(async () => {
    await chrome?.close();
    site?.close();
    if (folder) await rm(folder, {recursive: true, force: true});
  });

  // "Needs you", with the keyboard on the control with this name.
  async function on(t, name) {
    const page = await Page.open(chrome, `${site.address}/index.html`);
    t.after(() => page.close());
    await page.wait(`!!(${button(name)})`);
    await page.js(`(${button(name)}).focus()`);
    assert.equal(await page.js(ON), name);
    return page;
  }
  // The answers change, and the screen looks again by itself and draws them.
  const arrives = async (page, change, shown) => {
    await page.js(`{const start = window.ANSWERS['/start']; ${change}}`);
    await page.says(shown);
  };

  it('new data leaves the focus on the button of the same thing, and "More" stays open', async t => {
    const page = await on(t, 'More for demo');
    await page.js(`document.activeElement.parentElement.open = true`);
    await arrives(page, `start.news.unshift({repo: 'first', text: 'News that is new', news: 'n', since: 's'}); start.repairs[0].words = 'other words'`, 'News that is new');
    assert.equal(await page.js(ON), 'More for demo');
    assert.equal(await page.js(`document.activeElement.parentElement.open`), true, '"More" closed');
    // The same words on another row are not the same thing.
    await page.js(`(${button('Close the news of tool: A run stopped')}).focus()`);
    await arrives(page, `start.news.shift()`, 'A run stopped');
    await page.wait(`!document.body.innerText.includes('News that is new')`);
    assert.equal(await page.js(ON), 'Close the news of tool: A run stopped');
  });

  it('a question has its number in each of its names', async t => {
    const page = await on(t, 'Open on GitHub, demo #7');
    assert.equal(await page.js(`!!(${button('More for demo #7')})`), true);
  });

  it('after "Close" the focus is on the next row, and never on the page as a whole', async t => {
    const page = await on(t, CLOSE);
    await page.js(`document.activeElement.click()`);
    await page.wait(`!document.body.innerText.includes('A request was refused')`);
    assert.match(await page.js(`document.activeElement.textContent`), /A run stopped/);
    assert.equal(await page.js(`document.activeElement.tagName`), 'LI');
    // The row keeps the keyboard over the next look.
    await arrives(page, `start.repos[0].faults = ['a new fault']`, 'a new fault');
    assert.match(await page.js(`document.activeElement.textContent`), /A run stopped/);
  });

  it('with no row left the focus is on what the app said', async t => {
    const page = await on(t, CLOSE);
    await arrives(page, `start.needs = []; start.repairs = []; start.repos = []; start.news = []`, 'No news.');
    assert.equal(await page.js(`document.activeElement.getAttribute('role')`), 'status');
  });

  it('a look by itself leaves the focus where the person put it', async t => {
    const page = await on(t, 'Board');
    await arrives(page, `start.news.pop()`, 'A request was refused');
    await page.wait(`!document.body.innerText.includes('A run stopped')`);
    assert.equal(await page.js(ON), 'Board');
  });

  it('the button "Repositories" leaves the focus on the menu button of its screen', async t => {
    // With no repair the button stands in the row itself, not under "More".
    const page = await on(t, 'Board');
    await arrives(page, `start.repairs = []; start.repos[0].faults = ['a new fault']`, 'a new fault');
    await page.js(`(${button('Repositories for demo: open the screen')}).focus()`);
    assert.equal(await page.js(ON), 'Repositories for demo: open the screen');
    await page.js(`document.activeElement.click()`);
    await page.wait(`document.querySelector('.board > h2').textContent === 'Repositories'`);
    assert.equal(await page.js(ON), 'Repositories');
    assert.equal(await page.js(`document.activeElement.parentElement.className`), 'menu');
    await page.says('No repository is linked on this computer yet');
    assert.equal(await page.js(ON), 'Repositories');
    assert.deepEqual(page.errors, []);
  });
});
