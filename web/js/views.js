// Each screen, as a function of the state. `act` holds what the person can do.
import {h, safe} from './dom.js';
import {chart} from './chart.js';
import {there} from './vault.js';
import {map, mark, star, thinking, trace} from './sky.js';
import {STATE_REPO, TOKENS} from './github.js';
import {ago, cap, cut, date, DAYS, daysLeft, dayname, goodDate, headline, hours, isOld, moment, place, pull, schedule, second, short, SOON, timer} from './logic.js';

const out = {target: '_blank', rel: 'noopener noreferrer'};
const link = (url, text, more) => safe(url) && h('a', {href: url, ...out, ...more}, text);
const number = x => link(x.url, `#${x.number}`) || `#${x.number}`;
const head = text => h('h2', {tabindex: -1}, text);
const dim = (...kids) => h('p', {class: 'dim'}, kids);
const live = text => h('span', {class: 'live'}, text);
const acts = (...kids) => h('div', {class: 'act'}, kids);
const press = (text, onclick, cls, more) => h('button', {type: 'button', class: cls, onclick, ...more}, text);

function select(list, now, change, more) {
  if (now && !list.some(x => x[0] === now)) list = [...list, [now, now]];
  return h('select', {value: now, onchange: e => change(e.target.value), ...more}, list.map(([id, name]) => h('option', {key: id, value: id}, name)));
}
// A screen or a part of it with nothing to show, and why.
const empty = (title, why) => h('div', {class: 'one', key: 'none'}, head(title), why && dim(why));

// What a person writes stays under its `id` until it is sent.
const field = (app, id, label, rows, more) => h('textarea', {id: 'answer', rows, maxlength: 4000, 'aria-label': label, placeholder: label, value: app.ui.text[id] ?? '',
  oninput: e => { app.ui.text[id] = e.target.value; app.act.redo(); }, ...more});
const written = (text, send) => { if (text?.trim()) send(text.trim()); else document.getElementById('answer')?.focus(); };

// --- The sky on top.
export function sky(app, view, act) {
  const top = [mark(), app.repos.length > 1
    ? h('span', {class: 'which'}, select(app.repos.map(r => [r, app.repos.filter(x => short(x) === short(r)).length > 1 ? r : short(r)]), app.repo, act.repo, {'aria-label': 'Project'}))
    : h('b', null, short(app.repo)), press(view.paused ? 'Resume' : 'Pause', () => act.pause(!view.paused))];
  const n = needs(view).length;
  const title = view.paused ? 'Paused' : !n && wrong(app, view) ? 'Something went wrong' : headline(n);
  const old = isOld(view.written);
  return h('header', {class: 'sky'}, h('div', {class: 'in'},
    h('div', {class: 'top'}, top),
    h('h1', null, title),
    view.paused && dim('Nothing starts until you resume.'),
    app.trouble && h('p', {class: 'old'}, `${app.trouble === 'missing' ? 'The token cannot see this project now' : TITLES[app.trouble] ?? TITLES.github}. You see what was known ${ago(view.written)}.`),
    old && !app.trouble && h('p', {class: 'old'}, `Last seen ${ago(view.written)}. ${view.computer ? `The computer ${view.computer}` : 'Your computer'} may be off.`),
    app.route.tab === 'now' && view.constellations.length > 0 && trace(view.constellations, app.width, act.star)));
}
// Before there is a project to show: what pulsar is, and the pulsar.
export const welcome = app => h('header', {class: 'hello', key: 'hello'}, h('div', {class: 'in'}, star(), h('p', {class: 'name'}, 'Pulsar'),
  h('h1', null, TITLES[stage(app)] ?? TITLES.github), ['sign', 'lock'].includes(app.phase) && dim('Coding agents that plan, build and review. Nothing reaches main without you.')));
const stage = app => app.phase === 'trouble' ? app.trouble : app.phase;
const PITCH = 'Your agents work 24/7. You stay in control.';
const TITLES = {sign: PITCH, lock: PITCH, code: 'Almost there', password: 'One last step', load: 'One moment', empty: 'No project yet', offline: 'No connection', missing: `No ${STATE_REPO} yet`, limit: 'GitHub asks us to wait',
  version: 'This page is out of step', github: 'GitHub does not answer', framed: 'Open this page alone'};

export const tabs = tab => h('nav', {'aria-label': 'Views'}, h('div', {class: 'in'},
  [['now', 'Now'], ['stars', 'Constellations'], ['report', 'Report'], ['work', 'Work']].map(([id, name]) => h('a', {href: `#${id}`, 'aria-current': id === tab && 'page'}, name))));

// --- Requests that went wrong. Each stays until the person has seen it.
const lost = app => app.waiting.filter(p => p.repo === app.repo && ['silent', 'unsent', 'failed'].includes(p.phase));
const wrong = (app, view) => view.troubles.length + lost(app).length > 0;
export const notes = (app, act) => lost(app).map(p =>
  h('div', {class: 'note', key: p.body.id, role: 'alert'},
    h('p', null, h('b', null, cut(p.label, 80)), h('br'), p.phase === 'silent' ? 'The computer did not answer. It may be off. Your request waits there for 24 hours.'
      : p.phase === 'unsent' ? NOT_SENT[p.text] ?? NOT_SENT.github : p.text || 'This did not work.'),
    acts(p.phase !== 'failed' && press('Send again', () => act.again(p)), press(p.phase === 'unsent' ? 'Drop it' : 'Close', () => act.drop(p)))));
// What stopped, and why. It stays until it works again: there is nothing to close.
export const stopped = view => view.troubles.length > 0 && h('div', {class: 'note', key: 'stopped', role: 'alert'},
  h('p', null, h('b', null, view.troubles.length === 1 ? 'Something needs a look' : `${view.troubles.length} things need a look`)),
  view.troubles.map(t => h('p', {key: `${t.at} ${t.text}`}, view.computers.length > 1 && `${t.computer}: `, t.text.trim().replace(/[^.!?]$/, '$&.'), t.since && h('span', {class: 'dim'}, ` First seen ${ago(t.since)}.`))));
const NOT_SENT = {offline: 'Not sent: no connection. It goes out when the connection is back.', readonly: 'Not sent: the token may read but not write. Make a new one.', limit: 'Not sent: GitHub asks us to wait. It goes out after that.', github: 'Not sent: GitHub did not take it.'};

// --- Questions. A tap selects a choice, and Confirm sends it. A text is possible too.
export function needs(view) {
  const waits = view.talks.filter(t => t.status === 'asking' || t.status === 'draft').map(t => ({id: `talk ${t.id}`, talk: t, kind: 'talk', why: cut(t.wish, 120),
    title: t.status === 'draft' ? 'A milestone is ready for your yes' : 'The planner has a question'}));
  return [...view.asks, ...waits];
}

// What an agent shows. media.js fills in the files when they come into view.
const LOST = h('p', {class: 'lost'}, 'This one did not load. It may be too old.');
const file = (tag, name, more) => h('div', {class: 'med', key: name}, h(tag, {'data-file': name, key: name, ...more}), LOST);
export function media(m) {
  if (!m) return null;
  if (m.kind === 'chart') return h('div', {class: 'cw'}, chart(m.chart, m.alt));
  if (m.kind === 'video') return file('video', m.file, {'aria-label': m.alt, muted: true, loop: true, playsinline: true, controls: true, preload: 'auto'});
  if (m.kind === 'image') return file('img', m.file, {alt: m.alt});
  return h('div', {class: 'ba'}, [['Before', m.before], ['After', m.after]].map(([name, f]) => h('figure', null, h('figcaption', null, name), file('img', f, {alt: `${name}: ${m.alt}`}))));
}

// The two answers of a yes or no. The agent's words may stand on a button only if they say the same as the button does.
const two = a => [['Yes', 'yes', /^yes\b/i], ['No', 'no', /^no\b/i]].map(([name, value, fits], k) => {
  const o = a.options[k];
  return {text: o && fits.test(o.text) ? o.text : name, effect: o?.effect ?? '', value, best: a.best === k};
});
const choice = o => [h('span', null, h('strong', null, o.text), o.best && h('i', null, 'Recommended')), o.effect && h('em', null, o.effect)];

const asked = (a, note) => [h('h2', {tabindex: -1, class: a.title.length > 110 && 'long'}, a.title), note,
  a.context?.length ? h('div', {class: 'ctx'}, a.context.map(x => h('p', null, x))) : a.why && dim(a.why), media(a.media)];

// A merge into the default branch. The page cannot do it: the person does it on GitHub. The address is made here, from the project and the number, never from the data.
const opened = (app, a) => app.merging.find(m => m.repo === app.repo && m.number === pull(a) && m.head === a.head);
function merge(app, a, act, more) {
  const n = pull(a), url = n && safe(`https://github.com/${app.repo}/pull/${n}`), waits = opened(app, a);
  const go = (cls, ...kids) => h('a', {key: 'ok', class: cls, onclick: () => act.opened(a, n), ...(app.demo ? {href: '#now'} : {href: url, ...out})}, kids);
  return h('article', {class: 'one', key: a.id},
    asked(a, waits && h('p', {class: 'live', role: 'status'}, 'Waiting for your merge')),
    url && h('div', {class: 'pick'}, go('', choice({text: waits ? 'Open it again' : 'OK', effect: a.options[0]?.effect, best: a.best === 0})),
      press(choice({text: 'Not now', effect: a.options[1]?.effect, best: a.best === 1}), () => act.later(a))),
    dim('It opens on GitHub. You merge it there, not here.'),
    more);
}

function card(app, a, id, send, more) {
  const {ui} = app, texts = a.kind === 'text', writing = texts || ui.write === id, redo = app.act.redo;
  const typed = ui.text[id] ?? (texts ? a.options[a.best ?? 0]?.text ?? '' : '');
  const picks = a.kind === 'yes-no' ? two(a) : a.options.map((o, k) => ({...o, value: o.text, best: k === a.best}));
  const mine = picks.find(o => ui.pick?.id === id && ui.pick.value === o.value);
  return h('article', {class: 'one', key: id},
    asked(a),
    writing ? [field(app, id, 'Your answer', 3, {value: typed}), acts(press('Send', () => written(typed, v => send(v, v)), 'go'))]
      : [h('div', {class: 'pick'}, picks.map(o => press(choice(o),
        () => { ui.pick = o === mine ? null : {id, value: o.value}; redo(); }, null, {'aria-pressed': String(o === mine)}))),
      acts(press('Confirm', () => mine && send(mine.value, mine.text), 'go', {disabled: !mine}))],
    h('p', {class: 'links'}, link(a.url, 'Read all of it'), !texts && press(writing ? 'Back to the choices' : 'Write instead', () => { ui.write = writing ? null : id; ui.pick = null; redo('#answer'); }, 'txt')),
    more);
}

export function now(app, view, act) {
  // What the person merged is told once, when the computer has seen it.
  const over = app.merging.filter(m => m.repo === app.repo && !view.asks.some(a => pull(a) === m.number) && view.merged.some(x => x.number === m.number));
  const list = [...over.map(m => ({id: `over ${m.number}`, kind: 'over', m})), ...needs(view)], {ui} = app;
  if (!list.length) return wrong(app, view) ? empty('No question waits for you.') : empty('You are done.', view.paused ? 'The agents wait for you to resume.' : 'The agents go on alone.');
  ui.cur = Math.min(Math.max(ui.cur, 0), list.length - 1);
  const a = list[ui.cur];
  const dots = list.length > 1 && h('div', {class: 'dots'}, list.map((x, k) =>
    h('button', {type: 'button', 'aria-label': `Question ${k + 1} of ${list.length}`, 'aria-current': k === ui.cur && 'true', onclick: () => { ui.cur = k; ui.write = ui.pick = null; act.redo(); }})));
  if (a.kind === 'talk') return h('article', {class: 'one', key: a.id}, head(a.title), dim(a.why),
    acts(press(a.talk.status === 'draft' ? 'Look at it' : 'Answer', () => act.go(`work/talk/${a.talk.id}`), 'go')), dots);
  if (a.kind === 'over') return h('article', {class: 'one', key: a.id}, head('Merged'), dim(a.m.title), acts(press('Close', () => act.merged(a.m), 'go')), dots);
  if (a.kind === 'merge' || a.id.startsWith('merge')) return merge(app, a, act, dots);
  return card(app, a, a.id, (value, label) => act.answer(a, value, label), dots);
}

// --- Constellations.
export const stars = (app, view, act) => view.constellations.length
  ? view.computers.map(m => [view.computers.length > 1 && computer(view, act, m), view.constellations.map((c, i) => c.at === m.at && constellation(app, view, act, c, i))])
  : empty('No constellations yet.', 'Set one up on your computer. It shows here.');

// With several computers, each has its own agents and its own switches.
const computer = (view, act, m) => h('header', {class: 'pc', key: `pc ${m.at}`}, h('div', null, h('h2', null, m.name),
  h('small', null, isOld(m.written) ? `Last seen ${ago(m.written)}. It may be off.` : m.paused ? 'Paused. Nothing starts here.' : 'Its own agents')),
press(m.paused ? 'Resume' : 'Pause', () => act.pause(!m.paused, m), null, {'aria-label': `${m.paused ? 'Resume' : 'Pause'} ${m.name}`}));

function constellation(app, view, act, c, ci) {
  const {agents, paused} = view.computers.find(m => m.at === c.at);
  const {ui} = app, name = cap(c.id), r = c.running, when = schedule(c.schedule), agent = ui.agent?.[0] === c.key && c.agents.find(a => a.id === ui.agent[1]);
  const kit = a => agents.find(x => x.id === a.harness);
  const model = a => kit(a)?.models.find(m => m.id === a.model)?.name ?? a.model;
  const time = when ? `${dayname(when.days)} at ${when.time}${place(c.timezone)}` : c.next ? `Next: ${moment(c.next)}` : c.schedule ? 'At its own times' : 'No time set';
  const turns = c.to != null, soon = c.soon || turns && `Turns ${c.to ? 'on' : 'off'} when your computer has it` || r?.stopping && 'Stops after this session' || r?.restless_until && `Restless until ${moment(r.restless_until)}`;
  const say = soon ? live(soon) : c.by_hand ? 'Starts by hand only' : c.on ? time : when ? `Off. Its time is ${time[0].toLowerCase()}${time.slice(1)}` : 'Off';
  const task = /\/(\d+)$/.exec(r?.url)?.[1], busy = c.soon || r, rests = ui.rest === c.key && !busy && !paused, edits = ui.time === c.key && !c.by_hand;
  return h('article', {class: r ? 'map now' : c.on || c.by_hand ? 'map' : 'map off', key: c.key, id: `star-${ci}`},
    h('header', null, h('div', null, h('h3', {tabindex: -1}, name), h('small', null, c.does)),
      !c.by_hand && h('button', {type: 'button', class: 'sw', role: 'switch', 'aria-checked': String(c.on), 'aria-busy': String(turns), 'aria-label': `${name} timer`, onclick: () => act.set(c, null, 'on', !(c.to ?? c.on), `${name}: ${c.to ?? c.on ? 'off' : 'on'}`)})),
    map(c, ci, app.width, a => [model(a), a.effort].filter(Boolean).join(', '), agent?.id, id => { ui.agent = agent?.id === id ? null : [c.key, id]; act.redo(); }),
    h('div', {class: 'low'}, r && h('p', {class: 'job'}, h('b', null, cap(r.agent)), ' ', r.does ? r.does[0].toLowerCase() + r.does.slice(1).replace(/\.$/, '') : 'is at work', '. ', link(r.url, task && !r.does.includes(`#${task}`) ? `#${task}` : 'See it')),
    h('p', {class: 'when'}, say),
    agent && panel(agents, act, c, agent, kit(agent)),
    rests && h('div', {class: 'pan'}, h('b', null, 'Work without a pause for'),
      h('div', {class: 'chips'}, [2, 8, 24, 72].map(n => press(hours(n), () => { ui.hours = n; act.redo(); }, null, {'aria-pressed': String(ui.hours === n)}))),
      h('label', null, 'Work first on', select([['', 'The usual order'], ...view.milestones.map(m => [String(m.number), m.short])], ui.prefer, v => { ui.prefer = v; })),
      acts(press('Start restless run', () => act.restless(c), 'hot'), press('Cancel', () => { ui.rest = null; act.redo(); })),
      h('small', null, 'It uses your plan until the time is over.')),
    acts(
      r && !r.stopping && press('Stop after this session', () => act.stop(c)),
      !busy && !rests && !paused && [c.loop.length > 0 && press('Restless', () => { ui.rest = c.key; act.redo(); }), press('Run once', () => act.once(c))],
      !c.by_hand && !r?.restless_until && press('Set time', () => { ui.time = edits ? null : c.key; act.redo(); }, null, {'aria-expanded': String(edits)})),
    edits && times(act, c, when, name)));
}

function times(act, c, when, name) {
  const days = when?.days ?? '', time = when?.time ?? '';
  const save = (d, t) => t && act.set(c, null, 'schedule', timer(d, t), `${name}: ${dayname(d).toLowerCase()} at ${t}`);
  const list = DAYS.some(d => d[0] === days) ? DAYS : [...DAYS, [days, dayname(days)]];
  return h('div', {class: 'pan'}, h('div', {class: 'two'},
    h('label', null, 'Time', h('input', {type: 'time', value: time, onchange: e => save(days, e.target.value)})),
    h('label', null, 'Days', select(list, days, d => save(d, time || '22:00')))));
}

function panel(agents, act, c, a, kit) {
  const set = (key, value) => act.set(c, a, key, value, `${cap(a.id)} changed in ${cap(c.id)}`);
  const ready = agents.filter(x => x.ready), pair = l => l.map(x => [x, cap(x).replaceAll('-', ' ')]);
  const count = (key, min, max) => h('input', {type: 'number', inputmode: 'numeric', min: Math.min(min, a[key]), max: Math.max(max, a[key]), value: a[key],
    onchange: e => { if (e.target.checkValidity() && e.target.value) set(key, Number(e.target.value)); else e.target.value = a[key]; }});
  return h('div', {class: 'pan', key: a.id}, h('b', null, `${cap(a.id)} in ${cap(c.id)}`),
    kit && !kit.ready && h('p', {class: 'bad'}, `${kit.name} is not ready. ${kit.why_not}`),
    h('div', {class: 'two'},
      ready.length > 1 && h('label', null, 'Coding agent', select([...ready, ...(kit && !kit.ready ? [kit] : [])].map(x => [x.id, x.name]), a.harness, v => set('harness', v))),
      kit?.models.length > 0 && h('label', null, 'Model', select(kit.models.map(m => [m.id, m.name]), a.model, v => set('model', v))),
      kit?.efforts.length > 0 && h('label', null, 'Effort', select(pair(kit.efforts), a.effort, v => set('effort', v))),
      a.methods.length > 1 && h('label', null, 'Method', select(pair(a.methods), a.method, v => set('method', v))),
      h('label', null, 'Limit in minutes', count('max_minutes', 10, 480)),
      h('label', null, 'Tasks each time', count('max_tasks', 1, 20))),
    h('small', null, 'For this constellation only, from the next session.'));
}

// Which computer, when there are several.
const on = (view, x) => view.computers.length > 1 && x.computer ? ` on ${x.computer}` : '';

// --- Report: what each constellation did in the last day.
const ENDS = {merged: 'Merged', 'in-review': 'In review', waits: 'Waits for you', 'in-progress': 'In progress', stopped: 'Stopped'};
export function report(app, view, act) {
  const quiet = view.constellations.filter(c => !view.report.some(p => p.constellation === c.id && p.at === c.at));
  return [h('h2', {class: 'rh', tabindex: -1, key: 'rh'}, 'Last 24 hours'),
    view.report.map(p => [h('section', {class: 'proc', key: `p ${p.at} ${p.constellation}`}, h('h3', null, cap(p.constellation), on(view, p)), dim(p.line)), p.items.map(i => result(app, act, i))]),
    quiet.length > 0 && h('section', {class: 'proc', key: 'quiet'}, h('h3', null, view.report.length ? 'Other constellations' : 'All constellations'), dim('They did not run.')),
    !view.report.length && !quiet.length && h('p', {class: 'dim proc', key: 'none'}, 'Nothing ran.')];
}

function result(app, act, i) {
  const {ui} = app, id = `about ${i.id}`, open = ui.about?.id === i.id && ui.about;
  return h('article', {class: 'res', key: i.id},
    h('div', null, h('h3', null, i.title), h('p', null, i.text), h('small', null, ENDS[i.state] ?? cap(i.state), i.number > 0 && [', ', number(i)])),
    media(i.media),
    i.say.length > 0 && h('div', {class: 'say'}, i.say.map(s => h('p', {class: s.who === 'person' ? 'me' : 'it'}, s.text)), i.say.at(-1).who === 'person' && h('small', null, 'The agent answers at its next session.')),
    open ? [field(app, id, 'Your question', 2, open.at != null && {placeholder: `What about this moment, at ${second(open.at)}?`}),
      acts(press('Send', () => written(ui.text[id], v => act.about(i, v, id)), 'go'), press('Cancel', () => { ui.about = null; act.redo(); }))]
      : h('div', null, press('Ask about it', e => act.wonder(i, e.target), 'txt', {'aria-label': `Ask about it: ${i.title}`})));
}

// --- Work: the milestones first, the rest folded under them.
const bar = m => h('span', {class: 'bar'}, h('i', {'width%': m.total ? Math.min(100, m.done / m.total * 100) : 0}));
const far = m => m.total ? `${m.done} of ${m.total} tasks done` : 'Not started';
const back = (to, text) => h('p', {class: 'back'}, h('a', {href: `#${to}`}, text));

export function work(app, view, act) {
  const [what, id] = app.route.rest, m = view.milestones.find(x => String(x.number) === what);
  if (what === 'talk') { const t = view.talks.find(x => x.id === id); if (t) return talk(app, act, t); }
  if (what === 'new' || (m && id === 'change')) return wish(app, act, m);
  if (m) return milestone(view, act, m);
  return [
    h('div', {class: 'hd', key: 'hd'}, head('Milestones'), press('New', () => act.go('work/new'), 'go')),
    view.talks.filter(t => t.status !== 'done').map(t => h('button', {type: 'button', class: 'mrow', key: t.id, onclick: () => act.go(`work/talk/${t.id}`)}, h('b', null, cut(t.wish || 'Interview', 90)),
      live({asking: 'The planner has a question', draft: 'The draft waits for your yes', failed: 'The interview stopped'}[t.status] ?? 'The planner thinks'))),
    view.milestones.map(x => h('button', {type: 'button', class: 'mrow', key: `m${x.number}`, onclick: () => act.go(`work/${x.number}`)}, h('b', null, x.short), x.plain && h('span', null, x.plain), bar(x),
      h('small', null, far(x), date(x.due) && `, due ${date(x.due)}`))),
    !view.milestones.length && h('p', {class: 'dim', key: 'no'}, 'No milestones yet. Make one with the planner.'),
    lists(view)];
}

function milestone(view, act, m) {
  const open = view.talks.find(t => t.about === String(m.number) && t.status !== 'done');
  return h('div', {class: 'mile', key: `m${m.number}`}, back('work', 'All milestones'), head(m.short), h('p', null, m.plain),
    h('div', {class: 'far'}, bar(m), h('small', null, far(m))),
    m.done_when.length > 0 && [h('h3', null, 'Done when'), h('ul', null, m.done_when.map(x => h('li', null, x)))],
    h('label', {class: 'due'}, 'Due', h('input', {type: 'date', value: m.due, onchange: e => { if (goodDate(e.target.value)) act.due(m, e.target.value); }})),
    acts(press(open ? 'Go on with the planner' : 'Change with the planner', () => act.go(open ? `work/talk/${open.id}` : `work/${m.number}/change`)), link(m.url, 'Open on GitHub', {class: 'btn'})));
}

const WORDS = {'ready-for-agent': 'Waits for an agent', 'in-progress': 'An agent works on it', 'in-review': 'In review', 'changes-requested': 'Goes back for changes', 'ready-for-human': 'Waits for you', blocked: 'Blocked by another task'};
const line = (title, small, side, cls) => h('div', {class: 'row'}, h('div', null, h('b', null, title), small && h('small', null, small)), h('span', {class: cls}, side));
const fold = (name, items, none) => h('details', {key: name}, h('summary', null, name), items.length ? items : dim(none));

function lists(view) {
  const cost = r => r.cost ? `$${r.cost.toFixed(2)}` : '';
  return h('div', {class: 'rest', key: 'rest'},
    fold('Tasks in progress', view.tasks.map(t => line(t.title, (WORDS[t.state] ?? cap(t.state).replaceAll('-', ' ')) + (t.by && t.by !== view.computers[0].name || view.computers.length > 1 && t.by ? `: ${t.by}` : ''), number(t), 'tag')), 'No task is in progress.'),
    fold('Merged', view.merged.map(t => line(t.title, moment(t.when), number(t), 'tag')), 'Nothing merged yet.'),
    fold('Runs', [...view.runs.map(r => [
      line(cap(r.constellation) + on(view, r), [moment(r.started), r.line].filter(Boolean).join('. '), r.outcome === 'running' ? 'At work' : r.outcome === 'ok' ? cost(r) || 'OK' : cap(r.outcome), r.outcome === 'ok' ? 'tag' : 'tag w'),
      r.sessions.length > 0 && h('details', null, h('summary', null, 'What each agent did'), r.sessions.map(s => line(cap(s.agent), s.line, cost(s), 'tag')))]),
      view.runs.length > 0 && dim('Costs are at list price. They are not a bill.')].filter(Boolean), 'No runs yet.'));
}

// --- The interview for a milestone.
function wish(app, act, m) {
  const about = String(m?.number ?? 'new'), id = `wish ${about}`;
  return [back(m ? `work/${m.number}` : 'work', 'Cancel'), h('article', {class: 'one', key: id}, head(m ? 'What should change?' : 'What do you want?'), m && dim(m.short),
    field(app, id, 'Your wish', 3, {placeholder: m ? 'For example: leave out the export' : 'For example: search in all my notes'}),
    acts(press('Start', () => written(app.ui.text[id], v => act.start(about, v, id)), 'go')), dim('The planner then asks you a few short questions.'))];
}

function talk(app, act, t) {
  const id = `${t.id} ${t.count} ${t.status}`, {ui} = app, edit = t.about !== 'new', stop = press('Stop this interview', () => act.cancel(t), 'txt');
  const one = (...kids) => h('article', {class: 'one', key: id}, kids);
  const body = () => {
    if (t.status === 'asking' && t.ask) return card(app, t.ask, id, value => act.reply(t, value, id), dim(`Question ${t.count}`));
    if (t.status === 'draft' && t.draft && ui.write === id) return card(app, {kind: 'text', title: 'What should change?', options: [], why: '', media: null}, id, value => act.reply(t, value, id), press('Back to the draft', () => { ui.write = null; act.redo('h2'); }, 'txt'));
    if (t.status === 'draft' && t.draft) {
      const d = t.draft;
      return one(head(edit ? 'Save this change?' : 'Create this milestone?'),
        h('div', {class: 'draft'}, h('b', null, d.short), h('p', null, d.plain), d.done_when.length > 0 && [h('p', null, 'Done when:'), h('ul', null, d.done_when.map(x => h('li', null, x)))],
          h('small', null, [date(d.due) ? `Due ${date(d.due)}` : 'No date', d.tasks && `${d.tasks} task${d.tasks === 1 ? '' : 's'}`].filter(Boolean).join(', '))),
        acts(press(edit ? 'Save' : 'Create', () => act.create(t), 'go'), press('Change it', () => { ui.write = id; act.redo('#answer'); })));
    }
    if (t.status === 'failed') return one(head('The interview stopped.'), dim(t.why), acts(press('Start again', () => act.over(t), 'go')));
    if (t.status === 'done') return one(head(edit ? 'The change is saved.' : 'The milestone is there.'));
    return one(thinking(), head('The planner thinks.'), dim('You can leave. The next question waits for you.'));
  };
  return [back('work', 'All milestones'), body(), t.status !== 'done' && h('p', {class: 'links'}, stop)];
}

// --- Before there is a state to show.
const bad = app => app.said && h('p', {class: 'bad', role: 'alert'}, app.said);
// The names in `autocomplete` let the device's password manager make, keep and fill the password.
const secret = (name, label, kind) => h('input', {name, type: 'password', maxlength: 200, autocomplete: kind, spellcheck: 'false', autocapitalize: 'off', 'aria-label': label, placeholder: label});
const form = (send, ...kids) => h('form', {onsubmit: e => { e.preventDefault(); send(e.target.elements); }}, kids);
const forgets = (app, act) => press(app.sure ? 'Tap again to forget the sign-in' : 'Forget this device', act.leave, 'txt');

const reasons = () => h('details', null, h('summary', null, 'Why is this safe?'), h('ul', null, [
  'This page is empty. Your project is in your own private repository on GitHub, and a stranger who opens this page sees nothing.',
  'Your browser speaks with GitHub only. Pulsar has no server, so nobody collects your data.',
  'Your sign-in opens one small repository, not your code. It ends after 90 days.',
  'This device keeps the sign-in encrypted (AES-256). Only your password opens it, and nobody else has that password.',
  'Ten wrong tries delete the sign-in from this device.',
  'You lost the phone? Delete the token on GitHub. The sign-in is then dead everywhere.',
  'What you must trust: pulsar\'s author can change this page. You can host your own copy instead.',
].map(x => h('li', null, x))));

export const sign = (app, act) => h('div', {class: 'sign', key: 'sign'}, bad(app),
  h('div', {class: 'card'}, h('section', null, head('Scan the code to sign in'),
    h('ol', null, h('li', null, 'On your computer, run ', h('code', null, 'pulsar page'), '.'), h('li', null, 'Scan its code with your phone.'))),
  h('section', null, h('h3', null, 'No camera?'), h('p', {class: 'dim'}, 'Type ', h('code', null, 'link'), ' under the code, and paste the address here. In the iPhone app, paste what you copied.'),
    form(e => act.sign(e.address.value), h('input', {name: 'address', type: 'password', autocomplete: 'off', spellcheck: 'false', autocapitalize: 'off', 'aria-label': 'Sign-in address', placeholder: 'https://…'}), h('button', {class: 'go'}, 'Sign in')),
    app.shared && h('small', null, 'Other pages can share this address. So nothing is kept, and you sign in again each time.'))),
  h('p', {class: 'after'}, h('a', {href: '?demo'}, 'Look at an example first')), reasons());

const keep = (app, act) => there() && h('p', null, 'It takes the place of the sign-in on this device. ', press('Keep the old one', act.back, 'txt'));

// `navigator.standalone` is false only in a browser on an iPhone or iPad. There, the app on the home screen has a storage of its own.
export const code = (app, act) => h('div', {class: 'sign', key: 'code'}, bad(app),
  h('div', {class: 'card'}, h('section', null, head('Type the 8 characters'), h('p', null, 'They are under the code on your computer.'), keep(app, act),
    form(e => act.code(e.code.value), h('input', {name: 'code', maxlength: 20, autocomplete: 'off', autocapitalize: 'characters', spellcheck: 'false', 'aria-label': 'The 8 characters', placeholder: 'XXXX-XXXX'}), h('button', {class: 'go', disabled: app.busy}, 'Go on'))),
  navigator.standalone === false && h('section', null, h('h2', null, 'Want it as an app?'), h('p', null, 'Tap Share, then “Add to Home Screen”. Copy the sign-in here, open the app, and paste it there. It asks for the 8 characters.'),
    press(app.copied ? 'Copied. Now open the app' : 'Copy the sign-in', act.copy))));

export const password = (app, act) => h('div', {class: 'sign', key: 'password'}, bad(app),
  h('div', {class: 'card'}, h('section', null, head('Choose a password'), h('p', null, 'You sign in as ', h('b', null, app.fresh.client.me), '. If that is not you, stop here.'), keep(app, act),
    form(e => act.choose(e.password.value, e.again.value), secret('password', 'New password, 12 characters or more', 'new-password'), secret('again', 'The same password again', 'new-password'), h('button', {class: 'go', disabled: app.busy}, 'Save')),
    h('small', null, 'Four words that do not belong together are good. It opens the page on this device only. Nobody can tell it to you later.'))));

export const lock = (app, act) => h('div', {class: 'sign', key: 'lock'}, bad(app),
  h('div', {class: 'card'}, h('section', null, head('Welcome back'), h('p', {class: 'dim'}, 'Your password opens your project on this device.'),
    form(e => { act.unlock(e.password.value); e.password.value = ''; }, secret('password', 'Password', 'current-password'), h('button', {class: 'go', disabled: app.busy}, 'Unlock')))),
  h('p', {class: 'after'}, forgets(app, act)), reasons());

// Said on each screen from ten days before.
export function ending(app) {
  const n = app.demo ? SOON + 1 : daysLeft(app.ends);
  return n <= SOON && h('div', {class: 'note', key: 'ending'}, h('p', null, h('b', null, `Your sign-in ends on ${date(app.ends)}`), h('br'), 'On your computer, run “pulsar page”, and scan the new code.'));
}

const HELP = {
  empty: 'Start pulsar on your computer. Your project then shows here.',
  offline: 'The page tries again when you are online.',
  missing: `Set up pulsar on your computer first. If you did, your sign-in is for another repository: run “pulsar page” again, for ${STATE_REPO}.`,
  version: 'Update this page, or update pulsar on your computer.',
  framed: 'Another page shows this one inside it. That is not safe.',
};
export const wait = (app, act) => {
  const kind = stage(app);
  return h('div', {class: kind === 'load' ? 'one' : 'one card', key: 'wait'}, kind === 'load' ? [thinking(), h('p', {class: 'dim', role: 'status'}, 'Your project is on its way.')]
    : [h('p', null, HELP[kind] ?? 'The page tries again on its own.'), kind !== 'framed' && acts(press('Try again', act.retry, 'go'))]);
};

export const foot = (app, act) => app.demo ? h('p', {class: 'dim foot', key: 'foot'}, 'An example with an invented project. ', h('a', {href: '?'}, 'Leave it'))
  : app.client && h('p', {class: 'dim foot', key: 'foot'}, `Signed in as ${app.client.me}. `, app.key ? [press('Lock', act.lock, 'txt'), '. ', forgets(app, act)] : press('Sign out', act.leave, 'txt'), '. ', h('a', {href: TOKENS, ...out}, 'Your tokens'));

// --- The one line at the bottom: what was just done, and where it is.
export function toast(app, act) {
  const mine = app.waiting.filter(p => !p.quiet && p.repo === app.repo), held = mine.findLast(p => p.phase === 'held'), sent = mine.filter(p => p.phase === 'sending' || p.phase === 'sent');
  if (held) return h('div', {key: held.body.id}, h('span', null, held.label), press('Undo', () => act.undo(held)));
  if (sent.length) return h('div', {key: 'sent'}, h('span', null, sent.length > 1 ? `${sent.length} requests are on their way to your computer` : `${cut(sent[0].label, 60)}: on its way to your computer`));
  return app.done && h('div', {key: 'done'}, h('span', null, app.done));
}
