// Each screen, as a function of the state. `act` holds what the person can do.
import {h, safe} from './dom.js';
import {map, mark, thinking, trace} from './sky.js';
import {NEW_TOKEN, STATE_REPO, TOKENS} from './github.js';
import {ago, cap, cut, date, DAYS, dayname, goodDate, headline, hours, isOld, moment, place, schedule, short, timer} from './logic.js';

const out = {target: '_blank', rel: 'noopener noreferrer'};
const link = (url, text, more) => safe(url) && h('a', {href: url, ...out, ...more}, text);
const number = x => link(x.url, `#${x.number}`) || `#${x.number}`;
const press = (text, onclick, cls, more) => h('button', {type: 'button', class: cls, onclick, ...more}, text);

function select(list, now, change, more) {
  if (now && !list.some(x => x[0] === now)) list = [...list, [now, now]];
  return h('select', {value: now, onchange: e => change(e.target.value), ...more}, list.map(([id, name]) => h('option', {key: id, value: id}, name)));
}

// --- The sky on top.
export function sky(app, view, act) {
  const top = [mark()];
  if (!view) top.push(h('b', null, 'Pulsar'));
  else {
    top.push(app.repos.length > 1
      ? h('span', {class: 'which'}, select(app.repos.map(r => [r, app.repos.filter(x => short(x) === short(r)).length > 1 ? r : short(r)]), app.repo, act.repo, {'aria-label': 'Project'}))
      : h('b', null, short(app.repo)));
    top.push(press(view.paused ? 'Resume' : 'Pause', () => act.pause(!view.paused)));
  }
  const n = view ? needs(view).length : 0;
  const title = !view ? TITLES[app.phase === 'trouble' ? app.trouble : app.phase] ?? TITLES.github : view.paused ? 'Paused' : headline(n);
  const old = view && isOld(view.written);
  return h('header', {class: 'sky'}, h('div', {class: 'in'},
    h('div', {class: 'top'}, top),
    h('h1', null, title),
    view?.paused && h('p', {class: 'dim'}, 'Nothing starts until you resume.'),
    view && app.trouble && h('p', {class: 'old'}, `${WHY[app.trouble] ?? WHY.github} You see what was known ${ago(view.written)}.`),
    old && !app.trouble && h('p', {class: 'old'}, `Last seen ${ago(view.written)}. Your computer may be off.`),
    view && app.route.tab === 'now' && view.constellations.length > 0 && trace(view.constellations, app.width, act.star)));
}
const TITLES = {sign: 'Your agents, from here', load: 'One moment', empty: 'No project yet', offline: 'No connection', missing: `No ${STATE_REPO} yet`, limit: 'GitHub asks us to wait',
  version: 'This page is out of step', github: 'GitHub does not answer', framed: 'Open this page alone'};
const WHY = {offline: 'No connection.', missing: 'The token cannot see this project now.', limit: 'GitHub asks us to wait.', version: 'This page and your computer have different versions.', github: 'GitHub does not answer.'};

export const tabs = tab => h('nav', {'aria-label': 'Views'}, h('div', {class: 'in'},
  [['now', 'Now'], ['stars', 'Constellations'], ['work', 'Work']].map(([id, name]) => h('a', {href: `#${id}`, 'aria-current': id === tab && 'page'}, name))));

// --- Requests that went wrong. Each stays until the person has seen it.
export const notes = (app, act) => app.waiting.filter(p => p.repo === app.repo && ['silent', 'unsent', 'failed'].includes(p.phase)).map(p =>
  h('div', {class: 'note', key: p.body.id, role: 'alert'},
    h('p', null, h('b', null, cut(p.label, 80)), h('br'), p.phase === 'silent' ? 'The computer did not answer. It may be off. Your request waits there for 24 hours.'
      : p.phase === 'unsent' ? NOT_SENT[p.text] ?? NOT_SENT.github : p.text || 'This did not work.'),
    h('div', {class: 'act'}, p.phase !== 'failed' && press('Send again', () => act.again(p)), press(p.phase === 'unsent' ? 'Drop it' : 'Close', () => act.drop(p)))));
const NOT_SENT = {offline: 'Not sent: no connection.', readonly: 'Not sent: the token may read but not write. Sign out, and make a new one.', limit: 'Not sent: GitHub asks us to wait.', github: 'Not sent: GitHub did not take it.'};

// --- Questions. All kinds have one form: a question, one tap, or a text.
export function needs(view) {
  const waits = view.talks.filter(t => t.status === 'asking' || t.status === 'draft').map(t => ({id: `talk ${t.id}`, talk: t, kind: 'talk', why: cut(t.wish, 120),
    title: t.status === 'draft' ? 'A milestone is ready for your yes' : 'The planner has a question'}));
  return [...view.asks, ...waits];
}

function card(app, a, id, send, more) {
  const {ui} = app, texts = a.kind === 'text', writing = texts || ui.write === id, redo = app.act.redo;
  const typed = ui.text[id] ?? (texts ? a.options[a.best ?? 0] ?? '' : '');
  const reply = () => { const v = typed.trim(); if (v) send(v, v); else document.getElementById('answer')?.focus(); };
  const two = a.kind === 'merge' ? [a.head && ['Yes, merge', a.head], ['Not now', 'no']] : [['Yes', 'yes'], ['No', 'no']];
  const lead = a.kind === 'merge' ? a.head : a.best === 1 ? 'no' : 'yes';
  return h('article', {class: 'one', key: id},
    h('h2', {tabindex: -1, class: a.title.length > 110 && 'long'}, a.title),
    a.why && h('p', {class: 'dim'}, a.why),
    writing ? [h('textarea', {id: 'answer', rows: 3, maxlength: 4000, 'aria-label': 'Your answer', placeholder: 'Your answer', value: typed, oninput: e => { ui.text[id] = e.target.value; redo(); }}),
      h('div', {class: 'act'}, press('Send', reply, 'go'))]
      : a.kind === 'choice' ? h('div', {class: 'pick'}, a.options.map((o, k) => press([o, k === a.best && h('small', null, 'Recommended')], () => send(o, o), k === a.best && 'best')))
      : h('div', {class: 'act'}, two.filter(Boolean).map(([name, v]) => press(name, () => send(v, name), v === lead && 'go'))),
    h('p', {class: 'links'}, link(a.url, 'See why'), !texts && a.kind !== 'merge' && press(writing ? 'Back to the choices' : 'Write instead', () => { ui.write = writing ? null : id; redo('#answer'); }, 'txt')),
    more);
}

export function now(app, view, act) {
  const list = needs(view), {ui} = app;
  if (!list.length) return h('div', {class: 'one', key: 'none'}, h('h2', {tabindex: -1}, 'You are done.'), h('p', {class: 'dim'}, view.paused ? 'The agents wait for you to resume.' : 'The agents go on alone.'));
  ui.cur = Math.min(Math.max(ui.cur, 0), list.length - 1);
  const a = list[ui.cur];
  const dots = list.length > 1 && h('div', {class: 'dots'}, list.map((x, k) =>
    h('button', {type: 'button', 'aria-label': `Question ${k + 1} of ${list.length}`, 'aria-current': k === ui.cur && 'true', onclick: () => { ui.cur = k; ui.write = null; act.redo(); }})));
  if (a.kind === 'talk') return h('article', {class: 'one', key: a.id}, h('h2', {tabindex: -1}, a.title), h('p', {class: 'dim'}, a.why),
    h('div', {class: 'act'}, press(a.talk.status === 'draft' ? 'Look at it' : 'Answer', () => act.go(`work/talk/${a.talk.id}`), 'go')), dots);
  return card(app, a, a.id, (value, label) => act.answer(a, value, label), dots);
}

// --- Constellations.
export const stars = (app, view, act) => view.constellations.length
  ? view.constellations.map((c, i) => constellation(app, view, act, c, i))
  : h('div', {class: 'one', key: 'none'}, h('h2', {tabindex: -1}, 'No constellations yet.'), h('p', {class: 'dim'}, 'Set one up on your computer. It shows here.'));

function constellation(app, view, act, c, ci) {
  const {ui} = app, name = cap(c.id), r = c.running, when = schedule(c.schedule), agent = ui.agent?.[0] === c.id && c.agents.find(a => a.id === ui.agent[1]);
  const kit = a => view.agents.find(x => x.id === a.harness);
  const model = a => kit(a)?.models.find(m => m.id === a.model)?.name ?? a.model;
  const time = when ? `${dayname(when.days)} at ${when.time}${place(c.timezone)}` : c.next ? `Next: ${moment(c.next)}` : c.schedule ? 'At its own times' : 'No time set';
  const say = c.soon ? h('span', {class: 'live'}, c.soon) : r?.stopping ? h('span', {class: 'live'}, 'Stops after this session') : r?.restless_until ? h('span', {class: 'live'}, `Restless until ${moment(r.restless_until)}`)
    : c.by_hand ? 'Starts by hand only' : c.on ? time : when ? `Off. Its time is ${time[0].toLowerCase()}${time.slice(1)}` : 'Off';
  const busy = c.soon || r, rests = ui.rest === c.id && !busy && !view.paused, edits = ui.time === c.id && !c.by_hand;
  return h('article', {class: 'map', key: c.id, id: `star-${ci}`},
    h('header', null, h('div', null, h('h3', {tabindex: -1}, name), h('small', null, c.does)),
      !c.by_hand && h('button', {type: 'button', class: 'sw', role: 'switch', 'aria-checked': String(c.on), 'aria-label': `${name} timer`, onclick: () => act.set(c, null, 'on', !c.on, `${name} is ${c.on ? 'off' : 'on'}`)})),
    map(c, ci, app.width, a => [model(a), a.effort].filter(Boolean).join(', '), agent?.id, id => { ui.agent = agent?.id === id ? null : [c.id, id]; act.redo(); }),
    r && h('p', {class: 'job'}, h('b', null, cap(r.agent)), ' ', r.does ? r.does[0].toLowerCase() + r.does.slice(1).replace(/\.$/, '') : 'is at work', '. ', link(r.url, /\/(\d+)$/.test(r.url) ? `#${/\d+$/.exec(r.url)[0]}` : 'See it')),
    h('p', {class: 'when'}, say),
    agent && panel(view, act, c, agent, kit(agent)),
    rests && h('div', {class: 'pan'}, h('b', null, 'Work without a pause for'),
      h('div', {class: 'chips'}, [2, 8, 24, 72].map(n => press(hours(n), () => { ui.hours = n; act.redo(); }, null, {'aria-pressed': String(ui.hours === n)}))),
      h('label', null, 'Work first on', select([['', 'The usual order'], ...view.milestones.map(m => [String(m.number), m.short])], ui.prefer, v => { ui.prefer = v; })),
      h('div', {class: 'act'}, press('Start restless run', () => act.restless(c), 'hot'), press('Cancel', () => { ui.rest = null; act.redo(); })),
      h('small', null, 'It uses your plan until the time is over.')),
    h('div', {class: 'act'},
      r && !r.stopping && press('Stop after this session', () => act.stop(c)),
      !busy && !rests && !view.paused && [c.loop.length > 0 && press('Restless', () => { ui.rest = c.id; act.redo(); }), press('Run once', () => act.once(c))],
      !c.by_hand && !r?.restless_until && press('Set time', () => { ui.time = edits ? null : c.id; act.redo(); }, null, {'aria-expanded': String(edits)})),
    edits && times(act, c, when, name));
}

function times(act, c, when, name) {
  const days = when?.days ?? '', time = when?.time ?? '';
  const save = (d, t) => t && act.set(c, null, 'schedule', timer(d, t), `${name}: ${dayname(d).toLowerCase()} at ${t}`);
  const list = DAYS.some(d => d[0] === days) ? DAYS : [...DAYS, [days, dayname(days)]];
  return h('div', {class: 'pan'}, h('div', {class: 'two'},
    h('label', null, 'Time', h('input', {type: 'time', value: time, onchange: e => save(days, e.target.value)})),
    h('label', null, 'Days', h('select', {value: days, onchange: e => save(e.target.value, time || '22:00')}, list.map(([id, n]) => h('option', {value: id}, n))))));
}

function panel(view, act, c, a, kit) {
  const set = (key, value) => act.set(c, a, key, value, `${cap(a.id)} changed in ${cap(c.id)}`);
  const ready = view.agents.filter(x => x.ready), pair = l => l.map(x => [x, cap(x).replaceAll('-', ' ')]);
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
    h('div', {class: 'hd', key: 'hd'}, h('h2', {tabindex: -1}, 'Milestones'), press('New', () => act.go('work/new'), 'go')),
    view.talks.filter(t => t.status !== 'done').map(t => h('button', {type: 'button', class: 'mrow', key: t.id, onclick: () => act.go(`work/talk/${t.id}`)}, h('b', null, cut(t.wish || 'Interview', 90)),
      h('span', {class: 'live'}, {asking: 'The planner has a question', draft: 'The draft waits for your yes', failed: 'The interview stopped'}[t.status] ?? 'The planner thinks'))),
    view.milestones.map(x => h('button', {type: 'button', class: 'mrow', key: `m${x.number}`, onclick: () => act.go(`work/${x.number}`)}, h('b', null, x.short), x.plain && h('span', null, x.plain), bar(x),
      h('small', null, far(x), date(x.due) && `, due ${date(x.due)}`))),
    !view.milestones.length && h('p', {class: 'dim', key: 'no'}, 'No milestones yet. Make one with the planner.'),
    lists(view)];
}

function milestone(view, act, m) {
  const open = view.talks.find(t => t.about === String(m.number) && t.status !== 'done');
  return h('div', {class: 'mile', key: `m${m.number}`}, back('work', 'All milestones'), h('h2', {tabindex: -1}, m.short), h('p', null, m.plain),
    h('div', {class: 'far'}, bar(m), h('small', null, far(m))),
    m.done_when.length > 0 && [h('h3', null, 'Done when'), h('ul', null, m.done_when.map(x => h('li', null, x)))],
    h('label', {class: 'due'}, 'Due', h('input', {type: 'date', value: m.due, onchange: e => { if (goodDate(e.target.value)) act.due(m, e.target.value); }})),
    h('div', {class: 'act'}, press(open ? 'Go on with the planner' : 'Change with the planner', () => act.go(open ? `work/talk/${open.id}` : `work/${m.number}/change`)), link(m.url, 'Open on GitHub', {class: 'btn'})));
}

const WORDS = {'ready-for-agent': 'Waits for an agent', 'in-progress': 'An agent works on it', 'in-review': 'In review', 'changes-requested': 'Goes back for changes', 'ready-for-human': 'Waits for you', blocked: 'Blocked by another task'};
const line = (title, small, side, cls) => h('div', {class: 'row'}, h('div', null, h('b', null, title), small && h('small', null, small)), h('span', {class: cls}, side));
const fold = (name, items, none) => h('details', {key: name}, h('summary', null, name), items.length ? items : h('p', {class: 'dim'}, none));

function lists(view) {
  const cost = r => r.cost ? `$${r.cost.toFixed(2)}` : '';
  return h('div', {class: 'rest', key: 'rest'},
    fold('Tasks in progress', view.tasks.map(t => line(t.title, WORDS[t.state] ?? cap(t.state).replaceAll('-', ' '), number(t), 'tag')), 'No task is in progress.'),
    fold('Merged', view.merged.map(t => line(t.title, moment(t.when), number(t), 'tag')), 'Nothing merged yet.'),
    fold('Runs', [...view.runs.map(r => [
      line(cap(r.constellation), [moment(r.started), r.line].filter(Boolean).join('. '), r.outcome === 'running' ? 'At work' : r.outcome === 'ok' ? cost(r) || 'OK' : cap(r.outcome), r.outcome === 'ok' ? 'tag' : 'tag w'),
      r.sessions.length > 0 && h('details', null, h('summary', null, 'What each agent did'), r.sessions.map(s => line(cap(s.agent), s.line, cost(s), 'tag')))]),
      view.runs.length > 0 && h('p', {class: 'dim'}, 'Costs are at list price. They are not a bill.')].filter(Boolean), 'No runs yet.'));
}

// --- The interview for a milestone.
function wish(app, act, m) {
  const id = `wish ${m?.number ?? 'new'}`, {ui} = app, start = () => { const v = (ui.text[id] ?? '').trim(); if (v) act.start(m ? String(m.number) : 'new', v, id); else document.getElementById('answer').focus(); };
  return [back(m ? `work/${m.number}` : 'work', 'Cancel'), h('article', {class: 'one', key: id}, h('h2', {tabindex: -1}, m ? 'What should change?' : 'What do you want?'), m && h('p', {class: 'dim'}, m.short),
    h('textarea', {id: 'answer', rows: 3, maxlength: 4000, 'aria-label': 'Your wish', placeholder: m ? 'For example: leave out the export' : 'For example: search in all my notes', value: ui.text[id] ?? '', oninput: e => { ui.text[id] = e.target.value; act.redo(); }}),
    h('div', {class: 'act'}, press('Start', start, 'go')), h('p', {class: 'dim'}, 'The planner then asks you a few short questions.'))];
}

function talk(app, act, t) {
  const id = `${t.id} ${t.count} ${t.status}`, {ui} = app, edit = t.about !== 'new', stop = press('Stop this interview', () => act.cancel(t), 'txt');
  const one = (...kids) => h('article', {class: 'one', key: id}, kids);
  const body = () => {
    if (t.status === 'asking' && t.ask) return card(app, t.ask, id, value => act.reply(t, value, id), h('p', {class: 'dim'}, `Question ${t.count}`));
    if (t.status === 'draft' && t.draft && ui.write === id) return card(app, {kind: 'text', title: 'What should change?', options: [], why: ''}, id, value => act.reply(t, value, id), press('Back to the draft', () => { ui.write = null; act.redo('h2'); }, 'txt'));
    if (t.status === 'draft' && t.draft) {
      const d = t.draft;
      return one(h('h2', {tabindex: -1}, edit ? 'Save this change?' : 'Create this milestone?'),
        h('div', {class: 'draft'}, h('b', null, d.short), h('p', null, d.plain), d.done_when.length > 0 && [h('p', null, 'Done when:'), h('ul', null, d.done_when.map(x => h('li', null, x)))],
          h('small', null, [date(d.due) ? `Due ${date(d.due)}` : 'No date', d.tasks && `${d.tasks} task${d.tasks === 1 ? '' : 's'}`].filter(Boolean).join(', '))),
        h('div', {class: 'act'}, press(edit ? 'Save' : 'Create', () => act.create(t), 'go'), press('Change it', () => { ui.write = id; act.redo('#answer'); })));
    }
    if (t.status === 'failed') return one(h('h2', {tabindex: -1}, 'The interview stopped.'), h('p', {class: 'dim'}, t.why), h('div', {class: 'act'}, press('Start again', () => act.over(t), 'go')));
    if (t.status === 'done') return one(h('h2', {tabindex: -1}, edit ? 'The change is saved.' : 'The milestone is there.'));
    return one(thinking(), h('h2', {tabindex: -1}, 'The planner thinks.'), h('p', {class: 'dim'}, 'You can leave. The next question waits for you.'));
  };
  return [back('work', 'All milestones'), body(), t.status !== 'done' && h('p', {class: 'links'}, stop)];
}

// --- Before there is a state to show.
export function sign(app, act) {
  return h('div', {class: 'sign', key: 'sign'},
    app.said && h('p', {class: 'bad', role: 'alert'}, app.said),
    h('section', null, h('h2', null, '1. Make a token on GitHub'), h('p', null, 'At “Repository access”, choose “Only select repositories”, then ', h('b', null, STATE_REPO), '. The rest is filled in.'),
      h('a', {class: 'btn', href: NEW_TOKEN, ...out}, 'Open GitHub')),
    h('section', null, h('h2', null, '2. Paste it here'),
      h('form', {onsubmit: e => { e.preventDefault(); act.sign(e.target.elements.token.value, !app.shared || e.target.elements.keep.checked); }},
        h('input', {name: 'token', type: 'password', autocomplete: 'off', spellcheck: 'false', autocapitalize: 'off', 'aria-label': 'Token', placeholder: 'github_pat_…'}),
        app.shared && h('label', null, h('input', {type: 'checkbox', name: 'keep'}), h('span', null, 'Keep me signed in. Only if you have no other page at this address.')),
        h('button', {class: 'go'}, 'Sign in')),
      h('small', null, app.shared ? 'Without the check mark, the token is gone when you close the page.' : 'The token stays in this browser. “Sign out” deletes it.')),
    h('p', null, h('a', {href: '?demo'}, 'Look at an example first')));
}

const HELP = {
  empty: 'Start pulsar on your computer. Your project then shows here.',
  offline: 'The page tries again when you are online.',
  missing: `Set up pulsar on your computer first. If you did, your token is for another repository: sign out, and choose ${STATE_REPO}.`,
  version: 'Update this page, or update pulsar on your computer.',
  framed: 'Another page shows this one inside it. That is not safe.',
};
export const wait = (app, act) => {
  const kind = app.phase === 'trouble' ? app.trouble : app.phase;
  return h('div', {class: 'one', key: 'wait'}, kind === 'load' ? [thinking(), h('p', {class: 'dim', role: 'status'}, 'Your project is on its way.')]
    : [h('p', null, HELP[kind] ?? 'The page tries again on its own.'), kind !== 'framed' && h('div', {class: 'act'}, press('Try again', act.retry, 'go'))]);
};

export const foot = (app, act) => app.demo ? h('p', {class: 'dim foot', key: 'foot'}, 'An example with an invented project. ', h('a', {href: '?'}, 'Leave it'))
  : app.client && h('p', {class: 'dim foot', key: 'foot'}, `Signed in as ${app.client.me}. `, press('Sign out', act.leave, 'txt'), '. ', h('a', {href: TOKENS, ...out}, 'Your tokens'));

// --- The one line at the bottom: what was just done, and where it is.
export function toast(app, act) {
  const mine = app.waiting.filter(p => !p.quiet && p.repo === app.repo), held = mine.findLast(p => p.phase === 'held'), sent = mine.filter(p => p.phase === 'sending' || p.phase === 'sent');
  if (held) return h('div', {key: held.body.id}, h('span', null, held.label), press('Undo', () => act.undo(held)));
  if (sent.length) return h('div', {key: 'sent'}, h('span', null, sent.length > 1 ? `${sent.length} requests are on their way to your computer` : `${cut(sent[0].label, 60)}: on its way to your computer`));
  return app.done && h('div', {key: 'done'}, h('span', null, app.done));
}
