// The look of each screen of the local app in a headless Chrome, with a stand-in for the program: nothing is too wide,
// each group of buttons is one row, text can be read, and the labels of a row have one height. It needs Chrome, as
// page.test.mjs does: CHROME=<path> names one.
import assert from 'node:assert/strict';
import {mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {after, before, describe, it} from 'node:test';
import {Browser, Page, serve} from './browser.mjs';

const read = name => readFile(new URL(`../../${name}`, import.meta.url), 'utf8');
const SCREENS = ['needs', 'repositories', 'phones', 'places', 'accounts', 'pulsar'];
const TITLES = ['Needs you', 'Squads', 'Repositories', 'Phones', 'Places', 'Accounts', 'Pulsar'];
const LONG = 'Zusammenarbeitsbereitschaft';
const REPO = {repo: LONG, paused: false, reason: '', waits: true, squads: [LONG], account: {word: 'Claude account', folder: `/home/${LONG}`, logged_in: true}};
const ANSWERS = {
  '/state': {version: '9.9.9'},
  '/start': {needs: [{repo: LONG, text: 'Which name?', next: 'https://github.com/acme/demo/issues/7'},
    {repo: LONG, text: 'pulsar paused it: a test', next: `pulsar resume ${LONG}`}, {repo: LONG, text: 'It stopped', next: `pulsar logs ${LONG}`}],
  news: [{repo: LONG, text: 'A request was refused', news: 'refused', since: '2026-12-27T10:00:00Z'}],
  repos: [{name: LONG, on: 1, constellations: 2, at_work: ['builder'], paused: false, waits_until: null, faults: []}],
  repairs: [{repo: LONG, act: 'page-timer', words: 'run `pulsar page`'}], unread: []},
  '/repositories': [[`acme/${LONG}`, LONG]],
  '/repositories/list': {repos: [REPO, {...REPO, repo: 'demo', paused: true}]},
  '/link': {running: true, folder: `/home/${LONG}`, fault: null, question: {kind: 'plan', number: '0123456789', text: 'a plan'},
    steps: [{kind: 'gate', name: 'tools', state: 'pass', words: LONG}, {kind: 'gate', name: 'merge', state: 'you', words: LONG},
      {kind: 'gate', name: 'checks', state: 'FAIL', words: LONG}, {kind: 'command', words: LONG, command: `sudo apt install ${LONG}`}]},
  '/link/found': {projects: [{repo: `${LONG}/${LONG}`, folder: `/home/${LONG}`, shown: `/home/${LONG}/${LONG}`}, {repo: 'ada/tool', folder: '/h/tool', shown: '/h/tool'}], stopped: true},
  '/link/from-github': {repos: [`${LONG}/${LONG}`, 'ada/site']},
  '/link/where': {folder: `/home/${LONG}`, shown: `/home/${LONG}`, there: false, same: false},
  '/phones': {devices: [{name: LONG, ends: '2027-01-01', standing: 'signed-in', last: 'today'}], unnamed: null},
  '/phones/computers': {computers: [{name: LONG, seen: null}]},
  '/phones/page': {set_up: true, secret: false, repos: [{repo: LONG, on: true}, {repo: 'demo', on: false}], name: LONG},
  '/places': {faults: [], damaged: [], work: null, list: [{name: LONG, kind: 'ssh', engine: 'podman', network: true, about: LONG,
    state: 'ready', why: null, login: null, used: 12, active: 1, tested: 'passed', verdict: [],
    limits: [{name: 'jobs', meaning: 'jobs at the same time', value: 1, missing: false},
      {name: 'gpu_hours_week', meaning: 'GPU hours of all jobs in 7 days, 0 for none', value: 60, missing: false}],
    shares: [{project: `acme/${LONG}`, jobs: 1, gpu_hours_week: 60, used: 2}], unallowed: [],
    jobs: [{id: 'j1', name: LONG, state: 'running', repo: LONG, issue: 5, note: '', active: true, stopping: false}]}]},
  '/accounts': {repos: [{repo: LONG, word: 'Claude account', folder: `/home/${LONG}`, usual: true, logged_in: true, login_step: '',
    others: [`/home/${LONG}-two`], meaning: 'On a subscription it is no bill.', today_usd: 1,
    spending: {rows: [{name: LONG, today: '$1.00 (an estimate: 3 told no cost)', week: '$2.00'}], budget: 'The budget of a day is $5.00.', today_usd: 1, budget_usd: 5},
    wait: {until: '27 December, 19:00', repos: [LONG]}}]},
  '/pulsar': {running: '9.9.9', installed: '9.9.7', again: `/home/${LONG}${LONG}/bin/pulsar update --back`, back: '9.9.8',
    account: `/home/${LONG}${LONG}${LONG}/.claude`,
    found: {there: '10.0.0', newer: '11.0.0', news: ['new since 10.0.0:', `- ${LONG.repeat(8)}`]},
    work: {title: 'Update', lines: [`$ ${LONG.repeat(8)}`], ok: false},
    health: {running: false, items: [{repo: `acme/${LONG}${LONG}`, name: LONG.repeat(3), found: 'wrong', words: `run \`pulsar page\` for ${LONG.repeat(3)}`, repair: 'labels'},
      {repo: LONG, name: 'git', found: 'good', words: '', repair: null}]}},
};

const SHOWN = `e => e.getBoundingClientRect().width && getComputedStyle(e).visibility !== 'hidden'`;
const WIDE = width => `[...document.querySelectorAll('body *')].filter(e => { const r = e.getBoundingClientRect(); return r.width && (r.left < -0.5 || r.right > ${width}.5); }).map(e => e.outerHTML.slice(0, 120))`;
// The buttons of a group that do not stand on one line, are low, or cut their label.
const ROWS = `[...document.querySelectorAll('.act')].filter(${SHOWN}).flatMap(group => {
  const parts = [...group.children].filter(${SHOWN});
  const buttons = parts.map(e => e.matches('details') ? e.querySelector('summary') : e);
  const off = new Set(parts.map(e => Math.round(e.getBoundingClientRect().top))).size > 1 || parts.length > 2
    || buttons.some(e => e.getBoundingClientRect().height < 44 || e.scrollWidth > e.clientWidth + 1);
  return off ? [group.outerHTML.slice(0, 200)] : [];
})`;
// Text with a contrast under 4.5 to 1 against what lies under it.
const FAINT = `(() => {
  const read = colour => colour.match(/[\\d.]+/g).map(Number);
  const light = ([r, g, b]) => [r, g, b].map(v => v / 255).map(v => v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)
    .reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i], 0);
  const under = e => { for (; e; e = e.parentElement) { const c = read(getComputedStyle(e).backgroundColor); if (c[3] !== 0) return c; } return [255, 255, 255]; };
  return [...document.querySelectorAll('body *')].filter(${SHOWN})
    .filter(e => !e.closest(':disabled') && [...e.childNodes].some(n => n.nodeType === 3 && n.textContent.trim()))
    .filter(e => { const a = light(read(getComputedStyle(e).color)), b = light(under(e)); return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05) < 4.5; })
    .map(e => e.outerHTML.slice(0, 120));
})()`;
// Labels that stand in one row and have not one height.
const LABELS = `[...document.querySelectorAll('.fields')].filter(${SHOWN}).flatMap(row => {
  const boxes = [...row.querySelectorAll(':scope > label')].map(e => e.getBoundingClientRect());
  return boxes.some(a => boxes.some(b => Math.abs(a.top - b.top) < 1 && Math.abs(a.height - b.height) > 1)) ? [row.outerHTML.slice(0, 200)] : [];
})`;

describe('the look of the local app', () => {
  let chrome, site, folder;
  before(async () => {
    folder = await mkdtemp(join(tmpdir(), 'pulsar-app-'));
    const parts = await Promise.all(['app.js', ...SCREENS.map(name => `screens/${name}.js`)].map(name => read(`crates/app/web/${name}`)));
    const stand = `window.get = window.post = async address => JSON.stringify(${JSON.stringify(ANSWERS)}[address]);
window.call = async address => ({json: async () => JSON.parse(await window.get(address.split('?')[0]))}); window.send = async () => ({ok: true, lines: []});\n`;
    // As the program puts them together: the style of the page with no font, then the layout of the app.
    const page = (await read('web/page.css')).split('\n').filter(line => !line.startsWith('@font-face')).join('\n');
    const style = `${page}\n${await read('crates/app/web/app.css')}`;
    await writeFile(join(folder, 'app.js'), [stand, ...parts, 'start();\n'].join(''));
    await writeFile(join(folder, 'index.html'), `<!DOCTYPE html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><style>${style}</style><main id="app"></main><script src="app.js"></script>`);
    site = await serve(folder);
    chrome = new Browser();
  });
  after(async () => {
    await chrome?.close();
    site?.close();
    if (folder) await rm(folder, {recursive: true, force: true});
  });

  for (const title of TITLES) {
    it(`${title} at 320, 768 and 1440 pixels, by day and by night`, async t => {
      const page = await Page.open(chrome, `${site.address}/index.html`);
      t.after(() => page.close());
      await page.wait(`!!document.querySelector('.menu')`);
      await page.js(`[...document.querySelectorAll('.menu button')].find(e => e.textContent === ${JSON.stringify(title)}).click()`);
      await page.wait(`document.querySelector('.board > h2').textContent === ${JSON.stringify(title)}`);
      await page.wait(`!document.querySelector('.board').textContent.includes('This takes a moment')`);
      // What is closed at first is measured open too.
      await page.js(`document.querySelectorAll('.board button[aria-expanded=false]').forEach(e => e.click()); document.querySelectorAll('.board details:not(.more)').forEach(e => e.open = true)`);
      if (title === 'Repositories') {
        const press = name => `[...document.querySelectorAll('.board button')].find(e => (e.getAttribute('aria-label') ?? e.textContent) === ${JSON.stringify(name)})`;
        await page.wait(`!!${press(`Link it of ada/tool in /h/tool`)}`);
        await page.js(`${press('From GitHub')}.click()`);
        await page.wait(`!!${press('Pick of ada/site')}`);
        await page.js(`${press('Pick of ada/site')}.click()`);
        await page.wait(`!!${press('Clone and link of ada/site')}`);
      }
      for (const width of [320, 768, 1440]) {
        for (const scheme of ['light', 'dark']) {
          await page.call('Emulation.setDeviceMetricsOverride', {width, height: 900, deviceScaleFactor: 1, mobile: width < 700});
          await page.call('Emulation.setEmulatedMedia', {features: [{name: 'prefers-color-scheme', value: scheme}]});
          const at = `${title} at ${width}, ${scheme}`;
          assert.deepEqual(await page.js(WIDE(width)), [], `wider than the window: ${at}`);
          assert.deepEqual(await page.js(ROWS), [], `a group of buttons is not one row: ${at}`);
          assert.deepEqual(await page.js(FAINT), [], `text that is hard to read: ${at}`);
          assert.deepEqual(await page.js(LABELS), [], `labels of one row differ in height: ${at}`);
        }
      }
      assert.deepEqual(page.errors, []);
    });
  }
});
