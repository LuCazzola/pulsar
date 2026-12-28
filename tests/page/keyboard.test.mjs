// The views of the control page by keyboard alone, on the example page. These cases take long, so they have a file of
// their own: beside page.test.mjs, and not in its time.
import assert from 'node:assert/strict';
import {after, before, describe, it} from 'node:test';
import {fileURLToPath} from 'node:url';
import {Browser, Page, serve} from './browser.mjs';
import {named, openAll, walk} from './keys.mjs';

const WEB = fileURLToPath(new URL('../../web', import.meta.url));

describe('the views by keyboard', {concurrency: 2, timeout: 240e3}, () => {
  let chrome, site;
  before(async () => { chrome = new Browser(); site = await serve(WEB); });
  after(async () => { site?.close(); await chrome?.close(); });

  async function open(t) {
    const page = await Page.open(chrome, `${site.address}/?demo`);
    t.after(() => page.close());
    return page;
  }

  // A press can take its own button away. The views and their buttons are found on the way, so a new one is in the case by itself.
  it('no press of a button in the views of the demo leaves the keyboard nowhere', async t => {
    // Several tabs press at once, each on a page of its own: one after the other, the suite would take too long.
    const tabs = await Promise.all([1, 2, 3, 4].map(() => open(t)));
    const BUTTONS = `[...document.querySelectorAll('button')].filter(e => !e.disabled && e.getClientRects().length && !(e.closest('details') && !e.closest('details').open))`;
    const NAMES = `${BUTTONS}.map(e => e.getAttribute('aria-label') || e.textContent)`;
    const queue = [], seen = new Set(), lost = [], views = new Set();
    const view = name => { if (!views.has(name)) { views.add(name); queue.push({view: name, path: []}); } };
    ['now', 'stars', 'report', 'work'].forEach(view);
    const tried = async (page, {view: start, path}, turn) => {
      await page.go(`${site.address}/?demo&turn=${turn}#${start}`);
      await page.wait(`!!document.querySelector('main section')`);
      await openAll(page, 'main details');
      for (const name of path) {
        await page.wait(`${NAMES}.includes(${JSON.stringify(name)})`);
        await page.js(`{const e = ${BUTTONS}.find(e => (e.getAttribute('aria-label') || e.textContent) === ${JSON.stringify(name)}); e.focus(); e.click();}
          new Promise(done => setTimeout(done, 100))`);
      }
      if (path.length && await page.js(`document.activeElement === document.body`)) lost.push(`${start}: ${path.join(' → ')}`);
      // A view that a press leads to is tried from its own address. On the same view, a button can show another one.
      const at = await page.js(`location.hash.slice(1)`);
      if (at !== start) return view(at);
      if (path.length > 1) return;
      await openAll(page, 'main details');
      (await page.js(`[...document.querySelectorAll('main a[href^="#"]')].map(a => a.getAttribute('href').slice(1))`)).forEach(view);
      for (const name of await page.js(NAMES)) {
        if (!seen.has(`${at} ${name}`)) { seen.add(`${at} ${name}`); queue.push({view: start, path: [...path, name]}); }
      }
    };
    for (let turn = 0; turn < queue.length;) {
      const wave = queue.slice(turn, turn + tabs.length);
      await Promise.all(wave.map((item, k) => tried(tabs[k], item, turn + k)));
      turn += wave.length;
    }
    assert.deepEqual(lost.sort(), []);
    for (const name of ['now', 'stars', 'stars/edit', 'stars/new', 'report', 'work', 'work/2', 'work/new']) assert.ok(views.has(name), `never seen: ${name}, only ${[...views]}`);
    assert.ok(seen.has('now Question 2 of 4') && seen.has('stars/edit Cancel'), [...seen].join('\n'));
    for (const page of tabs) assert.deepEqual(page.errors, []);
  });

  // The next needs a real Chrome: its Tab key, its layout, its colours and its tree of names.
  it('each view of the demo works by keyboard alone and reads, at 320 and 1440 pixels, by day and by night', async t => {
    const page = await open(t);
    await page.wait(`!!document.querySelector('nav')`);
    const views = ['now', 'stars', 'report', 'work', 'work/2', 'work/jobs', 'work/new', 'stars/edit', 'stars/new'];
    const wrong = [];
    for (const width of [320, 1440]) {
      await page.call('Emulation.setDeviceMetricsOverride', {width, height: 900, deviceScaleFactor: 1, mobile: width < 700});
      for (const view of views) {
        const at = `${view} at ${width}`;
        await page.js(`location.hash = ${JSON.stringify(view)}`);
        await page.wait(`!!document.querySelector('main section.${view.split('/')[0]}')`);
        await openAll(page, 'main details:not(.more)');
        await page.js('new Promise(done => setTimeout(done, 1000))');
        await walk(page, at).catch(error => wrong.push(error.message));
        await named(page, at).catch(error => wrong.push(error.message));
        for (const scheme of ['light', 'dark']) {
          await page.call('Emulation.setEmulatedMedia', {features: [{name: 'prefers-color-scheme', value: scheme}]});
          // Nothing leaves the screen, but what stands in a part that scrolls by itself. Text has 4.5 to 1 against what lies under it.
          const faults = await page.js(`{const light = rgb => rgb.match(/[0-9.]+/g).slice(0, 3).map(v => v / 255).map(v => v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4).reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i], 0);
            const ratio = (a, b) => (Math.max(light(a), light(b)) + 0.05) / (Math.min(light(a), light(b)) + 0.05);
            const behind = e => { while (e && getComputedStyle(e).backgroundColor === 'rgba(0, 0, 0, 0)') e = e.parentElement; return getComputedStyle(e ?? document.body).backgroundColor; };
            const scrolls = e => { for (e = e.parentElement; e && e !== document.body; e = e.parentElement) if (getComputedStyle(e).overflowX !== 'visible') return true; return false; };
            const shown = [...document.querySelectorAll('#page *')].filter(e => e.getBoundingClientRect().width && getComputedStyle(e).visibility !== 'hidden');
            [...shown.filter(e => (e.getBoundingClientRect().left < -0.5 || e.getBoundingClientRect().right > ${width}.5) && !scrolls(e) && !e.closest('svg, .sr, .beam')).map(e => 'leaves the screen: ' + e.outerHTML.slice(0, 80)),
             ...shown.filter(e => e.matches('button:not(:disabled), a.btn, summary, h1, h2, h3, h4, p, small, dt, dd, label, li') && !e.closest('.sky, .hello') && e.textContent.trim())
               .filter(e => !(ratio(getComputedStyle(e).color, behind(e)) >= 4.5)).map(e => 'too faint: ' + e.textContent.trim().slice(0, 40))];}`);
          wrong.push(...faults.map(fault => `${fault}: ${scheme}, ${at}`));
        }
        await page.call('Emulation.setEmulatedMedia', {features: []});
      }
    }
    if (wrong.length) assert.fail(wrong.join('\n\n'));
    assert.deepEqual(page.errors, []);
  });
});
