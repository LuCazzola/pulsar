#!/usr/bin/env -S UV_THREADPOOL_SIZE=8 node --experimental-vm-modules --no-warnings
// A stand-in for Chrome, for a computer or a sandbox where none starts: CHROME=tests/page/standin.mjs node --test tests/page/page.test.mjs
// It answers what browser.mjs sends over the pipe, and runs the real files of the page in a small document (standin-dom.mjs). Node alone.
// It draws nothing. What needs a layout, a colour, a frame or a video has no answer here, so such a case fails.
// Of what lies over a button it sees one cover only (standin-dom.mjs), and it runs no handler that stands in an attribute. The proof is the CI's Chrome.
import {createReadStream, createWriteStream} from 'node:fs';
import {resolveObjectURL} from 'node:buffer';
import {webcrypto as crypto} from 'node:crypto';  // Node 18 has it under its own name only
import vm from 'node:vm';
import {Document, Event, parse, rendered} from './standin-dom.mjs';

const {setTimeout: later, clearTimeout: cancel, queueMicrotask: soon} = globalThis;
const out = createWriteStream(null, {fd: 4});
const say = message => out.write(JSON.stringify(message) + '\0');
const tabs = new Map(), profiles = new Map();
let count = 0;

// localStorage or sessionStorage of one document, over the map that the profile or the tab keeps.
function storage(map, alive) {
  const own = {
    getItem: name => map.get(String(name)) ?? null, setItem: (name, value) => { if (alive()) map.set(String(name), String(value)); },
    removeItem: name => { if (alive()) map.delete(String(name)); }, clear: () => { if (alive()) map.clear(); }, key: i => [...map.keys()][i] ?? null,
  };
  return new Proxy({}, {
    get: (_, name) => name === 'length' ? map.size : own[name] ?? map.get(name), set: (_, name, value) => { own.setItem(name, value); return true; },
    has: (_, name) => map.has(name) || name in own, deleteProperty: (_, name) => { own.removeItem(name); return true; }, ownKeys: () => [...map.keys()],
    getOwnPropertyDescriptor: (_, name) => map.has(name) ? {value: map.get(name), writable: true, enumerable: true, configurable: true} : undefined,
  });
}

const SAFE = ['cache-control', 'content-language', 'content-length', 'content-type', 'expires', 'last-modified', 'pragma'];

// One document with its window, from its first script until the tab goes elsewhere.
class View {
  alive = true; timers = new Map(); modules = new Map(); linking = Promise.resolve(); loaded = []; watchers = []; stop = null; policy = {};

  constructor(tab, url, html) {
    Object.assign(this, {tab, url: new URL(url)});
    this.over = new Promise((_, fail) => { this.stop = () => { this.alive = false; this.timers.forEach(cancel); fail(new Error('Execution context was destroyed.')); }; });
    this.over.catch(() => {});
    this.document = new Document(this);
    this.context = vm.createContext(this.#globals());
    this.window = this.run('globalThis');
    for (const name of ['window', 'self', 'top', 'parent', 'frames']) this.window[name] = this.window;
    // Node 18 lacks it, and each browser of today has it.
    this.run(`Array.prototype.toSorted ??= Object.defineProperty(Array.prototype, 'toSorted', {value(by) { return [...this].sort(by); }, writable: true, configurable: true}).toSorted; 1`);
    parse(html, this.document);
    const text = this.document.querySelector('meta[http-equiv=Content-Security-Policy]')?.getAttribute('content') ?? '';
    for (const [name, ...sources] of text.split(';').map(x => x.trim().split(/\s+/))) if (name) this.policy[name] = sources;
  }

  run(code) { return new vm.Script(code, {filename: 'evaluated', importModuleDynamically: name => this.module(new URL(name, this.url).href)}).runInContext(this.context); }
  report(error) { if (this.alive) this.tab.event('Runtime.exceptionThrown', {exceptionDetails: {text: 'Uncaught', exception: {description: String(error?.stack ?? error)}}}); }
  guard(f, ...a) { if (this.alive) try { return f(...a); } catch (error) { this.report(error); } }
  // Whether the page's policy lets `url` be used as `kind`, such as connect-src.
  allows(kind, url) { const from = this.policy[kind] ?? this.policy['default-src']; return !from || from.some(x => x === `'self'` ? url.origin === this.url.origin : x === url.protocol || x === url.origin); }

  // --- Scripts.
  async start() {
    const scripts = this.document.querySelectorAll('script[src]'), kind = x => x.getAttribute('type') === 'module';
    for (const x of scripts.filter(x => !kind(x))) { const {href} = new URL(x.getAttribute('src'), this.url), code = await this.#file(href); this.guard(() => new vm.Script(code, {filename: href}).runInContext(this.context)); }
    this.document.readyState = 'interactive';
    for (const x of scripts.filter(kind)) await this.module(new URL(x.getAttribute('src'), this.url).href).catch(error => this.report(error));
    if (!this.alive) return;
    this.document.dispatchEvent(new Event('DOMContentLoaded', {bubbles: true}));
    this.document.readyState = 'complete';
    for (const name of ['load', 'pageshow']) this.document.fire(new Event(name), [this.document.windowEvents]);
  }
  async #file(href) {
    const answer = await fetch(href);
    if (!answer.ok) throw new Error(`${href}: ${answer.status}`);
    this.loaded.push(href);
    return answer.text();
  }
  #load(href) {
    if (!this.modules.has(href)) this.modules.set(href, this.#file(href).then(code => new vm.SourceTextModule(code, {context: this.context, identifier: href,
      initializeImportMeta: meta => { meta.url = href; }, importModuleDynamically: name => this.module(new URL(name, href).href)})));
    return this.modules.get(href);
  }
  async module(href) {
    const it = await this.#load(href);
    const linked = this.linking.then(() => it.status === 'unlinked' && it.link((name, from) => this.#load(new URL(name, from.identifier).href)));
    this.linking = linked.catch(() => {});
    await linked;
    await it.evaluate();
    return it;
  }

  // --- The address.
  move(to) {
    const now = new URL(to, this.url);
    if (now.href === this.url.href && now.hash) return;
    if (!now.hash || now.href.split('#')[0] !== this.url.href.split('#')[0]) return void this.tab.go(now.href).catch(error => this.report(error));
    const oldURL = this.url.href;
    this.url = now; this.tab.entries.push(now.href);
    later(() => { if (this.alive) this.document.fire(Object.assign(new Event('hashchange'), {oldURL, newURL: now.href}), [this.document.windowEvents]); });
  }

  // --- GitHub's API, which the driver answers. A browser asks first (OPTIONS) when a header is not a usual one.
  async fetch(input, init = {}) {
    const refuse = () => { throw new this.window.TypeError('Failed to fetch'); }, url = new URL(input, this.url);
    if (!this.allows('connect-src', url)) refuse();
    const method = init.method ?? 'GET', headers = Object.fromEntries(new Headers(init.headers)), body = init.body ?? undefined;
    const unusual = Object.keys(headers).filter(name => name !== 'accept' && name !== 'content-type'), other = url.origin !== this.url.origin;
    if (body && !headers['content-type']) headers['content-type'] = 'text/plain;charset=UTF-8';
    if (init.referrerPolicy !== 'no-referrer' && this.document.querySelector('meta[name=referrer]')?.getAttribute('content') !== 'no-referrer') headers.referer = `${this.url.origin}/`;
    const open = answer => answer && ['*', this.url.origin].includes(answer.headers.get('access-control-allow-origin'));
    if (other && (unusual.length || !['GET', 'HEAD', 'POST'].includes(method))) {
      const first = await this.tab.paused({method: 'OPTIONS', url: url.href, headers: {'access-control-request-method': method, 'access-control-request-headers': unusual.join()}});
      const list = name => (first?.headers.get(`access-control-allow-${name}`) ?? '').toLowerCase().split(/\s*,\s*/);
      if (!open(first) || first.status >= 300 || unusual.some(name => !list('headers').includes(name)) || !['GET', 'HEAD', 'POST'].includes(method) && !list('methods').includes(method.toLowerCase())) refuse();
    }
    const answer = await this.tab.paused({method, url: url.href, headers, ...(body !== undefined && {postData: String(body)})});
    if (!this.alive) return new Promise(() => {});
    this.loaded.push(url.href);
    if (!answer || other && !open(answer)) refuse();
    const shown = [...SAFE, ...(answer.headers.get('access-control-expose-headers') ?? '').toLowerCase().split(/\s*,\s*/)];
    return new Response([204, 304].includes(answer.status) ? null : answer.body, {status: answer.status, headers: [...answer.headers].filter(([name]) => !other || shown.includes(name))});
  }

  // --- What an image holds, by its first bytes. A video has no answer.
  async show(image, src) {
    const blob = src.startsWith('blob:') && this.allows('img-src', new URL('blob:x')) && resolveObjectURL(src), bytes = blob ? Buffer.from(await blob.arrayBuffer()) : Buffer.alloc(0);
    const good = bytes.subarray(0, 8).toString('latin1') === '\x89PNG\r\n\x1a\n' && bytes.length > 24;
    if (!this.alive || image.getAttribute('src') !== src) return;
    image.naturalWidth = good ? bytes.readUInt32BE(16) : 0; image.naturalHeight = good ? bytes.readUInt32BE(20) : 0;
    image.dispatchEvent(new Event(good ? 'load' : 'error'));
  }

  #globals() {
    const view = this, {document, tab} = this, alive = () => view.alive;
    const timer = again => (f, ms = 0, ...a) => {
      const id = ++count, go = () => { if (!again) view.timers.delete(id); view.guard(f, ...a); if (again && view.timers.has(id)) view.timers.set(id, later(go, Math.max(ms, 1))); };
      if (alive()) view.timers.set(id, later(go, ms));
      return id;
    };
    const clear = id => { cancel(view.timers.get(id)); view.timers.delete(id); };
    const location = {
      get href() { return view.url.href; }, set href(to) { view.move(to); }, assign: to => view.move(to), reload: () => { tab.go(view.url.href).catch(() => {}); }, toString: () => view.url.href,
      get hash() { return view.url.hash; }, set hash(to) { const now = new URL(view.url); now.hash = to; if (now.href !== view.url.href) view.move(now.hash ? now.href : `${now.href}#`); },
    };
    for (const name of ['origin', 'protocol', 'host', 'hostname', 'port', 'pathname', 'search']) Object.defineProperty(location, name, {enumerable: true, get: () => view.url[name]});
    const write = push => (state, _, to) => {
      const now = new URL(to ?? view.url, view.url);
      if (now.origin !== view.url.origin) throw new Error('SecurityError');
      view.url = now; this.state = state ?? null;
      if (push) tab.entries.push(now.href); else tab.entries[tab.entries.length - 1] = now.href;
    };
    const {locks} = tab.profile;
    const navigator = {
      onLine: true, language: 'en', languages: ['en'], userAgent: 'pulsar-standin', clipboard: {writeText: () => Promise.reject(new Error('NotAllowedError'))},
      locks: {request(name, ...a) { const f = a.at(-1), mine = (locks.get(name) ?? Promise.resolve()).then(() => alive() ? f({name}) : undefined); locks.set(name, mine.catch(() => {})); return mine; }},
    };
    // Without a layout, only what was scrolled to is in view.
    class IntersectionObserver {
      targets = new Set();
      constructor(f) { this.tell = (el, isIntersecting) => later(() => { if (this.targets.has(el)) view.guard(f, [{target: el, isIntersecting}], this); }); view.watchers.push(this); }
      observe(el) { this.targets.add(el); this.tell(el, false); }
      unobserve(el) { this.targets.delete(el); }
      disconnect() { this.targets.clear(); }
    }
    const no = name => () => { throw new Error(`the stand-in has no layout and no style: ${name}`); };
    return {
      document, location, navigator, IntersectionObserver, Event, CustomEvent: Event, MouseEvent: Event, KeyboardEvent: Event, PointerEvent: Event,
      history: {get state() { return view.state ?? null; }, get length() { return tab.entries.length; }, replaceState: write(false), pushState: write(true)},
      localStorage: storage(tab.profile.kept, alive), sessionStorage: storage(tab.session, alive),
      setTimeout: timer(false), setInterval: timer(true), clearTimeout: clear, clearInterval: clear,
      requestAnimationFrame: f => timer(false)(() => f(performance.now()), 16), queueMicrotask: f => soon(() => view.guard(f)),
      fetch: (input, init) => view.fetch(input, init),
      matchMedia: words => { if (words !== '(prefers-reduced-motion: reduce)') no(`matchMedia ${words}`)(); return {matches: false, media: words, addEventListener() {}, removeEventListener() {}}; },
      getComputedStyle: no('getComputedStyle'), scrollTo() {}, get innerWidth() { return tab.width; }, name: '',
      performance: {now: () => performance.now(), timeOrigin: performance.timeOrigin, getEntries: () => [tab.entries.at(-1), ...view.loaded].map(name => ({name}))},
      addEventListener: (...a) => document.windowEvents.addEventListener(...a), removeEventListener: (...a) => document.windowEvents.removeEventListener(...a), dispatchEvent: event => document.fire(event, [document.windowEvents]),
      crypto, TextEncoder, TextDecoder, URL, URLSearchParams, Blob, Headers, Response, AbortController, AbortSignal, atob, btoa, structuredClone, console,
    };
  }
}

class Tab {
  entries = []; session = new Map(); scripts = []; waiting = new Map(); width = 800; view = null;
  constructor(id, profile) { Object.assign(this, {id, profile}); this.view = new View(this, 'about:blank', ''); this.entries.push('about:blank'); }
  event(method, params) { say({method, params, sessionId: this.id}); }

  // Asks the driver. Gives {status, headers, body}, or null when there is no connection.
  paused(request) {
    return new Promise(done => { const requestId = `r${++count}`; this.waiting.set(requestId, done); this.event('Fetch.requestPaused', {requestId, request}); });
  }

  async go(to) {
    const url = new URL(to), now = this.view.url;
    if (url.hash && url.href.split('#')[0] === now.href.split('#')[0]) return this.view.move(url.href);
    const html = await (await fetch(url)).text(), old = this.view;
    old.document.fire(new Event('pagehide'), [old.document.windowEvents]);
    old.document.dispatchEvent(new Event('visibilitychange', {bubbles: true}));
    old.stop();
    if (url.href !== now.href) this.entries.push(url.href);
    this.view = new View(this, url.href, html);
    for (const source of this.scripts) this.view.guard(() => this.view.run(source));
    this.view.start().catch(error => this.view.report(error));
  }

  async evaluate(expression) {
    const {view} = this;
    try {
      const value = await Promise.race([view.run(expression), view.over]);
      return {result: value === undefined ? {type: 'undefined'} : {value: JSON.parse(JSON.stringify(value) ?? 'null')}};
    } catch (error) {
      if (!view.alive) throw new Error('Execution context was destroyed.');
      return {result: {}, exceptionDetails: {text: 'Uncaught', exception: {description: String(error?.stack ?? error)}}};
    }
  }

  // The driver got the place of an element from getClientRects: its number stands for the point.
  mouse({type, x}) {
    const {document} = this.view, at = document.points[x];
    if (!at?.isConnected || !rendered(at)) return;
    if (type === 'mousePressed') { this.pressed = at; document.press(at); } else if (type === 'mouseReleased' && this.pressed === at) document.release(at);
  }

  does = {
    'Page.navigate': async ({url}) => { await this.go(url); return {frameId: this.id}; },
    'Page.addScriptToEvaluateOnNewDocument': ({source}) => { this.scripts.push(source); return {identifier: String(this.scripts.length)}; },
    'Page.getNavigationHistory': () => ({currentIndex: this.entries.length - 1, entries: this.entries.map((url, id) => ({id, url}))}),
    'Runtime.evaluate': ({expression}) => this.evaluate(expression),
    'Input.dispatchMouseEvent': params => { this.mouse(params); },
    'Input.insertText': ({text}) => { this.view.document.type(text); },
    'Emulation.setDeviceMetricsOverride': ({width}) => { this.width = width; this.view.document.fire(new Event('resize'), [this.view.document.windowEvents]); },
    'Emulation.setFocusEmulationEnabled': () => {}, 'Emulation.setCPUThrottlingRate': () => {}, 'Fetch.enable': () => {}, 'Page.enable': () => {}, 'Runtime.enable': () => {}, 'Log.enable': () => {}, 'Network.enable': () => {},
    'Fetch.fulfillRequest': ({requestId, responseCode, responseHeaders, body}) => this.#answer(requestId, {status: responseCode, headers: new Headers(responseHeaders.map(h => [h.name, h.value])), body: Buffer.from(body, 'base64')}),
    'Fetch.failRequest': ({requestId}) => this.#answer(requestId, null),
  };
  #answer(id, answer) { const done = this.waiting.get(id); if (!done) throw new Error('Invalid InterceptionId.'); this.waiting.delete(id); done(answer); }
}

const browser = {
  'Target.createBrowserContext': () => { const browserContextId = `p${++count}`; profiles.set(browserContextId, {kept: new Map(), locks: new Map()}); return {browserContextId}; },
  'Target.createTarget': ({browserContextId}) => { const targetId = `t${++count}`; tabs.set(targetId, new Tab(targetId, profiles.get(browserContextId))); return {targetId}; },
  'Target.attachToTarget': ({targetId}) => ({sessionId: targetId}),
  'Target.disposeBrowserContext': ({browserContextId}) => {
    const profile = profiles.get(browserContextId);
    for (const [id, tab] of tabs) if (tab.profile === profile) { tab.view.stop(); tabs.delete(id); }
    profiles.delete(browserContextId);
  },
};

// An error that nobody took belongs to the window whose Error it is. One of Node's own goes to each tab: better one failure too many than none.
function lost(error) {
  const all = [...tabs.values()].map(tab => tab.view), own = all.filter(view => { try { return error instanceof view.window.Error; } catch { return false; } });
  if (error?.message !== 'Execution context was destroyed.') (own.length ? own : all).forEach(view => view.report(error));
}
process.on('unhandledRejection', lost);
process.on('uncaughtException', lost);

let rest = Buffer.alloc(0);
createReadStream(null, {fd: 3}).on('data', piece => {
  rest = Buffer.concat([rest, piece]);
  for (let end; (end = rest.indexOf(0)) >= 0; rest = rest.subarray(end + 1)) {
    const {id, method, params, sessionId} = JSON.parse(rest.subarray(0, end).toString()), does = sessionId ? tabs.get(sessionId)?.does : browser;
    (async () => { if (!does?.[method]) throw new Error(does ? `the stand-in does not know ${method}` : 'Session with given id not found.'); return await does[method](params) ?? {}; })()
      .then(result => say({id, result, sessionId}), error => say({id, error: {message: error.message}, sessionId}));
  }
}).on('close', () => process.exit());
