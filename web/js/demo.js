// The example: an invented project, with a computer that answers. It speaks with nobody.
// `?demo=` can also be: quiet, new, paused, old, silent, failing, two, long.
const ago = min => new Date(Date.now() - min * 6e4).toISOString();
const day = n => new Date(Date.now() + n * 864e5).toISOString().slice(0, 10);
const at = 'https://github.com/example/tidepool/';
const LONG = 'This text is much longer than anybody wants to read on a phone, and it goes on with averyveryverylongwordwithoutanyspaceinitthatmustneverpushthepagetotheside, to show that the page keeps its form.';

function project() {
  const agent = (id, more) => ({id, harness: 'spark', model: 'large', effort: 'high', method: '', methods: [], max_minutes: 60, max_tasks: 6, ...more});
  const builder = () => agent('builder', {max_minutes: 120, max_tasks: 3, method: 'lion', methods: ['lion', 'elephant-goldfish']});
  const c = (id, does, schedule, agents, more) => ({id, does, on: true, by_hand: false, schedule, timezone: '', next: '', rounds: 1, loop: [], agents, running: null, ...more});
  return {
    v: 1, written: ago(0), repo: 'example/tidepool', runner: 'example', paused: false,
    available: {agents: [
      {id: 'spark', name: 'Spark', ready: true, why_not: '', models: [{id: 'large', name: 'Large'}, {id: 'small', name: 'Small'}], efforts: ['high', 'medium', 'low']},
      {id: 'ember', name: 'Ember', ready: true, why_not: '', models: [{id: 'e2', name: 'Ember 2'}], efforts: ['deep', 'quick']}], accounts: [{id: 'a1', name: 'personal'}]},
    asks: [
      {id: 'merge-31', kind: 'merge', title: 'Put three changes into main?', why: 'All tests pass, and the reviewer approved them.', options: [], best: null, url: at + 'pull/31', asked: ago(50), head: 'a'.repeat(40)},
      {id: 'issue-12', kind: 'yes-no', title: 'May the app store the last tide table?', why: 'It then works with no connection.', options: [], best: 0, url: at + 'issues/12', asked: ago(90), head: ''},
      {id: 'issue-18', kind: 'choice', title: 'The harbour list is missing. What now?', why: 'The map needs it to name the places.', options: ['I will add it', 'Go on without it', 'Ask me next week'], best: 1, url: at + 'issues/18', asked: ago(200), head: ''},
      {id: 'issue-21', kind: 'text', title: 'What did your friends say about the colours?', why: '', options: [], best: null, url: at + 'issues/21', asked: ago(300), head: ''}],
    constellations: [
      c('nightly-dev', 'Turns milestones into merged changes.', '*-*-* 22:30:00', [agent('planner', {max_minutes: 45, max_tasks: 8}), builder(), agent('reviewer', {model: 'small'})],
        {loop: ['builder', 'reviewer'], rounds: 3, running: {agent: 'builder', since: ago(24), does: 'Draws the tide curve on the map.', url: at + 'issues/27', restless_until: new Date(Date.now() + 40 * 36e5).toISOString(), stopping: false}}),
      c('morning-report', 'Writes the morning report for you.', '*-*-* 07:00:00', [agent('reporter', {model: 'small', max_minutes: 20, max_tasks: 1})]),
      c('midday-triage', 'Reads your answers and queues the next tasks.', 'Mon..Fri *-*-* 13:00:00', [agent('planner')], {on: false}),
      c('weekly-upkeep', 'Keeps the repository healthy.', 'Sun *-*-* 05:00:00', [agent('gardener', {max_minutes: 90}), agent('reviewer')]),
      c('hotfix', 'Builds and reviews now, without planning.', '', [builder(), agent('reviewer')], {on: false, by_hand: true, loop: ['builder', 'reviewer']})],
    milestones: [
      {number: 2, short: 'Tides without a connection', title: '', plain: 'The tables of the week are on the phone, also at sea.', done_when: ['The app opens in flight mode.', 'The tables renew when the phone is online.', 'Old tables say how old they are.'], done: 22, total: 26, due: day(14), url: at + 'milestone/2'},
      {number: 3, short: 'A map of the coast', title: '', plain: 'You tap a harbour, and you see its tide.', done_when: ['Forty harbours are on the map.', 'A tap shows the curve of today.'], done: 5, total: 12, due: day(40), url: at + 'milestone/3'},
      {number: 4, short: 'Warn me', title: '', plain: 'The phone tells you before the water is high.', done_when: ['You choose the height.', 'The warning comes one hour before.'], done: 0, total: 0, due: day(75), url: at + 'milestone/4'}],
    tasks: [{number: 27, title: 'Draw the tide curve on the map', state: 'in-progress', url: at + 'issues/27'}, {number: 29, title: 'Names of the harbours', state: 'blocked', url: at + 'issues/29'}],
    merged: [{number: 30, title: 'The table opens with today', when: ago(70), url: at + 'pull/30'}, {number: 28, title: 'Heights in feet, too', when: ago(130), url: at + 'pull/28'}],
    runs: [{constellation: 'nightly-dev', started: ago(200), ended: null, outcome: 'running', line: 'Two changes merged, one task in progress.', cost_usd: 12.4, sessions: [
      {agent: 'planner', line: 'Queued five tasks. One question for you.', cost_usd: 2.1}, {agent: 'builder', line: 'Opened two pull requests.', cost_usd: 7.9}, {agent: 'reviewer', line: 'Approved both.', cost_usd: 2.4}]},
      {constellation: 'morning-report', started: ago(840), ended: ago(832), outcome: 'ok', line: 'The report is in your inbox.', cost_usd: .4, sessions: []},
      {constellation: 'nightly-dev', started: ago(1500), ended: ago(1490), outcome: 'blocked', line: 'The login had ended.', cost_usd: 0, sessions: []}],
    talks: [], results: [],
  };
}

const STEPS = [{kind: 'choice', title: 'Who uses it first?', why: 'It decides how much help the screen needs.', options: ['Only me', 'My friends', 'Anybody'], best: 1},
  {kind: 'text', title: 'How do you see that it works?', why: '', options: [], best: null}, {kind: 'yes-no', title: 'Must it work without a connection?', why: '', options: [], best: 0}];

function apply(s, b) {
  const c = s.constellations.find(x => x.id === b.constellation), a = c?.agents.find(x => x.id === b.agent), t = s.talks.find(x => x.id === b.talk);
  switch (b.do) {
    case 'pause': case 'resume': s.paused = b.do === 'pause'; return s.paused ? 'Paused.' : 'Resumed.';
    case 'answer': s.asks = s.asks.filter(x => x.id !== b.ask); return b.ask.startsWith('merge') && b.value !== 'no' ? 'The changes are in main.' : 'Your answer is there.';
    case 'set': {
      const to = a ?? c; to[b.key] = b.value;
      if (b.key === 'harness') { const kit = s.available.agents.find(x => x.id === b.value); to.model = kit.models[0].id; to.effort = kit.efforts[0]; }
      return 'Saved.';
    }
    case 'run-once': case 'restless':
      c.running = {agent: c.agents[0].id, since: ago(0), does: 'Looks for the next task.', url: '', restless_until: b.hours ? new Date(Date.now() + b.hours * 36e5).toISOString() : null, stopping: false};
      return 'It is at work.';
    case 'stop': c.running.stopping = true; return 'It stops after this session.';
    case 'milestone-due': s.milestones.find(m => m.number === b.number).due = b.due; return 'The date is changed.';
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
  else Object.assign(t, {status: 'draft', count: t.count + 1, ask: null, draft: {short: t.wish.slice(0, 60), plain: 'Your wish, in one sentence.', done_when: ['You see it work on your phone.', 'It works without a connection.'], due: day(60), tasks: 6}});
}

export async function connect(kind) {
  const s = project();
  if (kind === 'quiet') { s.asks = []; s.constellations.forEach(c => { c.running = null; }); }
  if (kind === 'new') Object.assign(s, {asks: [], constellations: [], milestones: [], tasks: [], merged: [], runs: []});
  if (kind === 'paused') { s.paused = true; s.constellations[0].running = null; }
  if (kind === 'old') s.written = ago(185);
  if (kind === 'long') {
    s.asks.forEach(a => { a.title = LONG; a.why = LONG; a.options = a.options.map(() => LONG); });
    s.constellations.push(...['a', 'b'].map(x => ({...structuredClone(s.constellations[0]), id: `${x}-constellation-with-a-very-long-name`, does: LONG, running: null})));
    const c = s.constellations[0]; c.running.does = LONG; c.agents.push(...['documentation-writer', 'tester'].map(id => ({...c.agents[0], id, model: 'a-model-with-a-very-long-name'})));
    Object.assign(s.milestones[0], {short: LONG, plain: LONG, done_when: [LONG, LONG]}); s.tasks[0].title = s.merged[0].title = s.runs[0].line = LONG;
  }
  const others = kind === 'two' ? ['example/lighthouse'] : [];
  let count = 0;
  return {
    me: 'example',
    projects: async () => [...others, 'example/tidepool'],
    async read(repo, etag) {
      s.talks.forEach(t => { if (t.status === 'thinking' && Date.now() - (t.since ??= Date.now()) > 2500) { delete t.since; think(t); count++; } });
      if (kind !== 'old' && Date.now() - Date.parse(s.written) > 6e5) { s.written = ago(0); count++; }
      if (etag === `${repo}${count}`) return null;
      return {etag: `${repo}${count}`, raw: structuredClone(repo === 'example/tidepool' ? s : {...project(), repo, asks: []})};
    },
    async send(repo, b) {
      if (kind === 'silent') return;
      setTimeout(() => {
        s.results.push(kind === 'failing' ? {id: b.id, ok: false, text: 'The branch has moved. Look again.'} : {id: b.id, ok: true, text: apply(s, b)}); count++;
      }, 900);
    },
  };
}
