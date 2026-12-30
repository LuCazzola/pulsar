// The screen Places of the local app in a headless Chrome, with a stand-in for the program: what it looks like, and the
// keyboard. It needs Chrome, as page.test.mjs does: CHROME=<path> names one.
import assert from 'node:assert/strict';
import {mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {after, before, describe, it} from 'node:test';
import {Browser, Page, serve} from './browser.mjs';

const read = name => readFile(new URL(`../../crates/app/web/${name}`, import.meta.url), 'utf8');
// As the program puts them together: the style of the page with no font, then the layout of the app.
const style = async () => (await read('../../../web/page.css')).split('\n').filter(line => !line.startsWith('@font-face')).join('\n') + await read('app.css');
const SCREENS = ['needs', 'repositories', 'phones', 'board', 'places', 'accounts', 'pulsar'];
const LONG = 'x'.repeat(40);
const REPO = `${'o'.repeat(39)}/${'r'.repeat(60)}`;
const ANSWERS = {
  '/state': {version: '9.9.9'},
  '/places': {
    faults: [{name: LONG, why: `no kind in /home/${'f'.repeat(80)}`}], damaged: [],
    work: {title: `Test ${LONG}`, lines: [`FAIL: ${'w'.repeat(120)}`], ok: false},
    list: [{
      name: LONG, kind: 'slurm', engine: 'apptainer', network: true, about: 'a'.repeat(90), state: 'needs a login', why: 'the last test failed',
      login: `pulsar place login ${LONG}`, used: 12.5, active: 1, tested: 'failed', verdict: [[false, 'v'.repeat(90)]],
      limits: [{name: 'jobs', meaning: 'jobs at the same time', value: 1, missing: false},
        {name: 'gpu_hours_week', meaning: 'GPU hours in 7 days', value: null, missing: true}],
      shares: [{project: REPO, jobs: 1, gpu_hours_week: 60, used: 2}], unallowed: [],
      jobs: [{id: 'j'.repeat(30), name: 'n'.repeat(60), state: 'running', repo: REPO, issue: 5, note: '', active: true, stopping: false}],
    }],
  },
};
const CONTROLS = `[...document.querySelectorAll('a[href], button, input, summary')].filter(e => !e.disabled && e.getBoundingClientRect().width)`;

describe('the screen Places of the local app', () => {
  let chrome, site, folder;
  before(async () => {
    folder = await mkdtemp(join(tmpdir(), 'pulsar-app-'));
    const parts = await Promise.all(['app.js', ...SCREENS.map(name => `screens/${name}.js`)].map(read));
    const stand = `window.get = async address => JSON.stringify(${JSON.stringify(ANSWERS)}[address]);\n`;
    await writeFile(join(folder, 'app.js'), [stand, ...parts, 'start();\n'].join(''));
    await writeFile(join(folder, 'index.html'), `<!DOCTYPE html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><style>${await style()}</style><main id="app"></main><script src="app.js"></script>`);
    site = await serve(folder);
    chrome = new Browser();
  });
  after(async () => {
    await chrome?.close();
    site?.close();
    if (folder) await rm(folder, {recursive: true, force: true});
  });

  it('reads at 320 and 1440 pixels, by day and by night, and by keyboard alone', async t => {
    const page = await Page.open(chrome, `${site.address}/index.html`);
    t.after(() => page.close());
    const key = async (name, number, text) => {
      for (const type of ['keyDown', 'keyUp']) await page.call('Input.dispatchKeyEvent', {type, key: name, code: name, windowsVirtualKeyCode: number, ...(type === 'keyDown' && text && {text})});
    };
    // Enter on the control that `find` gives, which has the focus first.
    const enter = async find => { await page.wait(`!!(${find})`); await page.js(`(${find}).focus()`); await key('Enter', 13, '\r'); };

    await enter(`[...document.querySelectorAll('button')].find(e => e.textContent === 'More')`);
    await enter(`[...document.querySelectorAll('button')].find(e => e.textContent === 'Places')`);
    await page.says('It did not work.');
    await enter(`document.querySelector('summary')`);
    await page.says('Nickname, the only name that agents see');

    for (const width of [320, 1440]) {
      for (const scheme of ['light', 'dark']) {
        await page.call('Emulation.setDeviceMetricsOverride', {width, height: 900, deviceScaleFactor: 1, mobile: width < 700});
        await page.call('Emulation.setEmulatedMedia', {features: [{name: 'prefers-color-scheme', value: scheme}]});
        const wide = await page.js(`[...document.querySelectorAll('body *')].filter(e => { const r = e.getBoundingClientRect(); return r.width && (r.left < -0.5 || r.right > ${width}.5); }).map(e => e.outerHTML.slice(0, 120))`);
        assert.deepEqual(wide, [], `wider than the screen at ${width}, ${scheme}`);
        assert.ok(await page.js(`document.documentElement.scrollWidth <= ${width}`), `the page scrolls sideways at ${width}, ${scheme}`);
      }
    }

    await page.js(`document.activeElement.blur(); window.focused = new Set(); document.addEventListener('focusin', e => window.focused.add(e.target))`);
    const count = await page.js(`${CONTROLS}.length`);
    for (let n = 0; n < 3 * count; n++) await key('Tab', 9);
    const missed = await page.js(`${CONTROLS}.filter(e => !window.focused.has(e)).map(e => e.outerHTML.slice(0, 120))`);
    assert.deepEqual(missed, [], 'the Tab key does not reach these');
    assert.deepEqual(page.errors, []);
  });
});
