// What the page knows about the data, without the page: reading the state, requests, times and words.
export const VERSION = 1;
export const GONE = 30 * 864e5;
export const HOLD = 5e3, SILENT = 3 * 60e3, OLD = 20 * 60e3, ENDED = 24 * 36e5;
export const IDLE = 15 * 60e3, SOON = 10, MERGE = 10 * 60e3;
export const SKEW = 10 * 60e3;  // how far the clocks of a phone and a computer may be apart

// --- Reading state.json. It is data from outside: each field gets its type, and nothing else passes.
// Control and direction characters go too: they can make a text read as another one.
const HIDDEN = /[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u200e\u200f\u202a-\u202e\u2066-\u2069]/g;
const str = (v, max = 2000) => typeof v === 'string' ? v.replace(HIDDEN, '').slice(0, max) : typeof v === 'number' ? String(v) : '';
const num = (v, d = 0) => typeof v === 'number' && Number.isFinite(v) ? v : d;
const list = (v, f) => (Array.isArray(v) ? v : []).slice(0, 500).map(f);
const obj = v => v && typeof v === 'object' && !Array.isArray(v) ? v : {};
const rows = (v, f) => list(v, x => f(obj(x)));
const strs = v => list(v, x => str(x)).filter(Boolean);
const some = v => v && typeof v === 'object';

// A file's name is its hash and one of these endings. The type comes from the ending, never from the answer: no SVG, no HTML.
export const TYPES = {png: 'image/png', jpg: 'image/jpeg', jpeg: 'image/jpeg', webp: 'image/webp', gif: 'image/gif', mp4: 'video/mp4', webm: 'video/webm'};
const kindOf = name => { const m = /^[0-9a-f]{64}\.(\w+)$/.exec(name); return m && Object.hasOwn(TYPES, m[1]) ? TYPES[m[1]].split('/')[0] : ''; };

// A picture, two pictures, a video or numbers. What does not fit its kind is left out.
function media(m) {
  m = obj(m);
  const file = (name, kind) => kindOf(str(name)) === kind ? str(name) : '', alt = str(m.alt) || 'Made by an agent';
  if (m.kind === 'video' && file(m.file, 'video')) return {kind: 'video', alt, file: m.file};
  if (m.kind === 'image' && file(m.file, 'image')) return {kind: 'image', alt, file: m.file};
  if (m.kind === 'compare' && file(m.before, 'image') && file(m.after, 'image')) return {kind: 'compare', alt, before: m.before, after: m.after};
  const c = obj(m.chart), series = (Array.isArray(c.series) ? c.series : []).slice(0, 12).map(s => (s = obj(s), {name: str(s.name), main: s.main === true,
    values: (Array.isArray(s.values) ? s.values : []).slice(0, 2000).map(v => num(v, null))})).filter(s => s.values.some(v => v != null));
  if (m.kind === 'chart' && ['line', 'bar'].includes(c.type) && series.length) return {kind: 'chart', alt, chart: {type: c.type, unit: str(c.unit), x: (Array.isArray(c.x) ? c.x : []).slice(0, 2000).map(x => str(x)), series}};
  return null;
}

const asking = (a, at) => {
  const options = rows(a.options, o => ({text: str(o.text), effect: str(o.effect)})).filter(o => o.text || o.effect), kind = ['yes-no', 'choice', 'text', 'merge'].includes(a.kind) ? a.kind : 'text';
  return {id: str(a.id), kind: kind === 'choice' && !options.length ? 'text' : kind, title: str(a.title), why: str(a.why), context: strs(a.context), media: media(a.media), options,
    best: Number.isInteger(a.best) ? a.best : null, url: at(a.url), asked: str(a.asked), head: str(a.head), matter: str(a.matter, 20),
    advice: some(a.advice) && str(a.advice.text) ? {text: str(a.advice.text, 2000), when: str(a.advice.when, 40)} : null};
};

// An address in the data may only lead to an issue, a pull request or a milestone of this project.
export const address = (url, repo) => { const m = /^https:\/\/github\.com\/([\w.-]+\/[\w.-]+)\/(issues|pull|milestone)\/\d+(#[\w-]*)?$/.exec(str(url)); return m && m[1].toLowerCase() === repo.toLowerCase() ? m[0] : ''; };
// The word for a key from the data, and nothing for a key that is not in the table.
export const word = (table, key) => Object.hasOwn(table, key) ? table[key] : undefined;

const said = v => rows(v, s => ({who: s.who === 'person' ? 'person' : 'agent', text: str(s.text), when: str(s.when)}));

// The most signs in a branch name: the program's own limit, and a test keeps the two equal.
export const LONGEST_BRANCH = 120;

// The branches of a goal. None where an older pulsar wrote. A count that is not a whole number is not known.
const wayOf = (w, at) => some(w) ? {branch: str(w.branch, LONGEST_BRANCH), next: str(w.next, LONGEST_BRANCH), main: str(w.main, LONGEST_BRANCH), usual: str(w.usual, LONGEST_BRANCH), ask: str(w.ask, 20), set_branch: str(w.set_branch, LONGEST_BRANCH), set_next: str(w.set_next, LONGEST_BRANCH),
  ahead: Number.isInteger(w.ahead) && w.ahead >= 0 ? w.ahead : null, fault: str(w.fault, 400), changes: rows(w.changes, c => ({number: num(c.number), title: str(c.title), url: at(c.url)}))} : null;

// What a run does now, or null.
const work = (r, at) => some(r) ? {agent: str(r.agent), since: str(r.since), does: str(r.does), url: at(r.url), restless_until: str(r.restless_until),
  stops: typeof r.stops === 'string' ? r.stops : r.stopping === true ? 'session' : '', undo: typeof r.stops === 'string', branch: str(r.branch, LONGEST_BRANCH), run: str(r.run, 40), prefer: str(r.prefer, 300), task: num(r.task)} : null;

// About when the open tasks of a goal end. Nothing for a finished one, or from an older pulsar.
const endsOf = e => some(e) ? {waits: num(e.waits), few: e.few === true, low: num(e.low), high: num(e.high)} : null;
// The last week of each goal. A cost that is not known is null, and never 0.
const weekOf = (w, at) => some(w) ? {partial: w.partial === true, other: num(w.other_usd, null), other_partial: w.other_partial === true, goals: rows(w.goals, g => ({number: num(g.number), count: num(g.count), merged: rows(g.merged, p => ({number: num(p.number), url: at(p.url)})),
  sent_back: num(g.sent_back), uncounted: num(g.uncounted), cost: num(g.cost_usd, null), cost_partial: g.cost_partial === true, questions: num(g.questions), waited: num(g.waited_hours)}))} : null;

// `repo`: the project that the file stands under.
export function read(raw, repo) {
  raw = obj(raw);
  const at = url => address(url, repo ?? str(raw.repo)), ask = a => asking(a, at);
  if (raw.v !== VERSION) throw Object.assign(new Error('version'), {kind: 'version'});
  const ready = obj(raw.available);
  return {
    written: str(raw.written), repo: str(raw.repo), runner: str(raw.runner), marks: raw.marks === true, paused: raw.paused === true, waits_until: str(raw.waits_until, 40),
    goal: some(raw.goal) && str(raw.goal.text) ? {cause: str(raw.goal.cause, 10), text: str(raw.goal.text, 300), since: str(raw.goal.since, 40),
      url: at(raw.goal.url), old: raw.goal.old === true} : null,
    agents: rows(ready.agents, a => ({id: str(a.id), name: str(a.name) || str(a.id), ready: a.ready === true, why_not: str(a.why_not),
      models: rows(a.models, m => ({id: str(m.id), name: str(m.name) || str(m.id)})), efforts: strs(a.efforts)})),
    computer: str(list(raw.computers, obj).find(c => c.serves === true)?.name, 60),
    // A computer from before 0.4.1 has no switch for messages.
    messages: some(raw.messages) ? {on: raw.messages.on === true, quiet: str(raw.messages.quiet, 11)} : null,
    // Absent from a computer before the supervisor. One that was never on has no times.
    supervisor: some(raw.supervisor) ? {on: raw.supervisor.on === true, started: str(raw.supervisor.started, 40), until: str(raw.supervisor.until, 40),
      messages: rows(raw.supervisor.messages, m => ({text: str(m.text, 1000), when: str(m.when, 40), reply: str(m.reply, 600)})).filter(m => m.text)} : null,
    troubles: rows(raw.troubles, t => ({text: str(t.text), since: str(t.since), news: str(t.news, 90)})).filter(t => t.text),
    asks: rows(raw.asks, ask).filter(a => a.id),
    constellations: rows(raw.constellations, c => {
      return {id: str(c.id), own: c.own === true, changed: c.changed === true, does: str(c.does), on: c.on === true, by_hand: c.by_hand === true, schedule: str(c.schedule), timezone: str(c.timezone),
        next: str(c.next), loop: strs(c.loop),
        // A computer from before 0.4.1 says neither, and the card leaves those rows out.
        last: some(c.last) ? {ended: str(c.last.ended, 40), outcome: str(c.last.outcome, 10), line: str(c.last.line, 300)} : null,
        today: some(c.today) ? {sessions: num(c.today.sessions), merged: num(c.today.merged)} : null, first: strs(c.first), lines: rows(c.lines, l => ({id: str(l.id, 40), mark: str(l.mark, 40), agents: strs(l.agents)})).filter(l => l.id && l.agents.length),
        agents: rows(c.agents, a => ({id: str(a.id), harness: str(a.harness), model: str(a.model), effort: str(a.effort), method: str(a.method),
          methods: strs(a.methods), max_minutes: num(a.max_minutes), max_tasks: num(a.max_tasks)})),
        running: work(c.running, at),
        // A computer that knows no copies says no `most`.
        most: num(c.most), copies: rows(c.copies, x => ({id: str(x.id, 90), letter: str(x.letter, 1), running: work(x.running, at)})).filter(x => x.id && x.letter && x.running)};
    }).filter(c => c.id),
    // None from a computer that cannot start one task, a team or a squad that stays: it writes no `teams`.
    teams: Array.isArray(raw.teams) ? rows(raw.teams, t => ({id: str(t.id, 90), agents: strs(t.agents), running: work(t.running, at)})).filter(t => t.id && t.running) : null,
    crew: rows(raw.crew, a => ({id: str(a.id), can: str(a.can), does: str(a.does)})).filter(a => a.id), removed: strs(raw.removed),
    milestones: rows(raw.milestones, m => ({number: num(m.number), short: str(m.short) || str(m.title), title: str(m.title), plain: str(m.plain),
      done_when: strs(m.done_when), done: num(m.done), total: num(m.total), due: str(m.due, 10), rank: num(m.rank), url: at(m.url), way: wayOf(m.way, at), ends: endsOf(m.ends)})),
    week: weekOf(raw.week, at),
    tasks: rows(raw.tasks, t => ({number: num(t.number), title: str(t.title), state: str(t.state), url: at(t.url), by: str(t.by, 90), mark: str(t.mark, 40), branch: str(t.branch, LONGEST_BRANCH)})),
    merged: rows(raw.merged, t => ({number: num(t.number), title: str(t.title), when: str(t.when), url: at(t.url),
      back: t.back && {shipped: t.back.shipped === true, conflict: t.back.conflict === true, later: rows(t.back.later, l => ({number: num(l.number), title: str(l.title)}))}})),
    runs: rows(raw.runs, r => ({constellation: str(r.constellation), started: str(r.started), ended: str(r.ended), outcome: str(r.outcome), line: str(r.line),
      cost: num(r.cost_usd), sessions: rows(r.sessions, s => ({agent: str(s.agent), line: str(s.line), cost: num(s.cost_usd)}))})),
    talks: rows(raw.talks, t => {
      const d = t.draft;
      return {id: str(t.id), about: str(t.about), wish: str(t.wish), status: str(t.status), count: num(t.count), ask: some(t.ask) ? ask(t.ask) : null, why: str(t.why),
        draft: some(d) ? {short: str(d.short), plain: str(d.plain), done_when: strs(d.done_when), due: str(d.due, 10), tasks: num(d.tasks), title: str(d.title), outcome: str(d.outcome), told: 'parts' in d,
          parts: rows(d.parts, p => ({name: str(p.name, 60), lines: strs(p.lines)})).filter(p => p.lines.length)} : null};
    }).filter(t => t.id),
    report: rows(raw.report, p => ({constellation: str(p.constellation), line: str(p.line),
      items: rows(p.items, i => ({id: str(i.id), title: str(i.title), text: str(i.text), state: str(i.state), number: num(i.number), url: at(i.url), media: media(i.media),
        say: said(i.say)})).filter(i => i.id)})),
    jobs: rows(raw.jobs, j => ({id: str(j.id), name: str(j.name, 100) || 'A job', issue: num(j.issue), place: str(j.place, 40), state: str(j.state, 20), note: str(j.note, 600), asked: str(j.asked), started: str(j.started), ended: str(j.ended),
      hours: num(j.hours), most: num(j.most), files: num(j.files), progress: Array.isArray(j.progress) && num(j.progress[1]) > 0 ? [num(j.progress[0]), j.progress[1]] : null, stopping: j.stopping === true,
      say: said(j.say), thinking: j.thinking === true, why: str(j.why, 400)})).filter(j => j.id),
    places: rows(raw.places, p => ({id: str(p.name, 40), name: str(p.name, 40), about: str(p.about, 300), jobs: num(p.jobs), most: num(p.jobs_most), gpus: rows(p.gpus, g => g.taken === true), ready: p.ready === true, away: str(p.away), login: p.needs_login === true})).filter(p => p.id),
    // A computer from before 0.4.1 has no list of what the squads were told. A line with no `end` holds.
    stands: Array.isArray(raw.standing),
    standing: rows(raw.standing, x => ({id: str(x.id, 40), kind: str(x.kind, 10), by: str(x.by, 60), when: str(x.when, 40), squad: str(x.squad, 90), task: num(x.task), text: str(x.text, 600),
      why: str(x.why, 300), heard: x.heard === true, merged: rows(x.merged, p => ({number: num(p.number), url: at(p.url)})), end: some(x.end) ? {when: str(x.end.when, 40), how: str(x.end.how, 10)} : null})).filter(x => x.id && x.text),
    results: rows(raw.results, r => ({id: str(r.id), ok: r.ok === true, text: str(r.text), when: str(r.when), what: str(r.do), by: str(r.by, 60), sum: str(r.sum, 64)})),
  };
}

// What GitHub knows of the week, with the costs of each computer added up: each one knows its own sessions only.
function weeks(week, others) {
  if (!week) return week;
  const rest = others.filter(w => w), told = rest.filter(w => w.other !== null);
  return {...week, other: told.length ? told.reduce((sum, w) => sum + w.other, 0) : null, other_partial: rest.some(w => w.other_partial), goals: week.goals.map(g => {
    const all = others.map(w => w?.goals.find(x => x.number === g.number)).filter(x => x), known = all.filter(x => x.cost !== null);
    return {...g, cost: known.length ? known.reduce((sum, x) => sum + x.cost, 0) : null, cost_partial: known.length > 0 && all.some(x => x.cost_partial)};
  })};
}

// One view of the project from each of the person's computers. What GitHub knows comes from the newest one; what a computer does is its own, with its place `at`.
export function join(parts, now = Date.now()) {
  // A time that is still to come is not true, so that state is the last one to believe.
  const time = p => { const t = Date.parse(p.state.written) || 0; return t > now + SKEW ? 0 : t; };
  const newest = parts.toSorted((a, b) => time(b) - time(a));
  const all = newest.filter((p, i) => !i || now - Date.parse(p.state.written) < GONE).sort((a, b) => a.at < b.at ? -1 : 1), top = newest[0].state;
  const many = f => all.flatMap(p => p.state[f].map(x => ({...x, at: p.at, key: `${p.at} ${x.id}`, computer: p.state.computer}))), seen = new Set(), put = new Set();
  // A question counts from each computer that is on: none of them can take one away that another one asks.
  const each = newest.filter((p, i) => !i || !isOld(p.state.written, now)).flatMap(p => p.state.asks.map(a => ({...a, at: p.at, computer: p.state.computer,
    advice: a.advice && {...a.advice, at: p.at}})));
  // Advice is one computer's own: the question keeps it from whichever has it, and "Take it back" goes there.
  const same = a => JSON.stringify([a.id, a.head, a.title, a.why, a.context, a.options.map(o => o.text)]);
  const asks = each.filter(a => !put.has(same(a)) && put.add(same(a)))
    .map(a => ({...a, advice: each.find(b => b.advice && same(b) === same(a))?.advice ?? null}));
  // A pause or a limit is one computer's own: another one that goes on tells more.
  const mine = g => g && ['paused', 'limit'].includes(g.cause);
  const goal = mine(top.goal) ? newest.find(p => all.includes(p) && p.state.goal && !mine(p.state.goal))?.state.goal ?? top.goal : top.goal;
  // An order is on GitHub, so each computer tells the same one: it counts once, from the newest state. A text of `tell` is each computer's own.
  const orders = new Set(), standing = newest.filter(p => all.includes(p)).flatMap(p => p.state.standing.map(x => ({...x, at: p.at, key: `${p.at} ${x.id}`, computer: p.state.computer})))
    .filter(x => x.kind !== 'order' || !orders.has(x.id) && orders.add(x.id))
    .sort((a, b) => !!a.end - !!b.end || (b.end?.when ?? b.when).localeCompare(a.end?.when ?? a.when));
  return {...top, goal, standing, stands: all.some(p => p.state.stands), week: weeks(top.week, all.map(p => p.state.week)), asks, at: newest[0].at, computers: all.map(p => ({at: p.at, name: p.state.computer || 'A computer', written: p.state.written, runner: p.state.runner, paused: p.state.paused, waits_until: p.state.waits_until, messages: p.state.messages, supervisor: p.state.supervisor, can: !!p.state.teams, agents: p.state.agents, crew: p.state.crew, removed: p.state.removed})),
    paused: all.every(p => p.state.paused), teams: all.flatMap(p => (p.state.teams ?? []).map(t => ({...t, at: p.at, key: `${p.at} ${t.id}`}))), constellations: many('constellations'), troubles: many('troubles'), talks: many('talks'), results: many('results'), jobs: many('jobs'), places: many('places'),
    runs: many('runs').sort((a, b) => a.started < b.started ? 1 : -1),
    report: many('report').map(r => ({...r, items: r.items.filter(i => !seen.has(i.id) && seen.add(i.id)).map(i => ({...i, at: r.at}))}))};
}

// --- Requests. `phase`: held (Undo is possible), sending, sent, silent (no answer), unsent (did not reach GitHub), failed (refused).
export function request(what, keys = {}, now = Date.now()) {
  // The page never merges. The answers about a merge are "not now" and "not until the goal is done".
  if (what === 'answer' && /^merge/.test(keys.ask) && !['no', 'later'].includes(keys.value)) throw new Error('a merge happens on GitHub');
  return {v: VERSION, id: crypto.randomUUID(), made: new Date(now).toISOString(), do: what, ...keys};
}

// Git's own hash of the file that holds the request. The computer says it with the result. So the page sees when somebody put another request in its place.
export async function sum(file) {
  const bytes = Uint8Array.from(atob(file), c => c.charCodeAt(0)), head = new TextEncoder().encode(`blob ${bytes.length}\0`), all = new Uint8Array(head.length + bytes.length);
  all.set(head); all.set(bytes, head.length);
  return Array.from(new Uint8Array(await crypto.subtle.digest('SHA-1', all)), b => b.toString(16).padStart(2, '0')).join('');
}
// Whether a result is of what this device sent. A runner from before 0.3.17 says no hash.
export const same = (result, sent) => !result.sum || !sent || result.sum === sent;
const REPLACED = 'Your request was not done: somebody put another one in its place. If it was not you, delete your tokens, then look at “Last requests” under Work.';

// Whether a runner of this version, or a newer one, wrote the state.
// A version that is not released yet, such as 0.4.0-dev, has all that its number says.
export const since = (runner, least) => { const [a, b] = [runner, least].map(v => v.replace(/-[a-z0-9.]+$/i, '').split('.').map(Number)); return a.length === 3 && !a.some(isNaN) && (a[0] - b[0] || a[1] - b[1] || a[2] - b[2]) >= 0; };
// The newest of these versions, or ''. What is no version does not count.
const VERSIONED = /^\d{1,4}(\.\d{1,4}){2}$/;
export const newest = versions => versions.filter(v => VERSIONED.test(v)).reduce((a, b) => a && since(a, b) ? a : b, '');
// The computers whose pulsar is older than the newest release, or than another computer of this project, and that version.
export function behind(computers, release) {
  const last = newest([release, ...computers.map(m => m.runner)]);
  return {last, late: computers.filter(m => VERSIONED.test(m.runner) && !since(m.runner, last))};
}
export const runs = m => VERSIONED.test(m.runner) ? `${m.name} · Pulsar ${m.runner}` : m.name;
// The answer to a question names what the person saw. A runner from before 0.3.17 refuses a key that it does not know.
export const reply = (a, value, runner) => ({ask: a.id, value, ...(since(runner, '0.3.17') ? {head: a.head} : {})});

// Two requests about the same thing have one slot: the later one takes the place of one that still waits.
const ABOUT = {resume: 'pause', 'stop-round': 'stop', 'stop-undo': 'stop'};
export const slot = b => [word(ABOUT, b.do) ?? b.do, b.do === 'ask-about' || b.do === 'write-to-watch' ? b.id : '', b.constellation, b.agent, b.key, b.ask, b.number, b.task, b.talk, b.job, b.news, b.line].join(' ');

const answered = (state, p) => {
  const b = p.body, t = state.talks.find(x => x.id === b.talk);
  if (b.do === 'talk-start') return !!t;
  if (b.do === 'talk-answer') return !t || t.count > b.count || t.status === 'thinking';
  return false;
};

// Takes each request to its next phase. Returns what is over, with its result.
export function settle(state, waiting, now = Date.now()) {
  const over = [];
  const left = waiting.filter(p => {
    const r = state && state.results.find(x => x.id === p.body.id);
    if (r && p.phase !== 'failed') {
      if (!same(r, p.sum)) { p.phase = 'failed'; p.text = REPLACED; return true; }
      if (r.ok) { over.push({...p, text: r.text}); return false; }
      p.phase = 'failed'; p.text = r.text; return true;
    }
    if (state && ['sent', 'silent'].includes(p.phase) && answered(state, p)) return false;
    if (p.phase === 'sent' && now - p.since > SILENT) p.phase = 'silent';
    return !(p.phase === 'silent' && now - p.since > ENDED);
  });
  return {left, over};
}

// The agents of a constellation in a new order, each on its line. One that is new goes where the agent before it is: `reorder` in crates/base/src/lines.rs does the same.
export function relined(c, ids) {
  const parts = [c.first, ...c.lines.map(l => l.agents)], out = parts.map(() => []);
  let now = 0;
  for (const id of ids) { const i = parts.findIndex(p => p.includes(id)); if (i >= 0) now = i; out[now].push(id); }
  return {first: out[0], lines: c.lines.map((l, i) => ({...l, agents: out[i + 1]})).filter(l => l.agents.length)};
}

const STOPS = {stop: 'session', 'stop-round': 'round', 'stop-undo': ''};
const star = id => ({id, harness: '', model: '', effort: '', method: '', methods: [], max_minutes: 0, max_tasks: 0});  // an agent that the computer has to add first
// The state as it will be: each request that is on its way already shows its effect.
export function ahead(state, waiting) {
  const s = structuredClone(state);
  for (const p of waiting) {
    const b = p.body, c = s.constellations.find(x => x.id === b.constellation && x.at === p.at), here = s.computers.find(x => x.at === p.at), t = s.talks.find(x => x.id === b.talk), j = s.jobs.find(x => x.id === b.job && x.at === p.at);
    if (p.phase === 'failed') continue;
    if ((b.do === 'pause' || b.do === 'resume') && here && !['unsent', 'silent'].includes(p.phase)) here.asked = b.do;  // `paused` stays what the computer says
    if (b.do === 'messages' && here) here.messages = {on: b.on, quiet: b.quiet};
    // Still on: the computer says when it has ended.
    if (b.do === 'supervisor-off' && here?.supervisor?.started === b.started && !['unsent', 'silent'].includes(p.phase)) here.supervisor.asked = true;
    if (b.do === 'answer') s.asks = s.asks.filter(a => a.id !== b.ask);
    if (b.do === 'advice-back') s.asks = s.asks.map(a => a.id === `issue-${b.number}` && a.head === b.head ? {...a, advice: null} : a);
    if (b.do === 'write-to-watch' && here?.supervisor) here.supervisor = {...here.supervisor, messages: [...here.supervisor.messages, {text: b.text, when: b.made, reply: ''}]};
    if (b.do === 'rank') s.milestones = b.order.flatMap((group, i) => group.map(n => s.milestones.find(m => m.number === n)).filter(Boolean).map(m => ({...m, rank: i + 1})))
      .concat(s.milestones.filter(m => !b.order.flat().includes(m.number)));
    if (b.do === 'milestone-close') s.milestones = s.milestones.filter(m => m.number !== b.number);
    if (b.do === 'milestone-due') s.milestones.filter(m => m.number === b.number).forEach(m => { m.due = b.due; });
    // Only a branch of its own goes where `next` says, as the computer has it. A new branch has no count yet.
    if (b.do === 'milestone-way') s.milestones.filter(m => m.number === b.number && m.way).forEach(m => {
      const w = m.way, branch = b.branch || w.usual || w.branch, own = w.usual && branch !== w.usual, next = !w.usual ? b.next || w.next : own ? b.next || w.usual : w.main, moved = branch !== w.branch || next !== w.next;
      m.way = {...w, set_branch: b.branch, set_next: b.next, ask: b.ask, branch, next, fault: '', ...(moved && {ahead: null, changes: []})};
    });
    if (b.do === 'set' && c) {
      const to = b.agent ? c.agents.find(a => a.id === b.agent) : c;
      if (to && b.key !== 'on') to[b.key] = b.value;  // a switch tells what is true: `pendingSwitch` says what it waits for
      if (to && b.key === 'schedule') to.by_hand = !b.value;
      if (to && b.key === 'harness') {
        const h = here?.agents.find(x => x.id === b.value);
        if (h && !h.models.some(m => m.id === to.model)) to.model = h.models[0]?.id ?? '';
        if (h && !h.efforts.includes(to.effort)) to.effort = h.efforts[0] ?? '';
      }
    }
    if (b.do === 'run-once' && c) c.soon = 'Starts soon';
    if ((b.do === 'restless' || b.do === 'restless-stay') && c) { c.soon = `Restless until ${moment(b.until)}`; c.rest = true; }
    if (b.do === 'restless-task' && c) { c.soon = `Starts on #${b.task}, until ${moment(b.until)}`; c.rest = true; }
    if (b.do === 'another' && c) c.starting = true;
    if (b.do === 'copy-stop') [...s.teams.filter(x => x.at === p.at), ...s.constellations.filter(x => x.at === p.at).flatMap(x => [{id: x.id, running: x.running}, ...x.copies])]
      .filter(x => x.id === b.constellation && x.running?.run === b.started && x.running.stops !== 'now').forEach(x => Object.assign(x.running, {stops: b.undo ? '' : 'session', asked: true}));
    if (Object.hasOwn(STOPS, b.do) && c?.running && c.running.stops !== 'now') Object.assign(c.running, {stops: STOPS[b.do], asked: true});
    if (b.do === 'constellation-add' && !c) s.constellations.push({id: b.constellation, at: p.at, key: `${p.at} ${b.constellation}`, computer: here?.name, own: true, does: b.does, on: true, by_hand: !b.schedule, schedule: b.schedule,
      timezone: '', next: '', loop: [], first: [], lines: [], running: null, most: 0, copies: [], soon: 'Your computer makes it now',
      agents: b.agents.map(star)});
    if (b.do === 'constellation-agents' && c && !b.agents.length) c.soon = 'Gets the project’s own agents';
    if (b.do === 'constellation-agents' && c && b.agents.length) Object.assign(c, relined(c, b.agents), {agents: b.agents.map(id => c.agents.find(a => a.id === id) ?? star(id))});
    if (b.do === 'constellation-remove') { s.constellations = s.constellations.filter(x => x !== c); if (here && c && !c.own) here.removed.push(c.id); }
    if (b.do === 'constellation-back' && here) here.removed = here.removed.filter(x => x !== b.constellation);
    if (b.do === 'task-line') s.tasks.filter(x => x.number === b.number).forEach(x => { x.mark = b.mark; });
    if (b.do === 'talk-start' && !t) s.talks.push({id: b.talk, at: p.at, about: b.about, wish: b.wish, status: 'thinking', count: 0, ask: null, draft: null, why: ''});
    if (b.do === 'talk-answer' && t && t.count === b.count) t.status = 'thinking';
    if (b.do === 'ask-about') s.report.flatMap(r => r.items).filter(i => i.id === b.item).forEach(i => i.say.push({who: 'person', text: moments(b.at) + b.text, when: b.made}));
    if (b.do === 'job-stop' && j) j.asked_stop = true;
    if (b.do === 'job-ask' && j) { j.thinking = true; j.say.push({who: 'person', text: b.text, when: b.made}); }
    if (b.do === 'talk-create' && t) t.status = 'saving';
    if (b.do === 'talk-cancel') s.talks = s.talks.filter(x => x.id !== b.talk);
  }
  return s;
}

// --- The ranking of the milestones, as groups: those with one rank are equal. One without a rank is a group of its own, after them, by its date.
export function ranks(milestones) {
  const groups = [];
  for (const m of milestones) if (m.rank && groups.at(-1)?.[0].rank === m.rank) groups.at(-1).push(m); else groups.push([m]);
  return groups;
}
// The same groups in an order that the person makes now and did not save. A milestone that came meanwhile stands at the end.
export function arranged(milestones, order) {
  const named = order.flat();
  return [...order.map(g => milestones.filter(m => g.includes(m.number))), ...milestones.filter(m => !named.includes(m.number)).map(m => [m])].filter(g => g.length);
}
// One step up (-1) or down (1): out of a group it stands alone, and alone it joins the next group. Returns the numbers in their new groups.
export function moved(ranked, m, by) {
  const groups = ranked.map(g => g.map(x => x.number)), n = groups.findIndex(g => g.includes(m.number)), rest = groups[n].filter(x => x !== m.number);
  if (rest.length) groups.splice(n, 1, ...(by < 0 ? [[m.number], rest] : [rest, [m.number]]));
  else if (groups[n + by]) { groups[n + by].push(m.number); groups.splice(n, 1); }
  return groups;
}

// What ends a run by the person's wish, in the words of the runner (`Plan` in crates/base/src/runs.rs). `asked`: the computer did not answer yet.
export const plan = r => word({session: `Stops after ${r.agent ? `the ${r.agent}’s` : 'this'} session`, round: 'Ends after this round', now: 'Ends now'}, r.stops) ?? '';

// The open tasks that a squad or a team can take: none that waits for the person or for another task.
const TAKEN_UP = ['ready-for-agent', 'changes-requested', 'in-progress', 'in-review'];
export const takable = tasks => tasks.filter(t => TAKEN_UP.includes(t.state));

// The runs of a constellation that go on: the original as A, then its copies. `id` is the name that a request takes.
export const copiesOf = c => [c.running && {id: c.id, letter: 'A', running: c.running}, ...c.copies].filter(Boolean).map(x => ({...x, letter: x.letter.toUpperCase()}));

// What a person calls a constellation, as the name that the computer gives it.
export const named = text => text.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-/, '').slice(0, 40).replace(/-$/, '');

// --- A switch of a card. A request that moves one carries its `keys`, and `to`: where it goes.
export const switchKey = (kind, c) => `${kind} ${c.key}`;
// What is on its way for a switch: where it goes, since when, and its requests. Nothing once the computer has them, or refused one.
export function pendingSwitch(waiting, key) {
  const mine = waiting.filter(p => p.keys?.includes(key) && p.phase !== 'failed');
  return mine.length ? {to: mine.at(-1).to, since: Math.min(...mine.map(p => p.asked)), requests: mine} : null;
}
// The request that takes back one that is on its way.
export function opposite(b) {
  const stop = {do: 'stop', constellation: b.constellation};
  if (b.do === 'set') return {do: 'set', constellation: b.constellation, agent: null, key: b.key, value: !b.value};
  if (['run-once', 'restless', 'restless-stay', 'restless-task', 'stop-undo'].includes(b.do)) return stop;
  if (b.do === 'copy-stop') return {do: 'copy-stop', constellation: b.constellation, started: b.started, undo: !b.undo};
  return {do: 'stop-undo', constellation: b.constellation};
}
// What the request for a new run takes for what goes first, from what a run says: `fast`, `even`, `any`, a milestone's number, or null for the ranking.
export function preferred(prefer, milestones) {
  if (!prefer) return null;
  if (prefer.startsWith('*')) return prefer.slice(1);
  return milestones.find(m => m.title === prefer)?.number ?? null;
}

// --- About when a goal is done, and its last week, in words.
const plural = (n, one, more = `${one}s`) => `${n} ${n === 1 ? one : more}`;
export function doneBy(e) {
  if (!e) return '';
  const waits = e.waits ? `${plural(e.waits, 'task')} ${e.waits === 1 ? 'waits' : 'wait'} for you` : '';
  const span = e.few ? 'Too little to say when it is done' : !e.low ? ''
    : e.high <= 1 ? 'Done in about a day' : e.low === e.high ? `Done in about ${e.low} days` : `Done in ${e.low} to ${e.high} days`;
  return [span, waits].filter(Boolean).join('. ');
}
// What the sessions cost that no open goal has, such as reviews and plans. Nothing when there was none.
export function otherCost({other, other_partial: partial}) {
  if (other === null) return partial ? 'The cost of other sessions, such as reviews and plans, is not known.' : '';
  return `Other sessions, such as reviews and plans, cost ${partial ? 'at least ' : ''}$${other.toFixed(2)}${partial ? ', some told no cost' : ''}.`;
}
// One line each: what was merged, how often it was sent back, what it cost, and how long questions waited.
export function weekly(g) {
  const back = g.uncounted ? `Sent back ${plural(g.sent_back, 'time')}, with ${plural(g.uncounted, 'change')} not counted yet` : `Sent back ${plural(g.sent_back, 'time')}`;
  const cost = g.cost === null ? 'Cost not known' : `${g.cost_partial ? 'At least' : 'Cost'} $${g.cost.toFixed(2)}${g.cost_partial ? ', some sessions told no cost' : ''}`;
  const hours = g.waited < 1 ? 'under an hour' : g.waited < 48 ? plural(Math.round(g.waited), 'hour') : plural(Math.round(g.waited / 24), 'day');
  return [g.count ? `${plural(g.count, 'change')} merged` : 'Nothing was merged', g.count > 0 && back, cost,
    g.questions ? `${plural(g.questions, 'question')} waited ${hours} for you` : 'No question waited for you'].filter(Boolean);
}

// --- Times.
export const DAYS = [['', 'Every day'], ['Mon..Fri', 'Weekdays'], ['Sun', 'Sundays']];
const LONG = {Mon: 'Mondays', Tue: 'Tuesdays', Wed: 'Wednesdays', Thu: 'Thursdays', Fri: 'Fridays', Sat: 'Saturdays', Sun: 'Sundays'};

// A schedule of the form "<days> *-*-* 22:30:00". Others are possible, and are null here.
export function schedule(text) {
  const m = /^(?:((?:Mon|Tue|Wed|Thu|Fri|Sat|Sun)(?:(?:\.\.|,)(?:Mon|Tue|Wed|Thu|Fri|Sat|Sun))*) +)?(?:\*-\*-\* +)?([01]?\d|2[0-3]):([0-5]\d)(?::00)?$/.exec(text.trim());
  return m && {days: m[1] || '', time: `${m[2].padStart(2, '0')}:${m[3]}`};
}
export const timer = (days, time) => `${days ? days + ' ' : ''}*-*-* ${time}:00`;
export const dayname = d => DAYS.find(x => x[0] === d)?.[1] ?? LONG[d] ?? d.replaceAll('..', ' to ').replaceAll(',', ', ');

const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'];
const two = n => String(n).padStart(2, '0');
export function moment(iso) {
  const d = new Date(iso);
  return iso && !isNaN(d) ? `${d.getDate()} ${MONTHS[d.getMonth()]}, ${two(d.getHours())}:${two(d.getMinutes())}` : '';
}
export function date(day) {
  const m = /^(\d{4})-(\d\d)-(\d\d)$/.exec(day);
  return m && MONTHS[m[2] - 1] ? `${+m[3]} ${MONTHS[m[2] - 1]}` : '';
}
// What a calendar with a clock holds: the day and the time here.
export const local = t => new Date(t - new Date(t).getTimezoneOffset() * 6e4).toISOString().slice(0, 16);
export const morning = (now = Date.now()) => { const d = new Date(now); d.setHours(32, 0, 0, 0); return local(d.getTime()); };  // tomorrow at 08:00
export const goodDate = v => /^20[2-9]\d-\d\d-\d\d$/.test(v);

export function ago(iso, now = Date.now()) {
  const min = Math.floor((now - Date.parse(iso)) / 6e4), say = (n, w) => `${n} ${w}${n === 1 ? '' : 's'} ago`;
  if (isNaN(min)) return 'a long time ago';
  return min < 1 ? 'just now' : min < 60 ? say(min, 'minute') : min < 2880 ? say(Math.floor(min / 60), 'hour') : say(Math.floor(min / 1440), 'day');
}
// Until when a computer's account waits for its usage limit, in words. Nothing once that moment passed.
export const waitsUntil = (iso, now = Date.now()) => Date.parse(iso) > now ? moment(iso) : '';
export const isOld = (iso, now = Date.now()) => !(now - Date.parse(iso) <= OLD) || Date.parse(iso) > now + SKEW;

// Hours of a job, in words: how long it runs or ran, by the clock of the page.
export const span = hours => { const min = Math.max(1, Math.round(hours * 60)); return min < 60 ? `${min}\u00a0min` : `${hours < 10 ? Math.round(hours * 10) / 10 : Math.round(hours)}\u00a0h`; };
export const spent = (job, now) => Math.max(0, ((job.ended ? Date.parse(job.ended) : now) - Date.parse(job.started)) / 36e5) || 0;

// Where the schedule's clock is, when it is not the clock of the person who reads.
export function place(zone, here = Intl.DateTimeFormat().resolvedOptions().timeZone) {
  if (!zone || zone === here) return '';
  const at = z => new Date().toLocaleString('en-GB', {timeZone: z});
  try { return at(zone) === at(here) ? '' : ` (${zone.split('/').pop().replaceAll('_', ' ')})`; } catch { return ''; }
}

// Days until the sign-in ends.
export const daysLeft = (ends, now = Date.now()) => Math.max(0, Math.ceil((Date.parse(ends) - now) / 864e5));

// --- Words.
export const second = at => `${at.toFixed(1)} s`;
const moments = at => at == null ? '' : `At ${second(at)}: `;
// The name of a constellation as it is shown: Nightly-Dev. In requests and files it stays as it is.
export const proper = id => id.split('-').map(cap).join('-');
export const cap = s => s && s[0].toUpperCase() + s.slice(1);
export const headline = n => n ? `Your call on ${n} thing${n === 1 ? '' : 's'}` : 'Skies are clear';
export const cut = (s, n) => s.length > n ? s.slice(0, n - 1).trimEnd() + '…' : s;
// The pull request behind a question about a merge: 0 for any other question.
export const pull = a => Number(/^merge-([1-9]\d{0,8})$/.exec(a.id)?.[1] ?? 0);
export const short = repo => repo.split('/').pop();
