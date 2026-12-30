// A headless Chrome, spoken to over a pipe, and a server for the page. Node alone: no package, and nothing that Node 18 lacks.
import {spawn} from 'node:child_process';
import {accessSync, constants, mkdtempSync} from 'node:fs';
import {readFile, rm} from 'node:fs/promises';
import {createServer} from 'node:http';
import {tmpdir} from 'node:os';
import {delimiter, extname, join, normalize, sep} from 'node:path';

const TYPES = {'.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.png': 'image/png', '.woff2': 'font/woff2', '.webmanifest': 'application/manifest+json'};
const pause = ms => new Promise(done => setTimeout(done, ms));

// Serves the files of `folder` at /. Gives its address, and `close`.
export async function serve(folder) {
  const server = createServer(async (request, answer) => {
    // /sub/path/ is an address that other pages can share, and /frame is another page with the page inside it.
    if (request.url === '/frame') return void answer.writeHead(200, {'Content-Type': 'text/html'}).end('<h1>Another page</h1><iframe src="/index.html"></iframe>');
    const path = normalize(join(folder, decodeURIComponent(new URL(request.url, 'http://x').pathname).replace('/sub/path/', '/').replace(/\/$/, '/index.html')));
    const data = path.startsWith(folder + sep) && await readFile(path).catch(() => null);
    answer.writeHead(data ? 200 : 404, {'Content-Type': TYPES[extname(path)] ?? 'text/plain'});
    answer.end(data || '');
  });
  await new Promise(done => server.listen(0, '127.0.0.1', done));
  return {address: `http://127.0.0.1:${server.address().port}`, close() { server.close(); server.closeAllConnections(); }};
}

// CHROME=<path> names one. Without any, the suite must fail: a page that nobody opened is not proved.
function chrome() {
  const runs = path => { try { accessSync(path, constants.X_OK); return true; } catch { return false; } };
  if (process.env.CHROME) {
    if (runs(process.env.CHROME)) return process.env.CHROME;
    throw new Error(`Chrome is missing: CHROME names ${process.env.CHROME}, and no program is there.`);
  }
  const found = ['google-chrome', 'google-chrome-stable', 'chromium', 'chromium-browser'].flatMap(name => (process.env.PATH ?? '').split(delimiter).map(at => join(at, name))).find(runs);
  if (!found) throw new Error('Chrome is missing: this suite needs Chrome or Chromium. CHROME=<path> names one.');
  return found;
}

export class Browser {
  #rest = []; #count = 0; #waiting = new Map(); #over = null;
  pages = new Map();

  constructor() {
    const program = chrome();
    this.home = mkdtempSync(join(tmpdir(), 'pulsar-page-'));
    this.process = spawn(program, ['--headless=new', '--remote-debugging-pipe', `--user-data-dir=${this.home}`, '--no-first-run', '--disable-extensions', '--disable-background-networking', '--lang=en', 'about:blank'],
      {stdio: ['ignore', 'ignore', 'ignore', 'pipe', 'pipe']});
    const [, , , to, from] = this.process.stdio;
    this.ended = new Promise(done => {
      const over = why => { this.#over ??= new Error(`Chrome has ended: ${why}`); this.#waiting.forEach(({fail}) => fail(this.#over)); this.#waiting.clear(); done(); };
      this.process.on('error', error => over(error.message));
      this.process.on('exit', (code, signal) => over(signal ?? `code ${code}`));
    });
    to.on('error', () => {});  // `exit` says it
    from.on('error', () => {});
    from.on('data', piece => this.#take(piece));
  }

  // Each message ends with a zero byte.
  #take(piece) {
    for (let end; (end = piece.indexOf(0)) >= 0; piece = piece.subarray(end + 1)) {
      const {id, error, result, sessionId, method, params} = JSON.parse(Buffer.concat([...this.#rest, piece.subarray(0, end)]).toString());
      this.#rest = [];
      if (!id) { this.pages.get(sessionId)?.event(method, params); continue; }
      const call = this.#waiting.get(id);
      this.#waiting.delete(id);
      if (error) call?.fail(new Error(`${call.method}: ${error.message}`)); else call?.done(result);
    }
    if (piece.length) this.#rest.push(piece);
  }

  call(method, params = {}, sessionId) {
    return new Promise((done, fail) => {
      if (this.#over) return fail(this.#over);
      const id = ++this.#count;
      this.#waiting.set(id, {method, done, fail});
      this.process.stdio[3].write(JSON.stringify({id, method, params, sessionId}) + '\0');
    });
  }

  async close() {
    this.process.kill();
    await this.ended;
    await rm(this.home, {recursive: true, force: true, maxRetries: 20, retryDelay: 50});  // a child of Chrome can still write there for a moment
  }
}

// Timers run `speed` times as fast, 20 when a case names none, and time can jump (`skip`): no case waits for real minutes. `away` hides the page, and
// `asking` counts the requests with no answer yet.
const CLOCK = speed => `{const now = Date.now.bind(Date), later = setTimeout.bind(window), ask = fetch.bind(window);
window.skip = 0; window.asking = 0; Date.now = () => now() + window.skip; window.setTimeout = (f, ms, ...a) => later(f, (ms || 0) / ${speed}, ...a);
const again = setInterval.bind(window); window.setInterval = (f, ms, ...a) => again(f, (ms || 0) / ${speed}, ...a);
window.fetch = (...a) => { window.asking++; return ask(...a).finally(() => { window.asking--; }); };
Object.defineProperty(document, 'hidden', {get: () => !!window.away});}`;
const FIND = `words => [...document.querySelectorAll('button, a, summary, [role=button]')].find(e => (e.getAttribute('aria-label') || (e.querySelector('strong') || e).textContent).trim() === words)`;
// Where a click on the element goes, and what lies over it there, if anything. Null while the element moves: it has to be in one place in two
// looks, with a drawn frame between them. The first frame call comes before a frame is drawn, and the second one after it.
const POINT = `async e => {
  if (!e) return null;
  e.scrollIntoView({block: 'center', behavior: 'instant'});
  const look = () => { const r = e.getClientRects()[0]; return r && [r.left, r.top, r.width, r.height]; }, frame = () => new Promise(requestAnimationFrame);
  const first = look();
  await frame(); await frame();
  const now = look();
  if (!first || !now || first.join() !== now.join()) return null;
  const [left, top, width, height] = now, x = left + width / 2, y = top + height / 2, hit = document.elementFromPoint(x, y);
  return [x, y, e.disabled || hit && e.contains(hit) ? '' : hit?.outerHTML.slice(0, 120) ?? 'nothing'];
}`;

// One tab in a profile of its own. `github` answers what the tab asks of GitHub's API. Nothing goes out to the network.
export class Page {
  errors = []; asked = [];

  // `beside`: a second tab in the profile of that page.
  static async open(browser, address, github, beside, speed = 20) {
    const page = new Page();
    Object.assign(page, {browser, github, beside});
    page.profile = beside?.profile ?? (await browser.call('Target.createBrowserContext')).browserContextId;
    const {targetId} = await browser.call('Target.createTarget', {url: 'about:blank', browserContextId: page.profile});
    page.session = (await browser.call('Target.attachToTarget', {targetId, flatten: true})).sessionId;
    browser.pages.set(page.session, page);
    for (const domain of ['Page', 'Runtime', 'Log', 'Network']) await page.call(`${domain}.enable`);
    await page.call('Fetch.enable', {patterns: [{urlPattern: 'https://*'}]});
    await page.call('Emulation.setFocusEmulationEnabled', {enabled: true});  // several tabs at once, and each has the focus
    await page.call('Emulation.setDeviceMetricsOverride', {width: 400, height: 900, deviceScaleFactor: 1, mobile: true});
    await page.call('Page.addScriptToEvaluateOnNewDocument', {source: CLOCK(speed)});
    await page.go(address);
    return page;
  }

  call(method, params) { return this.browser.call(method, params, this.session); }

  event(method, params) {
    if (method === 'Fetch.requestPaused') {
      const {requestId, request} = params;
      this.asked.push(`${request.method} ${request.url}`);
      const said = this.github?.answer(request);
      const reply = said ? this.call('Fetch.fulfillRequest', {requestId, responseCode: said.status, body: Buffer.from(said.body).toString('base64'), responseHeaders: Object.entries(said.headers).map(([name, value]) => ({name, value}))})
        : this.call('Fetch.failRequest', {requestId, errorReason: 'ConnectionFailed'});
      reply.catch(() => {});  // the tab was closed, or it does not want the answer any more
    } else if (method === 'Runtime.exceptionThrown') this.errors.push(params.exceptionDetails.exception?.description ?? params.exceptionDetails.text);
    else if (method === 'Log.entryAdded' && ['security', 'javascript'].includes(params.entry.source)) this.errors.push(params.entry.text);
  }

  async go(address) {
    await this.call('Page.navigate', {url: address});
    await this.wait(`document.readyState === 'complete' && !!document.querySelector('h1, nav.menu')`, 30);  // a busy computer loads a page slowly
  }

  async js(expression) {
    const {result, exceptionDetails: wrong} = await this.call('Runtime.evaluate', {expression, awaitPromise: true, returnByValue: true});
    if (wrong) throw new Error(wrong.exception?.description ?? wrong.text);
    return result.value;
  }

  // Gives the first value of `code` that is not empty.
  async wait(code, seconds = this.patience ?? 10) {
    for (const end = Date.now() + seconds * 1e3; Date.now() < end; await pause(30)) {
      try { const got = await this.js(code); if (got) return got; } catch (error) { if (!/context/i.test(error.message)) throw error; }  // a new document came in between
    }
    throw new Error(`never came: ${code}\nThe page says: ${(await this.text()).slice(0, 600)}`);
  }

  text() { return this.js('document.body.innerText'); }
  says(words) { return this.wait(`document.body.innerText.includes(${JSON.stringify(words)})`); }

  // A click with the mouse on the button or link with this text or name, once it stands still. It fails when something lies over it.
  async press(words) {
    const it = `(${FIND})(${JSON.stringify(words)})`;
    await this.wait(`!!${it}`);
    let point;
    for (const end = Date.now() + (this.patience ?? 10) * 1e3; !(point = await this.js(`(${POINT})(${it})`));) {  // each look finds it anew: the page may have drawn it again
      if (Date.now() >= end) throw new Error(`“${words}” never stood still`);
    }
    const [x, y, over] = point;
    if (over) throw new Error(`a click on “${words}” lands on ${over}`);
    for (const type of ['mousePressed', 'mouseReleased']) await this.call('Input.dispatchMouseEvent', {type, x, y, button: 'left', clickCount: 1});
  }

  async type(where, words) {
    const it = `document.querySelector(${JSON.stringify(where)})`;
    await this.wait(`!!${it}`);
    await this.js(`{const e = ${it}; e.value = ''; e.focus();}`);
    await this.call('Input.insertText', {text: words});
  }

  async close() {
    this.browser.pages.delete(this.session);
    if (!this.beside) await this.browser.call('Target.disposeBrowserContext', {browserContextId: this.profile});  // a second tab goes with it
  }
}
