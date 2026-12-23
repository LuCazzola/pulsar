// The page's life: signing in, reading the state, holding and sending requests, and drawing.
import {h, show} from './dom.js';
import {connect} from './github.js';
import {ahead, cut, date, hours, HOLD, read, request, settle, slot} from './logic.js';
import {tend} from './media.js';
import * as views from './views.js';

const FAST = 5e3, SLOW = 20e3, LOOK = 10 * 60e3;
const params = new URLSearchParams(location.search), root = document.getElementById('page');
const app = {
  phase: 'load', trouble: '', client: null, repos: [], repo: '', state: null, etag: null, waiting: [], done: '', said: '',
  demo: params.has('demo'),
  // Pages of one origin share the browser's storage. These addresses often hold other pages too, so the token stays in memory there.
  shared: location.pathname.replace(/[^/]*$/, '') !== '/' || location.hostname.endsWith('.github.io') && document.documentElement.dataset.own !== location.hostname,
  keep: false, looked: 0, width: 320, route: {tab: 'now', rest: []},
  ui: {cur: 0, write: null, pick: null, text: {}, agent: null, rest: null, time: null, hours: 8, prefer: '', about: null},
};

// --- What this browser keeps: the token, the chosen project, and the requests with no answer yet.
const store = {
  get(name) { try { return localStorage.getItem(`pulsar.${name}`); } catch { return null; } },
  set(name, value) { if (app.keep && !app.demo) try { localStorage.setItem(`pulsar.${name}`, value); } catch { /* no storage: the page forgets on close */ } },
  clear() { try { Object.keys(localStorage).filter(k => k.startsWith('pulsar.')).forEach(k => localStorage.removeItem(k)); } catch { /* nothing was kept */ } },
};
const save = () => store.set('waiting', JSON.stringify(app.waiting.map(({timer, ...p}) => p)));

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
  const n = view ? views.needs(view).length : 0;
  document.title = n ? `(${n}) Pulsar` : 'Pulsar';
  show(root, views.sky(app, view, act), view && views.tabs(app.route.tab),
    h('main', {class: 'in'}, view && views.stopped(view), view && views.notes(app, act),
      view ? h('section', {key: app.route.tab, class: app.route.tab, 'aria-label': {now: 'Now', stars: 'Constellations', report: 'Report', work: 'Work'}[app.route.tab]}, views[app.route.tab](app, view, act)) : app.phase === 'sign' ? views.sign(app, act) : views.wait(app, act),
      views.foot(app, act)),
    h('div', {id: 'toast', role: 'status'}, view && views.toast(app, act)));
  const {client, repo} = app;
  tend(root, name => client.media(repo, name));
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
      const repos = await client.projects();
      if (mine !== turn) return;
      app.repos = repos; app.looked = Date.now();
      if (!repos.includes(app.repo)) { app.repo = repos.includes(store.get('repo')) ? store.get('repo') : repos[0] ?? ''; app.state = app.etag = null; }
    }
    if (!app.repo) app.phase = 'empty';
    else {
      const got = await client.read(app.repo, app.etag);
      if (mine !== turn) return;
      if (got) { app.state = read(got.raw); app.etag = got.etag; }
      app.phase = 'ready'; app.trouble = '';
    }
    fails = 0;
    next(open() ? FAST : SLOW);
  } catch (e) {
    if (mine !== turn) return;
    if (e.kind === 'token') return forget('The token is wrong, or it has ended. Make a new one.');
    if (e.kind === 'missing') app.looked = 0;
    if (e.kind === 'version') { app.state = null; app.etag = null; }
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
  const said = over.filter(p => !p.quiet).at(-1);
  if (said) say(said.text || 'Done.');
  save();
}
function say(text) { app.done = text; clearTimeout(say.t); say.t = setTimeout(() => { app.done = ''; draw(); }, 6e3); }

function ask(what, keys, label, {quiet, now, back} = {}) {
  const body = request(what, keys);
  app.waiting = app.waiting.filter(p => { const gone = p.phase === 'held' && p.repo === app.repo && slot(p.body) === slot(body); if (gone) clearTimeout(p.timer); return !gone; });
  const p = {body, label, quiet: !!quiet, repo: app.repo, phase: 'held', at: Date.now()};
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
    try { await client.send(p.repo, p.body, last); p.phase = 'sent'; p.at = Date.now(); next(1500); } catch (e) {
      if (e.kind === 'token') return forget('The token is wrong, or it has ended. Make a new one.');
      p.phase = 'unsent'; p.text = e.kind ?? 'github';
    }
    save(); draw();
  };
  save(); draw();
  return last ? go() : (line = line.then(go));
}
const flush = () => Promise.all(app.waiting.filter(p => p.phase === 'held').map(p => send(p, true)));

// --- Signing in and out.
async function start(token, keep) {
  app.phase = 'load'; app.said = ''; draw();
  try { app.client = app.demo ? await (await import('./demo.js')).connect(params.get('demo')) : await connect(token); } catch (e) {
    if (e.kind === 'token') return forget('The token is wrong, or it has ended. Make a new one.');
    app.phase = 'trouble'; app.trouble = e.kind ?? 'github'; app.token = token; app.keep = keep;
    clearTimeout(clock); clock = setTimeout(() => start(token, keep), Math.max(e.wait ?? 0, SLOW));
    return draw();
  }
  app.keep = keep; app.token = null;
  if (!app.demo) {
    if (keep) app.waiting = kept(); else store.clear();
    store.set('token', token);
  }
  app.waiting.filter(p => p.phase === 'held' || p.phase === 'sending').forEach(p => { p.phase = 'held'; send(p); });
  poll();
}
function kept() {
  try { return JSON.parse(store.get('waiting') ?? '[]').filter(p => p?.body?.id && p.repo && typeof p.label === 'string'); } catch { return []; }
}
function forget(said = '') {
  clearTimeout(clock); turn++;
  app.waiting.forEach(p => clearTimeout(p.timer));
  store.clear();
  Object.assign(app, {phase: 'sign', client: null, token: null, state: null, etag: null, repo: '', repos: [], waiting: [], looked: 0, trouble: '', said, done: '', keep: false});
  app.ui.text = {};
  history.replaceState(null, '', location.pathname + location.search);
  draw('h2');
}

// --- What the person can do.
const act = app.act = {
  redo: to => draw(to),
  go(to) { location.hash = to; },
  retry() { app.looked = 0; app.phase = 'load'; draw(); if (app.client) poll(); else start(app.token, app.keep); },
  sign(text, keep) {
    const token = text.trim();
    if (!/^github_pat_\w{20,}$/.test(token)) {
      app.said = !token ? 'Paste the token first.' : /^gh[a-z]_/.test(token) ? 'That token can open too much. Make one with the button below.' : 'That is not a complete token. It starts with github_pat_.';
      return draw('input[name=token]');
    }
    start(token, keep);
  },
  async leave() { await flush(); forget(); },
  repo(repo) { app.repo = repo; app.state = app.etag = null; app.phase = 'load'; Object.assign(app.ui, {cur: 0, write: null, pick: null, agent: null, rest: null, time: null, about: null}); store.set('repo', repo); draw(); poll(); },
  star(id) { act.go('stars'); requestAnimationFrame(() => requestAnimationFrame(() => { const i = app.state.constellations.findIndex(c => c.id === id); document.getElementById(`star-${i}`)?.scrollIntoView({block: 'start'}); document.querySelector(`#star-${i} h3`)?.focus({preventScroll: true}); })); },
  undo(p) { clearTimeout(p.timer); app.waiting = app.waiting.filter(x => x !== p); p.back?.(); save(); draw('h2'); },
  again(p) { p.phase = 'held'; send(p); },
  drop(p) { app.waiting = app.waiting.filter(x => x !== p); save(); draw('h2'); },

  pause: on => ask(on ? 'pause' : 'resume', {}, on ? 'Paused' : 'Resumed'),
  answer(a, value, label) {
    app.ui.write = app.ui.pick = null;
    ask('answer', {ask: a.id, value}, `Your answer: ${cut(label, 60)}`, {now: true});
    draw('h2');
  },
  set: (c, a, key, value, label) => ask('set', {constellation: c.id, agent: a ? a.id : null, key, value}, label),
  once: c => ask('run-once', {constellation: c.id}, `${c.id} starts once`),
  restless(c) { const n = app.ui.hours; app.ui.rest = null; ask('restless', {constellation: c.id, hours: n, prefer: app.ui.prefer ? Number(app.ui.prefer) : null}, `${c.id} works without a pause for ${hours(n)}`); },
  stop: c => ask('stop', {constellation: c.id}, `${c.id} stops after this session`),
  due: (m, due) => ask('milestone-due', {number: m.number, due}, `Due ${date(due)}`),
  // About a result. For a video, the question keeps the moment that was on the screen.
  wonder(item, from) {
    const video = from.closest('article').querySelector('video'), at = video && video.currentTime > .05 ? Math.round(video.currentTime * 10) / 10 : null;
    video?.pause();
    app.ui.about = {id: item.id, at}; draw('#answer');
  },
  about(item, text, id) {
    const about = app.ui.about; app.ui.about = null; delete app.ui.text[id];
    ask('ask-about', {item: item.id, text, at: about.at}, `Your question: ${cut(text, 60)}`, {back: () => { app.ui.about = about; app.ui.text[id] = text; }});
  },
  start(about, wish, id) {
    const talk = crypto.randomUUID();
    ask('talk-start', {talk, about, wish}, `Interview: ${wish}`, {quiet: true});
    delete app.ui.text[id];
    history.replaceState(null, '', `#work/talk/${talk}`); draw('h2');
  },
  reply(t, value, id) { app.ui.write = app.ui.pick = null; delete app.ui.text[id]; ask('talk-answer', {talk: t.id, count: t.count, value}, `Your answer: ${value}`, {quiet: true}); draw('h2'); },
  create(t) { ask('talk-create', {talk: t.id}, t.about === 'new' ? 'The planner writes the milestone' : 'The planner saves the change'); act.go('work'); },
  cancel(t) { ask('talk-cancel', {talk: t.id}, 'Interview stopped'); act.go('work'); },
  over(t) { app.ui.text[`wish ${t.about}`] = t.wish; ask('talk-cancel', {talk: t.id}, 'A new interview', {quiet: true}); act.go(t.about === 'new' ? 'work/new' : `work/${t.about}/change`); },
};

// --- Start.
addEventListener('hashchange', () => { app.ui.write = app.ui.pick = null; if (location.hash.includes('/')) scrollTo(0, 0); draw(location.hash.includes('/') ? 'h2' : ''); });
addEventListener('resize', () => draw());
addEventListener('online', () => { if (app.client) poll(); });
addEventListener('keydown', e => {
  const held = app.waiting.findLast(p => p.phase === 'held' && !p.quiet);
  if (e.key === 'z' && (e.ctrlKey || e.metaKey) && held && !/^(INPUT|TEXTAREA)$/.test(document.activeElement?.tagName)) { e.preventDefault(); act.undo(held); }
});
// Who leaves the page has done with it: what still waits goes out now, or it could stay behind.
document.addEventListener('visibilitychange', () => {
  if (document.hidden) { clearTimeout(clock); turn++; flush(); } else if (app.client) poll();
});
addEventListener('pagehide', flush);

if (window.top !== window.self) { app.phase = 'framed'; draw(); } else if (app.demo) start('', false); else {
  const token = store.get('token');
  if (token) start(token, true); else { app.phase = 'sign'; draw(); }
}
