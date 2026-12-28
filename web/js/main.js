// The page's life: signing in, the password, reading the state, holding and sending requests, and drawing.
import {h, show} from './dom.js';
import {connect, counts, release} from './github.js';
import {ahead, cap, copiesOf, cut, date, HOLD, IDLE, join, MERGE, moment, morning, named, opposite, pendingSwitch, preferred, proper, pull, read, reply, request, schedule, settle, slot, sum, switchKey, takable, timer} from './logic.js';
import {tend} from './media.js';
import {space} from './sky.js';
import * as vault from './vault.js';
import * as views from './views.js';

const FAST = 5e3, SLOW = 20e3, LOOK = 10 * 60e3, SENT = 300;
const params = new URLSearchParams(location.search), root = document.getElementById('page');
// What one sign-in brings. `sealed`: what the QR code held. `fresh`: a sign-in that has no password yet. `key`: from the password, for what this device keeps.
// `places`: the folders of each project, one for each computer. `parts`: what each of them said last. `answered`: questions that a computer took your answer to; another one may still show them.
// `mine`: the computers of each project that this device takes the state from. `refused`: those that the person said no to. `newcomers`: those it did not hear of yet.
// `merging`: pull requests that the person opened to merge. `sent`: the ids and hashes of the last requests from this device.
const nobody = () => ({client: null, sealed: '', fresh: null, key: null, ends: '', state: null, parts: [], answered: [], mine: {}, refused: [], newcomers: [], repo: '', wanted: '', places: {}, repos: [], waiting: [], merging: [], sent: [],
  looked: 0, unread: [], release: '', trouble: '', busy: false, sure: false, copied: false, lost: 0});
// What is open on the screen of one project.
const closed = () => ({cur: 0, write: null, pick: null, agent: null, rest: null, closing: null, date: null, order: null, sure: false, made: null, draft: [], until: '', prefer: '', task: '', stay: false, team: null, about: null, undoing: null, job: null, folds: []});
const app = {
  ...nobody(), phase: 'load', said: '', demo: params.has('demo'), width: 320, route: {tab: 'now', rest: []}, ui: {...closed(), text: {}},
  // Pages of one origin share the browser's storage. These addresses often hold other pages too, so nothing is kept there.
  shared: location.pathname.replace(/[^/]*$/, '') !== '/' || location.hostname.endsWith('.github.io') && document.documentElement.dataset.own !== location.hostname,
};

// --- What this device keeps, under the password: the chosen project, the requests with no answer yet, and half-written texts.
// Whether a request has not reached a computer that can read it.
const left = p => p.unread || ['held', 'sending', 'unsent'].includes(p.phase);
const save = () => app.key && vault.tally(app.waiting.filter(left).length) && vault.keep(app.key, {repo: app.repo, waiting: app.waiting.map(({timer, back, filing, ...p}) => p), merging: app.merging, sent: app.sent, mine: app.mine, refused: app.refused, text: app.ui.text});

// --- The keyboard's place. A press can take its own button away: the keyboard then goes to what took its place.
const CONTROLS = 'button, a[href], input, select, textarea, summary';
const called = el => el.getAttribute('aria-label') || el.textContent;
let pressed = null;
// The control with the keyboard, its name, the parts around it up to its section, and all controls as they stand now.
function note(el, hash) {
  const around = [];
  for (let at = el.parentElement; at && at !== root && !['SECTION', 'MAIN'].includes(at.tagName); at = at.parentElement) around.push(at);
  return {el, hash, name: called(el), around, all: [...root.querySelectorAll(CONTROLS)]};
}
root.addEventListener('click', e => {
  const el = e.target.closest(CONTROLS);
  if (el && el === document.activeElement) pressed = note(el, location.hash);
}, true);
// After a drawing. On another view its heading comes first. Else: the same name, the same part (a button before a link), the
// next control, the one before.
function follow() {
  const {el, hash, name, around, all} = pressed, now = document.activeElement;
  if (now === el && el.isConnected && !el.disabled) return;
  if (now !== el && now !== document.body) { pressed = null; return; }  // the keyboard is elsewhere already
  const controls = at => [...at.querySelectorAll(CONTROLS)], was = all.indexOf(el), heading = root.querySelector('main h2');
  const next = location.hash !== hash ? [heading] : [...controls(root).filter(x => called(x) === name), ...around.filter(at => at.isConnected).flatMap(at => controls(at).sort((a, b) => (a.tagName === 'A') - (b.tagName === 'A'))),
    ...[...all.slice(was + 1), ...all.slice(0, was).reverse()].filter(x => x.isConnected), heading];
  // A browser can leave the keyboard on a button that was just switched off, for a moment: it is no place to stay.
  for (const to of next.filter(x => x && !x.disabled)) {
    to.focus({preventScroll: true});
    if (document.activeElement === to) { pressed = note(to, location.hash); return; }
  }
}

// --- Drawing.
// The line of the list of what the squads were told, for the focus.
const row = line => `[data-line=${JSON.stringify(line.key)}]`;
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
  const wide = Math.min(document.documentElement.clientWidth, 978);
  app.width = Math.round(wide - 2 * Math.min(Math.max(document.documentElement.clientWidth * .05, 16), 24));
  const ready = app.phase === 'ready' && app.state, view = ready ? ahead(app.state, app.waiting.filter(p => p.repo === app.repo)) : null;
  if (view) {
    view.asks = view.asks.filter(a => !app.answered.includes(about(a)));
    view.opened = view.asks.filter(a => merging(a));  // not a question any more: it is on GitHub's page now
    view.asks = view.asks.filter(a => !view.opened.includes(a));
    // News that the person closed is gone at once. It is back when the request did not get through.
    const closing = app.waiting.filter(p => p.repo === app.repo && ['held', 'sending', 'sent'].includes(p.phase)).map(p => p.hide);
    view.troubles = view.troubles.filter(t => !t.news || ![...app.answered, ...closing].includes(newsId(t)));
  }
  const n = view ? views.needs(view).length : 0;
  document.title = n ? `(${n}) Pulsar` : 'Pulsar';
  show(root, !view && space(), view ? views.sky(app, view, act) : views.welcome(app), view && views.tabs(app.route.tab),
    h('div', {id: 'toast', role: 'status'}, view && views.toast(app, act)),
    h('main', {class: 'in'}, view && views.stopped(view), view && views.news(view, act), view && ['now', 'stars'].includes(app.route.tab) && views.late(app, view), view && views.ending(app), view && views.notes(app, act), views.unread(app), view && views.readable(app), views.newcomers(app, act),
      view ? h('section', {key: app.route.tab, class: app.route.tab, 'aria-label': {now: 'Now', stars: 'Constellations', report: 'Report', work: 'Work'}[app.route.tab]}, views[app.route.tab](app, view, act)) : ['sign', 'code', 'password', 'lock'].includes(app.phase) ? views[app.phase](app, act) : views.wait(app, act)),
    views.foot(app, act));
  const {client, parts} = app;
  tend(root, name => parts.reduce((found, p) => found.catch(() => client.media(p.at, name)), Promise.reject(new Error('no place'))));
  if (focus) { document.querySelector(focus === 'h2' ? 'main h2' : focus)?.focus({preventScroll: focus === 'h2'}); focus = ''; }
  if (pressed) follow();
}

// --- Reading. Often while something is open, seldom otherwise, never while the page is hidden.
let clock = 0, turn = 0, fails = 0;
function next(ms) { clearTimeout(clock); if (!document.hidden && app.client) clock = setTimeout(poll, ms); }
const open = () => app.state?.asks.some(merging) || app.waiting.some(p => p.phase === 'sending' || p.phase === 'sent') || app.state?.jobs.some(j => j.thinking) || app.state?.talks.some(t => ['thinking', 'asking', 'draft'].includes(t.status));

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
      const parts = [], faults = [], unread = [], all = app.places[app.repo], taken = app.mine[app.repo] ??= all;
      // Who has the page's token can add a folder too. So a computer counts only after the person's yes; those of the first look count.
      const places = all.filter(at => taken.includes(at));
      app.newcomers = await Promise.all(all.filter(at => !places.includes(at) && !app.refused.includes(at)).map(async at => {
        const known = app.newcomers.find(x => x.at === at);
        return known ?? {at, name: await client.read(at).then(got => read(got.raw, app.repo).computer, () => '')};
      }));
      if (mine !== turn) return;
      if (!places.length) { app.state = null; app.parts = []; app.phase = 'strangers'; next(SLOW); return draw(); }
      await Promise.all(places.map(async at => {
        const was = app.parts.find(p => p.at === at);
        try { const got = await client.read(at, was?.etag); parts.push(got ? {at, etag: got.etag, state: read(got.raw, app.repo)} : was); } catch (e) {
          faults.push(e); if (was && e.kind !== 'missing' && e.kind !== 'version') parts.push(was);
          if (['plain', 'sealed', 'nosecret'].includes(e.kind)) unread.push({at, kind: e.kind, computer: e.computer});
        }
      }));
      if (mine !== turn) return;
      app.unread = unread;
      // A computer whose state no longer opens may have another secret: it then does nothing of what this device asks.
      app.waiting.filter(p => p.repo === app.repo && ['held', 'unsent'].includes(p.phase) && unread.some(u => u.kind === 'sealed' && u.at === p.at)).forEach(p => {
        clearTimeout(p.timer); Object.assign(p, {phase: 'failed', unread: true, text: UNDONE});
      });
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
  await sums();
  if (mine !== turn) return;
  pressed = null;  // what arrives by itself never moves the keyboard
  check(); draw();
}

// --- Requests. Each waits 5 seconds for an Undo, then goes to GitHub, then waits for the computer. An answer was confirmed: it goes at once.
function check() {
  const {left, over} = settle(app.state, app.waiting.filter(p => p.repo === app.repo));
  app.waiting = [...app.waiting.filter(p => p.repo !== app.repo), ...left];
  app.merging = app.merging.filter(m => Date.now() - m.at < 7 * 864e5);
  app.answered.push(...over.map(p => p.hide).filter(Boolean));
  save();
}

// The sealed file of a request, made once, and its hash, for the comparison with its result.
function sealed(p) {
  const {client} = app;
  // A computer from before the marks refuses a request with that key, so only one that says it takes it gets it.
  return p.file ? Promise.resolve(p.file) : p.filing ??= client.seal(p.at, p.body, app.parts.some(x => x.at === p.at && x.state.marks)).then(async file => {
    p.sum = await sum(file); p.file = file;
    const sent = app.sent.find(x => x.id === p.body.id);
    if (sent) sent.sum = p.sum;
    return file;
  }).finally(() => { delete p.filing; });
}
const sums = () => Promise.all(app.waiting.filter(p => !p.sum && app.client).map(p => sealed(p).catch(() => {})));  // `send` says why

// One question as it was asked: asked again, it is another one.
const about = a => `${a.id} ${a.asked} ${a.head}`;
// The same for news: other words under one name have another time.
const newsId = t => `news ${t.at} ${t.news} ${t.since}`;
// Whether the person opened this merge on GitHub just now. It is asked again after 10 minutes, or with a new commit.
const merging = a => app.merging.some(m => m.repo === app.repo && m.number === pull(a) && m.head === a.head && Date.now() - m.at < MERGE);
// Takes back what this fits and has not gone out.
function take(fits) {
  app.waiting = app.waiting.filter(p => { if (!fits(p)) return true; clearTimeout(p.timer); return false; });
}
// `at`: the computer that does it, by its place; else the one with the newest state.
// `moves`: the switches that it moves, and `to`: where. One `group` is undone together.
function ask(what, keys, label, {quiet, now, back, hide, at = app.state.at, moves, to, group} = {}) {
  const body = request(what, keys);
  take(p => ['held', 'unsent'].includes(p.phase) && p.repo === app.repo && p.at === at && slot(p.body) === slot(body));
  const p = {body, label, quiet: !!quiet, repo: app.repo, at, hide, back, phase: 'held', since: Date.now(), ...(moves && {keys: moves, to, group, asked: Date.now()})};
  app.waiting.push(p); app.sent = [...app.sent, {id: body.id}].slice(-SENT);
  sums().then(save);
  // At this computer a pause or a resume acts at once: it is undone with the same switch.
  if (quiet || now || app.client?.local && (what === 'pause' || what === 'resume')) send(p); else p.timer = setTimeout(() => send(p), HOLD);
  save(); draw();
}

// One after another: two writes at the same moment would meet on the branch.
let line = Promise.resolve();
function send(p, last) {
  clearTimeout(p.timer);
  if (p.phase === 'sending' || !app.client) return;
  p.phase = 'sending'; delete p.back;
  const {client} = app, go = async () => {
    try { await client.send(p.at, p.body.id, p.file ?? await sealed(p), last); p.phase = 'sent'; p.since = Date.now(); next(client.local ? 0 : 1500); } catch (e) {
      if (e.kind === 'token' && client === app.client) return forget(OVER);
      p.phase = 'unsent'; p.text = e.kind ?? 'github';
    }
    save(); draw();
  };
  save(); draw();
  return last || client.local ? go() : (line = line.then(go));
}
const flush = () => Promise.all(app.waiting.filter(p => p.phase === 'held').map(p => send(p, true)));

// --- Signing in and out. The token is in memory while the page is open and unlocked, and nowhere else in the clear.
const UNDONE = 'Your request was not done: the page cannot read that computer any more. Sign in again with “pulsar page”, then send it once more.';
const OVER = 'The sign-in is wrong, or it has ended. Run “pulsar page” on your computer, and scan the new code.';
let retry = null;

// From the QR code: the characters on the computer open it.
function scanned(sealed) { dropped(); Object.assign(app, {phase: 'code', sealed, said: ''}); draw('input[name=code]'); }
// A sign-in that is new here: whose it is comes first, then a password. What this device had stays until the new password is set.
async function arrive(fresh) {
  dropped();
  Object.assign(app, {phase: 'load', fresh, said: ''}); draw();
  const mine = turn;
  try { const client = await connect(fresh.token, true, fresh.secret); if (mine !== turn) return; fresh.client = client; } catch (e) {
    if (mine !== turn) return;
    if (e.kind === 'token') return refuse(OVER);
    if (e.kind === 'wide') return refuse('This token opens other private repositories too, so the page does not take it. Delete it on GitHub, and run “pulsar page” on your computer again.');
    return trouble(e, () => arrive(fresh));
  }
  if (app.shared) return begin(fresh);
  app.phase = 'password'; draw('input[name=password]');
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
  Object.assign(app, nobody());
  Object.assign(app.ui, closed(), {text: {}});
}
// The same for a new sign-in, which takes no request along: how many are left behind is said.
function dropped() { const lost = app.lost + app.waiting.filter(left).length; quiet(); app.lost = lost; }
function refuse(said = '') { quiet(); app.said = said; app.phase = vault.there() ? 'lock' : 'sign'; draw(app.phase === 'lock' ? 'input[name=password]' : 'h2'); }
function begin({client, ends}) {
  Object.assign(app, {client, ends, fresh: null, phase: 'load', said: ''}); used = Date.now();
  app.waiting.filter(p => p.phase === 'held' || p.phase === 'sending').forEach(p => { p.phase = 'held'; send(p); });
  draw(); poll();
  if (!app.demo && !client.local) release().then(v => { app.release = v; draw(); });
}
async function unlocked({key, secret}) {
  const mine = ++turn;
  Object.assign(app, {phase: 'load', said: '', key}); draw();
  try {
    const client = await connect(secret.token, false, secret.secret), was = await vault.kept(key);
    if (mine !== turn) return;
    app.waiting = (Array.isArray(was.waiting) ? was.waiting : []).filter(p => p?.body?.id && p.repo && typeof p.at === 'string' && typeof p.label === 'string');
    app.merging = Array.isArray(was.merging) ? was.merging : [];
    app.mine = Object.fromEntries(Object.entries(was.mine ?? {}).filter(([, v]) => Array.isArray(v))); app.refused = Array.isArray(was.refused) ? was.refused : [];
    app.sent = (Array.isArray(was.sent) ? was.sent : app.waiting.map(p => p.body.id)).map(x => typeof x === 'string' ? {id: x} : x);
    app.wanted = was.repo; Object.assign(app.ui.text, was.text);
    begin({...secret, client});
  } catch (e) {
    if (mine !== turn) return;
    if (e.kind === 'token') return forget(OVER);
    trouble(e, () => unlocked({key, secret}));
  }
}
function lock() {
  if (app.demo || app.client?.local || !(app.client || app.key || app.fresh || retry)) return;
  save(); flush(); refuse();
}
function forget(said = '') { vault.clear(); refuse(said); history.replaceState(null, '', location.pathname + location.search); }

// Nobody touched the page for 15 minutes: it locks. A device that slept locks when it wakes up, before it shows anything.
let used = Date.now();
const idle = () => Date.now() - used > IDLE && !!(app.client || app.key || app.fresh || retry) && !app.demo && !app.client?.local && (lock(), true);
const touch = () => { if (!idle()) used = Date.now(); };
['pointerdown', 'keydown', 'scroll', 'touchmove'].forEach(name => addEventListener(name, touch, {capture: true, passive: true}));
setInterval(idle, 5e3);

// --- What the person can do.
const act = app.act = {
  redo: to => draw(to),
  fold(name, open) { app.ui.folds = app.ui.folds.filter(x => x !== name).concat(open ? name : []); draw(); },
  start() { app.client.start(); },
  go(to) { location.hash = to; },
  retry() { app.looked = 0; app.phase = 'load'; draw(); if (app.client) poll(); else retry?.(); },
  // By hand: the address that `pulsar page` gives, or that the page copied for the app on the home screen. Never a bare token.
  sign(text) {
    text = text.trim();
    const sealed = /^https?:\/\/\S+#s=([\w-]{60,600})$/.exec(text);
    if (sealed) return scanned(sealed[1]);
    app.said = !text ? 'Paste the address first.' : /gh[a-z]_|github_pat_/.test(text) ? 'That is a token. Give it to “pulsar page” on your computer only, never to a web page.' : 'That is not a complete sign-in address.';
    draw('input[name=address]');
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
  async choose(password, again) {
    const {fresh} = app;
    if (app.busy || !fresh?.client) return;
    app.said = vault.weak(password) || (password !== again ? 'The two passwords are not the same.' : '');
    if (app.said) return draw('input[name=password]');
    app.busy = true; draw();
    app.lost = Math.max(app.lost, vault.tallied());
    const mine = turn, {token, ends} = fresh, {secret} = fresh;
    let key = null;
    try { key = await vault.make(password, {token, ends, secret}); } catch { /* this browser keeps nothing: the sign-in lasts until the page closes */ }
    if (mine !== turn) return;
    app.busy = false; app.key = key; begin(fresh);
  },
  async unlock(password) {
    if (app.busy) return;
    if (password.length < 8) { app.said = 'Your password is longer than that.'; return draw('input[name=password]'); }
    app.busy = true; app.said = ''; draw();
    const mine = turn, got = await vault.open(password);
    if (mine !== turn) return;
    app.busy = false;
    if (got.key) return unlocked(got);
    if (!got.left) return forget('Ten wrong passwords. The sign-in is deleted from this device. Run “pulsar page” on your computer.');
    app.said = `That is not the password. ${got.left === 1 ? 'One try is' : `${got.left} tries are`} left, then this device forgets the sign-in.`;
    draw('input[name=password]');
  },
  back: () => refuse(),
  lock,
  async leave() { if (vault.there() && !app.sure) { app.sure = true; return draw(); } if (app.client) await flush(); forget(); },
  opened(a, n) {
    app.merging = [...app.merging.filter(m => m.repo !== app.repo || m.number !== n), {repo: app.repo, number: n, head: a.head, title: a.title, at: Date.now()}];
    app.client.opened?.(n); save(); next(FAST);
    setTimeout(() => draw('h2'));  // after the browser has followed the link
  },
  mine(at, yes) {
    if (yes) app.mine = {...app.mine, [app.repo]: [...app.mine[app.repo], at]}; else app.refused = [...app.refused, at];
    app.newcomers = app.newcomers.filter(x => x.at !== at); save(); draw('h2'); poll();
  },
  // Each computer remembers a "not now" itself. A "later" is kept in the milestone, and writing it twice changes nothing.
  later(a, value = 'no', label = 'Not now') { app.state.computers.forEach(({at, runner}) => ask('answer', reply(a, value, runner), label, {at, hide: about(a)})); draw('h2'); },
  reopen(a) { app.merging = app.merging.filter(m => m.repo !== app.repo || m.number !== pull(a)); save(); draw('h2'); },
  repo(repo) { app.repo = repo; app.state = null; app.parts = []; app.newcomers = []; app.unread = []; app.phase = 'load'; Object.assign(app.ui, closed()); save(); draw(); poll(); },
  star(key) { act.go('stars'); paint(); const i = app.state.constellations.findIndex(c => c.key === key); document.getElementById(`star-${i}`)?.scrollIntoView({block: 'start'}); document.querySelector(`#star-${i} h3`)?.focus({preventScroll: true}); },
  undo(one) {  // one tap can be a request to each computer
    take(p => p.phase === 'held' && p.repo === one.repo && (slot(p.body) === slot(one.body) || !!one.group && p.group === one.group));
    one.back?.(); save(); draw('h2');
  },
  again(p) { p.phase = 'held'; send(p); },
  supervisorOff(m) { ask('supervisor-off', {started: m.supervisor.started}, 'Supervisor off', {at: m.at}); },
  unadvise(a) { ask('advice-back', {number: Number(a.id.slice('issue-'.length)), head: a.head}, 'Advice taken back', {at: a.advice.at}); draw('h2'); },
  write(m, text, id) { delete app.ui.text[id]; ask('write-to-watch', {text}, `To the supervisor: ${cut(text, 60)}`, {at: m.at, back: () => { app.ui.text[id] = text; }}); draw(); },
  messages(m, on, quiet) { ask('messages', {on, quiet}, `Phone messages ${on ? 'on' : 'off'}`, {at: m.at}); },
  // One hour alone is no span yet: it waits on the screen for the other one.
  quiet(m, [from, to]) {
    const whole = from && to && from !== to, none = !from && !to;
    app.ui.quiet = {...app.ui.quiet, [m.at]: whole || none ? undefined : [from, to]};
    if (whole || none) act.messages(m, true, whole ? `${from}-${to}` : ''); else draw();
  },
  closeNews(t) { ask('news-close', {news: t.news, since: t.since}, 'News closed', {at: t.at, hide: newsId(t)}); draw('h2'); },
  drop(p) { app.waiting = app.waiting.filter(x => x !== p); save(); draw('h2'); },
  seen() { app.lost = 0; draw('h2'); },

  // One computer, or all of them.
  pause(on, one) {
    app.state.computers.filter(c => !one || c.at === one.at).forEach(({at}) => ask(on ? 'pause' : 'resume', {}, (on ? 'Paused' : 'Resumed') + (one ? `: ${one.name}` : ''), {at}));
  },
  answer(a, value, label) {
    app.ui.write = app.ui.pick = null; delete app.ui.text[a.id];
    ask('answer', reply(a, value, app.state.computers.find(c => c.at === a.at)?.runner ?? ''), `Your answer: ${cut(label, 60)}`, {at: a.at, now: true, hide: about(a)});
    draw('h2');
  },
  set: (c, a, key, value, label) => ask('set', {constellation: c.id, agent: a ? a.id : null, key, value}, label, {at: c.at}),
  moveTask: (c, t, line) => ask('task-line', {number: t.number, mark: line.mark}, `#${t.number} goes to ${cap(line.id)}`, {at: c.at}),
  // The switch at the top of a card: a timer starts or stops, and by hand a run does. Off also ends what runs, after its session.
  flip(c, on) {
    const label = `${proper(c.id)}: ${on ? 'on' : 'off'}`, more = {at: c.at, moves: [switchKey('top', c)], to: on, group: `${c.key} ${Date.now()}`};
    const all = copiesOf(c), stopping = all.filter(x => x.running.stops === 'session' || x.running.stops === 'round' && on), goes = all.filter(x => !['session', 'now'].includes(x.running.stops));
    if (!c.by_hand && c.on !== on) ask('set', {constellation: c.id, agent: null, key: 'on', value: on}, label, more);
    if (on) {
      if (stopping.length) stopping.forEach(x => c.copies.length ? act.copyGoesOn(c, x, more) : act.goOn(c, more));
      else if (c.by_hand) ask('run-once', {constellation: c.id}, label, more);
    } else if (c.copies.length) goes.forEach(x => ask('copy-stop', {constellation: x.id, started: x.running.run, undo: false}, label, more));
    else if (goes.length) ask('stop', {constellation: c.id}, label, more);
    draw();
  },
  // A tap on a switch in the middle. What did not go out is dropped. For what is on its way, the opposite goes out.
  takeBack(c, kind) {
    const pend = pendingSwitch(app.waiting.filter(p => p.repo === app.repo), switchKey(kind, c));
    if (!pend) return;
    const gone = pend.requests.filter(p => ['held', 'unsent'].includes(p.phase)), sent = pend.requests.filter(p => !gone.includes(p));
    take(p => gone.includes(p));
    for (const p of sent) {
      const {do: what, ...keys} = opposite(p.body), moves = p.keys;
      p.keys = [];  // it moves no switch any more: the one that takes it back does
      ask(what, keys, `${proper(c.id)}: taken back`, {at: c.at, moves, to: !pend.to, now: true});
    }
    save(); draw();
  },
  restless(c) {
    const until = new Date(app.ui.until).toISOString(); app.ui.rest = null;
    const can = app.state.computers.find(m => m.at === c.at)?.can, task = can && takable(app.state.tasks).some(t => String(t.number) === app.ui.task) ? Number(app.ui.task) : 0;
    const how = {at: c.at, moves: [switchKey('restless', c), switchKey('top', c)], to: true}, prefer = Number(app.ui.prefer) || app.ui.prefer || null;
    if (task) ask('restless-task', {constellation: c.id, task, until}, `${proper(c.id)} starts on #${task}`, how);
    else ask(can && app.ui.stay ? 'restless-stay' : 'restless', {constellation: c.id, until, prefer}, `${proper(c.id)} is restless until ${moment(until)}`, how);
  },
  team(m, agents, task) {
    const until = new Date(app.ui.until).toISOString(); app.ui.team = null;
    ask('team', {agents, task, until}, `A team starts on #${task}`, {at: m.at});
  },
  stopTeam: t => ask('copy-stop', {constellation: t.id, started: t.running.run, undo: false}, `${proper(t.id)} stops after this session`, {at: t.at}),
  // One more like the first: its end and what goes first. A run with no end gets the one that the form proposes.
  another(c) {
    const all = copiesOf(c), end = Date.parse(all[0].running.restless_until), until = new Date(end > Date.now() ? end : morning()).toISOString();
    ask('another', {constellation: c.id, until, prefer: preferred(all[0].running.prefer, app.state.milestones), after: all.map(x => x.running.run).sort().at(-1)}, `One more ${proper(c.id)} starts`, {at: c.at});
  },
  fewer(c) { const newest = copiesOf(c).filter(x => !['session', 'now'].includes(x.running.stops)).at(-1); if (newest) act.stopCopy(c, newest); },
  stopCopy: (c, x) => ask('copy-stop', {constellation: x.id, started: x.running.run, undo: false}, `${proper(c.id)} ${x.letter} stops after this session`, {at: c.at}),
  copyGoesOn(c, x, more) {
    const ours = p => p.repo === app.repo && p.at === c.at && p.body.do === 'copy-stop' && p.body.constellation === x.id && !p.body.undo;
    const unsent = app.waiting.some(p => ours(p) && ['held', 'unsent'].includes(p.phase));
    take(p => ours(p) && ['held', 'unsent'].includes(p.phase));
    if (unsent) { save(); draw(); }
    else ask('copy-stop', {constellation: x.id, started: x.running.run, undo: true}, `${proper(c.id)} ${x.letter}: undo the stop`, {at: c.at, now: true, ...more});
  },
  // The constellations are edited as a draft: nothing goes out before "Save". Each entry is a request that waits.
  draft(at, what, keys, label) {
    const body = {do: what, ...keys}, gone = what === 'constellation-remove';
    app.ui.draft = [...app.ui.draft.filter(d => d.at !== at || (gone ? d.body.constellation !== keys.constellation : slot(d.body) !== slot(body))), {at, what, keys, label, body, phase: 'held'}];
  },
  undraft(at, id) { app.ui.draft = app.ui.draft.filter(d => d.at !== at || d.body.constellation !== id); draw(); },
  saveAll() { const all = app.ui.draft; app.ui.draft = []; all.forEach(d => ask(d.what, d.keys, d.label, {at: d.at})); act.go('stars'); },
  leaveAll() { app.ui.draft = []; act.go('stars'); },
  make(m) { const id = named(m.name); app.ui.made = null; act.draft(m.at, 'constellation-add', {constellation: id, does: '', agents: m.agents, schedule: m.days === 'hand' ? '' : timer(m.days, m.time)}, `${proper(id)} is new`); act.go('stars/edit'); },
  change(c) { const when = schedule(c.schedule); app.ui.made = {of: c.key, at: c.at, name: c.id, agents: c.agents.map(a => a.id), days: c.by_hand ? 'hand' : when ? when.days : 'own', time: when?.time ?? '22:00'}; act.go('stars/new'); },
  fresh() { app.ui.made = null; act.go('stars/new'); },
  // What differs goes in the draft: the agents, the time, or both.
  keep(c, m) {
    const time = m.days === 'hand' ? '' : timer(m.days, m.time), when = schedule(c.schedule);
    app.ui.made = null;
    if (m.agents.join() !== c.agents.map(a => a.id).join()) act.draft(c.at, 'constellation-agents', {constellation: c.id, agents: m.agents}, `${proper(c.id)}: its agents`);
    if (m.days !== 'own' && time !== (c.by_hand ? '' : when ? timer(when.days, when.time) : c.schedule)) act.draft(c.at, 'set', {constellation: c.id, agent: null, key: 'schedule', value: time}, `${proper(c.id)}: its time`);
    act.go('stars/edit');
  },
  reset(c) { app.ui.made = null; act.draft(c.at, 'constellation-agents', {constellation: c.id, agents: []}, `${proper(c.id)}: the project’s own agents`); act.go('stars/edit'); },
  remove(c) { act.draft(c.at, 'constellation-remove', {constellation: c.id}, `${proper(c.id)} is removed`); draw(); },
  bring(m, id) { act.draft(m.at, 'constellation-back', {constellation: id}, `${proper(id)} comes back`); draw(); },
  stopRound: c => ask('stop-round', {constellation: c.id}, `${proper(c.id)} ends after this round`, {at: c.at, moves: [switchKey('restless', c)], to: false}),
  goOnRestless(c) { act.goOn(c, {moves: [switchKey('restless', c)], to: true}); },
  // A stop that did not go out is only dropped. The computer hears of the others at once: its run can end at any moment.
  goOn(c, more) {
    const ours = p => p.repo === app.repo && p.at === c.at && slot(p.body) === slot({do: 'stop', constellation: c.id});
    take(p => ours(p) && ['held', 'unsent'].includes(p.phase));
    if (app.state.constellations.find(x => x.key === c.key)?.running?.stops || app.waiting.some(ours)) ask('stop-undo', {constellation: c.id}, `${proper(c.id)}: undo the stop`, {at: c.at, now: true, ...more});
    else { save(); draw(); }
  },
  move(order) { app.ui.order = order; app.ui.sure = false; draw(); },
  sure(yes) { app.ui.sure = yes; draw('.save button'); },
  stay() { app.ui.order = null; app.ui.sure = false; draw(); },
  rank(order) { app.ui.order = null; app.ui.sure = false; ask('rank', {order}, 'The new order', {now: true}); },
  close(m) { ask('milestone-close', {number: m.number}, `${cut(m.short, 40)}: closed`); act.go('work'); },
  due: (m, due) => ask('milestone-due', {number: m.number, due}, `Due ${date(due)}`),
  way: (m, {branch, next, ask: when}) => { ask('milestone-way', {number: m.number, branch, next, ask: when}, `${cut(m.short, 40)}: its branch`); draw(); },
  // About a result. For a video, the question keeps the moment that was on the screen.
  wonder(item, from) {
    const video = from.closest('article').querySelector('video'), at = video && video.currentTime > .05 ? Math.round(video.currentTime * 10) / 10 : null;
    video?.pause();
    app.ui.undoing = null; app.ui.about = {id: item.id, at}; draw('#answer');
  },
  about(item, text, id) {
    const about = app.ui.about; app.ui.about = null; delete app.ui.text[id];
    ask('ask-about', {item: item.id, text, at: about.at}, `Your question: ${cut(text, 60)}`, {at: item.at, back: () => { app.ui.about = about; app.ui.text[id] = text; }});
  },
  undoing(item) { app.ui.about = null; app.ui.undoing = item.id; draw('#answer'); },
  undoChange(item, reason, id) {
    app.ui.undoing = null; delete app.ui.text[id];
    ask('take-back', {number: item.number, reason}, `Take back #${item.number}`, {at: item.at, back: () => { app.ui.undoing = item.id; app.ui.text[id] = reason; }});
    draw('h2');
  },
  lifting(line) { app.ui.lifting = line.key; draw(); },
  keepLine(line) { app.ui.lifting = null; draw(`${row(line)} button`); },
  takeLine(line) {
    app.ui.lifting = null;
    ask('line-back', {line: line.id}, `Take back: ${cut(line.text, 60)}`, {at: line.at, back: () => { app.ui.lifting = line.key; }});
    draw(row(line));  // its buttons are gone
  },
  stopJob(j) { app.ui.job = null; ask('job-stop', {job: j.id}, `Stop ${cut(j.name, 60)}`, {at: j.at, now: true}); draw('h2'); },
  askJob(j, text, id) { app.ui.job = null; delete app.ui.text[id]; ask('job-ask', {job: j.id, text}, `Your question: ${cut(text, 60)}`, {at: j.at, quiet: true}); draw('h2'); },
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
  app.ui.write = app.ui.pick = app.ui.closing = app.ui.date = null; app.ui.folds = [];  // a list is closed when the person comes back, so it makes no rows
  if (location.hash.includes('/')) scrollTo(0, 0); draw(location.hash.includes('/') ? 'h2' : '');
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
else if (window.pulsarLocal) { app.wanted = window.pulsarLocal.wanted; begin({client: window.pulsarLocal}); }
else if (came) scanned(came); else { refuse(); counts().then(n => { app.counts = n; draw(); }); }
