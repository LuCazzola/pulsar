// The document of standin.mjs: elements, selectors, events, the text that a person sees, and the few things that a click does by itself.
// It holds what the page and its cases use. What it does not know, it refuses with an error.
import {appendFileSync, readFileSync} from 'node:fs';

const SVG = 'http://www.w3.org/2000/svg', HTML = 'http://www.w3.org/1999/xhtml';
const VOID = ['area', 'base', 'br', 'col', 'embed', 'hr', 'img', 'input', 'link', 'meta', 'source', 'track', 'wbr'], RAW = ['script', 'style', 'noscript', 'textarea', 'title'];
const ENTITIES = {amp: '&', lt: '<', gt: '>', quot: '"', apos: `'`, nbsp: '\u00a0'};
const plain = text => text.replace(/&(?:#(\d+)|#x([\da-f]+)|(\w+));/gi, (all, n, x, name) => n ? String.fromCodePoint(n) : x ? String.fromCodePoint(parseInt(x, 16)) : ENTITIES[name] ?? all);
const escape = text => text.replaceAll('&', '&amp;').replaceAll('\u00a0', '&nbsp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');

// --- Events.
export class Event {
  defaultPrevented = false; target = null; currentTarget = null; stopped = false;
  constructor(type, init = {}) { Object.assign(this, {bubbles: false, cancelable: false, detail: null}, init, {type}); }
  preventDefault() { if (this.cancelable) this.defaultPrevented = true; }
  stopPropagation() { this.stopped = true; }
  stopImmediatePropagation() { this.stopped = this.halted = true; }
}
class Target {
  heard = [];
  addEventListener(type, f, how) { const capture = how === true || !!how?.capture; if (f && !this.heard.some(x => x.type === type && x.f === f && x.capture === capture)) this.heard.push({type, f, capture, once: !!how?.once}); }
  removeEventListener(type, f, how) { const capture = how === true || !!how?.capture; this.heard = this.heard.filter(x => x.type !== type || x.f !== f || x.capture !== capture); }
  hear(event, capture) {
    const {view} = this.ownerDocument;
    event.currentTarget = this;
    for (const x of [...this.heard]) if (x.type === event.type && (capture === null || x.capture === capture) && !event.halted) {
      if (x.once) this.removeEventListener(x.type, x.f, x.capture);
      view.guard(() => typeof x.f === 'function' ? x.f.call(this, event) : x.f.handleEvent(event));
    }
    const own = this[`on${event.type}`];
    if (capture !== true && typeof own === 'function') view.guard(() => { if (own.call(this, event) === false) event.preventDefault(); });
  }
}

// --- Nodes.
class Node extends Target {
  childNodes = []; parentNode = null;
  constructor(document) { super(); this.ownerDocument = document; }
  get firstChild() { return this.childNodes[0] ?? null; }
  get lastChild() { return this.childNodes.at(-1) ?? null; }
  get children() { return this.childNodes.filter(x => x.nodeType === 1); }
  get parentElement() { return this.parentNode?.nodeType === 1 ? this.parentNode : null; }
  get nextSibling() { const all = this.parentNode?.childNodes; return all?.[all.indexOf(this) + 1] ?? null; }
  get previousSibling() { const all = this.parentNode?.childNodes; return all?.[all.indexOf(this) - 1] ?? null; }
  get isConnected() { let at = this; while (at.parentNode) at = at.parentNode; return at.nodeType === 9; }
  contains(other) { for (let at = other; at; at = at.parentNode) if (at === this) return true; return false; }
  insertBefore(node, before) {
    if (node.nodeType === 11) { for (const x of [...node.childNodes]) this.insertBefore(x, before); return node; }
    if (node.contains(this)) throw new Error('HierarchyRequestError');
    node.remove();
    const at = before ? this.childNodes.indexOf(before) : this.childNodes.length;
    if (at < 0) throw new Error('NotFoundError');
    this.childNodes.splice(at, 0, node); node.parentNode = this; this.ownerDocument.version++;
    return node;
  }
  appendChild(node) { return this.insertBefore(node, null); }
  append(...nodes) { for (const x of nodes) this.insertBefore(typeof x === 'object' ? x : this.ownerDocument.createTextNode(x), null); }
  replaceChildren(...nodes) { for (const x of [...this.childNodes]) x.remove(); this.append(...nodes); }
  removeChild(node) { if (node.parentNode !== this) throw new Error('NotFoundError'); node.remove(); return node; }
  remove() {
    const all = this.parentNode?.childNodes;
    if (!all) return;
    all.splice(all.indexOf(this), 1); this.parentNode = null; this.ownerDocument.version++;
  }
  get textContent() { return this.childNodes.map(x => x.textContent).join(''); }
  set textContent(text) { this.replaceChildren(...(text === '' || text == null ? [] : [String(text)])); }
  *all() { for (const x of this.childNodes) if (x.nodeType === 1) { yield x; yield* x.all(); } }
  querySelectorAll(words) { const fits = selector(words); return [...this.all()].filter(fits); }
  querySelector(words) { const fits = selector(words); for (const x of this.all()) if (fits(x)) return x; return null; }
  dispatchEvent(event) {
    const path = [];
    for (let at = this; at; at = at.parentNode) path.push(at);
    if (path.at(-1).nodeType === 9) path.push(this.ownerDocument.windowEvents);
    event.target = this;
    return this.ownerDocument.fire(event, path);
  }
}
class Text extends Node {
  nodeType = 3; #data;
  constructor(document, data) { super(document); this.#data = String(data); }
  get data() { return this.#data; }
  set data(text) { this.#data = String(text); this.ownerDocument.version++; }
  get textContent() { return this.#data; }
  set textContent(text) { this.data = text; }
  get nodeValue() { return this.#data; }
}
class Fragment extends Node { nodeType = 11; }

const dashed = name => name.replace(/[A-Z]/g, c => `-${c.toLowerCase()}`);
const FOCUS = 'input, select, textarea, button, a[href], summary, [tabindex]';

// An attribute can change what a person can type or send. So on a field and its form only these are known, and on each other element those in
// BARS are not. What is not known is an error: it goes to the page's errors, and to the file that quick.mjs reads.
const PLAIN = 'id class style title hidden tabindex role type name value placeholder autocomplete autocapitalize spellcheck inputmode'.split(' ');
const FIELDS = {
  input: [...PLAIN, 'maxlength', 'min', 'max', 'pattern', 'required', 'readonly', 'disabled', 'checked'],
  textarea: [...PLAIN, 'maxlength', 'required', 'readonly', 'disabled', 'rows'],
  select: [...PLAIN, 'required', 'disabled'], button: [...PLAIN, 'disabled'], option: ['value', 'selected', 'class', 'id'],
  form: ['id', 'class'], label: ['id', 'class', 'for'], fieldset: ['id', 'class'], optgroup: ['id', 'class', 'label'], datalist: ['id'],
};
const BARS = ['inert', 'contenteditable', 'popover', 'popovertarget', 'popovertargetaction', 'command', 'commandfor'];
// The types that `pattern` speaks of, those that `readonly` speaks of, and all that are known. Another one, such as email, has a check of its own
// in a browser, so it is an error too.
const TYPED = ['text', 'search', 'tel', 'password'];
const LOCKABLE = [...TYPED, 'number', 'date', 'time', 'datetime-local'];
const TYPES = {input: [...LOCKABLE, 'button', 'checkbox', 'submit', 'hidden'], button: ['button', 'submit']};

class Element extends Node {
  nodeType = 1; attributes = new Map(); #value = null; #checked = null; typed = false;
  constructor(document, name, space = HTML) {
    super(document);
    this.namespaceURI = space; this.localName = name; this.tagName = space === HTML ? name.toUpperCase() : name;
    if (name === 'template') this.content = new Fragment(document);
    this.dataset = new Proxy({}, {get: (_, key) => typeof key === 'string' ? this.getAttribute(`data-${dashed(key)}`) ?? undefined : undefined, set: (_, key, value) => { this.setAttribute(`data-${dashed(key)}`, value); return true; }});
    const styles = {};
    this.style = new Proxy(styles, {get: (_, key) => styles[key] ?? '', set: (_, key, value) => { styles[key] = String(value); this.#put('style', Object.entries(styles).map(([k, v]) => `${dashed(k)}: ${v};`).join(' ')); return true; }});
  }
  get nodeName() { return this.tagName; }
  get ownerSVGElement() { return this.namespaceURI === SVG ? this.parentElement?.closest('svg') ?? null : null; }

  #put(name, value) { const had = this.attributes.has(name); this.#judge(name, String(value)); this.attributes.set(name, String(value)); this.ownerDocument.version++; if (!had) this.#toggled(name); }
  // As a browser does: a details that opens or closes says so, a moment later.
  #toggled(name) { if (name === 'open' && this.localName === 'details') queueMicrotask(() => this.dispatchEvent(new Event('toggle'))); }
  #judge(name, value) {
    if (name === 'type' && TYPES[this.localName]?.includes(value.toLowerCase()) === false) this.#unknown(`the type ${value} of <${this.localName}>`);
    const known = FIELDS[this.localName];
    if (known ? !known.includes(name) && !/^(aria|data)-/.test(name) : BARS.includes(name)) this.#unknown(`the attribute ${name} on <${this.localName}>`);
  }
  #unknown(what) {
    const text = `the stand-in does not know ${what}`, file = process.env.PULSAR_STANDIN_UNKNOWN;
    if (file) appendFileSync(file, `${text}\n`);
    this.ownerDocument.view.report(new Error(text));
  }
  getAttribute(name) { return this.attributes.get(name) ?? null; }
  hasAttribute(name) { return this.attributes.has(name); }
  removeAttribute(name) { if (this.attributes.delete(name)) { this.ownerDocument.version++; this.#toggled(name); } }
  setAttribute(name, value) {
    const {view} = this.ownerDocument;
    if (name === 'style' && view.policy['style-src'] && !view.policy['style-src'].includes(`'unsafe-inline'`)) return view.tab.event('Log.entryAdded', {entry: {source: 'security', text: 'Refused to apply inline style'}});
    this.#put(name, value);
    if (name === 'src' && this.localName === 'img') view.show(this, String(value)).catch(error => view.report(error));
  }
  matches(words) { return selector(words)(this); }
  closest(words) { const fits = selector(words); for (let at = this; at?.nodeType === 1; at = at.parentNode) if (fits(at)) return at; return null; }

  get className() { return this.getAttribute('class') ?? ''; }
  set className(text) { this.setAttribute('class', text); }
  get href() { const to = this.getAttribute('href'); if (to === null) return ''; try { return new URL(to, this.ownerDocument.view.url).href; } catch { return to; } }
  set href(to) { this.setAttribute('href', to); }
  get type() { return this.getAttribute('type')?.toLowerCase() ?? {input: 'text', button: 'submit'}[this.localName] ?? ''; }

  // --- Fields.
  get form() { return this.closest('form'); }
  get elements() { const all = this.querySelectorAll('input, select, textarea, button'); for (const x of [...all].reverse()) for (const name of [x.id, x.name]) if (name) all[name] = x; return all; }
  get options() { return this.querySelectorAll('option'); }
  get value() {
    if (this.localName === 'option') return this.getAttribute('value') ?? this.textContent;
    if (this.localName === 'select') { const all = this.options; return this.#value === null ? all[0]?.value ?? '' : all.some(x => x.value === this.#value) ? this.#value : ''; }
    return this.#value ?? (this.localName === 'textarea' ? this.textContent : this.getAttribute('value') ?? '');
  }
  set value(text) { if (this.localName === 'option') return this.setAttribute('value', text); this.#value = this.localName === 'input' ? String(text).replace(/[\r\n]/g, '') : String(text); }
  get checked() { return this.#checked ?? this.hasAttribute('checked'); }
  set checked(yes) { this.#checked = !!yes; }
  // Whether a person cannot write here, so that the browser checks nothing.
  get fixed() { return this.disabled || this.readOnly && (this.localName === 'textarea' || LOCKABLE.includes(this.type)); }
  checkValidity() {
    if (this.fixed) return true;
    const pattern = this.localName === 'input' && TYPED.includes(this.type) ? this.getAttribute('pattern') : null;
    if (pattern !== null && this.value) {
      let whole;
      try { whole = new RegExp(`^(?:${pattern})$`, 'u'); } catch { this.#unknown(`the pattern ${pattern}`); return false; }
      if (!whole.test(this.value)) return false;
    }
    const {value} = this, number = this.type === 'number', limit = name => { const x = this.getAttribute(name); return x === null || x === '' ? null : number ? Number(x) : x; };
    if (!value) return !this.hasAttribute('required');
    const now = number ? Number(value) : value, low = limit('min'), high = limit('max');
    return !(number && Number.isNaN(now)) && !(low !== null && now < low) && !(high !== null && now > high);
  }
  focus() {
    const {ownerDocument: document} = this, old = document.activeElement;
    if (old === this || !this.isConnected || this.disabled || !rendered(this) || !this.matches(FOCUS)) return;
    old.blur?.();
    document.focused = this; this.typed = false;
    this.dispatchEvent(new Event('focus')); this.dispatchEvent(new Event('focusin', {bubbles: true}));
  }
  blur() {
    const {ownerDocument: document} = this;
    if (document.focused !== this) return;
    document.focused = null;
    if (this.typed) { this.typed = false; this.dispatchEvent(new Event('change', {bubbles: true})); }
    this.dispatchEvent(new Event('blur')); this.dispatchEvent(new Event('focusout', {bubbles: true}));
  }
  click() { if (!this.disabled) this.ownerDocument.click(this); }

  // --- A video that never plays: it has no first picture here, so nothing says that it is ready.
  currentTime = 0; paused = true;
  play() { return Promise.reject(new Error('the stand-in plays no video')); }
  pause() {}
  load() {}

  // --- Places. The number of the element stands for its point, and nothing is ever over another thing.
  getClientRects() { if (!rendered(this)) return []; const {points} = this.ownerDocument, at = points.includes(this) ? points.indexOf(this) : points.push(this) - 1; return [{left: at, top: 0, width: 0, height: 0}]; }
  getBoundingClientRect() { throw new Error('the stand-in has no layout: getBoundingClientRect'); }
  get scrollWidth() { throw new Error('the stand-in has no layout: scrollWidth'); }
  get clientWidth() { if (this.localName === 'html') return this.ownerDocument.view.tab.width; throw new Error('the stand-in has no layout: clientWidth'); }
  scrollIntoView() { for (const watch of this.ownerDocument.view.watchers) for (const el of watch.targets) if (this.contains(el)) watch.tell(el, true); }

  // --- Text in and out.
  get innerText() { return seen(this); }
  get innerHTML() { return this.childNodes.map(x => write(x)).join(''); }
  set innerHTML(html) {
    const {view} = this.ownerDocument;
    if (view.policy['require-trusted-types-for']) throw new view.window.TypeError(`Failed to set the 'innerHTML' property on 'Element': This document requires 'TrustedHTML' assignment.`);
    const at = this.content ?? this;
    at.replaceChildren(); build(String(html), at, this.ownerDocument);
  }
  get outerHTML() { return write(this); }
}
for (const name of ['id', 'name', 'target', 'rel', 'src', 'alt', 'title', 'placeholder']) Object.defineProperty(Element.prototype, name, {get() { return this.getAttribute(name) ?? ''; }, set(text) { this.setAttribute(name, text); }});
// What a script gives a tab index can take the focus.
Object.defineProperty(Element.prototype, 'tabIndex', {get() { return Number(this.getAttribute('tabindex') ?? (this.matches(FOCUS) ? 0 : -1)); }, set(number) { this.setAttribute('tabindex', String(number)); }});
for (const [name, attribute] of [...['disabled', 'open', 'hidden', 'muted', 'required', 'inert'].map(x => [x, x]), ['readOnly', 'readonly']]) Object.defineProperty(Element.prototype, name, {get() { return this.hasAttribute(attribute); }, set(yes) { if (yes) this.setAttribute(attribute, ''); else this.removeAttribute(attribute); }});

function write(node) {
  if (node.nodeType === 3) return RAW.slice(0, 3).includes(node.parentNode?.localName) ? node.data : escape(node.data);
  const heads = [...node.attributes].map(([name, value]) => ` ${name}="${value.replaceAll('&', '&amp;').replaceAll('\u00a0', '&nbsp;').replaceAll('"', '&quot;')}"`).join('');
  return `<${node.localName}${heads}>${VOID.includes(node.localName) ? '' : `${(node.content ?? node).childNodes.map(write).join('')}</${node.localName}>`}`;
}

// --- Selectors: names, #id, .class, [attribute], :is, :not, and the four ways to combine them.
const known = new Map();
export function selector(words) {
  if (!known.has(words)) {
    const s = {text: words, i: 0}, fits = list(s);
    if (s.i < words.length) throw new Error(`the stand-in does not know the selector ${words}`);
    known.set(words, fits);
  }
  return known.get(words);
}
function list(s) {
  const all = [];
  do { s.i += /^\s*,?\s*/.exec(s.text.slice(s.i))[0].length; all.push(chain(s)); } while (/^\s*,/.test(s.text.slice(s.i)));
  return Object.assign(el => all.some(f => f(el)), {weight: Math.max(...all.map(f => f.weight))});
}
function chain(s) {
  let left = one(s);
  for (;;) {
    const [all, by] = /^\s*([>+~])\s*|^\s+(?=[^\s,)])/.exec(s.text.slice(s.i)) ?? [];
    if (!all) return left;
    s.i += all.length;
    const before = left, last = one(s);
    const back = {'>': el => { const p = el.parentElement; return !!p && before(p); },
      '+': el => { const x = siblings(el).at(-1); return !!x && before(x); }, '~': el => siblings(el).some(before)}[by] ?? (el => { for (let p = el.parentElement; p; p = p.parentElement) if (before(p)) return true; return false; });
    left = Object.assign(el => last(el) && back(el), {weight: before.weight + last.weight});
  }
}
const siblings = el => { const all = el.parentNode?.children ?? []; return all.slice(0, all.indexOf(el)); };
function one(s) {
  const tests = [];
  let weight = 0;
  for (let m; (m = /^(?:(\*)|([\w-]+)|#([\w-]+)|\.([\w-]+)|\[\s*([\w-]+)\s*(?:([~^$*|]?=)\s*(?:"([^"]*)"|'([^']*)'|([^\]\s]+))\s*)?\]|:(is|not)\(|:(first-child|last-child|empty|root))/.exec(s.text.slice(s.i)));) {
    const [all, any, tag, id, cls, name, how, a, b, c, group, place] = m, want = a ?? b ?? c;
    if (tag && tests.length) break;
    s.i += all.length;
    if (any) tests.push(() => true);
    else if (tag) { weight += 1; tests.push(el => el.localName === (el.namespaceURI === HTML ? tag.toLowerCase() : tag)); }
    else if (id) { weight += 1e4; tests.push(el => el.id === id); }
    else if (cls) { weight += 100; tests.push(el => (el.getAttribute('class') ?? '').split(/\s+/).includes(cls)); }
    else if (name) {
      weight += 100;
      tests.push(el => { const is = el.getAttribute(name); return is !== null && (!how || {'=': is === want, '^=': is.startsWith(want), '$=': is.endsWith(want), '*=': is.includes(want), '~=': is.split(/\s+/).includes(want), '|=': is === want || is.startsWith(`${want}-`)}[how]); });
    } else if (group) {
      const inner = list(s);
      if (s.text[s.i++] !== ')') throw new Error(`the stand-in does not know the selector ${s.text}`);
      weight += inner.weight; tests.push(group === 'is' ? inner : el => !inner(el));
    } else { weight += 100; tests.push({'first-child': el => !siblings(el).length, 'last-child': el => el.parentNode?.children.at(-1) === el, empty: el => !el.childNodes.length, root: el => el.localName === 'html'}[place]); }
  }
  if (!tests.length) throw new Error(`the stand-in does not know the selector ${s.text}`);
  return Object.assign(el => tests.every(f => f(el)), {weight});
}

// --- What a person sees. Of the page's own style only `display` counts, outside of @media. A rule with a selector from above that is not known is left out.
const RULES = [], PLACED = [], COVERS = [];
{
  const css = readFileSync(new URL('../../web/page.css', import.meta.url), 'utf8').replace(/\/\*[^]*?\*\//g, '').replace(/@[\w-]+[^{;]*(;|\{(?:[^{}]|\{[^{}]*\})*\})/g, '');
  for (const [, words, body] of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    const display = /(?:^|;)\s*display:\s*([\w-]+)/.exec(body)?.[1], position = /(?:^|;)\s*position:\s*(relative|absolute|fixed|sticky)/.exec(body);
    if (position) for (const x of words.split(/,(?![^(]*\))/)) try { PLACED.push({fits: selector(x.trim()), above: /(?:^|;)\s*z-index:\s*[1-9]/.test(body)}); } catch { /* such as ::before */ }
    // The one cover that is known: a button stretched over its row.
    if (words.trim() === '.rank .open::after' && position?.[1] === 'absolute' && /(?:^|;)\s*inset:\s*0\s*(;|$)/.test(body)) COVERS.push(selector('.rank .open'));
    if (display) for (const x of words.split(/,(?![^(]*\))/)) try { const fits = selector(x.trim()); RULES.push({fits, display, weight: fits.weight}); } catch { /* such as ::before */ }
  }
  RULES.sort((a, b) => a.weight - b.weight);
}
const NONE = ['head', 'script', 'style', 'template', 'title', 'meta', 'link', 'noscript', 'defs'];
const BLOCK = ['html', 'body', 'div', 'p', 'h1', 'h2', 'h3', 'h4', 'ul', 'ol', 'li', 'main', 'nav', 'section', 'article', 'header', 'footer', 'form', 'details', 'summary', 'figure', 'figcaption', 'pre', 'hr', 'option', 'text'];
function display(el) {
  const {ownerDocument: {shown, version}} = el;
  if (shown.version !== version) { shown.version = version; shown.map = new Map(); }
  if (!shown.map.has(el)) {
    const up = el.parentElement, closed = up?.localName === 'details' && !up.open && up.children.find(x => x.localName === 'summary') !== el;
    const own = closed || NONE.includes(el.localName) ? 'none' : RULES.findLast(rule => rule.fits(el))?.display ?? (el.hidden ? 'none' : BLOCK.includes(el.localName) ? 'block' : 'inline');
    shown.map.set(el, own);
  }
  return shown.map.get(el);
}
export const rendered = el => { for (let at = el; at?.nodeType === 1; at = at.parentElement) if (display(at) === 'none') return false; return el.isConnected; };

function seen(root) {
  const {ownerDocument: document} = root;
  if (document.said?.root === root && document.said.version === document.version) return document.said.text;
  let text = '';
  const line = () => { text = text.replace(/ $/, ''); if (text && !text.endsWith('\n')) text += '\n'; };
  const walk = (node, flex) => {
    if (node.nodeType === 3) { const piece = node.data.replace(/[\t\n\r ]+/g, ' '); text += /[\s]$|^$/.test(text) ? piece.replace(/^ /, '') : piece; return; }
    const how = display(node);
    if (how === 'none') return;
    if (node.localName === 'br') { text += '\n'; return; }
    if (['input', 'textarea', 'img', 'video'].includes(node.localName)) return;
    const own = flex || !how.startsWith('inline');
    if (own) line();
    for (const x of node.childNodes) walk(x, /flex|grid/.test(how));
    if (own) line();
  };
  if (rendered(root)) walk(root, false);
  document.said = {root, version: document.version, text: text.trim()};
  return document.said.text;
}

// --- The document.
export class Document extends Node {
  nodeType = 9; readyState = 'loading'; version = 0; points = []; focused = null; shown = {version: -1, map: null};
  constructor(view) { super(null); this.ownerDocument = this; this.view = view; this.windowEvents = Object.assign(new Target(), {ownerDocument: this}); }
  get defaultView() { return this.view.window; }
  get hidden() { return false; }
  get visibilityState() { return this.hidden ? 'hidden' : 'visible'; }
  get documentElement() { return this.children[0] ?? null; }
  get head() { return this.querySelector('head'); }
  get body() { return this.querySelector('body'); }
  get links() { return this.querySelectorAll('a[href]'); }
  get title() { return this.querySelector('title')?.textContent ?? ''; }
  set title(text) { const at = this.querySelector('title') ?? this.head.appendChild(this.createElement('title')); if (at.textContent !== text) at.textContent = text; }
  get activeElement() { return this.focused?.isConnected ? this.focused : this.body; }
  createElement(name) { return new Element(this, name.toLowerCase()); }
  createElementNS(space, name) { return new Element(this, name, space); }
  createTextNode(text) { return new Text(this, text); }
  createDocumentFragment() { return new Fragment(this); }
  getElementById(id) { for (const x of this.all()) if (x.id === id) return x; return null; }
  // Nothing lies over anything, but for COVERS. The cover fills the nearest placed element around its host. In it, only what is placed too and
  // comes later, or has a z-index, stays on top.
  elementFromPoint(x) {
    const at = this.points[x] ?? null, placed = el => PLACED.filter(rule => rule.fits(el));
    for (const host of at ? [...this.all()].filter(el => COVERS.some(fits => fits(el)) && rendered(el)) : []) {
      let block = host;
      while (block.parentElement && !placed(block).length) block = block.parentElement;
      if (at === block || !block.contains(at) || host.contains(at)) continue;
      let lifted = false;
      for (let el = at; el !== block; el = el.parentElement) {
        const rules = placed(el), later = () => { const order = [...block.all()]; return order.indexOf(el) > order.indexOf(host); };
        if (rules.length && (rules.some(rule => rule.above) || later())) lifted = true;
      }
      if (!lifted) return host;
    }
    return at;
  }

  // `path` goes from the target to the window.
  fire(event, path) {
    event.target ??= this.view.window;
    for (const at of path.slice(1).reverse()) if (!event.stopped) at.hear(event, true);
    if (!event.stopped) path[0].hear(event, null);
    if (event.bubbles) for (const at of path.slice(1)) if (!event.stopped) at.hear(event, false);
    return !event.defaultPrevented;
  }

  // --- What a person does.
  press(el) {
    const on = {bubbles: true, cancelable: true, button: 0};
    el.dispatchEvent(new Event('pointerdown', on));
    if (el.dispatchEvent(new Event('mousedown', on)) && el.isConnected) { const to = el.closest(FOCUS); if (to) to.focus(); else this.activeElement?.blur(); }
  }
  release(el) {
    const on = {bubbles: true, cancelable: true, button: 0};
    el.dispatchEvent(new Event('pointerup', on)); el.dispatchEvent(new Event('mouseup', on));
    if (el.isConnected && !el.closest('button, input, select, textarea')?.disabled) this.click(el);
  }
  click(el) {
    const box = el.localName === 'input' && ['checkbox', 'radio'].includes(el.type), was = el.checked;
    if (box) el.checked = el.type === 'radio' || !was;
    if (!el.dispatchEvent(new Event('click', {bubbles: true, cancelable: true, button: 0}))) { if (box) el.checked = was; return; }
    if (box && el.checked !== was) { el.dispatchEvent(new Event('input', {bubbles: true})); el.dispatchEvent(new Event('change', {bubbles: true})); }
    const at = el.closest('a[href], button, summary, label, input');
    if (!at || !at.isConnected) return;
    if (at.localName === 'a') { if (at.target !== '_blank') this.view.move(at.href); }
    else if (at.localName === 'summary') { const up = at.parentElement; if (up?.localName === 'details') up.open = !up.open; }
    else if (at.localName === 'label') { const to = at.querySelector('input, select, textarea'); if (to && !to.contains(el)) { to.focus(); this.click(to); } }
    else if (at.type === 'submit' && at.form && !at.disabled) this.submit(at.form);
  }
  submit(form) {
    if (form.elements.some(x => !x.checkValidity())) return;
    if (form.dispatchEvent(new Event('submit', {bubbles: true, cancelable: true}))) throw new Error('the stand-in sends no form');
  }
  type(text) {
    const at = this.activeElement;
    if (!['input', 'textarea'].includes(at?.localName) || at.fixed) return;
    const most = Number(at.getAttribute('maxlength') ?? Infinity);
    at.value = (at.value + text).slice(0, Math.max(most, at.value.length));
    at.typed = true;
    at.dispatchEvent(new Event('input', {bubbles: true}));
  }
}

// --- Reading markup.
function build(html, root, document) {
  const stack = [root], top = () => stack.at(-1);
  const put = text => { if (text) top().append(document.createTextNode(text)); };
  for (let i = 0; i < html.length;) {
    const at = html.indexOf('<', i);
    if (at < 0) { put(plain(html.slice(i))); break; }
    put(plain(html.slice(i, at)));
    const rest = html.slice(at), skip = /^<!--[^]*?-->|^<![^>]*>/.exec(rest), end = /^<\/([\w-]+)\s*>/.exec(rest), open = /^<([a-zA-Z][\w-]*)((?:\s+[^\s=>\/]+(?:\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>"']+))?)*)\s*(\/?)>/.exec(rest);
    if (skip) { i = at + skip[0].length; continue; }
    if (end) { const k = stack.findLastIndex(x => x.localName === end[1].toLowerCase()); if (k > 0) stack.length = k; i = at + end[0].length; continue; }
    if (!open) { put('<'); i = at + 1; continue; }
    const name = open[1].toLowerCase(), svg = name === 'svg' || top().namespaceURI === SVG, el = svg ? document.createElementNS(SVG, open[1]) : document.createElement(name);
    for (const [, key, a, b, c] of open[2].matchAll(/([^\s=>\/]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>"']+)))?/g)) if (!el.hasAttribute(key.toLowerCase())) el.setAttribute(key.toLowerCase(), plain(a ?? b ?? c ?? ''));
    top().append(el);
    i = at + open[0].length;
    if (RAW.includes(name) && !svg) {
      const close = html.toLowerCase().indexOf(`</${name}`, i), to = close < 0 ? html.length : close, text = html.slice(i, to);
      if (text) el.append(document.createTextNode(['textarea', 'title'].includes(name) ? plain(text) : text));
      i = close < 0 ? to : html.indexOf('>', to) + 1;
    } else if (!open[3] && !VOID.includes(name)) stack.push(el);
  }
}
export function parse(html, document) {
  build(html, document, document);
  if (document.documentElement?.localName === 'html') return;
  const old = [...document.childNodes], root = document.createElement('html'), body = document.createElement('body');
  root.append(document.createElement('head'), body);
  body.append(...old);
  document.replaceChildren(root);
}
