// The look of each screen of the local app in a headless Chrome, with a stand-in for the program: nothing is too wide,
// each group of buttons is one row, text can be read, and the labels of a row have one height. Each screen works by keyboard
// alone, and each control has a name. It needs Chrome, as page.test.mjs does: CHROME=<path> names one.
import assert from 'node:assert/strict';
import {mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {after, before, describe, it} from 'node:test';
import {Browser, Page, serve} from './browser.mjs';

const read = name => readFile(new URL(`../../${name}`, import.meta.url), 'utf8');
// The files of the screens as the program sends them, so a screen that is added later is in the cases by itself.
const SCREENS = [...(await read('crates/app/src/serve.rs')).matchAll(/include_str!\("\.\.\/web\/screens\/([\w-]+)\.js"\)/g)].map(found => found[1]);
const TITLES = ['Needs you', 'Squads', 'Repositories', 'Phones', 'Board', 'Places', 'Accounts', 'Pulsar'];
const LONG = 'Zusammenarbeitsbereitschaft';
const REPO = {repo: LONG, paused: false, reason: '', waits: true, squads: [LONG], account: {word: 'Claude account', folder: `/home/${LONG}`, logged_in: true},
  supervisor: {on: false, ending: false, until: null, started: null, failed: null}};
const ANSWERS = {
  '/state': {version: '9.9.9'},
  '/start': {needs: [{repo: LONG, text: 'Which name?', next: 'https://github.com/acme/demo/issues/7'},
    {repo: LONG, text: 'Which port?', next: 'https://github.com/acme/demo/issues/8'},
    {repo: LONG, text: 'pulsar paused it: a test', next: `pulsar resume ${LONG}`, screens: ['Repositories']}, {repo: LONG, text: `${LONG} stopped: run pulsar page`, next: `pulsar logs ${LONG}`, squad: {id: LONG, name: LONG}, screens: ['Phones'], commands: []},
    {repo: LONG, text: 'The token ends', next: 'pulsar status', squad: null, screens: [], commands: [`pulsar place login ${LONG}`]}],
  news: [{repo: LONG, text: 'A request was refused', news: 'refused', since: '2026-12-27T10:00:00Z'}],
  repos: [{name: LONG, on: 1, constellations: 2, at_work: ['builder'], paused: false, waits_until: null, faults: []}],
  repairs: [{repo: LONG, act: 'page-timer', words: 'run `pulsar page`'}], unread: []},
  '/repositories': [[`acme/${LONG}`, LONG]],
  '/runs': {runs: [{started: '2026-12-27T10:00:00', outcome: 'preflight-failed', summary: `${LONG.repeat(8)}\nhttps://evil.example/${LONG.repeat(4)}`},
    {started: null, outcome: 'success', summary: ''}]},
  '/repairs': {},
  '/board': {when: '2026-12-28T07:00:00Z', struggling: [`#5: sent back 3 times ${LONG.repeat(4)}. More hands: can help.`], repeating: [`3 times: ${LONG.repeat(4)} (${LONG})`],
    builders: [{squad: `${LONG}-squad`, agent: 'gardener'}],
    board: {missing: [`GitHub did not answer: ${LONG.repeat(3)}.`], unseen: [LONG.repeat(3)], left_out: [9], agents: [{name: LONG, squads: [LONG], tasks: [5], changes: [8]}],
      goals: [{title: LONG.repeat(3), tasks: [{number: 5, state: 'changes-requested', title: LONG.repeat(3)}]}],
      changes: [{number: 8, author: LONG, branch: `agents/pulsar/${LONG}/issue-5`, into: 'agents/pulsar/main', draft: true, title: LONG}],
      questions: [{number: 6, title: LONG.repeat(3)}], waits: [{task: 7, says: `#7 waits for ${LONG.repeat(3)}`}],
      shared: [{first: 8, second: 9, why: 'it is the older one', files: [`${LONG}/${LONG}/${LONG}.rs`]}]}},
  '/repositories/list': {repos: [REPO, {...REPO, repo: 'demo', paused: true, supervisor: {on: true, ending: false, until: '18:00', started: '2026-12-28T06:00:00Z', failed: null}}]},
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
    wait: {until: '27 December, 19:00', repos: [LONG]}},
    {repo: 'demo', word: 'Claude account', folder: '/home/a/.claude', usual: true, logged_in: false,
      login_step: `Run in a terminal, and log in: CLAUDE_CONFIG_DIR=/home/${LONG} claude`, others: [], spending: {rows: [], budget: null}, wait: null}]},
  '/repositories/look': {look: '1', repo: `acme/${LONG}`, commit: '0123456', branch: null, changes: ['model of the builder', 'time of the builder']},
  '/pulsar': {running: '9.9.9', installed: '9.9.7', again: `/home/${LONG}${LONG}/bin/pulsar update --back`, back: '9.9.8',
    account: `/home/${LONG}${LONG}${LONG}/.claude`,
    found: {there: '10.0.0', newer: '11.0.0', news: ['new since 10.0.0:', `- ${LONG.repeat(8)}`]},
    work: {title: 'Update', lines: [`$ ${LONG.repeat(8)}`], ok: false},
    health: {running: false, items: [{repo: `acme/${LONG}${LONG}`, name: LONG.repeat(3), found: 'wrong', words: `run \`pulsar page\` for ${LONG.repeat(3)}`, repair: 'labels'},
      {repo: LONG, name: 'git', found: 'good', words: '', repair: null}]}},
};

const SHOWN = `e => e.getBoundingClientRect().width && getComputedStyle(e).visibility !== 'hidden'`;
const WIDE = width => `[...document.querySelectorAll('body *')].filter(e => { const r = e.getBoundingClientRect(); return r.width && (r.left < -0.5 || r.right > ${width}.5); }).map(e => e.outerHTML.slice(0, 120))`;
// What the measures of the details use.
const HELP = `const box = e => e.getBoundingClientRect(), all = of => [...document.querySelectorAll(of)].filter(${SHOWN});`;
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

// A button and what stands beside it or beside a part around it, when they are so near that the keyboard frame (3 pixels,
// 2 pixels away) lies on it.
const NEAR = `all('.board button, .board summary, .board a.btn').filter(e => !e.closest('details.more > div')).flatMap(button => {
  const a = box(button), off = [];
  for (let e = button; !e.matches('.board'); e = e.parentElement) {
    for (const other of [...e.parentElement.children].filter(o => o !== e && o.matches(':not(details.more > div)'))) {
      const b = box(other);
      if (b.width && b.height && Math.max(a.left - b.right, b.left - a.right) < 5 && Math.max(a.top - b.bottom, b.top - a.bottom) < 5) {
        off.push(button.textContent + ' stands against ' + other.textContent.slice(0, 60));
      }
    }
  }
  return off;
})`;
// The texts, lists and groups of buttons of a card that have not its distance.
const TIGHT = `all('.board .box').flatMap(card => {
  const parts = [...card.querySelectorAll('h3, h4, p, pre, ul, .act, .cmd')].filter(e => card.contains(e) && box(e).height
    && !e.parentElement.closest('li, .act, .cmd')).sort((a, b) => box(a).top - box(b).top);
  return parts.slice(1).flatMap((next, i) => box(next).top - box(parts[i]).bottom < 9.5
    ? [parts[i].textContent.slice(0, 40) + ' is near ' + next.textContent.slice(0, 40)] : []);
})`;

describe('the look of the local app', () => {
  let chrome, site, folder;
  before(async () => {
    folder = await mkdtemp(join(tmpdir(), 'pulsar-app-'));
    const parts = await Promise.all(['app.js', ...SCREENS.map(name => `screens/${name}.js`)].map(name => read(`crates/app/web/${name}`)));
    const stand = `window.unanswered = []; window.get = window.post = async address => {
  const answer = ${JSON.stringify(ANSWERS)}[address];
  if (answer === undefined) window.unanswered.push(address);
  return JSON.stringify(answer);
};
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

  // A screen of the menu with all that it holds: what is closed at first is open too.
  async function screen(t, title) {
    const page = await Page.open(chrome, `${site.address}/index.html`);
    t.after(() => page.close());
    await page.wait(`!!document.querySelector('.menu')`);
    await page.js(`[...document.querySelectorAll('.menu button')].find(e => e.textContent === ${JSON.stringify(title)}).click()`);
    await unfold(page, title);
    return page;
  }

  // Waits for the screen with this title, and opens what is closed at first.
  async function unfold(page, title) {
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
      await page.wait(`!!document.querySelector('.steps .mark') && !!document.querySelector('.board article')`);
    }
  }

  // What the Tab key can reach now, in the order of the document.
  const CONTROLS = `[...document.querySelectorAll('button, a[href], input, select, textarea, summary, [tabindex]:not([tabindex="-1"])')]
    .filter(e => !e.disabled && e.checkVisibility({visibilityProperty: true}))`;
  // Parts with a control that do not stand after the part before them: neither below it nor at its right.
  const ORDER = `[document.body, ...document.body.querySelectorAll('*')].flatMap(parent => {
    const parts = [...parent.children].filter(part => C.some(c => part.contains(c))).map(part => [part, part.getBoundingClientRect()]).filter(([, r]) => r.width && r.height);
    return parts.slice(1).filter(([, b], i) => b.top < parts[i][1].bottom - 1 && b.left < parts[i][1].right - 1).map(([part]) => part.outerHTML.slice(0, 120));
  })`;
  const MARKED = `(s => s.outlineStyle !== 'none' && parseFloat(s.outlineWidth) >= 2)(getComputedStyle(document.activeElement))`;

  async function key(page, name, number, {text, shift} = {}) {
    for (const type of ['keyDown', 'keyUp']) {
      await page.call('Input.dispatchKeyEvent', {type, key: name, code: name, windowsVirtualKeyCode: number, modifiers: shift ? 8 : 0, ...(type === 'keyDown' && text && {text})});
    }
  }

  // Tab goes through each control in the order in which it is seen, Shift+Tab goes back, and each shows where it is.
  async function walk(page, at) {
    const count = await page.js(`(window.C = ${CONTROLS}).length`);
    const all = Array.from({length: count}, (_, number) => number);
    assert.deepEqual(await page.js(ORDER), [], `seen in another order than the Tab key takes: ${at}`);
    const unmarked = new Set();
    const go = async (shift, last) => {
      const stops = [await page.js(`C.indexOf(document.activeElement)`)];
      for (let n = 0; n < 3 * count && stops.at(-1) !== last; n++) {
        await key(page, 'Tab', 9, {shift});
        // A part that scrolls can take the keyboard too: it has its mark, and no number.
        const [number, marked, what] = await page.js(`[C.indexOf(document.activeElement), ${MARKED}, document.activeElement.outerHTML.slice(0, 120)]`);
        if (!marked) unmarked.add(what);
        if (number >= 0) stops.push(number);
      }
      return stops;
    };
    await page.js(`C[0].focus()`);
    assert.deepEqual(await go(false, count - 1), all, `the Tab key: ${at}`);
    assert.deepEqual(await go(true, 0), [...all].reverse(), `Shift+Tab: ${at}`);
    assert.deepEqual([...unmarked], [], `no visible mark on the control with the focus: ${at}`);
  }

  // Chrome's own tree of names, as a screen reader gets it.
  async function named(page, at) {
    const buttons = ['button', 'switch', 'DisclosureTriangle'];
    const kinds = [...buttons, 'link', 'textbox', 'searchbox', 'spinbutton', 'checkbox', 'combobox'];
    const found = (await page.call('Accessibility.getFullAXTree')).nodes.filter(node => !node.ignored && kinds.includes(node.role?.value))
      .map(node => ({kind: node.role.value, name: (node.name?.value ?? '').trim()}));
    assert.ok(found.length >= await page.js(`C.length`), `the tree of names misses controls: ${at}`);
    assert.deepEqual(found.filter(one => !one.name), [], `with no name: ${at}`);
    // Buttons with one name must do one thing. These do: they copy that command, or lead to that place.
    const names = found.filter(one => buttons.includes(one.kind) && !/^(Copy |Open the squads of )/.test(one.name)).map(one => one.name);
    assert.deepEqual(names.filter((name, i) => names.indexOf(name) !== i), [], `two buttons with one name: ${at}`);
    assert.deepEqual(await page.js(`[...Map.groupBy(document.querySelectorAll('a[href]'), a => a.getAttribute('aria-label') ?? a.textContent)]
      .filter(([, links]) => new Set(links.map(a => a.href)).size > 1).map(([name]) => name)`), [], `two links with one name: ${at}`);
  }

  it('each screen of the menu works by keyboard alone, at 320 and 1440 pixels', async t => {
    const page = await Page.open(chrome, `${site.address}/index.html`);
    t.after(() => page.close());
    await page.wait(`!!document.querySelector('.menu')`);
    const titles = await page.js(`[...document.querySelectorAll('.menu button:not(.wider)')].map(e => e.textContent)`);
    assert.ok(titles.length >= TITLES.length, `screens are missing: ${titles}`);
    const item = title => `[...document.querySelectorAll('.menu button')].find(e => e.textContent === ${JSON.stringify(title)})`;
    const press = async find => {
      await page.js(`(${find}).focus()`);
      await key(page, 'Enter', 13, {text: '\r'});
    };
    for (const width of [320, 1440]) {
      await page.call('Emulation.setDeviceMetricsOverride', {width, height: 900, deviceScaleFactor: 1, mobile: width < 700});
      for (const title of titles) {
        const at = `${title} at ${width}`;
        if (!await page.js(`(${item(title)}).checkVisibility()`)) await press(`document.querySelector('.menu .wider')`);
        await press(item(title));
        await page.wait(`document.querySelector('.board > h2').textContent === ${JSON.stringify(title)}`);
        assert.ok(await page.js(`(e => !!e.closest('.menu, .board') && e.checkVisibility())(document.activeElement)`), `the keyboard is lost after the menu: ${at}`);
        await unfold(page, title);
        await page.js(`document.querySelectorAll('.board details').forEach(e => e.open = true)`);
        await walk(page, at);
        await named(page, at);
      }
    }
    // The menu with all screens open, on a narrow window.
    await page.call('Emulation.setDeviceMetricsOverride', {width: 320, height: 900, deviceScaleFactor: 1, mobile: true});
    await press(`document.querySelector('.menu .wider')`);
    await walk(page, 'the open menu at 320');
    await named(page, 'the open menu at 320');
    assert.deepEqual(await page.js(`window.unanswered`), [], 'the stand-in has no answer for these');
    assert.deepEqual(page.errors, []);
  });

  for (const title of TITLES) {
    it(`${title} at 320, 768 and 1440 pixels, by day and by night`, async t => {
      const page = await screen(t, title);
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

  it('What happened of a stopped squad reads at 320 and 1440 pixels, by day and by night', async t => {
    const page = await screen(t, 'Needs you');
    await page.js(`[...document.querySelectorAll('.board button')].find(e => e.textContent === 'What happened').click()`);
    await page.wait(`!!document.querySelector('.board pre')`);
    for (const width of [320, 1440]) {
      for (const scheme of ['light', 'dark']) {
        await page.call('Emulation.setDeviceMetricsOverride', {width, height: 900, deviceScaleFactor: 1, mobile: width < 700});
        await page.call('Emulation.setEmulatedMedia', {features: [{name: 'prefers-color-scheme', value: scheme}]});
        assert.deepEqual(await page.js(WIDE(width)), [], `wider than the window at ${width}, ${scheme}`);
        assert.deepEqual(await page.js(FAINT), [], `text that is hard to read at ${width}, ${scheme}`);
      }
    }
    assert.equal(await page.js(`document.activeElement.textContent`), 'Back', 'the keyboard is not on Back');
    assert.deepEqual(await page.js(`(() => { ${HELP} return ${NEAR}; })()`), [], 'at 1440 pixels');
    await page.call('Emulation.setDeviceMetricsOverride', {width: 320, height: 900, deviceScaleFactor: 1, mobile: true});
    assert.deepEqual(await page.js(`(() => { ${HELP} return ${NEAR}; })()`), [], 'at 320 pixels');
    assert.deepEqual(page.errors, []);
  });

  // The details of #533, each as a distance or a line. All that is off comes out at once, with the width.
  const measure = async (t, title, code, widths = [320, 1440], first = '') => {
    const page = await screen(t, title);
    if (first) {
      await page.js(first);
      await page.wait(`[...document.querySelectorAll('.board article button')].some(e => e.textContent === 'Use these settings')`);
    }
    const off = [];
    for (const width of widths) {
      await page.call('Emulation.setDeviceMetricsOverride', {width, height: 900, deviceScaleFactor: 1, mobile: width < 700});
      off.push(...(await page.js(`(() => { ${HELP} ${code} })()`)).map(said => `${said} at ${width}`));
    }
    assert.deepEqual(off, []);
  };
  const CHANGED = `[...document.querySelectorAll('.board article button')].find(e => e.textContent === 'Changed settings').click()`;

  it('a mark of a step stands in front of its name, with the words below the name', t => measure(t, 'Repositories', `
    if (all('.steps .mark').length !== 3) return ['the steps are not shown'];
    return all('.mark').flatMap(mark => {
      const name = mark.parentElement.querySelector('strong'), words = name.nextElementSibling;
      const [m, n, w] = [mark, name, words].map(box), off = [];
      if (Math.abs(m.top - n.top) > 4 || m.right > n.left + 0.5) off.push('the mark is not in front of ' + name.textContent);
      if (w.top < n.bottom - 1 || Math.abs(w.left - n.left) > 1) off.push('the words are not below ' + name.textContent);
      return off;
    });`));

  it('the changed settings keep their buttons apart, and the sentence near its button', t => measure(t, 'Repositories', `
    const opens = all('.board article button').filter(e => e.textContent === 'Open');
    const yes = all('.board article button').find(e => e.textContent === 'Use these settings');
    const why = all('.board article p').find(e => e.textContent === 'Open 2 more first.');
    const off = [];
    if (opens.length !== 2 || !yes || !why) return ['the changed settings are not shown'];
    if (box(opens[1]).top - box(opens[0]).bottom < 8) off.push('the two Open buttons touch');
    const near = box(why).top - box(yes).bottom, far = box(yes).top - box(opens[1]).bottom;
    if (near < 0 || near > 8 || far < near + 6) off.push('the sentence is ' + near + ' from its button, and the button ' + far + ' from the list');
    return off;`, [320, 1440], CHANGED));

  it('Stop stands at the right end of its job, apart from the text', t => measure(t, 'Places', `
    const stops = all('.board li button').filter(e => e.textContent === 'Stop');
    if (!stops.length) return ['no job can be stopped'];
    return stops.flatMap(stop => {
      const item = stop.closest('li'), range = document.createRange(), off = [];
      range.setStart(item, 0);
      range.setEndBefore(stop);
      const b = box(stop);
      if (Math.abs(box(item).right - b.right) > 1) off.push('Stop is not at the right end');
      if ([...range.getClientRects()].some(r => r.right > b.left - 8 && r.bottom > b.top && r.top < b.bottom)) off.push('Stop touches the text');
      return off;
    });`));

  it('the usage limit has its paragraphs apart, and its headings near their text', t => measure(t, 'Accounts', `
    const off = [];
    if (all('.board article h4').length !== 3) off.push('the headings are not shown');
    for (const head of all('.board article h4')) {
      const section = head.parentElement, over = section.previousElementSibling, next = head.nextElementSibling;
      const above = box(head).top - box(over).bottom, below = box(next).top - box(head).bottom;
      if (above > 16 || below > 10) off.push(head.textContent + ' has ' + above + ' above and ' + below + ' below');
      if (head.textContent !== 'Usage limit') continue;
      const parts = [...section.querySelectorAll(':scope > p')];
      if (parts.length !== 3) off.push('the usage limit has ' + parts.length + ' paragraphs');
      parts.slice(1).forEach((part, i) => { if (box(part).top - box(parts[i]).bottom < 6) off.push('paragraphs of the usage limit touch'); });
    }
    return off;`));

  it('from 1000 pixels the logo lines up with the menu, and the version with the cards', t => measure(t, 'Repositories', `
    const text = e => { const range = document.createRange(); range.selectNodeContents(e); return range.getBoundingClientRect(); };
    const logo = box(document.querySelector('.sky img')).left, menu = text(document.querySelector('.menu button')).left;
    const version = text(document.querySelector('.sky small')).right, cards = Math.max(...all('.board .cards > article').map(e => box(e).right));
    const off = [];
    if (Math.abs(logo - menu) > 1) off.push('the logo is at ' + logo + ' and the menu at ' + menu);
    if (Math.abs(version - cards) > 1) off.push('the version ends at ' + version + ' and the cards at ' + cards);
    return off;`, [1000, 1440]));

  it('Needs you has one heading that says so', t => measure(t, 'Needs you', `
    const heads = all('.board h2, .board h3').map(e => e.textContent).filter(words => words.startsWith('Needs you'));
    return heads.length === 1 ? [] : ['the headings are ' + heads.join(', ')];`));

  it('the command for a login stands in a box with Copy', t => measure(t, 'Accounts', `
    const code = all('.board .cmd code').find(e => e.textContent.endsWith(' claude'));
    return code && code.parentElement.querySelector('button').textContent === 'Copy' ? [] : ['no box with Copy holds the command'];`));

  it('the cards of Pulsar have the distance of a card inside, and Way back stands beside the others', async t => {
    await measure(t, 'Pulsar', `return ${TIGHT};`);
    await measure(t, 'Pulsar', `
      const [version, update, back] = all('.board .cards .box').map(box);
      return Math.abs(back.top - version.top) < 1 && back.left > update.right ? [] : ['Way back does not stand beside the others'];`, [1440]);
  });

  // Also for a screen that comes later: the keyboard frame of each button is seen whole.
  for (const title of TITLES) {
    it(`each button of ${title} has room around it`, t => measure(t, title, `return ${NEAR};`, [320, 1440], title === 'Repositories' ? CHANGED : ''));
  }

  // Also for a screen that comes later: no button stands against another one.
  for (const title of TITLES) {
    it(`no two buttons of ${title} touch`, t => measure(t, title, `
      const buttons = all('.board button, .board summary, .board a.btn').filter(e => !e.closest('details.more > div'));
      return buttons.flatMap((one, i) => buttons.slice(i + 1).filter(two => {
        const a = box(one), b = box(two);
        return Math.max(a.left - b.right, b.left - a.right) < 4 && Math.max(a.top - b.bottom, b.top - a.bottom) < 4;
      }).map(two => one.textContent + ' touches ' + two.textContent));`,
    [320, 1440], title === 'Repositories' ? CHANGED : ''));
  }
});
