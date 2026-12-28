// The example: an invented project, with a computer that answers. It speaks with nobody.
// `?demo=` can also be: several (two computers), quiet, new, trouble (with the jobs), paused, old, silent, failing, two, long, lost (the pictures do not load).
import {relined} from './logic.js';

const ago = min => new Date(Date.now() - min * 6e4).toISOString();
const day = n => new Date(Date.now() + n * 864e5).toISOString().slice(0, 10);
const at = 'https://github.com/example/tidepool/';
const LONG = 'This text is much longer than anybody wants to read on a phone, and it goes on with averyveryverylongwordwithoutanyspaceinitthatmustneverpushthepagetotheside, to show that the page keeps its form.';

const HOURS = Array.from({length: 25}, (_, i) => `${i}:00`);
const tide = wind => HOURS.map((_, i) => Math.round((2.1 + 1.3 * Math.sin((i - 3) / 12.4 * 6.283) + wind * Math.exp(-(((i - 7) / 5) ** 2))) * 100) / 100);
const job = (id, name, more) => ({id, name, issue: 0, place: 'attic', state: 'running', note: '', gpus: 1, progress: null, asked: ago(400), started: '', ended: '', hours: 4, most: 6, files: 0, stopping: false, say: [], thinking: false, why: '', ...more});
const spot = (name, about, more) => ({name, kind: 'ssh', about, jobs: 0, jobs_most: 1, gpus: [{name: 'Example GPU', gb: 24, taken: false}], away: '', needs_login: false, ready: true, ...more});
// The way of a goal's branch. `set` names what the milestone itself chooses.
const way = (branch, next, ahead, changes, more) => ({branch, next, main: 'main', usual: 'agents/pulsar/main', ask: 'goal done', set_branch: '', set_next: '', ahead, changes, fault: '', ...more});
const item = (id, title, text, state, number, media = null, say = []) => ({id, title, text, state, number, url: `${at}issues/${number}`, media, say});

function project() {
  const agent = (id, more) => ({id, harness: 'spark', model: 'large', effort: 'high', method: '', methods: [], max_minutes: 60, max_tasks: 6, ...more});
  const builder = () => agent('builder', {max_minutes: 120, max_tasks: 3, method: 'lion', methods: ['lion', 'elephant-goldfish']});
  const soon = hours => new Date(Date.now() + hours * 36e5).toISOString();
  const last = (min, outcome, line) => ({ended: ago(min), outcome, line});
  const c = (id, does, schedule, agents, more) => ({id, does, on: true, by_hand: false, schedule, timezone: '', next: '', last: null, today: {sessions: 0, merged: 0}, rounds: 1, loop: [], agents, running: null, most: 4, copies: [], ...more});
  const at_work = (number, does, hours) => ({agent: 'gardener', since: ago(12), does, url: `${at}issues/${number}`, branch: 'agents/pulsar/main', run: ago(12 + number), restless_until: soon(hours), stops: '', prefer: ''});
  return {
    v: 1, written: ago(0), repo: 'example/tidepool', runner: '0.3.20', paused: false, troubles: [],
    available: {agents: [
      {id: 'spark', name: 'Spark', ready: true, why_not: '', models: [{id: 'large', name: 'Large'}, {id: 'small', name: 'Small'}], efforts: ['high', 'medium', 'low']},
      {id: 'ember', name: 'Ember', ready: true, why_not: '', models: [{id: 'e2', name: 'Ember 2'}], efforts: ['deep', 'quick']}], accounts: [{id: 'a1', name: 'personal'}]},
    asks: [
      {id: 'merge-31', matter: 'danger', kind: 'merge', title: 'Put three changes into main?', best: 0, url: at + 'pull/31', asked: ago(50), head: 'a'.repeat(40), media: null,
        context: ['The agents finished three changes since your last merge. All tests pass, and the reviewer approved each one.', 'New: the first screen opens with today, and heights show in feet too. A test now covers the change to summer time.', 'Until you answer, the changes wait on their own branch.'],
        options: [{text: 'OK', effect: 'Main gets all three. The next tasks start from it.'}, {text: 'Not now', effect: 'The agents go on. The changes wait.'}]},
      {id: 'issue-12', matter: 'danger', kind: 'yes-no', title: 'May the app keep the last tide table?', best: 0, url: at + 'issues/12', asked: ago(90), head: '', media: null,
        context: ['The app must work at sea, with no connection. For this, the phone keeps the tables of one week.', 'They take 2 MB. The privacy page says that the app stores nothing, so only you can decide this.', 'Until you answer, the app shows an empty screen at sea.'],
        options: [{text: 'Yes', effect: 'The agent stores one week, and corrects the privacy page.'}, {text: 'No', effect: 'The app asks for a connection. The milestone text then needs a change.'}]},
      {id: 'issue-18', matter: 'danger', kind: 'choice', title: 'Trust the harbour gauge, or the forecast?', best: 1, url: at + 'issues/18', asked: ago(200), head: '',
        context: ['The app compares its forecast with the gauge in the harbour. Yesterday the gauge was up to 40 cm higher.', 'The wind came from the west, and the forecast does not know the wind. Other days fit within 5 cm.', 'The task cannot go on until the app knows which number to show.'],
        options: [{text: 'Show the gauge', effect: 'Exact now, but there is no number for tomorrow.'}, {text: 'Show the forecast, with a warning', effect: 'The curve stays. A line says when the gauge differs by more than 20 cm.'}, {text: 'Show both', effect: 'Two numbers on a small screen. The agent makes a new layout first.'}],
        media: {kind: 'chart', alt: 'Height of the water yesterday. The gauge goes to 3.8 metres, the forecast to 3.4.', chart: {type: 'line', unit: 'm', x: HOURS, series: [{name: 'Gauge', main: true, values: tide(.4)}, {name: 'Forecast', main: false, values: tide(0)}]}}},
      {id: 'issue-21', matter: 'fact', kind: 'text', title: 'What did your friends say about the colours?', options: [], best: null, url: at + 'issues/21', asked: ago(300), head: '', media: null,
        context: ['The agent made the water darker, so that the curve is easy to read in the sun. You wanted to show it to three friends.', 'Their words decide if the dark water stays. Until then, the change is not in the app.']}],
    constellations: [
      c('dream-team', 'Builds what is clear, and answers what is open.', '*-*-* 22:30:00', [agent('planner', {max_minutes: 45, max_tasks: 8}), builder(), agent('reviewer', {model: 'small'}), agent('scientist', {max_minutes: 120, max_tasks: 1}), agent('reviewer-2', {harness: 'ember', model: 'e2', effort: 'deep'})],
        {next: soon(9), last: last(1490, 'blocked', 'The login had ended.'), today: {sessions: 4, merged: 2}, first: ['planner'], lines: [{id: 'build', mark: '', agents: ['builder', 'reviewer']}, {id: 'research', mark: 'explore', agents: ['scientist', 'reviewer-2']}], rounds: 3, running: {agent: 'builder', since: ago(24), does: 'Draws the tide curve on the map.', url: at + 'issues/27', branch: 'agents/pulsar/map', run: ago(200), restless_until: new Date(Date.now() + 40 * 36e5).toISOString(), stops: ''}}),
      c('task-radar', 'Reads your answers and queues the next tasks.', 'Mon..Fri *-*-* 13:00:00', [agent('planner')], {on: false, last: last(2900, 'ok', 'Queued three tasks.')}),
      c('code-gardeners', 'Keeps the repository healthy.', 'Sun *-*-* 05:00:00', [agent('gardener', {max_minutes: 90}), agent('reviewer')],
        {next: soon(30), today: {sessions: 2, merged: 1}, running: at_work(40, 'Tidies the tests.', 18), copies: [{id: 'code-gardeners-b', letter: 'b', running: {...at_work(41, '', 18), agent: '', url: '', does: 'Waits since 06:10 for new work: nothing is open. It stays until tomorrow at 08:00.'}}]}),
      c('bug-squad', 'Builds and reviews now, without planning.', '', [builder(), agent('reviewer')], {on: false, by_hand: true, loop: ['builder', 'reviewer'], last: last(600, 'ok', 'Two changes merged.')})],
    crew: [{id: 'planner', can: 'plan', does: 'Turn milestones into tasks.'}, {id: 'builder', can: 'code', does: 'Implement one issue per pull request.'}, {id: 'reviewer', can: 'review', does: 'Decide whether a pull request merges.'},
      {id: 'scientist', can: 'research', does: 'Answer one open question with experiments.'}, {id: 'reviewer-2', can: 'challenge', does: 'Try to break the result of the scientist.'},
      {id: 'gardener', can: 'code', does: 'Keep the repository healthy.'}], removed: [],
    teams: [{id: 'team-b', agents: ['scientist', 'reviewer-2'], running: {agent: 'scientist', since: ago(8), does: 'Looks for the answer to #33: Does the wind make the forecast better?', url: at + 'issues/33', branch: 'agents/pulsar/main', run: ago(40), restless_until: soon(6), stops: '', prefer: '', task: 33}}],
    goal: {cause: 'you', text: 'Tides without a connection waits for your answer on #18.', since: ago(180), url: at + 'issues/18', old: false},
    milestones: [
      {number: 2, short: 'Tides without a connection', title: '', plain: 'The tables of the week are on the phone, also at sea.', done_when: ['The app opens in flight mode.', 'The tables renew when the phone is online.', 'Old tables say how old they are.'], done: 22, total: 26, due: day(14), url: at + 'milestone/2', way: way('agents/pulsar/main', 'main', 2, [{number: 30, title: 'The table opens with today', url: at + 'pull/30'}, {number: 28, title: 'Heights in feet, too', url: at + 'pull/28'}])},
      {number: 3, short: 'A map of the coast', title: '', plain: 'You tap a harbour, and you see its tide.', done_when: ['Forty harbours are on the map.', 'A tap shows the curve of today.'], done: 5, total: 12, due: day(40), url: at + 'milestone/3', way: way('agents/pulsar/map', 'agents/pulsar/main', 1, [{number: 36, title: 'The coast as a map', url: at + 'pull/36'}], {set_branch: 'agents/pulsar/map', ask: 'each change'})},
      {number: 4, short: 'Warn me', title: '', plain: 'The phone tells you before the water is high.', done_when: ['You choose the height.', 'The warning comes one hour before.'], done: 0, total: 0, due: day(75), url: at + 'milestone/4', way: way('agents/pulsar/main', 'main', null, [])}],
    tasks: [{number: 27, title: 'Draw the tide curve on the map', state: 'in-progress', url: at + 'issues/27', branch: 'agents/pulsar/map'}, {number: 29, title: 'Names of the harbours', state: 'blocked', url: at + 'issues/29'},
      {number: 32, title: 'Show the wind beside the tide', state: 'ready-for-agent', url: at + 'issues/32'}, {number: 34, title: 'A darker map at night', state: 'ready-for-agent', url: at + 'issues/34'},
      {number: 33, title: 'Does the wind make the forecast better?', state: 'ready-for-agent', url: at + 'issues/33', mark: 'explore'}],
    merged: [{number: 30, title: 'The table opens with today', when: ago(70), url: at + 'pull/30', back: {conflict: true, later: [{number: 28, title: 'Heights in feet, too'}]}}, {number: 28, title: 'Heights in feet, too', when: ago(130), url: at + 'pull/28', back: {conflict: false, later: []}}],
    runs: [{constellation: 'dream-team', started: ago(200), ended: null, outcome: 'running', line: 'Two changes merged, one task in progress.', cost_usd: 12.4, sessions: [
      {agent: 'planner', line: 'Queued five tasks. One question for you.', cost_usd: 2.1}, {agent: 'builder', line: 'Opened two pull requests.', cost_usd: 7.9}, {agent: 'reviewer', line: 'Approved both.', cost_usd: 2.4}]},
      {constellation: 'dream-team', started: ago(1500), ended: ago(1490), outcome: 'blocked', line: 'The login had ended.', cost_usd: 0, sessions: []}],
    report: [
      {constellation: 'dream-team', line: 'Three changes merged. One task waits for you.', items: [
        item('r1', 'The first screen shows the tide now', 'A curve took the place of the long table.', 'merged', 30, {kind: 'compare', alt: 'The first screen of the app', before: 'b'.repeat(64) + '.webp', after: 'a'.repeat(64) + '.webp'}),
        item('r2', 'The harbour view moves with the water', 'Boats and pier follow the height of the day.', 'in-review', 27, {kind: 'video', alt: 'The harbour view during one day: the water rises and falls', file: 'c'.repeat(64) + '.mp4'}),
        item('r3', 'The gauge and the forecast differ', 'West wind lifts the water. The forecast does not know it.', 'waits', 18, {kind: 'chart', alt: 'Largest difference between gauge and forecast on five days', chart: {type: 'bar', unit: 'cm', x: ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday'], series: [{name: '', main: true, values: [4, 3, 5, 12, 40]}]}},
          [{who: 'person', text: 'Is Friday a fault of the gauge?', when: ago(300)}, {who: 'agent', text: 'No. Two gauges nearby show the same.', when: ago(200)}]),
        item('r4', 'Heights in feet, too', 'You choose the unit in the settings.', 'merged', 28)]}],
    jobs: [job('j0000000a', 'Learn the wind from ten years of tides', {issue: 33, progress: [42, 120], started: ago(130), hours: 6, most: 9}),
      job('j0000000b', 'Compare three gauges', {issue: 34, state: 'done', started: ago(900), ended: ago(780), files: 12, say: [{who: 'person', text: 'Which gauge is the best one?', when: ago(700)}, {who: 'agent', text: 'The second one. Its largest error is 4 cm.', when: ago(699)}]})],
    places: [spot('attic', 'One GPU. Free at night.', {jobs: 1, gpus: [{name: 'Example GPU', gb: 24, taken: true}]}), spot('harbour', 'A cluster. The queue takes some hours.', {kind: 'slurm', gpus: []})],
    standing: [{id: 't2', kind: 'tell', by: '', when: ago(90), squad: 'dream-team', task: 27, text: 'Keep the old colours of the water.', heard: true, merged: [{number: 30, url: at + 'pull/30'}], end: null},
      {id: 'o34-32', kind: 'order', by: 'you', when: ago(400), squad: '', task: 34, text: '#34 waits for #32', heard: false, merged: [], end: null},
      {id: 't1', kind: 'tell', by: '', when: ago(3000), squad: 'code-gardeners', task: 29, text: 'Leave the harbour names alone.', heard: true, merged: [], end: {when: ago(1400), how: 'back'}}],
    messages: {on: false, quiet: ''}, supervisor: {on: true, started: ago(60).replace(/\.\d+/, ''), until: new Date(Date.now() + 7 * 36e5).toISOString()}, talks: [], results: [{id: 'other', ok: true, text: 'Resumed.', when: ago(190), do: 'resume', by: 'example'}],
  };
}

const STEPS = [{kind: 'choice', title: 'Who uses it first?', why: 'It decides how much help the screen needs.', options: [{text: 'Only me', effect: ''}, {text: 'My friends', effect: ''}, {text: 'Anybody', effect: ''}], best: 1},
  {kind: 'text', title: 'How do you see that it works?', why: '', options: [], best: null}, {kind: 'yes-no', title: 'Must it work without a connection?', why: '', options: [], best: 0}];

const GONE = {}, LATER = [];  // LATER: [when, what] of the jobs, done at a look of the page
function apply(s, b) {
  const c = s.constellations.find(x => x.id === b.constellation), a = c?.agents.find(x => x.id === b.agent), t = s.talks.find(x => x.id === b.talk), j = s.jobs.find(x => x.id === b.job);
  switch (b.do) {
    case 'pause': case 'resume': s.paused = b.do === 'pause'; return s.paused ? 'Paused.' : 'Resumed.';
    case 'answer': s.asks = s.asks.filter(x => x.id !== b.ask); return 'Your answer is there.';
    case 'set': {
      const to = a ?? c; to[b.key] = b.value;
      if (b.key === 'harness') { const kit = s.available.agents.find(x => x.id === b.value); to.model = kit.models[0].id; to.effort = kit.efforts[0]; }
      return 'Saved.';
    }
    case 'another': c.copies.push({id: `${c.id}-c${c.copies.length}`, letter: 'bcd'[c.copies.length] ?? 'e', running: {...c.running, run: ago(0), restless_until: b.until, stops: ''}}); return 'One more starts.';
    case 'copy-stop': {
      const copy = [...s.teams, ...s.constellations.flatMap(x => [x, ...x.copies])].find(x => x.id === b.constellation);
      copy.running.stops = b.undo ? '' : 'session';
      return b.undo ? 'It goes on.' : 'It stops after this session.';
    }
    case 'run-once': case 'restless': case 'restless-stay': case 'restless-task':
      c.running = {agent: c.agents[0].id, since: ago(0), does: 'Looks for the next task.', url: '', restless_until: b.until ?? null, stops: '', task: b.task};
      return 'It is at work.';
    case 'team': s.teams.push({id: `team-c${s.teams.length}`, agents: b.agents, running: {agent: b.agents[0], since: ago(0), does: 'Looks at the task.', url: '', run: ago(0), restless_until: b.until, stops: '', task: b.task}}); return 'A team starts.';
    case 'constellation-add': s.constellations.push({id: b.constellation, own: true, does: b.does, on: true, by_hand: !b.schedule, schedule: b.schedule, timezone: '', next: '', rounds: 1, loop: [], running: null,
      agents: b.agents.map(id => ({id, harness: 'spark', model: 'large', effort: 'high', method: '', methods: [], max_minutes: 60, max_tasks: 3}))}); return 'It is there.';
    case 'constellation-agents': Object.assign(c, relined({first: [], lines: [], ...c}, b.agents)); c.agents = b.agents.map(id => c.agents.find(a => a.id === id) ?? {id, harness: 'spark', model: 'large', effort: 'high', method: '', methods: [], max_minutes: 60, max_tasks: 3}); return 'It has its new agents.';
    case 'constellation-remove': s.constellations = s.constellations.filter(x => x !== c); if (!c.own) { s.removed.push(c.id); GONE[c.id] = c; } return 'It is removed.';
    case 'constellation-back': s.removed = s.removed.filter(x => x !== b.constellation); s.constellations.push(GONE[b.constellation]); return 'It is back.';
    case 'task-line': s.tasks.find(x => x.number === b.number).mark = b.mark; return `#${b.number} is on the other line now.`;
    case 'stop': (c ?? s.teams.find(x => x.id === b.constellation)).running.stops = 'session'; return 'It stops after this session.';
    case 'stop-round': c.running.stops = 'round'; return 'It ends after this round.';
    case 'stop-undo': c.running.stops = ''; return 'It goes on.';
    case 'rank': b.order.forEach((g, i) => g.forEach(n => { s.milestones.find(m => m.number === n).rank = i + 1; })); s.milestones.sort((x, y) => x.rank - y.rank); return 'The ranking is saved.';
    case 'milestone-close': s.milestones = s.milestones.filter(m => m.number !== b.number); return 'The milestone is closed.';
    case 'milestone-due': s.milestones.find(m => m.number === b.number).due = b.due; return 'The date is changed.';
    case 'milestone-way': { const w = s.milestones.find(m => m.number === b.number).way; Object.assign(w, {set_branch: b.branch, set_next: b.next, ask: b.ask, branch: b.branch || 'agents/pulsar/main', next: b.next || (b.branch ? 'agents/pulsar/main' : 'main'), ahead: 0, changes: [], fault: ''}); return 'Saved. Tasks at work keep their branch.'; }
    case 'ask-about': s.report.flatMap(r => r.items).find(i => i.id === b.item).say.push({who: 'person', text: (b.at == null ? '' : `At ${b.at.toFixed(1)} s: `) + b.text, when: ago(0)}); return 'Your question is there.';
    case 'take-back': return 'Its task is open again with your reason.';
    case 'supervisor-off': s.supervisor = {...s.supervisor, on: false}; return 'The supervisor ends now.';
    case 'line-back': s.standing.find(x => x.id === b.line).end = {when: ago(0), how: 'back'}; return 'It is taken back.';
    case 'messages': s.messages = {on: b.on, quiet: b.quiet}; return 'Saved.';
    case 'news-close': s.troubles = s.troubles.filter(x => x.news !== b.news); return 'It is closed.';
    case 'job-stop': j.stopping = true; LATER.push([Date.now() + 5000, () => Object.assign(j, {state: 'stopped', note: 'the person stopped it on the page', ended: ago(0)})]); return 'It is being stopped.';
    case 'job-ask': j.say.push({who: 'person', text: b.text, when: ago(0)}); j.thinking = true; LATER.push([Date.now() + 4000, () => { j.thinking = false; j.say.push({who: 'agent', text: 'It is on time. The error gets smaller with each step.', when: ago(0)}); }]); return 'The agent reads the log.';
    case 'talk-start': s.talks.push({id: b.talk, about: b.about, wish: b.wish, status: 'thinking', count: 0, ask: null, draft: null, why: ''}); return 'The interview starts.';
    case 'talk-answer': t.status = 'thinking'; t.ask = null; return 'Your answer is there.';
    case 'talk-cancel': s.talks = s.talks.filter(x => x !== t); return 'The interview is stopped.';
    case 'talk-create': {
      const d = t.draft, m = s.milestones.find(x => String(x.number) === t.about);
      if (m) Object.assign(m, {short: d.short, plain: d.plain, done_when: d.done_when});
      else s.milestones.push({number: 5, title: '', done: 0, total: d.tasks, url: at + 'milestone/5', ...d});
      s.talks = s.talks.filter(x => x !== t); return m ? 'The milestone is changed.' : 'The milestone is there.';
    }
  }
}
function think(t) {
  if (t.count < STEPS.length) Object.assign(t, {status: 'asking', ask: {id: '', url: '', asked: ago(0), head: '', ...STEPS[t.count]}, count: t.count + 1});
  else Object.assign(t, {status: 'draft', count: t.count + 1, ask: null, draft: {short: t.wish.slice(0, 60), plain: 'Your wish, in one sentence.', done_when: ['You see it work on your phone.', 'It works without a connection.'], due: day(60), tasks: 2, title: t.wish.slice(0, 60), outcome: 'You can do what you asked for.',
    parts: [{name: 'In scope', lines: ['The screen that you described', 'The same without a connection']}, {name: 'Decisions', lines: ['No account, because one person uses it']}]}});
}

export async function connect(kind) {
  const s = project();
  if (kind === 'quiet') { s.asks = []; s.constellations.forEach(c => { c.running = null; c.copies = []; }); s.teams = []; s.jobs.shift(); Object.assign(s.places[0], {jobs: 0, gpus: []}); }
  if (kind === 'new') Object.assign(s, {asks: [], constellations: [], teams: [], milestones: [], tasks: [], merged: [], runs: [], report: [], jobs: [], places: [], goal: null});
  if (kind === 'trouble') {
    s.troubles.push({text: 'This computer took the settings that you changed: protect.paths: added "docs/"', since: ago(120), news: 'settings-taken'});
    Object.assign(s.jobs[0], {note: 'no new line in its log for 3 hours', started: ago(500), say: [{who: 'person', text: 'Does it still work?', when: ago(9)}], why: 'The agent took too long. Ask again.'});
    s.jobs.push(job('j0000000c', 'Tides of the north coast', {issue: 35, state: 'failed', note: 'it was killed: most often it used too much memory', started: ago(300), ended: ago(240)}),
      job('j0000000d', 'Tides of the south coast', {issue: 36, state: 'queued', place: '', note: 'attic has 1 job, its most; harbour cannot be used now: it needs a login'}));
    Object.assign(s.places[1], {needs_login: true, away: ago(100)});
  }
  if (kind === 'paused') { s.paused = true; s.constellations[0].running = null; }
  if (kind === 'old') s.written = ago(185);
  if (kind === 'long') {
    s.asks.forEach(a => { a.title = LONG; a.context = [LONG, LONG]; a.options = a.options.map(() => ({text: LONG, effect: LONG})); });
    s.report.forEach(r => { r.line = LONG; r.items.forEach(i => { i.title = i.text = LONG; i.say.forEach(x => { x.text = LONG; }); }); });
    s.constellations.push(...['a', 'b'].map(x => ({...structuredClone(s.constellations[0]), id: `${x}-constellation-with-a-very-long-name`, does: LONG, running: null})));
    const c = s.constellations[0]; c.running.does = LONG; c.agents.push(...['documentation-writer', 'tester'].map(id => ({...c.agents[0], id, model: 'a-model-with-a-very-long-name'})));
    Object.assign(s.milestones[0], {short: LONG, plain: LONG, done_when: [LONG, LONG]}); s.goal.text = s.tasks[0].title = s.merged[0].title = s.runs[0].line = LONG;
    s.jobs.forEach(x => { x.name = LONG.replaceAll(' ', '-').slice(0, 80); x.note = LONG; x.say = [{who: 'person', text: LONG, when: ago(1)}, {who: 'agent', text: LONG, when: ago(0)}]; }); s.places[0].about = LONG;
  }
  const main = 'example/tidepool', second = `example.${'2'.repeat(32)}/tidepool`, b2 = project();
  Object.assign(b2, {written: ago(1), runner: '0.3.19', computers: [{id: '2', name: 'Rigel', serves: true}], asks: [], paused: true, troubles: [], report: [], runs: [], constellations: b2.constellations.slice(1, 3), teams: []});
  if (kind === 'several') { s.computers = [{id: '1', name: 'Vega', serves: true}]; s.tasks[0].by = 'Vega'; s.tasks.push({number: 32, title: 'A quiet sound at high tide', state: 'in-progress', url: at + 'issues/32', by: 'maren, Deneb'}); }
  const all = {[main]: s, ...(kind === 'several' && {[second]: b2}), ...(kind === 'two' && {'example/lighthouse': {...project(), repo: 'example/lighthouse', asks: []}})};
  let count = 0;
  return {
    me: 'example',
    projects: async () => kind === 'two' ? {'example/lighthouse': ['example/lighthouse'], [main]: [main]} : {[main]: Object.keys(all)},
    async read(place, etag) {
      s.talks.forEach(t => { if (t.status === 'thinking' && Date.now() - (t.since ??= Date.now()) > 2500) { delete t.since; think(t); count++; } });
      while (LATER[0]?.[0] <= Date.now()) { LATER.shift()[1](); count++; }
      if (kind !== 'old' && Date.now() - Date.parse(s.written) > 6e5) { s.written = ago(0); count++; }
      if (etag === `${place}${count}`) return null;
      return {etag: `${place}${count}`, raw: structuredClone(all[place])};
    },
    async media(place, name) {
      if (kind === 'lost') throw new Error('lost');
      const {FILES} = await import('./demo-media.js');
      return new Blob([Uint8Array.from(atob(FILES[name]), c => c.charCodeAt(0))]);
    },
    // The person merges on GitHub. Here, that takes four seconds.
    opened(n) { setTimeout(() => { s.asks = s.asks.filter(a => a.id !== `merge-${n}`); s.merged.unshift({number: n, title: 'Three changes', when: ago(0), url: `${at}pull/${n}`}); count++; }, 4000); },
    async seal(place, b) { return btoa(String.fromCharCode(...new TextEncoder().encode(JSON.stringify(b)))); },
    async send(place, id, file) {
      if (kind === 'silent') return;
      const b = JSON.parse(new TextDecoder().decode(Uint8Array.from(atob(file), c => c.charCodeAt(0))));
      setTimeout(() => {
        all[place].results.push({id: b.id, when: ago(0), do: b.do, by: 'example', ...(kind === 'failing' ? {ok: false, text: 'The branch has moved. Look again.'} : {ok: true, text: apply(all[place], b)})}); count++;
      }, 900);
    },
  };
}
