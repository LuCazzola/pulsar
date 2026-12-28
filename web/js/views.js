// Each screen, as a function of the state. `act` holds what the person can do.
import {h} from './dom.js';
import {chart} from './chart.js';
import * as jobs from './jobs.js';
import * as lines from './lines.js';
import {acts, back, bar, dim, empty, field, gh, head, link, live, menu, number, on, out, press, select, talked, written} from './parts.js';
import {there} from './vault.js';
import {endless, icon, mark, moon, star, thinking, trace} from './sky.js';
import {SOURCE, STATE_REPO, TOKENS} from './github.js';
import {ago, ahead, arranged, behind, cap, copiesOf, cut, date, DAYS, daysLeft, dayname, doneBy, goodDate, headline, isOld, local, LONGEST_BRANCH, moment, morning, moved, named, pendingSwitch, place, plan, pull, proper, ranks, relined, runs, same, schedule, second, short, since, SOON, switchKey, takable, timer, waitsUntil, weekly, otherCost, word} from './logic.js';

const WEEK = 7 * 864e5;
// Whether a computer is paused, or will be: a request that is on its way counts, and the words say that it is not there yet.
const stop = c => c.asked ? c.asked === 'pause' : c.paused, stops = view => view.computers.every(stop);

// --- The sky on top.
export function sky(app, view, act) {
  const top = [mark(), app.repos.length > 1
    ? h('span', {class: 'which'}, select(app.repos.map(r => [r, app.repos.filter(x => short(x) === short(r)).length > 1 ? r : short(r)]), app.repo, act.repo, {'aria-label': 'Project'}))
    : h('b', null, short(app.repo)), press(stops(view) ? 'Resume' : 'Pause', () => act.pause(!stops(view)))];
  const n = needs(view).length;
  const title = view.paused ? 'Paused' : stops(view) ? 'Pausing' : !n && wrong(app, view) ? 'Something went wrong' : headline(n);
  const old = isOld(view.written);
  return h('header', {class: 'sky'}, h('div', {class: 'in'},
    h('div', {class: 'top'}, top),
    h('p', {class: 'pcs'}, view.computers.map((m, i) => [i > 0 && ', ', h('span', null, runs(m))])),
    h('h1', null, title.split(/(\d+)/).map((t, i) => i % 2 ? h('b', null, t) : t), title === headline(0) && moon()),
    view.paused ? dim(stops(view) ? 'Nothing starts until you resume.' : 'The agents go on when your computer has your request.') : stops(view) && dim('Your computer pauses when it has your request.'),
    view.computers.filter(m => waitsUntil(m.waits_until)).map(m => h('p', {class: 'old', key: `limit ${m.at}`}, `${view.computers.length > 1 ? `${m.name} waits` : 'The agents wait'} until ${waitsUntil(m.waits_until)}: the usage limit is reached.`)),
    app.trouble && h('p', {class: 'old'}, `${app.trouble === 'missing' ? 'The token cannot see this project now' : word(TITLES, app.trouble) ?? TITLES.github}. You see what was known ${ago(view.written)}.${app.trouble === 'app' ? ' Open it again with its icon.' : ''}`),
    old && !app.trouble && h('p', {class: 'old'}, `Last seen ${ago(view.written)}. ${view.computer ? `The computer ${view.computer}` : 'Your computer'} may be off.`),
    app.route.tab === 'now' && view.constellations.length > 0 && trace(view.constellations, app.width, act.star)));
}
// Before there is a project to show: what pulsar is, and the pulsar.
export const welcome = app => h('header', {class: 'hello', key: 'hello'}, h('div', {class: 'in'}, h('div', {class: 'sun'}, h('div', {class: 'beam', 'aria-hidden': 'true'}), star()), h('p', {class: 'name'}, 'Pulsar'),
  h('h1', null, word(TITLES, stage(app)) ?? TITLES.github), ['sign', 'lock'].includes(app.phase) && dim('Coding agents that plan, build and review. Nothing reaches main without you.')));
const stage = app => app.phase === 'trouble' ? app.trouble : app.phase;
const PITCH = ['Your ', h('b', null, 'agents work 24/7'), ',', h('br'), h('b', null, h('u', null, 'You')), ' stay in ', h('b', null, 'control')];
const TITLES = {sign: PITCH, lock: PITCH, code: 'Almost there', password: 'One last step', load: 'One moment', empty: 'No project yet', strangers: 'A new computer', offline: 'No connection', missing: `No ${STATE_REPO} yet`, limit: 'GitHub asks us to wait',
  version: 'This page is out of step', plain: 'A computer needs an update', sealed: 'Something was changed', nosecret: 'Sign in once more', github: 'GitHub does not answer', app: 'The app does not answer', framed: 'Open this page alone'};

export const tabs = tab => h('nav', {'aria-label': 'Views'}, h('div', {class: 'in'},
  [['now', 'Now'], ['stars', 'Constellations'], ['report', 'Report'], ['work', 'Work']].map(([id, name]) => h('a', {href: `#${id}`, 'aria-current': id === tab && 'page'}, name))));

// --- Requests that went wrong. Each stays until the person has seen it.
const lost = app => app.waiting.filter(p => p.repo === app.repo && ['silent', 'unsent', 'failed'].includes(p.phase));
const wrong = (app, view) => down(view).length + lost(app).length > 0;
export const notes = (app, act) => [app.lost > 0 && h('div', {class: 'note', key: 'lost', role: 'alert'},
  h('p', null, h('b', null, app.lost === 1 ? '1 request that waited here was not sent.' : `${app.lost} requests that waited here were not sent.`), h('br'), 'A new sign-in takes none along. Send again what you still want.'),
  acts(press('Close', () => act.seen()))), ...lost(app).map(p =>
  h('div', {class: 'note', key: p.body.id, role: 'alert'},
    h('p', null, h('b', null, cut(p.label, 80)), h('br'), p.phase === 'silent' ? 'The computer did not answer. It may be off. Your request waits there for 24 hours.'
      : p.phase === 'unsent' ? NOT_SENT[p.text] ?? NOT_SENT.github : p.text || 'This did not work.'),
    acts(p.phase !== 'failed' && press('Send again', () => act.again(p)), press(p.phase === 'unsent' ? 'Drop it' : 'Close', () => act.drop(p)))))];
// A computer that this device did not hear of yet. Until the person says yes, nothing of it is shown and nothing is sent to it.
export const newcomers = (app, act) => app.newcomers.map(m => h('div', {class: 'note', key: `new ${m.at}`, role: 'alert'},
  h('p', null, h('b', null, m.name ? `A new computer, “${m.name}”, writes here.` : 'A new computer writes here.'), h('br'), 'Did you set this page up on it? If you did not, somebody else has your sign-in: say no, and delete ', link(TOKENS, 'your tokens'), '.'),
  acts(press('Yes, mine', () => act.mine(m.at, true), null, {'aria-label': 'Yes, it is mine'}), press('No', () => act.mine(m.at, false)))));
// A state that the page does not show, and what to do about it.
const UNREAD = {
  plain: m => [h('b', null, `${m.computer || 'A computer'} needs an update.`), h('br'), 'What it writes is not sealed, so the page does not show it. On it, run ', h('code', null, 'pulsar update'), ', then ', h('code', null, 'pulsar page'), '.'],
  sealed: () => [h('b', null, 'Something was changed there.'), h('br'), 'A state was changed or moved, or the secret of the page was changed. So the page does not show it, and what you ask there is not done. After “pulsar page --new-secret”, scan the new code. If that was not you, delete ', link(TOKENS, 'your tokens'), '.'],
  nosecret: () => [h('b', null, 'This sign-in cannot open a computer’s state.'), h('br'), 'On your computer, run ', h('code', null, 'pulsar page'), ', and scan the new code.'],
};
export const unread = app => app.unread.map(m => h('div', {class: 'note', key: `unread ${m.at}`, role: 'alert'}, h('p', null, UNREAD[m.kind](m))));
// The way over: this sign-in has no secret, so what it shows is not sealed.
export const readable = app => app.client?.sealed === false && h('div', {class: 'note', key: 'readable'}, h('p', null, h('b', null, 'Your token alone reads this page, and it can send nothing.'), h('br'),
  'To seal it, run on each computer ', h('code', null, 'pulsar update'), ', then ', h('code', null, 'pulsar page'), ', and scan the new code.'));
// What stopped, and why. It stays until it works again: there is nothing to close.
const down = view => view.troubles.filter(t => !t.news);
const trouble = (view, t) => [view.computers.length > 1 && `${t.computer}: `, t.text.trim().replace(/[^.!?]$/, '$&.'), t.since && h('span', {class: 'dim'}, t.news ? ` ${cap(ago(t.since))}.` : ` First seen ${ago(t.since)}.`)];
export const stopped = view => down(view).length > 0 && h('div', {class: 'note', key: 'stopped', role: 'alert'},
  h('p', null, h('b', null, down(view).length === 1 ? 'Something needs a look' : `There are ${down(view).length} things to look at`)),
  down(view).map(t => h('p', {key: `${t.at} ${t.text}`}, trouble(view, t))));
// What happened and is over. It needs nothing, so it stands apart and can be closed.
export const news = (view, act) => view.troubles.filter(t => t.news).map(t => h('div', {class: 'note news', key: `${t.at} ${t.news}`},
  h('p', null, h('b', null, 'News'), h('br'), trouble(view, t)), acts(press('Close', () => act.closeNews(t)))));
// Which computer has an older pulsar, and what to run there. The page cannot do it: a stolen phone would then install code.
export function late(app, view) {
  const {last, late} = behind(view.computers, app.release);
  return late.length > 0 && h('div', {class: 'note', key: 'late'}, h('p', null, h('b', null, `Pulsar ${last} is out`)),
    late.map(m => h('p', {key: m.at}, `${m.name} has ${m.runner}. `, since(m.runner, '0.3.20') ? 'In a terminal on it, run: ' : 'Update the pulsar plugin of the coding agent there, then run: ',
      h('code', null, since(m.runner, '0.3.20') ? 'pulsar update' : 'pulsar install'))));  // before 0.3.20, no command does both
}
const NOT_SENT = {offline: 'Not sent: no connection. It goes out when the connection is back.', readonly: 'Not sent: the token may read but not write. Make a new one.', limit: 'Not sent: GitHub asks us to wait. It goes out after that.', github: 'Not sent: GitHub did not take it.', app: 'Not sent: the app does not answer. Open it again with its icon.', nosecret: 'Not sent: this sign-in cannot seal it. Run “pulsar page” on your computer, and scan the new code.'};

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

// What a question is about, as the computer worked it out. None where an older pulsar wrote.
const MATTERS = {work: 'A choice about the work', protected: 'Needs a file that only you change', fact: 'Asks for what you know', danger: 'Only you can decide'};
const asked = (a, note) => [h('h2', {tabindex: -1, class: a.title.length > 110 && 'long'}, a.title), word(MATTERS, a.matter) && h('p', {class: 'tag'}, word(MATTERS, a.matter)), note,
  a.context?.length ? h('div', {class: 'ctx'}, a.context.map(x => h('p', null, x))) : a.why && dim(a.why), media(a.media)];

// A merge into the default branch. The page cannot do it: the person does it on GitHub. The address is made here, from the project and the number, never from the data.
const onGithub = (app, a, act, kids, cls) => h('a', {key: 'ok', class: cls, onclick: () => act.opened(a, pull(a)), ...(app.demo ? {href: '#now'} : {href: `https://github.com/${app.repo}/pull/${pull(a)}`, ...out})}, kids, gh());
function merge(app, a, act, more) {
  return h('article', {class: 'one', key: a.id},
    asked(a),
    pull(a) > 0 && h('div', {class: 'pick'}, onGithub(app, a, act, choice({text: 'OK', effect: a.options[0]?.effect, best: a.best === 0}), 'btn'),
      press(choice({text: 'Not now', effect: a.options[1]?.effect, best: a.best === 1}), () => act.later(a)),
      a.options[2] && press(choice({text: 'Not until the goal is done', effect: a.options[2].effect}), () => act.later(a, 'later', 'Not until the goal is done'))),
    dim('It opens on GitHub. You merge it there, not here.'),
    more);
}

// The merges that the person opened. The computer sees what became of them.
const onTheWay = (app, view, act) => view.opened.map(a => h('p', {class: 'dim way', key: `way ${a.id}`, role: 'status'}, `#${pull(a)} waits for your merge on GitHub. `,
  onGithub(app, a, act, 'Open it again'), ' or ', press('ask me again', () => act.reopen(a), 'txt')));

function card(app, a, id, send, more) {
  const {ui} = app, texts = a.kind === 'text', writing = texts || ui.write === id, redo = app.act.redo;
  const typed = ui.text[id] ?? (texts ? a.options[a.best ?? 0]?.text ?? '' : '');
  const picks = a.kind === 'yes-no' ? two(a) : a.options.map((o, k) => ({...o, value: o.text, best: k === a.best}));
  const mine = picks.find(o => ui.pick?.id === id && ui.pick.value === o.value);
  return h('article', {class: 'one', key: id},
    asked(a),
    a.advice && advice(app, a),
    writing ? [field(app, id, 'Your answer', 3, {value: typed}), acts(press('Send', () => written(typed, v => send(v, v)), 'go'))]
      : [h('div', {class: 'pick'}, picks.map(o => press(choice(o),
        () => { ui.pick = o === mine ? null : {id, value: o.value}; redo(); }, null, {'aria-pressed': String(o === mine)}))),
      acts(press('Confirm', () => mine && send(mine.value, mine.text), 'go', {disabled: !mine}))],
    h('p', {class: 'links'}, link(a.url, 'Read all of it'), !texts && press(writing ? 'Back to the choices' : 'Write instead', () => { ui.write = writing ? null : id; ui.pick = null; redo('#answer'); }, 'txt')),
    more);
}

// What the supervisor would do. It answers nothing: the choices below stay the person's.
const advice = (app, a) => h('div', {class: 'ctx advice', key: 'advice'}, h('p', null, h('b', null, 'The supervisor advises')), h('p', {class: 'said'}, a.advice.text),
  h('p', null, press('Take it back', () => app.act.unadvise(a), 'txt')));

// What holds the first goal back, in the sentence of the computer. A cause that waits for the person has its link.
const holds = ({goal}) => goal && h('div', {class: 'goal', key: 'goal'},
  h('p', null, goal.text, goal.since && h('span', {class: 'dim'}, ` Since ${moment(goal.since)}.`)),
  goal.old && h('p', {class: 'old'}, 'GitHub does not answer, so this is old.'),
  goal.url && h('p', null, link(goal.url, 'Open it')));
export const now = (app, view, act) => [holds(view), question(app, view, act), onTheWay(app, view, act), jobs.glance(view)];
function question(app, view, act) {
  const list = needs(view), {ui} = app;
  if (!list.length) return wrong(app, view) ? empty('No question waits for you.') : empty('You are done.', view.paused ? 'The agents wait for you to resume.' : 'The agents go on alone.');
  ui.cur = Math.min(Math.max(ui.cur, 0), list.length - 1);
  const a = list[ui.cur];
  const dots = list.length > 1 && h('div', {class: 'dots'}, list.map((x, k) =>
    h('button', {type: 'button', 'aria-label': `Question ${k + 1} of ${list.length}`, 'aria-current': k === ui.cur && 'true', onclick: () => { ui.cur = k; ui.write = ui.pick = null; act.redo(); }})));
  if (a.kind === 'talk') return h('article', {class: 'one', key: a.id}, head(a.title), dim(a.why),
    acts(press(a.talk.status === 'draft' ? 'Look at it' : 'Answer', () => act.go(`work/talk/${a.talk.id}`), 'go')), dots);
  const more = [list.some(x => x !== a && x.id === a.id) && dim(`${a.computer || 'A computer'} asks it this way. Another one of your computers does not: read it on GitHub.`), dots];
  if (a.kind === 'merge' || a.id.startsWith('merge')) return merge(app, a, act, more);
  return card(app, a, a.id, (value, label) => act.answer(a, value, label), more);
}

// --- Constellations.
const ends = ui => Date.parse(ui.until) > Date.now() && Date.parse(ui.until) <= Date.now() + WEEK;
const until = (app, act) => h('label', null, 'Until', h('input', {type: 'datetime-local', value: app.ui.until, min: local(Date.now()), max: local(Date.now() + WEEK), onchange: e => { app.ui.until = e.target.value; act.redo(); }}));
const taskChoices = (view, before) => takable(view.tasks).map(t => [String(t.number), `${before}#${t.number} ${cut(t.title, 60)}`]);
// The task of the form, while it is still one that can be taken.
const chosenTask = (view, ui) => takable(view.tasks).some(t => String(t.number) === ui.task) ? ui.task : '';

// A team of single agents on one task: each one that runs, and the form that puts one together.
function teams(app, view, act, m) {
  const {ui} = app, open = ui.team?.at === m.at && ui.team, task = open && chosenTask(view, ui);
  const running = view.teams.filter(t => t.at === m.at).map(t => {
    const r = t.running, name = proper(t.id), stops = planned(r, m.paused);
    return h('article', {class: 'mrow ed team', key: `team ${t.key}`, 'aria-label': name}, h('div', null, h('h3', null, name),
      h('small', null, `${t.agents.map(cap).join(', ')}${r.restless_until ? `. Until ${moment(r.restless_until)}` : ''}`), job(r), stops && h('p', {class: 'when'}, live(stops))),
    !['session', 'now'].includes(r.stops) && acts(press('Stop', () => act.stopTeam(t), 'halt', {'aria-label': `Stop ${name}`})));
  });
  if (!m.can || !m.crew.length || m.paused) return running;
  if (!open) return [running, h('div', {class: 'act', key: `new team ${m.at}`, 'data-team': m.at}, press('Put a team together', () => { ui.team = {at: m.at, agents: []}; ui.rest = null; ui.until = morning(); ui.task = ''; act.redo(`[data-team="${m.at}"] input`); }))];
  const agents = m.crew.filter(a => open.agents.includes(a.id));
  const tick = a => h('label', {class: 'tick', key: a.id}, h('input', {type: 'checkbox', checked: open.agents.includes(a.id),
    onchange: e => { open.agents = e.target.checked ? [...open.agents, a.id] : open.agents.filter(x => x !== a.id); act.redo(); }}), cap(a.id));
  return [running, h('div', {class: 'mrow ed', key: `new team ${m.at}`, 'data-team': m.at}, h('div', {class: 'pan', role: 'group', 'aria-label': 'Put a team together'}, h('b', null, 'Put a team together'),
    m.crew.map(tick),
    h('label', null, 'Task', select([['', 'Choose one task'], ...taskChoices(view, '')], task, v => { ui.task = v; act.redo(); })),
    until(app, act),
    agents.length > 0 && !agents.some(a => a.can === 'review') && h('p', {class: 'bad'}, 'This team has no reviewer: its pull request waits for the reviewer of another squad.'),
    acts(press('Start', () => act.team(m, open.agents, Number(task)), 'hot', {'aria-label': 'Start the team', disabled: !(open.agents.length && task && ends(ui))}), press('Cancel', () => { ui.team = null; act.redo(`[data-team="${m.at}"] button`); })),
    h('small', null, 'The agents take turns in the order that you ticked them. It uses your plan until the task ends, or until this time.')))];
}
export function stars(app, view, act) {
  const able = view.computers.filter(m => m.crew.length), [what] = app.route.rest;
  if (able.length && (what === 'edit' || what === 'new')) return editing(app, view, act, what);
  if (!view.constellations.length && !able.length) return empty('No constellations yet.', 'Set one up on your computer. It shows here.');
  return [able.length > 0 && h('div', {class: 'hd', key: 'hd'}, head('Constellations'), press(app.ui.draft.length ? 'Edit: not saved yet' : 'Edit', () => act.go('stars/edit'))),
    lines.stray(view),
    !view.constellations.length && dim('No constellations yet. Tap “Edit” to make one.'),
    view.computers.map(m => [view.computers.length > 1 && computer(view, act, m), view.constellations.map((c, i) => c.at === m.at && constellation(app, view, act, c, i)), teams(app, view, act, ahead(view, app.waiting.filter(p => p.repo === app.repo)).computers.find(x => x.at === m.at) ?? m)]),
    ahead(view, app.waiting.filter(p => p.repo === app.repo)).computers.map(m => m.messages && messages(app, act, m, view.computers.length > 1)),
    view.computers.map(m => m.supervisor && supervisor(app, view, act, m))];
}

// The supervisor of one computer: what the person writes to it, and what it replied. The page can end its time, and cannot
// start one: that is the person's, at that computer. With none on, no message is taken.
function supervisor(app, view, act, m) {
  const id = `watch ${m.at}`, many = view.computers.length > 1, {on, started, until} = m.supervisor;
  const sent = ahead(view, app.waiting.filter(p => p.repo === app.repo)).computers.find(x => x.at === m.at)?.supervisor ?? m.supervisor;
  const where = app.client?.local ? 'You switch it on in this app, under Repositories.' : 'You switch it on at that computer: in the pulsar app under Repositories, or with “pulsar supervisor on”.';
  const state = !on ? `No supervisor is on, so it takes no message. ${where}`
    : sent.asked ? 'It ends when that computer has your request.' : `${until ? `On until ${moment(until)}.` : 'It is on.'} It reads a message within 2 minutes.`;
  return h('div', {class: 'mrow ed', key: id}, h('div', null, h('b', null, many ? `Supervisor: ${m.name}` : 'Supervisor'), h('small', null, state)),
  on && started && !sent.asked && acts(press('Turn off', () => act.supervisorOff(m), null, {'aria-label': `Turn off the supervisor${many ? ` of ${m.name}` : ''}`})),
  sent.messages.map(x => h('div', {class: 'said'}, h('p', null, h('b', null, 'You: '), x.text), h('p', {class: x.reply ? '' : 'dim'}, x.reply ? [h('b', null, 'Supervisor: '), x.reply] : 'No reply yet.'))),
  on && [field(app, id, 'Write to the supervisor', 2, {placeholder: 'For example: how is it going?'}),
    acts(press('Send', () => written(app.ui.text[id], v => act.write(m, v, id)), null, {'aria-label': `Send to the supervisor${many ? ` of ${m.name}` : ''}`}))]);
}

// The switch for pulsar's own message to the phone, and the hours in which none comes.
function messages(app, act, m, many) {
  const [from, to] = app.ui.quiet?.[m.at] ?? (m.messages.quiet ? m.messages.quiet.split('-') : ['', '']);
  const hour = (at, label) => h('label', null, label, h('input', {type: 'time', value: at ? to : from, onchange: e => act.quiet(m, at ? [from, e.target.value] : [e.target.value, to])}));
  return h('div', {class: 'mrow ed', key: `messages ${m.at}`}, h('div', null, h('b', null, many ? `Phone messages: ${m.name}` : 'Phone messages'),
    h('small', null, m.messages.on ? 'One message when something waits for you.' : 'Off. Each question calls you at once.'),
    m.messages.on && h('div', {class: 'two'}, hour(0, 'Quiet from'), hour(1, 'to'))),
  acts(press(m.messages.on ? 'Turn off' : 'Turn on', () => act.messages(m, !m.messages.on, m.messages.quiet), null, {'aria-label': `${m.messages.on ? 'Turn off' : 'Turn on'} phone messages${many ? ` of ${m.name}` : ''}`})));
}

// All constellations in a list. What the person changes is a draft on this page, until "Save".
function editing(app, view, act, what) {
  const {draft} = app.ui, of = (at, id, did) => draft.some(d => d.at === at && d.body.constellation === id && d.what === `constellation-${did}`);
  const then = ahead(view, draft.filter(d => !/-(remove|back)$/.test(d.what)));
  if (what === 'new') return making(app, then, act, then.computers.filter(m => m.crew.length));
  const line = (key, name, small, ...buttons) => h('div', {class: 'mrow ed', key}, h('div', null, h('b', null, name), small.map(x => x && h('small', null, x))), acts(buttons));
  const one = (c, m) => {
    const name = proper(c.id), more = {'aria-label': `Remove ${name}`}, who = c.agents.map(a => cap(a.id)).join(', '), time = c.by_hand ? 'By hand only' : times(c);
    if (of(c.at, c.id, 'remove')) return line(c.key, name, [live(c.own ? 'Deleted for good when you save' : 'Removed when you save')], press('Keep it', () => act.undraft(c.at, c.id), null, {'aria-label': `Keep ${name}`}));
    if (of(c.at, c.id, 'add')) return line(c.key, name, [who, time, live('New when you save')], press('Remove', () => act.undraft(c.at, c.id), 'end', more));
    return line(c.key, name, [who, time, c.soon ? live(c.soon) : draft.some(d => d.at === c.at && d.body.constellation === c.id) ? live('Changed when you save') : copiesOf(c).length > 0 && 'It runs now. Stop it before you remove it.'],
      m.crew.length > 0 && !c.soon && press('Change', () => act.change(c), null, {'aria-label': `Change ${name}`}), m.crew.length > 0 && !c.soon && !copiesOf(c).length && press('Remove', () => act.remove(c), 'end', more));
  };
  return [h('div', {class: 'hd', key: 'hd'}, back('stars', 'Constellations'), head('Edit constellations'), press('New', act.fresh, 'hot')),
    then.computers.map(m => [then.computers.length > 1 && h('h3', {class: 'pc', key: `pc ${m.at}`}, m.name), then.constellations.filter(c => c.at === m.at).map(c => one(c, m)),
      m.removed.map(id => of(m.at, id, 'back') ? line(`gone ${m.at} ${id}`, proper(id), [live('Comes back when you save')], press('Leave it out', () => act.undraft(m.at, id), null, {'aria-label': `Leave ${id} out`}))
        : line(`gone ${m.at} ${id}`, proper(id), ['Removed'], press('Bring back', () => act.bring(m, id), null, {'aria-label': `Bring back ${id}`})))]),
    h('div', {class: 'save', key: 'save'}, acts(press('Save', act.saveAll, 'go', {disabled: !draft.length}), press('Cancel', act.leaveAll)))];
}

// When it starts, in words.
function times(c) {
  const when = schedule(c.schedule);
  return when ? `${dayname(when.days)} at ${when.time}${place(c.timezone)}` : c.next ? `Next: ${moment(c.next)}` : c.schedule ? 'At its own times' : 'No time set';
}

// A new constellation, or one with other agents or another time: agents that the project has, in the order of the taps.
const CAN = {code: 'Writes code', review: 'Reviews', plan: 'Plans', research: 'Researches', challenge: 'Tests answers'};
function making(app, view, act, able) {
  const m = app.ui.made ??= {at: able[0].at, name: '', agents: [], days: 'hand', time: '22:00'}, {crew, removed} = able.find(x => x.at === m.at) ?? able[0];
  const of = id => crew.find(a => a.id === id), picked = m.agents.map(of).filter(Boolean), id = named(m.name), set = more => { Object.assign(m, more); act.redo(); };
  const tap = a => set({agents: m.agents.includes(a) ? m.agents.filter(x => x !== a) : [...m.agents, a]});
  const old = view.constellations.find(c => c.key === m.of), when = [['hand', 'By hand only'], ...(m.days === 'own' ? [['own', 'At its own times']] : []), ...DAYS];
  const taken = !old && (view.constellations.some(c => c.at === m.at && c.id === id) || of(id)), gone = !old && removed.includes(id), k = picked.findIndex((a, i) => ({code: 'review', research: 'challenge'})[a.can] === (picked[i + 1]?.can ?? ''));
  return [h('article', {class: 'map make', key: 'make'},
    h('header', null, back('stars/edit', 'Edit constellations'), h('div', null, head(id ? proper(id) : 'A new constellation'), h('small', null, 'Tap the agents in the order in which they work.'))),
    picked.length > 0 && lines.chart({id: id || 'new', agents: picked, loop: k < 0 ? [] : [picked[k].id, picked[k + 1].id], on: true, by_hand: false, running: null, ...(old ? relined(old, m.agents) : {first: [], lines: []})}, 0, app.width,
      a => word(CAN, a.can) ?? '', null, id => { if (of(id)) tap(id); }, l => ({words: l.mark ? `Label ${l.mark}` : 'All other tasks'})),
    h('div', {class: 'low'},
      h('div', {class: 'pick'}, crew.map(a => { const n = m.agents.indexOf(a.id) + 1; return h('button', {type: 'button', key: a.id, 'aria-pressed': String(n > 0), onclick: () => tap(a.id)}, h('span', null, h('strong', null, cap(a.id)), h('i', null, n ? `Number ${n}` : CAN[a.can])), a.does && h('em', null, a.does)); })),
      picked.some(a => a.can === 'code') && !picked.some(a => a.can === 'review') && dim('Nobody reviews here. Its changes wait until a constellation with a reviewer runs.'),
      h('div', {class: 'pan'},
        !old && h('label', null, 'Name', h('input', {id: 'name', maxlength: 40, autocomplete: 'off', value: m.name, placeholder: 'For example: evening tests', oninput: e => set({name: e.target.value})})),
        (taken || gone) && h('p', {class: 'bad', role: 'alert'}, gone ? 'You removed one with this name. Bring it back, or choose another name.' : 'This name is taken.'),
        !old && able.length > 1 && h('label', null, 'Computer', select(able.map(x => [x.at, x.name]), m.at, at => set({at, agents: []}))),
        h('div', {class: 'two'}, h('label', null, 'When', select(DAYS.some(d => d[0] === m.days) || ['hand', 'own'].includes(m.days) ? when : [...when, [m.days, dayname(m.days)]], m.days, days => set({days}))),
          !['hand', 'own'].includes(m.days) && h('label', null, 'Time', h('input', {type: 'time', value: m.time, onchange: e => { if (e.target.value) set({time: e.target.value}); }})))),
      acts(old ? press('OK', () => act.keep(old, m), 'go', {disabled: !picked.length}) : press('Add', () => act.make(m), 'go', {disabled: !id || taken || gone || !picked.length}),
        old?.changed && press('Own agents', () => act.reset(old), null, {'aria-label': 'Use the project’s own agents'})),
      dim(old ? 'It holds for this computer only, from the next pass. ' : 'It is on this computer only. ', 'For a new kind of agent, type /pulsar:agent in your coding agent.')))];
}

// With several computers, each has its own agents and its own switches.
const computer = (view, act, m) => h('header', {class: 'pc', key: `pc ${m.at}`}, h('div', null, h('h2', null, m.name),
  h('small', null, isOld(m.written) ? `Last seen ${ago(m.written)}. It may be off.` : stop(m) !== m.paused ? (stop(m) ? 'Pauses when it has your request.' : 'Resumes when it has your request.') : m.paused ? 'Paused. Nothing starts here.' : 'Its own agents'), runs(m) !== m.name && h('small', null, `Pulsar ${m.runner}`)),
press(stop(m) ? 'Resume' : 'Pause', () => act.pause(!stop(m), m), null, {'aria-label': `${stop(m) ? 'Resume' : 'Pause'} ${m.name}`}));

// What ends the run, and whether the computer knows it. Also a pause ends it after the present session.
const planned = (r, paused) => r.asked ? `${plan(r) || 'Goes on'}, when your computer has your request` : plan(r) || paused && `${plan({...r, stops: 'session'})}, because Pulsar is paused`;
// What the restless switch says while the constellation runs.
const during = r => !r.restless_until ? 'You can start it when this run has ended' : r.stops === 'now' ? 'This run ends now' : r.stops ? `Switch it on to go on until ${moment(r.restless_until)}` : `Until ${moment(r.restless_until)}`;

const LAST = {ok: 'all went well', blocked: 'it stopped early', failed: 'it failed'};
const several = (n, one) => `${n} ${n === 1 ? one : `${one}s`}`;
// When the card's constellation runs, in a short list. A row without a value is left out.
function facts(view, c, paused) {
  const next = c.by_hand || !c.on ? 'When you switch it on' : !paused && moment(c.next);
  const last = c.last && moment(c.last.ended) && [`${moment(c.last.ended)}, ${word(LAST, c.last.outcome) ?? c.last.outcome}`, c.last.outcome !== 'ok' && c.last.line && `: ${cut(c.last.line, 120)}`].filter(Boolean).join('');
  // The tasks of its lines. Without lines, those with no label, when one of its agents writes code.
  const crew = view.computers.find(m => m.at === c.at)?.crew ?? [], marks = c.lines.length ? c.lines.map(l => l.mark) : c.agents.some(a => crew.find(x => x.id === a.id)?.can === 'code') ? [''] : [];
  const ready = view.tasks.filter(t => marks.includes(t.mark) && ['ready-for-agent', 'changes-requested'].includes(t.state)).length;
  const done = c.today && [c.today.sessions > 0 && several(c.today.sessions, 'session'), c.today.merged > 0 && `${several(c.today.merged, 'change')} merged`].filter(Boolean).join(', ');
  const rows = [['Next', next], ['Last', last], ['Waiting', ready > 0 && `${several(ready, 'task')} ready for it`], ['Today', done]].filter(x => x[1]);
  return rows.length > 0 && h('dl', {class: 'facts', key: 'facts'}, rows.map(([name, value]) => h('div', {key: name}, h('dt', null, name), h('dd', null, value))));
}

// A switch whose request is on its way: the word at it, and after a minute why it takes so long.
const turning = pend => `Turning ${pend.to ? 'on' : 'off'}`;
function slow(view, c, pend) {
  if (!pend || Date.now() - pend.since < 60e3) return null;
  const m = view.computers.find(x => x.at === c.at);
  return `${view.computers.length > 1 ? `The computer ${m.name}` : 'Your computer'} was last seen ${ago(m.written)}.`;
}

function constellation(app, view, act, c, ci) {
  const {agents, paused} = view.computers.find(m => m.at === c.at);
  const {ui} = app, name = proper(c.id), r = c.running, chosen = ui.agent?.[0] === c.key ? ui.agent[1] : null, agent = c.agents.find(a => a.id === chosen), line = lines.chosenLine(c, chosen);
  const kit = a => agents.find(x => x.id === a.harness);
  const model = a => (kit(a)?.models.find(m => m.id === a.model)?.name ?? a.model).split(',')[0];
  // With one copy the card is as it always was. With more, each has a row of its own.
  const all = copiesOf(c), many = c.copies.length > 0;
  const mine = (app.waiting ?? []).filter(p => p.repo === app.repo), top = pendingSwitch(mine, switchKey('top', c)), bottom = pendingSwitch(mine, switchKey('restless', c));
  const rest = bottom ? !bottom.to : !!(c.rest || r?.restless_until && !r.stops), rests = ui.rest === c.key && !r && !c.soon && !paused;
  // A run that is not told to stop after its session counts as on, as does a timer that is on.
  const is = all.some(x => !['session', 'now'].includes(x.running.stops)) || (!c.by_hand && c.on) || !!(rest && !r) || !!(c.by_hand && c.soon);
  const checked = top ? !top.to : is, stuck = !top && !is && c.by_hand && (paused || r?.stops === 'now');
  const why = slow(view, c, top) || slow(view, c, bottom);
  const say = c.soon ? live(c.soon) : !many && r && planned(r, paused) && live(planned(r, paused));
  // What a computer from before cannot do is not offered to it.
  const {can} = view.computers.find(m => m.at === c.at);
  const form = () => {
    const task = can ? chosenTask(view, ui) : '';
    return h('div', {class: 'pan in-rl'},
      until(app, act),
      can && h('label', null, 'What it works on', select([['', 'All open tasks'], ...taskChoices(view, 'One task alone: ')], task, v => { ui.task = v; act.redo(); })),
      !task && h('label', null, 'What goes first', select([['', `Your ranking${view.milestones[0] ? `: ${view.milestones[0].short}` : ''}`], ['fast', 'Most merges: small tasks first'], ['even', 'Even progress on all milestones'], ['any', 'No order: the agents choose'],
        ...view.milestones.map(m => [String(m.number), `First: ${m.short}`])], ui.prefer, v => { ui.prefer = v; })),
      can && !task && h('label', {class: 'tick'}, h('input', {type: 'checkbox', checked: ui.stay, onchange: e => { ui.stay = e.target.checked; }}), 'Stay until the time is over'),
      !can && h('small', null, 'Update Pulsar on that computer to send a squad to one task, or to let it stay.'),
      acts(press('Start', () => { act.restless(c); act.redo(`#star-${ci} .rl`); }, 'hot', {'aria-label': 'Start restless run', disabled: !ends(ui)}), press('Cancel', () => { ui.rest = null; act.redo(`#star-${ci} .rl`); })),
      h('small', null, 'It uses your plan until then, for 7 days at most. The checks and the review stay the same with each choice.'));
  };
  return h('article', {class: all.length ? 'map now' : checked || c.by_hand ? 'map' : 'map off', key: c.key, id: `star-${ci}`},
    h('header', null, h('div', null, h('h3', {tabindex: -1}, name), h('small', null, c.does)),
      h('span', {class: 'state', role: 'status'}, top ? turning(top) : !checked && 'Off'),
      h('button', {type: 'button', class: 'sw', role: 'switch', 'aria-checked': String(checked), 'aria-busy': String(!!top), disabled: stuck, 'aria-label': `${name} ${c.by_hand ? 'run' : 'timer'}`,
        onclick: () => top ? act.takeBack(c, 'top') : act.flip(c, !checked)}, top && h('i', {'aria-hidden': 'true'}))),
    lines.chart(c, ci, app.width, a => [model(a), a.effort].filter(Boolean).join(', '), chosen, id => { ui.agent = chosen === id ? null : [c.key, id]; act.redo(); }, lines.load(view, c)),
    h('div', {class: 'low'}, !many && r && job(r),
    say && h('p', {class: 'when'}, say, !many && r?.stops && r.stops !== 'now' && r.undo && press('Undo', () => act.goOn(c), 'txt', {'aria-label': `Undo the stop of ${name}`})),
    stuck && paused && h('p', {class: 'when'}, 'Resume Pulsar first'),
    why && h('p', {class: 'when'}, live(why)),
    facts(view, c, paused),
    many && all.map(x => copy(view, act, name, c, x, paused)),
    c.lines.length > 0 && lines.rule(c),
    agent && panel(agents, act, c, agent, kit(agent)), line && lines.tasks(view, act, c, line)),
    // A row of its own under the rest: it changes how the whole constellation works. What it asks opens below it.
    !many && h('button', {type: 'button', class: 'rl', role: 'switch', 'aria-checked': String(rest), 'aria-busy': String(!!bottom), 'aria-label': `${name} restless`,
      disabled: !bottom && (r ? !(r.restless_until && r.undo && r.stops !== 'now') : !!c.soon || paused),
      onclick: () => { if (bottom) act.takeBack(c, 'restless'); else if (r) (rest ? act.stopRound : act.goOnRestless)(c); else { ui.rest = rests ? null : c.key; ui.team = null; ui.until = morning(); ui.task = ''; ui.stay = false; act.redo(); } }},
    endless(), h('span', null, 'Restless', h('small', null, bottom ? turning(bottom) : r ? during(r) : paused ? 'Resume Pulsar first' : 'Starts again each time it ends')), h('i')),
    !many && rests && form(),
    all.length > 0 && !c.soon && squads(act, name, c, all, paused));
}

// How many copies are at work. Plus starts one more like the first, minus stops the newest one after its session.
function squads(act, name, c, all, paused) {
  const stay = all.filter(x => !['session', 'now'].includes(x.running.stops)), leaving = all.filter(x => x.running.stops === 'session').map(x => `${name} ${x.letter}`);
  const off = !c.most ? 'Update Pulsar on this computer to start another' : paused ? 'Resume Pulsar first' : c.starting ? 'Your computer starts one more' : all.length >= c.most && `${c.most} run at once at most. You change that on your computer`;
  const note = off || leaving.length > 0 && `${leaving.join(' and ')} ${leaving.length === 1 ? 'stops' : 'stop'} after this session`;
  return h('div', {class: 'count', key: 'count', role: 'group', 'aria-label': `Copies of ${name} at work`},
    h('span', null, 'Copies at work', note && h('small', null, note)),
    press('−', () => act.fewer(c), null, {disabled: stay.length < 2, 'aria-label': `One copy of ${name} less`}),
    h('b', null, String(stay.length)),
    press('+', () => act.another(c), null, {disabled: !!off, 'aria-label': `One more copy of ${name}`}));
}

// What an agent does now, with its link.
function job(r) {
  const task = /\/(\d+)$/.exec(r.url)?.[1];
  // With no agent at work, such as in a wait for a usage limit, the sentence stands alone.
  const does = r.does && (r.agent ? r.does[0].toLowerCase() + r.does.slice(1) : r.does).replace(/[^.!?]$/, '$&.');
  return h('p', {class: 'job'}, r.agent && [h('b', null, cap(r.agent)), ' '], does || 'is at work.', ' ', link(r.url, task && !r.does.includes(`#${task}`) ? `#${task}` : 'See it'), r.task > 0 && h('small', {class: 'on'}, `For task #${r.task} alone`), r.branch && h('small', {class: 'on'}, `Its work goes to ${r.branch}`));
}
const FIRST = {'': 'your ranking', '*fast': 'small tasks first', '*even': 'even progress', '*any': 'no order'};
// One of several copies: its letter, its end, what goes first, what it does, and its own stop.
function copy(view, act, name, c, x, paused) {
  const r = x.running, stops = planned(r, paused), whole = `${name} ${x.letter}`;
  return h('div', {class: 'copy', key: `copy ${x.letter}`, role: 'group', 'aria-label': whole},
    h('div', null, h('h4', null, whole), h('small', null, `${r.restless_until ? `Until ${moment(r.restless_until)}` : 'One run'} · ${word(FIRST, r.prefer) ?? `first: ${r.prefer}`}`)),
    !['session', 'now'].includes(r.stops) && press('Stop', () => act.stopCopy(c, x), 'halt', {'aria-label': `Stop ${whole}`}),
    job(r), stops && h('p', {class: 'when'}, live(stops), r.stops && r.stops !== 'now' && r.undo && press('Undo', () => act.copyGoesOn(c, x), 'txt', {'aria-label': `Undo the stop of ${whole}`})));
}

function panel(agents, act, c, a, kit) {
  const set = (key, value) => act.set(c, a, key, value, `${cap(a.id)} changed in ${proper(c.id)}`);
  const ready = agents.filter(x => x.ready), pair = l => l.map(x => [x, cap(x).replaceAll('-', ' ')]);
  const count = (key, min, max) => h('input', {type: 'number', inputmode: 'numeric', min: Math.min(min, a[key]), max: Math.max(max, a[key]), value: a[key],
    onchange: e => { if (e.target.checkValidity() && e.target.value) set(key, Number(e.target.value)); else e.target.value = a[key]; }});
  return h('div', {class: 'pan', key: a.id}, h('b', null, `${cap(a.id)} in ${proper(c.id)}`),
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

// --- Report: what each constellation did in the last day.
const ENDS = {merged: 'Merged', 'in-review': 'In review', waits: 'Waits for you', 'in-progress': 'In progress', stopped: 'Stopped'};
export function report(app, view, act) {
  const quiet = view.constellations.filter(c => !view.report.some(p => p.constellation === c.id && p.at === c.at));
  return [h('h2', {class: 'rh', tabindex: -1, key: 'rh'}, 'Last 24 hours'),
    // Closed, each constellation is one line. Open, each of its results is one line, and opens too.
    view.report.map(p => { const top = [h('h3', null, proper(p.constellation), on(view, p)), h('small', null, p.line)], key = `p ${p.at} ${p.constellation}`;
      return p.items.length ? h('details', {class: 'proc', key}, h('summary', null, top), p.items.map(i => result(app, act, i, view.merged))) : h('section', {class: 'proc', key}, top); }),
    quiet.length > 0 && h('section', {class: 'proc', key: 'quiet'}, h('h3', null, 'Did not run'), h('small', null, quiet.map(c => proper(c.id) + on(view, c)).join(', '))),
    !view.report.length && !quiet.length && h('p', {class: 'dim proc', key: 'none'}, 'Nothing ran.'),
    week(view)];
}

// The last week of each goal. A state of an older pulsar has none, and then nothing is said.
function week(view) {
  const goals = view.week?.goals.map(g => [g, view.milestones.find(m => m.number === g.number)]).filter(([, m]) => m);
  if (!goals?.length) return null;
  const whose = view.computers.length > 1 ? 'the computers that write here' : 'this project’s computer';
  return [h('h2', {class: 'rh', key: 'wh'}, 'Last week'),
    goals.map(([g, m]) => h('section', {class: 'proc week', key: `w ${g.number}`}, h('h3', null, m.short), weekly(g).map(line => h('small', {key: line}, line)),
      g.count > 0 && h('p', null, g.merged.map((p, i) => [i > 0 && ' ', link(p.url, `#${p.number}`)]), g.count > g.merged.length && ` and ${g.count - g.merged.length} more`))),
    h('p', {class: 'dim', key: 'of'}, `Costs are of the sessions of ${whose} only.`, ' A goal has the cost of the sessions that noted its tasks.', otherCost(view.week) && ` ${otherCost(view.week)}`, view.week.partial && ' The week was too large to read whole, so its numbers are too low.')];
}

const labelled = name => `[aria-label=${JSON.stringify(name)}]`;
const SHOWS = {image: 'picture', compare: 'picture', video: 'video', chart: 'chart'};
// A merged change of the agents can be taken back. What follows stands there before the second tap.
function undo(app, act, i, merged) {
  const back = i.state === 'merged' && merged.find(m => m.number === i.number)?.back, id = `back ${i.id}`;
  if (!back) return null;
  if (back.shipped) return h('p', null, 'It is in your main branch, so only you can undo it: ', link(i.url, 'Take it back on GitHub'));
  if (app.ui.undoing !== i.id) return h('div', null, press('Take it back', () => act.undoing(i), 'txt', {'aria-label': `Take it back: ${i.title}`}));
  return [h('p', null, back.conflict ? 'Later work stands on this change. No pull request opens: a builder undoes it by hand. Its task opens again.'
    : 'A pull request that undoes this change goes through the usual review. Its task opens again with your reason.'),
  back.later.length > 0 && h('ul', null, back.later.map(l => h('li', null, `#${l.number} ${l.title}`))),
  field(app, id, 'Why do you take it back?', 2),
  acts(press('Take it back', () => written(app.ui.text[id], v => act.undoChange(i, v, id)), 'go'), press('Keep it', () => { app.ui.undoing = null; act.redo(labelled(`Take it back: ${i.title}`)); }))];
}

function result(app, act, i, merged) {
  const {ui} = app, id = `about ${i.id}`, open = ui.about?.id === i.id && ui.about;
  return h('details', {class: 'res', key: i.id},
    h('summary', null, h('b', null, i.title), h('small', {class: i.state === 'waits' && 'live'}, [word(ENDS, i.state) ?? cap(i.state), word(SHOWS, i.media?.kind) && `with a ${SHOWS[i.media.kind]}`, i.say.at(-1)?.who === 'agent' && 'your question has an answer'].filter(Boolean).join(', '))),
    h('article', null, h('p', null, i.text, i.number > 0 && [' ', number(i)]),
    media(i.media),
    talked(i.say, 'The agent answers at its next session.'),
    !open && undo(app, act, i, merged),
    open ? [field(app, id, 'Your question', 2, open.at != null && {placeholder: `What about this moment, at ${second(open.at)}?`}),
      acts(press('Send', () => written(ui.text[id], v => act.about(i, v, id)), 'go'), press('Cancel', () => { ui.about = null; act.redo(labelled(`Ask about it: ${i.title}`)); }))]
      : h('div', null, press('Ask about it', e => act.wonder(i, e.target), 'txt', {'aria-label': `Ask about it: ${i.title}`}))));
}

// --- Work: the milestones first, the rest folded under them.
const far = m => !m.total ? 'Not started' : m.done === m.total ? `All ${m.total} tasks done` : `${m.done} of ${m.total} tasks done`;
export function work(app, view, act) {
  const [what, id] = app.route.rest, m = view.milestones.find(x => String(x.number) === what);
  if (what === 'talk') { const t = view.talks.find(x => x.id === id); if (t) return talk(app, act, t); }
  if (what === 'jobs' && jobs.some(view)) return jobs.jobs(app, view, act);
  if (what === 'new' || (m && id === 'change')) return wish(app, act, m);
  if (m) return milestone(app, view, act, m);
  const {order, sure} = app.ui, many = view.milestones.length > 1, now = ranks(view.milestones), groups = order ? arranged(view.milestones, order) : now;
  const numbers = groups.map(g => g.map(x => x.number)), said = g => JSON.stringify(g.map(x => x.map(m => m.number).sort())), same = said(groups) === said(now);
  return [
    h('div', {class: 'hd', key: 'hd'}, order && back(() => { act.stay(); act.redo('h2'); }, 'Milestones'), head(order ? 'Change the order' : 'Milestones'), !order && many && press('Change order', () => { act.move(numbers); act.redo('h2'); }), !order && press('New', () => act.go('work/new'), 'hot')),
    view.talks.filter(t => t.status !== 'done').map(t => h('button', {type: 'button', class: 'mrow', key: t.id, onclick: () => act.go(`work/talk/${t.id}`)}, h('b', null, cut(t.wish || 'Interview', 90)),
      live(word({asking: 'The planner has a question', draft: 'The draft waits for your yes', failed: 'The interview stopped', saving: 'The planner writes it'}, t.status) ?? 'The planner thinks'))),
    many && h('p', {class: 'dim', key: 'how'}, 'The agents work on number 1 first. Two with the same number are equally important.'),
    groups.map((group, n, all) => group.map(x => h('div', {class: 'mrow rank', key: `m${x.number}`},
      h('b', {class: 'nr', 'aria-label': `Rank ${n + 1}`}, n + 1),
      h(order ? 'div' : 'button', {type: !order && 'button', class: 'open', onclick: order ? null : () => act.go(`work/${x.number}`)}, h('b', null, x.short), !order && x.plain && h('span', null, x.plain), h('small', null, far(x), date(x.due) && `, due ${date(x.due)}`), !order && x.ends && h('small', null, doneBy(x.ends)), !order && x.way && h('small', {class: 'on'}, onBranch(x.way))),
      order && h('div', {class: 'move'}, [[-1, 'higher', 'M4 10l5-5 5 5'], [1, 'lower', 'M4 6l5 5 5-5']].map(([by, word, d]) =>
        h('button', {type: 'button', 'aria-label': `${x.short}: ${word}`, disabled: group.length < 2 && !all[n + by], onclick: () => act.move(moved(groups, x, by))}, h('svg', {viewBox: '0 0 18 16', 'aria-hidden': 'true'}, h('path', {d}))))),
      bar(x.done, x.total)))),
    order && h('div', {class: 'save', key: 'save'}, sure ? [h('b', null, 'Use this order from now on?'), acts(press('Yes, use it', () => act.rank(numbers), 'hot'), press('Not yet', () => act.sure(false)))]
      : acts(press('Save', () => act.sure(true), 'go', {disabled: same, 'aria-label': 'Save the order'}), press('Cancel', () => { act.stay(); act.redo('h2'); }))),
    !view.milestones.length && h('p', {class: 'dim', key: 'no'}, 'No milestones yet. Make one with the planner.'),
    !order && jobs.entry(view, act),
    lists(app, view, act)];
}

// --- The branches of a goal. A state of an older pulsar has no `way`, and then nothing is said of them.
const WHEN = {'each change': 'at each change', 'goal done': 'when the goal is done', never: 'never'};
const count = n => typeof n !== 'number' ? 'how far ahead is not known' : n === 1 ? '1 change ahead' : `${n} changes ahead`;
const onBranch = w => w.fault ? 'Its branch cannot be read, so its tasks wait' : `On ${w.branch}, ${count(w.ahead)}`;

// The way of the work, from the goal's branch to the default branch. A screen reader gets the same as a sentence.
function path(w) {
  const stops = [...new Set([w.branch, w.next, w.main])];
  return h('div', {class: 'path', role: 'img', 'aria-label': `The work is collected on ${stops[0]}${stops.slice(1).map(s => `, then goes into ${s}`).join('')}.`},
    stops.map((s, i) => [i > 0 && h('i', {'aria-hidden': 'true', key: `to ${s}`}, '→'), h('code', {'aria-hidden': 'true', key: s}, s)]));
}

// The due date as a row of the same list. Its field opens with "Change".
function due(app, act, m) {
  const open = app.ui.date === m.number;
  return h('div', {key: 'due'}, h('dt', null, 'Due'),
    h('dd', null, open ? h('input', {type: 'date', 'aria-label': 'Due', value: m.due, onchange: e => { if (goodDate(e.target.value)) { app.ui.date = null; act.due(m, e.target.value); } }}) : date(m.due) || 'No date'),
    press(open ? 'Cancel' : 'Change', () => { app.ui.date = open ? null : m.number; act.redo(); }, null, {'aria-label': open ? 'Keep the due date' : 'Change the due date'}));
}

const CHANGE_BRANCH = '[aria-label="Change the branch"]';
function branches(app, act, m) {
  const w = m.way, {ui} = app;
  if (!w) return h('dl', {class: 'facts rows', key: 'branch'}, due(app, act, m));
  const now = {branch: w.set_branch, next: w.set_next, ask: w.ask || 'goal done'};
  const open = ui.way?.number === m.number, typed = open && {...now, ...ui.way.to};
  // Only a branch of its own goes on to another one. The usual branch goes into the default one.
  const own = open && !!typed.branch && typed.branch !== w.usual, to = open && {...typed, next: own ? typed.next : ''};
  const set = (key, value) => { ui.way.to[key] = value; act.redo(); };
  // No `maxlength`: a browser cuts a pasted name there and says nothing, and the program takes the cut one.
  const long = open && [to.branch, to.next].some(name => name.length > LONGEST_BRANCH);
  const branch = (key, label) => h('label', null, label, h('input', {id: `way-${key}`, autocomplete: 'off', autocapitalize: 'off', spellcheck: 'false', placeholder: 'The usual one', value: typed[key], oninput: e => set(key, e.target.value.trim())}));
  // A line that cannot be read is repaired by a save, also of the usual values.
  const changed = open && (w.fault || Object.keys(now).some(k => to[k] !== now[k]));
  return h('section', {class: 'way-of', key: 'branch'},
    h('dl', {class: 'facts rows', key: 'rows'},
      h('div', {key: 'branch'}, h('dt', null, 'Branch'), h('dd', null, w.fault ? 'It cannot be read' : w.branch), !open && press('Change', () => { ui.way = {number: m.number, to: {}}; act.redo('#way-branch'); }, null, {'aria-label': 'Change the branch'})),
      due(app, act, m)),
    w.fault ? h('p', {class: 'bad', role: 'alert'}, `Its tasks wait: ${w.fault}`)
      : [path(w), h('p', null, `${typeof w.ahead === 'number' ? `${cap(count(w.ahead))} of ${w.next}` : `How far it is ahead of ${w.next} is not known`}. You are asked ${word(WHEN, w.ask) ?? w.ask}.`)],
    w.changes?.length > 0 && h('details', {key: 'changes'}, h('summary', null, 'The changes that are ahead'), w.changes.map(c => h('p', {key: c.number}, link(c.url, `#${c.number} ${c.title}`)))),
    open && h('div', {class: 'pan'},
        branch('branch', 'The work is collected on'), own && branch('next', 'Then it goes into'),
        h('label', null, 'Ask me to merge', select(Object.entries(WHEN), to.ask, v => set('ask', v), {'aria-label': 'Ask me to merge'})),
        long && h('p', {class: 'bad', role: 'alert'}, `A branch name has at most ${LONGEST_BRANCH} signs.`),
        changed && !long && h('p', {role: 'status'}, `New tasks will be collected on ${to.branch || 'the usual branch'}, and go into ${own ? to.next || 'the usual branch' : w.main}. You are asked ${WHEN[to.ask]}. Tasks at work keep their branch.`),
        acts(press('Save', () => { ui.way = null; act.way(m, to); act.redo(CHANGE_BRANCH); }, 'go', {disabled: !changed || long}), press('Cancel', () => { ui.way = null; act.redo(CHANGE_BRANCH); }))));
}

function milestone(app, view, act, m) {
  const open = view.talks.find(t => t.about === String(m.number) && t.status !== 'done'), closing = app.ui.closing === m.number;
  return h('div', {class: 'mile', key: `m${m.number}`}, h('div', {class: 'hd'}, back('work', 'Milestones'), head(m.short),
    menu(`More about ${m.short}`, [press(closing ? 'Tap again to close' : 'Close it', () => { if (closing) { app.ui.closing = null; act.close(m); } else { app.ui.closing = m.number; act.redo(); } }, 'halt'),
      dim(m.done < m.total ? 'When you close it, its open tasks go to the general list.' : 'It stays open until you close it, because work can come back.')], {key: `close ${m.number}`})), h('p', null, m.plain),
    h('div', {class: 'far'}, bar(m.done, m.total), h('small', null, far(m)), m.ends && h('small', null, doneBy(m.ends))),
    m.done_when.length > 0 && [h('h3', null, 'Done when'), h('ul', null, m.done_when.map(x => h('li', null, x)))],
    branches(app, act, m),
    acts(press(open ? 'Go on' : 'Change it', () => act.go(open ? `work/talk/${open.id}` : `work/${m.number}/change`), null, {'aria-label': open ? 'Go on with the planner' : 'Change with the planner'}), link(m.url, 'GitHub', {class: 'btn', 'aria-label': `GitHub: ${m.short}`})));
}

const line = (title, small, side, cls) => h('div', {class: 'row'}, h('div', null, h('b', null, title), small && h('small', null, small)), h('span', {class: cls}, side));
// A closed list shows its name and number, and makes no rows: hundreds of them cost a slow phone a second.
function fold(app, act, name, rows, none, n) {
  const open = app.ui.folds.includes(name), items = open ? rows() : [];
  return h('details', {key: name, open, ontoggle: e => { if (e.target.open !== open) act.fold(name, e.target.open); }},
    h('summary', null, name, n > 0 && h('span', {class: 'num'}, ` (${n})`)), open && (items.length ? items : dim(none)));
}

// What the computers did with the last requests. Who has the page's token can send one too, and GitHub names the owner then: so the others are marked.
const DID = {another: 'One more copy', 'copy-stop': 'A stop of a copy', pause: 'Pause', resume: 'Resume', answer: 'An answer', set: 'A setting', 'run-once': 'One run', restless: 'A restless run', 'restless-stay': 'A restless run that stays', 'restless-task': 'A run for one task', team: 'A team', stop: 'Stop after this session', 'stop-round': 'Stop after this round', 'stop-undo': 'A stop undone',
  'constellation-add': 'A new constellation', 'constellation-agents': 'The agents of a constellation', 'constellation-remove': 'A constellation removed', 'constellation-back': 'A constellation back',
  rank: 'The order of the milestones', 'milestone-close': 'A milestone closed', 'milestone-due': 'The due date of a milestone', 'milestone-way': 'The branch of a milestone', 'talk-start': 'A new interview', 'talk-answer': 'An answer in an interview',
  'talk-create': 'A milestone from an interview', 'talk-cancel': 'An interview stopped', 'ask-about': 'A question about a result', 'task-line': 'A task on another line', 'job-stop': 'A job stopped', 'job-ask': 'A question about a job', 'news-close': 'News closed', 'take-back': 'A change taken back', 'line-back': 'A line to the squads taken back', messages: 'Phone messages', 'write-to-watch': 'A message to the supervisor', 'advice-back': 'Advice taken back', 'supervisor-off': 'The supervisor switched off'};
const mine = (app, r) => app.sent.some(x => x.id === r.id && same(r, x.sum));
const last = (app, view) => view.results.filter(r => r.when).sort((a, b) => a.when < b.when ? 1 : -1).slice(0, 30).map(r => line(Object.hasOwn(DID, r.what) ? DID[r.what] : 'A request that was not read',
  [moment(r.when) + on(view, r), !r.ok && 'Refused', r.text].filter(Boolean).join('. '), mine(app, r) ? 'This device' : `Not this device${r.by && r.by !== app.client.me ? `: ${r.by}` : ''}`, mine(app, r) ? 'tag' : 'tag w'));

function lists(app, view, act) {
  const cost = r => r.cost ? `$${r.cost.toFixed(2)}` : '';
  return h('div', {class: 'rest', key: 'rest'},
    view.stands && fold(app, act, 'Told to the squads', () => told(app, view, act), 'Nothing is told to a squad, and no order holds.', view.standing.filter(x => !x.end).length),
    fold(app, act, 'Tasks in progress', () => view.tasks.map(t => line(t.title, (word(lines.WORDS, t.state) ?? cap(t.state).replaceAll('-', ' ')) + (t.by && t.by !== view.computers[0].name || view.computers.length > 1 && t.by ? `: ${t.by}` : '') + (t.branch ? `, on ${t.branch}` : ''), number(t), 'tag')), 'No task is in progress.', view.tasks.length),
    fold(app, act, 'Merged', () => view.merged.map(t => line(t.title, moment(t.when), number(t), 'tag')), 'Nothing merged yet.', view.merged.length),
    fold(app, act, 'Last requests', () => [...last(app, view), view.results.some(r => r.when && !mine(app, r)) && dim('Your other devices are “not this device” too. You sent none of these? Delete the token on GitHub.')].filter(Boolean), 'No request yet.', last(app, view).length),
    fold(app, act, 'Runs', () => [...view.runs.map(r => [
      line(proper(r.constellation) + on(view, r), [moment(r.started), r.line].filter(Boolean).join('. '), r.outcome === 'running' ? 'At work' : r.outcome === 'ok' ? cost(r) || 'OK' : cap(r.outcome), r.outcome === 'ok' ? 'tag' : 'tag w'),
      r.sessions.length > 0 && h('details', null, h('summary', null, 'What each agent did'), r.sessions.map(s => line(cap(s.agent), s.line, cost(s), 'tag')))]),
      view.runs.length > 0 && dim('Costs are at list price. They are not a bill.')].filter(Boolean), 'No runs yet.', view.runs.length));
}

// --- What the person told the squads: each text and each order of two tasks. What ended stands below what holds.
const ENDED = {back: 'Taken back', closed: 'Ended with a closed task', gone: 'Ended with its squad', called: 'Called back', over: 'Ended'};
// Who did what, for each kind of line.
function whose(x) {
  const supervisor = x.by === 'supervisor';
  if (x.kind === 'order') return `${supervisor ? 'The supervisor' : x.by || 'A person'} set this order`;
  if (x.kind === 'instruct') return `The supervisor told ${proper(x.squad)} about #${x.task}`;
  if (supervisor) return 'The supervisor did this';
  return `You told ${proper(x.squad)} about #${x.task}`;
}
function told(app, view, act) {
  return view.standing.map(x => {
    // What the person took back of the supervisor's words and orders says what was merged since, also when nothing was.
    const undone = x.by === 'supervisor' && x.end?.how === 'back' && ['instruct', 'order'].includes(x.kind);
    // One that was refused leaves the button, and the note on top says why.
    const sent = app.waiting.some(p => p.body.do === 'line-back' && p.body.line === x.id && p.at === x.at && p.phase !== 'failed');
    return h('div', {class: 'row told', key: x.key, 'data-line': x.key, tabindex: -1}, h('div', null,
      h('b', null, x.text),
      h('small', null, [whose(x), moment(x.when)].filter(Boolean).join(', ') + on(view, x)),
      x.why && h('small', null, `Why: ${x.why}`),
      !x.end && x.heard && h('small', null, 'A session has it already.'),
      x.merged.length > 0 && h('small', null, 'Merged since: ', x.merged.map((p, i) => [i > 0 && ', ', link(p.url, `#${p.number}`) || `#${p.number}`]), '. Taking it back undoes no code.'),
      undone && x.merged.length < 1 && h('small', null, `Nothing of #${x.task} was merged since.`),
      undone && x.merged.length > 0 && h('div', null, press('Take a merged change back', () => act.fold('Merged', true), 'txt')),
      x.end && h('small', null, [word(ENDED, x.end.how) ?? 'Ended', moment(x.end.when)].filter(Boolean).join(', ')),
      !x.end && !sent && (app.ui.lifting === x.key
        ? acts(press('Take it back', () => act.takeLine(x), 'go', {'aria-label': `Yes, take it back: ${x.text}`}), press('Keep it', () => act.keepLine(x), null, {'aria-label': `Keep it: ${x.text}`}))
        : h('div', null, press('Take it back', () => act.lifting(x), 'txt', {'aria-label': `Take it back: ${x.text}`}))),
      !x.end && sent && h('small', {role: 'status'}, 'You asked to take it back.')));
  });
}

// --- The interview for a milestone.
function wish(app, act, m) {
  const about = String(m?.number ?? 'new'), id = `wish ${about}`;
  return [back(m ? `work/${m.number}` : 'work', m ? cut(m.short, 40) : 'Milestones'), h('article', {class: 'one', key: id}, head(m ? 'What should change?' : 'What do you want?'), m && dim(m.short),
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
        h('div', {class: 'draft'}, h('b', null, d.short), h('p', null, d.plain), d.title && h('p', null, 'Title: ', d.title), d.outcome && h('p', null, d.outcome), d.done_when.length > 0 && [h('p', null, 'Done when:'), h('ul', null, d.done_when.map(x => h('li', null, x)))],
          d.parts.map(p => h('details', {key: p.name}, h('summary', null, `${p.name}: ${p.lines.length}`), h('ul', null, p.lines.map(x => h('li', null, x))))),
          !d.told && h('p', null, 'Pulsar on your computer is older than this page, so its scope and decisions are not shown.'),
          h('small', null, [date(d.due) ? `Due ${date(d.due)}` : 'No date', d.tasks && `${d.tasks} task${d.tasks === 1 ? '' : 's'}`].filter(Boolean).join(', '))),
        acts(press(edit ? 'Save' : 'Create', () => act.create(t), 'go'), press('Change it', () => { ui.write = id; act.redo('#answer'); })));
    }
    if (t.status === 'failed') return one(head('The interview stopped.'), dim(t.why), acts(press('Start again', () => act.over(t), 'go')));
    if (t.status === 'done') return one(head(edit ? 'The change is saved.' : 'The milestone is there.'));
    return one(thinking(), head('The planner thinks.'), dim('You can leave. The next question waits for you.'));
  };
  return [back('work', 'Milestones'), body(), t.status !== 'done' && h('p', {class: 'links'}, stop)];
}

// --- Before there is a state to show.
const bad = app => app.said && h('p', {class: 'bad', role: 'alert'}, app.said);
// The names in `autocomplete` let the device's password manager make, keep and fill the password.
const secret = (name, label, kind) => h('input', {name, type: 'password', maxlength: 200, autocomplete: kind, spellcheck: 'false', autocapitalize: 'off', 'aria-label': label, placeholder: label});
const form = (send, ...kids) => h('form', {onsubmit: e => { e.preventDefault(); send(e.target.elements); }}, kids);
const forgets = (app, act) => press(app.sure ? 'Tap again to forget' : 'Forget this device', act.leave, 'txt');

const reasons = () => h('details', {key: 'safe'}, h('summary', null, 'Safety and privacy'), h('ul', null, [
  'This page is empty. Your project is in your own private repository on GitHub, and a stranger who opens this page sees nothing.',
  'Your browser speaks with GitHub only. Pulsar has no server, so nobody collects your data.',
  'It sets no cookies, shows no ads and tracks nobody. So no banner asks you.',
  'This browser keeps three things: your encrypted sign-in, the count of wrong passwords, and your encrypted answers and drafts. “Forget this device” deletes all of them.',
  'GitHub delivers this page, so GitHub sees your internet address, as on each of its sites.',
  'Your sign-in opens one small repository, not the one with your code. It ends after 90 days.',
  'The encryption is AES-256. Only your password opens it, and nobody else has that password.',
  'Ten wrong tries delete the sign-in from this device.',
  'You lost the phone? Delete the token on GitHub. The sign-in is then dead everywhere. Until then, a thief can give the agents work, and read parts of your project in an interview.',
  'What you must trust: pulsar\'s author can change this page. You can host your own copy instead.',
].map(x => h('li', null, x))));

const many = n => n < 1000 ? n : `${(Math.floor(n / 100) / 10).toFixed(n < 1e4 ? 1 : 0).replace('.0', '')}k`;
const source = app => h('p', {class: 'after end'}, link(`https://github.com/${SOURCE}`, [icon('cat'), SOURCE,
  app.counts?.map((n, i) => h('span', {class: 'num', key: i}, icon(['stars', 'forks'][i]), many(n), h('span', {class: 'sr'}, [' stars', ' forks'][i])))], {class: 'src btn'}, false));

// The card stands in the middle of the window: what is above it and what is below it share the rest.
const below = (...kids) => h('div', {class: 'below'}, kids);
export const sign = (app, act) => h('div', {class: 'sign', key: 'sign'},
  h('div', {class: 'card'}, bad(app), h('section', null, head('Scan the code to sign in'),
    h('ol', null, h('li', null, 'On your computer, open a terminal in your repository, and run ', h('code', null, 'pulsar page'), '.'),
      h('li', null, 'Scan its code with your smartphone, and follow the instructions.'),
      h('li', null, 'For easy access, save this page as an app: in the browser menu, tap “Add to Home Screen”.'))),
  // The app on an iPhone's home screen has a storage of its own, so the sign-in is carried there by hand.
  navigator.standalone && h('section', null, h('h3', null, 'Or paste it'), h('p', {class: 'dim'}, 'You tapped “Copy the sign-in” in the browser? Paste it here.'),
    form(e => act.sign(e.address.value), h('input', {name: 'address', type: 'password', autocomplete: 'off', spellcheck: 'false', autocapitalize: 'off', 'aria-label': 'Sign-in address', placeholder: 'https://…'}), h('button', {class: 'go'}, 'Sign in'))),
    app.shared && h('small', null, 'Other pages can share this address. So nothing is kept, and you sign in again each time.')),
  below(!navigator.standalone && h('details', {key: 'here'}, h('summary', null, 'No phone at hand?'), h('p', {class: 'dim'}, 'Type ', h('code', null, 'here'), ' under the code in the terminal. This page then opens on that computer, and signs you in there.')),
    reasons(), h('p', {class: 'after'}, h('a', {href: '?demo'}, 'Look at an example first')), source(app)));

const keep = (app, act) => there() && h('p', null, 'It takes the place of the sign-in on this device. ', press('Keep the old one', act.back, 'txt'));

// `navigator.standalone` is false only in a browser on an iPhone or iPad. There, the app on the home screen has a storage of its own.
export const code = (app, act) => h('div', {class: 'sign', key: 'code'},
  h('div', {class: 'card'}, bad(app), h('section', null, head('Type the 12 characters'), h('p', null, 'They are under the code on your computer.'), keep(app, act),
    form(e => act.code(e.code.value), h('input', {name: 'code', maxlength: 20, autocomplete: 'off', autocapitalize: 'characters', spellcheck: 'false', 'aria-label': 'The 12 characters', placeholder: 'XXXX-XXXX-XXXX'}), h('button', {class: 'go', disabled: app.busy}, 'Go on'))),
  navigator.standalone === false && h('section', null, h('h2', null, 'Want it as an app?'), h('p', null, 'Tap Share, then “Add to Home Screen”. Copy the sign-in here, open the app, and paste it there. It asks for the 12 characters.'),
    press(app.copied ? 'Copied. Now open the app' : 'Copy the sign-in', act.copy))), below());

export const password = (app, act) => h('div', {class: 'sign', key: 'password'},
  h('div', {class: 'card'}, bad(app), h('section', null, head('Choose a password'), h('p', null, 'You sign in as ', h('b', null, app.fresh.client.me), '. If that is not you, stop here.'), keep(app, act),
    form(e => act.choose(e.password.value, e.again.value), secret('password', 'New password, 12 characters or more', 'new-password'), secret('again', 'The same password again', 'new-password'), h('button', {class: 'go', disabled: app.busy}, 'Save')),
    h('small', null, 'Four words that do not belong together are good. Nobody can tell the password to you later. “Save” keeps your sign-in in this browser, encrypted, until you tap “Forget this device”.'))), below());

export const lock = (app, act) => h('div', {class: 'sign', key: 'lock'},
  h('div', {class: 'card'}, bad(app), h('section', null, head('Welcome back'), h('p', {class: 'dim'}, 'Your password opens your project on this device.'),
    form(e => { act.unlock(e.password.value); e.password.value = ''; }, secret('password', 'Password', 'current-password'), h('button', {class: 'go', disabled: app.busy}, 'Unlock')))),
  below(h('p', {class: 'after'}, forgets(app, act)), reasons(), source(app)));

// Said on each screen from ten days before.
export function ending(app) {
  const n = app.demo ? SOON + 1 : daysLeft(app.ends);
  return n <= SOON && h('div', {class: 'note', key: 'ending'}, h('p', null, h('b', null, `Your sign-in ends on ${date(app.ends)}`), h('br'), 'On your computer, run “pulsar page”, and scan the new code.'));
}

const HELP = {
  empty: 'Start pulsar on your computer. Your project then shows here.',
  strangers: 'None of the computers that you know writes here now. Say whether the new one is yours.',
  offline: 'The page tries again when you are online.',
  missing: `Set up pulsar on your computer first. If you did, your sign-in is for another repository: run “pulsar page” again, for ${STATE_REPO}.`,
  version: 'Update this page, or update pulsar on your computer.',
  framed: 'Another page shows this one inside it. That is not safe.',
  app: 'Open it again with its icon.',
  plain: 'On that computer, run “pulsar update”, then “pulsar page”.',
  sealed: 'What is there was changed or moved, or the secret of the page was changed. After “pulsar page --new-secret”, scan the new code. If that was not you, delete your tokens on GitHub.',
  nosecret: 'On your computer, run “pulsar page”, and scan the new code.',
};
export const wait = (app, act) => {
  const kind = stage(app);
  return h('div', {class: kind === 'load' ? 'one' : 'one card', key: 'wait'}, kind === 'load' ? [thinking(), h('p', {class: 'dim', role: 'status'}, 'Your project is on its way.')]
    : [h('p', null, HELP[kind] ?? 'The page tries again on its own.'), kind !== 'framed' && acts(press('Try again', act.retry, 'go'))]);
};

// The end of each screen: whose sign-in this is and how to end it, then the ways out of the page.
const FOUR = 340;  // the narrowest page on which four actions stand in one row
export function foot(app, act) {
  if (!app.demo && !app.client) return null;
  const local = app.client?.local;
  const own = app.demo ? [h('a', {href: '?'}, 'Leave it')] : local ? [press('Start', act.start)] : app.key ? [press('Lock', act.lock), press(app.sure ? 'Tap again to forget' : 'Forget this device', act.leave)] : [press('Sign out', act.leave)];
  const away = [!app.demo && !local && link(TOKENS, 'Your tokens', {class: 'btn'}), link(`https://github.com/${SOURCE}`, 'GitHub', {class: 'btn'})].filter(Boolean);
  const all = [...own, ...away], fits = all.length < 4 || app.width >= FOUR;
  return h('footer', {class: 'foot', key: 'foot'}, h('div', {class: 'in'},
    h('p', null, app.demo ? 'An example with an invented project' : local ? 'At this computer' : ['Signed in as ', h('b', null, app.client.me)]),
    h('div', {class: 'ways'}, fits ? all : [own, menu('More actions', away)])));
}

// --- The one line at the bottom: what was just done, while it can be taken back. After that, the page itself shows it.
export function toast(app, act) {
  const held = app.waiting.findLast(p => !p.quiet && p.repo === app.repo && p.phase === 'held');
  return held && h('div', {key: held.body.id}, h('span', null, held.label), press('Undo', () => act.undo(held)));
}
