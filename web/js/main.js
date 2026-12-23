// The page's life: signing in, the PIN, reading the state, holding and sending requests, and drawing.
import {h, show} from './dom.js';
import {connect} from './github.js';
import {ahead, cut, date, hours, HOLD, IDLE, join, pull, read, request, settle, slot} from './logic.js';
import {tend} from './media.js';
import * as vault from './vault.js';
import * as views from './views.js';

const FAST = 5e3, SLOW = 20e3, LOOK = 10 * 60e3;
const params = new URLSearchParams(location.search), root = document.getElementById('page');
const app = {
  phase: 'load', trouble: '', client: null, places: {}, repos: [], repo: '', parts: [], state: null, answered: [], waiting: [], done: '', said: '',
  demo: params.has('demo'),
  // `sealed`: what the QR code held. `fresh`: a sign-in that has no PIN yet. `key`: from the PIN, for what this device keeps. `merging`: pull requests that the person opened to merge.
  sealed: '', fresh: null, key: null, ends: {}, busy: false, sure: false, merging: [],
  // Pages of one origin share the browser's storage. These addresses often hold other pages too, so nothing is kept there.
  shared: location.pathname.replace(/[^/]*$/, '') !== '/' || location.hostname.endsWith('.github.io') && document.documentElement.dataset.own !== location.hostname,
  looked: 0, width: 320, route: {tab: 'now', rest: []},
  ui: {cur: 0, write: null, pick: null, text: {}, agent: null, rest: null, time: null, hours: 8, prefer: '', about: null},
};

// --- What this device keeps, under the PIN: the chosen project, the requests with no answer yet, and half-written texts.
// `places`: the folders of each project, one for each computer. `parts`: what each of them said last. `answered`: questions that a computer took your answer to; another one may still show them.
const save = () => app.key && vault.keep(app.key, {repo: app.repo, waiting: app.waiting.map(({timer, back, ...p}) => p), merging: app.merging, text: app.ui.text});

// --- Drawing.
let focus = '', queued = false;
function draw(to) {
  if (typeof to === 'string') focus = to;
  if (queued) return;
  queued = true;
  queueMicrotask(() => { queued = false; paint(); });
}
function paint() {
  const [tab, ...rest] = location.hash.slice(1).split('/');
  app.route = {tab: ['now', 'stars', 'report', 'work'].includes(tab) ? tab : 'now', rest};
  const wide = Math.min(document.documentElement.clientWidth, 900);
  app.width = Math.round(wide - 2 * Math.max(document.documentElement.clientWidth * .05, 16));
  const ready = app.phase === 'ready' && app.state, view = ready ? ahead(app.state, app.waiting.filter(p => p.repo === app.repo)) : null;
  if (view) view.asks = view.asks.filter(a => !app.answered.includes(about(a)));
  const n = view ? views.needs(view).length : 0;
  document.title = n ? `(${n}) Pulsar` : 'Pulsar';
  show(root, views.sky(app, view, act), view && views.tabs(app.route.tab),
    h('div', {id: 'toast', role: 'status'}, view && views.toast(app, act)),
    h('main', {class: 'in'}, view && views.stopped(view), view && views.ending(app), view && views.notes(app, act),
      view ? h('section', {key: app.route.tab, class: app.route.tab, 'aria-label': {now: 'Now', stars: 'Constellations', report: 'Report', work: 'Work'}[app.route.tab]}, views[app.route.tab](app, view, act)) : ['sign', 'code', 'pin', 'lock'].includes(app.phase) ? views[app.phase](app, act) : views.wait(app, act),
      views.foot(app, act)));
  const {client, parts} = app;
  tend(root, name => parts.reduce((found, p) => found.catch(() => client.media(p.at, name)), Promise.reject(new Error('no place'))));
  if (focus) { document.querySelector(focus === 'h2' ? 'main h2' : focus)?.focus({preventScroll: focus === 'h2'}); focus = ''; }
}

// --- Reading. Often while something is open, seldom otherwise, never while the page is hidden.
let clock = 0, turn = 0, fails = 0;
function next(ms) { clearTimeout(clock); if (!document.hidden && app.client) clock = setTimeout(poll, ms); }
const open = () => app.waiting.some(p => p.phase === 'sending' || p.phase === 'sent') || app.state?.talks.some(t => ['thinking', 'asking', 'draft'].includes(t.status));

async function poll() {
  const mine = ++turn, {client} = app;
  clearTimeout(clock);
  try {
    if (!app.repo || Date.now() - app.looked > LOOK) {
      const places = await client.projects(), repos = Object.keys(places);
      if (mine !== turn) return;
      app.places = places; app.repos = repos; app.looked = Date.now();
      if (!repos.includes(app.repo)) { app.repo = repos.includes(app.wanted) ? app.wanted : repos[0] ?? ''; app.state = null; app.parts = []; }
    }
    if (!app.repo) app.phase = 'empty';
    else {
      const parts = [], faults = [], places = app.places[app.repo];
      await Promise.all(places.map(async at => {
        const was = app.parts.find(p => p.at === at);
        try { const got = await client.read(at, was?.etag); parts.push(got ? {at, etag: got.etag, state: read(got.raw)} : was); } catch (e) { faults.push(e); if (was && e.kind !== 'missing' && e.kind !== 'version') parts.push(was); }
      }));
      if (mine !== turn) return;
      if (faults.some(e => e.kind === 'missing')) app.looked = 0;  // a computer was taken off
      const fault = faults.find(e => e.kind === 'token') ?? (faults.length === places.length && faults[0]);
      if (fault) throw fault;
      app.parts = parts; app.state = join(parts);
      app.phase = 'ready'; app.trouble = '';
    }
    fails = 0;
    app.waiting.filter(p => p.phase === 'unsent' && ['offline', 'limit'].includes(p.text)).forEach(act.again);  // GitHub answers again
    next(open() ? FAST : SLOW);
  } catch (e) {
    if (mine !== turn) return;
    if (e.kind === 'token') return forget(OVER);
    if (e.kind === 'missing') app.looked = 0;
    if (e.kind === 'version') { app.state = null; app.parts = []; }
    app.trouble = e.kind ?? 'github';
    if (!app.state) app.phase = 'trouble';
    next(Math.max(e.wait ?? 0, Math.min(SLOW * 2 ** fails++, 12e4)));
  }
  check(); draw();
}

// --- Requests. Each waits 5 seconds for an Undo, then goes to GitHub, then waits for the computer. An answer was confirmed: it goes at once.
function check() {
  const {left, over} = settle(app.state, app.waiting.filter(p => p.repo === app.repo));
  app.waiting = [...app.waiting.filter(p => p.repo !== app.repo), ...left];
  app.merging = app.merging.filter(m => Date.now() - m.at < 7 * 864e5);
  app.answered.push(...over.map(p => p.hide).filter(Boolean));
  const said = over.filter(p => !p.quiet).at(-1);
  if (said) say(said.text || 'Done.');
  save();
}
function say(text) { app.done = text; clearTimeout(say.t); say.t = setTimeout(() => { app.done = ''; draw(); }, 6e3); }

// One question as it was asked: asked again, it is another one.
const about = a => `${a.id} ${a.asked} ${a.head}`;
// `at`: the computer that does it, by its place; else the one with the newest state.
function ask(what, keys, label, {quiet, now, back, hide, at = app.state.at} = {}) {
  const body = request(what, keys);
  app.waiting = app.waiting.filter(p => { const gone = ['held', 'unsent'].includes(p.phase) && p.repo === app.repo && p.at === at && slot(p.body) === slot(body); if (gone) clearTimeout(p.timer); return !gone; });
  const p = {body, label, quiet: !!quiet, repo: app.repo, at, hide, phase: 'held', since: Date.now()};
  p.back = back; app.done = '';
  app.waiting.push(p);
  if (quiet || now) send(p); else p.timer = setTimeout(() => send(p), HOLD);
  save(); draw();
}

// One after another: two writes at the same moment would meet on the branch.
let line = Promise.resolve();
function send(p, last) {
  clearTimeout(p.timer);
  if (p.phase === 'sending' || !app.client) return;
  p.phase = 'sending'; delete p.back;
  const {client} = app, go = async () => {
    try { await client.send(p.at, p.body, last); p.phase = 'sent'; p.since = Date.now(); next(1500); } catch (e) {
      if (e.kind === 'token' && client === app.client) return forget(OVER);
      p.phase = 'unsent'; p.text = e.kind ?? 'github';
    }
    save(); draw();
  };
  save(); draw();
  return last ? go() : (line = line.then(go));
}
const flush = () => Promise.all(app.waiting.filter(p => p.phase === 'held').map(p => send(p, true)));

// --- Signing in and out. The token is in memory while the page is open and unlocked, and nowhere else in the clear.
const OVER = 'The sign-in is wrong, or it has ended. Run “pulsar page” on your computer, and scan the new code.';
let retry = null;

// From the QR code: the 8 characters on the computer open it.
function scanned(sealed) { quiet(); Object.assign(app, {phase: 'code', sealed, said: ''}); draw('input[name=code]'); }
// A sign-in that is new here: whose it is comes first, then a PIN. What this device had stays until the new PIN is set.
async function arrive(fresh) {
  quiet();
  Object.assign(app, {phase: 'load', fresh, said: ''}); draw();
  const mine = turn;
  try { const client = await connect(fresh.token, true); if (mine !== turn) return; fresh.client = client; } catch (e) {
    if (mine !== turn) return;
    if (e.kind === 'token') return refuse(OVER);
    if (e.kind === 'wide') return refuse('This token opens other private repositories too, so the page does not take it. Delete it on GitHub, and make one for pulsar-state alone.');
    return trouble(e, () => arrive(fresh));
  }
  if (app.shared) return begin(fresh);
  app.phase = 'pin'; draw('input[name=pin]');
}
function trouble(e, again) {
  app.phase = 'trouble'; app.trouble = e.kind ?? 'github'; retry = again;
  clearTimeout(clock); clock = setTimeout(again, Math.max(e.wait ?? 0, SLOW));
  draw();
}
// Forgets what is in memory. What the device keeps stays.
function quiet() {
  clearTimeout(clock); turn++; retry = null;
  app.waiting.forEach(p => clearTimeout(p.timer));
  Object.assign(app, {client: null, sealed: '', fresh: null, key: null, ends: {}, state: null, parts: [], answered: [], repo: '', wanted: '', places: {}, repos: [], waiting: [], merging: [], looked: 0, trouble: '', done: '', busy: false, sure: false, copied: false});
  Object.assign(app.ui, {cur: 0, write: null, pick: null, text: {}, agent: null, rest: null, time: null, about: null});
}
function refuse(said = '') { quiet(); app.said = said; app.phase = vault.there() ? 'lock' : 'sign'; draw(app.phase === 'lock' ? 'input[name=pin]' : 'h2'); }
function begin({client, ends, since}) {
  Object.assign(app, {client, ends: {ends, since}, fresh: null, phase: 'load', said: ''}); used = Date.now();
  app.waiting.filter(p => p.phase === 'held' || p.phase === 'sending').forEach(p => { p.phase = 'held'; send(p); });
  draw(); poll();
}
async function unlocked({key, secret}) {
  const mine = ++turn;
  Object.assign(app, {phase: 'load', said: '', key}); draw();
  try {
    const client = await connect(secret.token), was = await vault.kept(key);
    if (mine !== turn) return;
    app.waiting = (Array.isArray(was.waiting) ? was.waiting : []).filter(p => p?.body?.id && p.repo && typeof p.at === 'string' && typeof p.label === 'string');
    app.merging = Array.isArray(was.merging) ? was.merging : [];
    app.wanted = was.repo; Object.assign(app.ui.text, was.text);
    begin({...secret, client});
  } catch (e) {
    if (mine !== turn) return;
    if (e.kind === 'token') return forget(OVER);
    trouble(e, () => unlocked({key, secret}));
  }
}
function lock() {
  if (app.demo || !(app.client || app.key || app.fresh || retry)) return;
  save(); flush(); refuse();
}
function forget(said = '') { vault.clear(); refuse(said); history.replaceState(null, '', location.pathname + location.search); }

// Nobody touched the page for 15 minutes: it locks. A device that slept locks when it wakes up, before it shows anything.
let used = Date.now();
const idle = () => Date.now() - used > IDLE && !!(app.client || app.key || app.fresh || retry) && !app.demo && (lock(), true);
const touch = () => { if (!idle()) used = Date.now(); };
['pointerdown', 'keydown', 'scroll', 'touchmove'].forEach(name => addEventListener(name, touch, {capture: true, passive: true}));
setInterval(idle, 5e3);

// --- What the person can do.
const act = app.act = {
  redo: to => draw(to),
  go(to) { location.hash = to; },
  retry() { app.looked = 0; app.phase = 'load'; draw(); if (app.client) poll(); else retry?.(); },
  // By hand: a token, or what the page copied for the app on the home screen.
  sign(text) {
    text = text.trim();
    const sealed = /^https?:\/\/\S+#s=([\w-]{60,400})$/.exec(text);
    if (sealed) return scanned(sealed[1]);
    if (!/^github_pat_\w{20,240}$/.test(text)) {
      app.said = !text ? 'Paste the token first.' : /^gh[a-z]_/.test(text) ? 'That token can open too much. Make one with the link below.' : 'That is not a complete token. It starts with github_pat_.';
      return draw('input[name=token]');
    }
    navigator.clipboard?.writeText('').catch(() => {});  // the next app must not find it there
    arrive({token: text, ends: ''});
  },
  async code(typed) {
    if (app.busy) return;
    app.busy = true; app.said = ''; draw();
    const mine = turn, {sealed} = app, fresh = await vault.unwrap(sealed, typed.toUpperCase().replace(/[^A-Z0-9]/g, '')).catch(() => null);
    if (mine !== turn) return;
    if (fresh) return arrive(fresh);
    app.busy = false; app.said = 'Those are not the characters that belong to this code.'; draw('input[name=code]');
  },
  copy() { navigator.clipboard.writeText(`${location.origin}${location.pathname}#s=${app.sealed}`).then(() => { app.copied = true; draw(); }, () => {}); },
  async choose(pin, again) {
    const {fresh} = app;
    if (app.busy || !fresh?.client) return;
    app.said = vault.weak(pin) || (pin !== again ? 'The two PINs are not the same.' : '');
    if (app.said) return draw('input[name=pin]');
    app.busy = true; draw();
    fresh.since = Date.now();
    const mine = turn, {token, ends, since} = fresh;
    let key = null;
    try { key = await vault.make(pin, {token, ends, since}); } catch { /* this browser keeps nothing: the sign-in lasts until the page closes */ }
    if (mine !== turn) return;
    app.busy = false; app.key = key; begin(fresh);
  },
  async unlock(pin) {
    if (app.busy) return;
    if (!/^\d{8,}$/.test(pin)) { app.said = 'Your PIN has 8 digits or more.'; return draw('input[name=pin]'); }
    app.busy = true; app.said = ''; draw();
    const mine = turn, got = await vault.open(pin);
    if (mine !== turn) return;
    app.busy = false;
    if (got.key) return unlocked(got);
    if (!got.left) return forget('Ten wrong PINs. The sign-in is deleted from this device. Run “pulsar page” on your computer.');
    app.said = `That is not the PIN. ${got.left === 1 ? 'One try is' : `${got.left} tries are`} left, then this device forgets the sign-in.`;
    draw('input[name=pin]');
  },
  back: () => refuse(),
  lock,
  async leave() { if (vault.there() && !app.sure) { app.sure = true; return draw(); } if (app.client) await flush(); forget(); },
  opened(a, n) {
    app.merging = [...app.merging.filter(m => m.repo !== app.repo || m.number !== n), {repo: app.repo, number: n, head: a.head, title: a.title, at: Date.now()}];
    app.client.opened?.(n); save();
    setTimeout(draw);  // after the browser has followed the link
  },
  // Each computer remembers a "not now" itself.
  later(a) { app.state.computers.forEach(({at}) => ask('answer', {ask: a.id, value: 'no'}, 'Not now', {at, hide: about(a)})); draw('h2'); },
  merged(m) { app.merging = app.merging.filter(x => x !== m); save(); draw('h2'); },
  repo(repo) { app.repo = repo; app.state = null; app.parts = []; app.phase = 'load'; Object.assign(app.ui, {cur: 0, write: null, pick: null, agent: null, rest: null, time: null, about: null}); save(); draw(); poll(); },
  star(key) { act.go('stars'); requestAnimationFrame(() => requestAnimationFrame(() => { const i = app.state.constellations.findIndex(c => c.key === key); document.getElementById(`star-${i}`)?.scrollIntoView({block: 'start'}); document.querySelector(`#star-${i} h3`)?.focus({preventScroll: true}); })); },
  undo(one) {  // one tap can be a request to each computer
    app.waiting = app.waiting.filter(p => { const gone = p.phase === 'held' && p.repo === one.repo && slot(p.body) === slot(one.body); if (gone) clearTimeout(p.timer); return !gone; });
    one.back?.(); save(); draw('h2'); },
  again(p) { p.phase = 'held'; send(p); },
  drop(p) { app.waiting = app.waiting.filter(x => x !== p); save(); draw('h2'); },

  // One computer, or all of them.
  pause(on, one) {
    app.state.computers.filter(c => !one || c.at === one.at).forEach(({at}) => ask(on ? 'pause' : 'resume', {}, (on ? 'Paused' : 'Resumed') + (one ? `: ${one.name}` : ''), {at}));
  },
  answer(a, value, label) {
    app.ui.write = app.ui.pick = null;
    ask('answer', {ask: a.id, value}, `Your answer: ${cut(label, 60)}`, {now: true, hide: about(a)});
    draw('h2');
  },
  set: (c, a, key, value, label) => ask('set', {constellation: c.id, agent: a ? a.id : null, key, value}, label, {at: c.at}),
  once: c => ask('run-once', {constellation: c.id}, `${c.id} starts once`, {at: c.at}),
  restless(c) { const n = app.ui.hours; app.ui.rest = null; ask('restless', {constellation: c.id, hours: n, prefer: app.ui.prefer ? Number(app.ui.prefer) : null}, `${c.id} works without a pause for ${hours(n)}`, {at: c.at}); },
  stop: c => ask('stop', {constellation: c.id}, `${c.id} stops after this session`, {at: c.at}),
  due: (m, due) => ask('milestone-due', {number: m.number, due}, `Due ${date(due)}`),
  // About a result. For a video, the question keeps the moment that was on the screen.
  wonder(item, from) {
    const video = from.closest('article').querySelector('video'), at = video && video.currentTime > .05 ? Math.round(video.currentTime * 10) / 10 : null;
    video?.pause();
    app.ui.about = {id: item.id, at}; draw('#answer');
  },
  about(item, text, id) {
    const about = app.ui.about; app.ui.about = null; delete app.ui.text[id];
    ask('ask-about', {item: item.id, text, at: about.at}, `Your question: ${cut(text, 60)}`, {at: item.at, back: () => { app.ui.about = about; app.ui.text[id] = text; }});
  },
  start(about, wish, id) {
    const talk = crypto.randomUUID();
    ask('talk-start', {talk, about, wish}, `Interview: ${wish}`, {quiet: true});
    delete app.ui.text[id];
    history.replaceState(null, '', `#work/talk/${talk}`); draw('h2');
  },
  reply(t, value, id) { app.ui.write = app.ui.pick = null; delete app.ui.text[id]; ask('talk-answer', {talk: t.id, count: t.count, value}, `Your answer: ${value}`, {quiet: true, at: t.at}); draw('h2'); },
  create(t) { ask('talk-create', {talk: t.id}, t.about === 'new' ? 'The planner writes the milestone' : 'The planner saves the change', {at: t.at}); act.go('work'); },
  cancel(t) { ask('talk-cancel', {talk: t.id}, 'Interview stopped', {at: t.at}); act.go('work'); },
  over(t) { app.ui.text[`wish ${t.about}`] = t.wish; ask('talk-cancel', {talk: t.id}, 'A new interview', {quiet: true, at: t.at}); act.go(t.about === 'new' ? 'work/new' : `work/${t.about}/change`); },
};

// --- Start.
addEventListener('hashchange', () => {
  const came = pulsarSignIn();  // the code was scanned while the page was open
  if (came && !app.demo && window.top === window.self) { if (app.client) { save(); flush(); } return scanned(came); }
  app.ui.write = app.ui.pick = null; if (location.hash.includes('/')) scrollTo(0, 0); draw(location.hash.includes('/') ? 'h2' : '');
});
addEventListener('resize', () => draw());
addEventListener('online', () => { if (app.client) poll(); });
addEventListener('keydown', e => {
  const held = app.waiting.findLast(p => p.phase === 'held' && !p.quiet);
  if (e.key === 'z' && (e.ctrlKey || e.metaKey) && held && !/^(INPUT|TEXTAREA)$/.test(document.activeElement?.tagName)) { e.preventDefault(); act.undo(held); }
});
// Who leaves the page has done with it: what still waits goes out now, or it could stay behind.
document.addEventListener('visibilitychange', () => {
  if (document.hidden) { if (app.client) { clearTimeout(clock); turn++; } save(); flush(); } else if (!idle() && app.client) poll();
});
addEventListener('pagehide', flush);
addEventListener('pageshow', idle);

const came = pulsarSignIn();
if (window.top !== window.self) { app.phase = 'framed'; draw(); } else if (app.demo) import('./demo.js').then(d => d.connect(params.get('demo'))).then(client => begin({client}));
else if (came) scanned(came); else refuse();
