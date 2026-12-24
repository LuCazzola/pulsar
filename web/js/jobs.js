// The long commands at places: what runs, what waits, what ended, and the places themselves.
import {h} from './dom.js';
import {address, ago, cap, isOld, moment, span, spent, word} from './logic.js';
import {acts, back, bar, dim, field, head, link, live, press, talked, written} from './parts.js';

const LATELY = 7 * 864e5, ENDED_MOST = 20;
const LIVE = ['running', 'sending', 'queued'];
const works = j => LIVE.includes(j.state), many = (n, one, more) => `${n} ${n === 1 ? one : more}`;
const stops = j => j.stopping || j.asked_stop;
const wrong = j => j.state === 'failed' || j.state === 'lost' || j.state === 'running' && !stops(j) && !!j.note;
const full = p => p.most > 0 && p.jobs >= p.most || p.gpus.length > 0 && p.gpus.every(taken => taken);
const bad = p => p.login || p.away || !p.ready;
const at = p => p.login ? 'Needs a login' : p.away ? `No answer since ${moment(p.away)}` : !p.ready ? 'Not tested yet' : full(p) ? 'Busy' : p.jobs ? `Room for more: ${many(p.jobs, 'job', 'jobs')} there` : 'Free';
const waiting = list => list.sort((a, b) => LIVE.indexOf(a.state) - LIVE.indexOf(b.state) || (a.asked < b.asked ? -1 : 1));

// Whether there is something to show at all: a person without a place and a job sees nothing of this.
export const some = view => view.jobs.length + view.places.length > 0;
const count = view => {
  const now = view.jobs.filter(works), run = now.filter(j => j.state === 'running').length, wait = now.length - run;
  return [run && many(run, 'job runs', 'jobs run'), wait && (run ? `${wait} ${wait === 1 ? 'waits' : 'wait'}` : many(wait, 'job waits', 'jobs wait'))].filter(Boolean).join(', ');
};
// One quiet line on the first screen, while a job runs or waits.
export const glance = view => count(view) && h('p', {class: 'dim way', key: 'jobs'}, count(view), '. ', h('a', {href: '#work/jobs'}, 'See it'));
// The way in, among the lists of Work.
export function entry(view, act) {
  if (!some(view)) return null;
  const trouble = view.places.find(bad), one = view.jobs.find(j => works(j) && wrong(j));
  return h('button', {type: 'button', class: 'mrow', key: 'jobs', onclick: () => act.go('work/jobs')}, h('b', null, 'Jobs'), h('small', null, count(view) || 'No job runs now'),
    one ? live(`${one.name}: ${one.note}`) : trouble && live(`${trouble.name}: ${at(trouble).toLowerCase()}`));
}

export function jobs(app, view, act) {
  const now = waiting(view.jobs.filter(works)), over = view.jobs.filter(j => !works(j) && Date.now() - Date.parse(j.ended) < LATELY).sort((a, b) => a.ended < b.ended ? 1 : -1).slice(0, ENDED_MOST);
  return [h('div', {class: 'hd', key: 'hd'}, back('work', 'Work'), head('Jobs')),
    now.map(j => h('article', {class: 'proc run', key: j.key}, h('h3', null, j.name), body(app, view, act, j))),
    !now.length && h('p', {class: 'dim proc run', key: 'none'}, 'No job runs or waits now.'),
    over.length > 0 && [h('h3', {class: 'rh', key: 'over'}, 'Ended in the last 7 days'), h('div', {class: 'proc', key: 'ended'}, over.map(j => h('details', {class: 'res', key: j.key},
      h('summary', null, h('b', null, j.name), h('small', {class: wrong(j) && 'live'}, `${word(STATE, j.state) ?? cap(j.state)}, ${ago(j.ended)}`)), h('article', null, body(app, view, act, j)))))],
    view.places.length > 0 && [h('h3', {class: 'rh', key: 'places'}, 'Places'), h('div', {class: 'proc spots', key: 'list'}, view.places.map(p => h('div', {class: 'row', key: p.key},
      h('div', null, h('b', null, p.name), view.computers.length > 1 && p.computer && h('small', null, `Connected to ${p.computer}.`), p.about && h('small', null, p.about), p.login && h('small', null, `On ${p.computer || 'your computer'}, run “pulsar place login ${p.name}”.`)), h('span', {class: bad(p) ? 'tag w' : 'tag'}, at(p)))))]];
}

const STATE = {done: 'Done', failed: 'Failed', stopped: 'Stopped', lost: 'Lost', queued: 'Waits', sending: 'On its way there'};
// A computer that is off says nothing new, so the time stands still at its last word.
const last = (view, j) => { const c = view.computers.find(x => x.at === j.at); return isOld(c.written) ? c.written : ''; };

function body(app, view, act, j) {
  const seen = last(view, j), hours = spent(j, seen ? Date.parse(seen) : Date.now()), late = j.state === 'running' && hours > j.hours;
  const state = stops(j) ? live(j.stopping ? 'Is being stopped' : 'Stops when your computer has your request')
    : j.state === 'running' ? h('span', {class: late && 'live'}, `Runs for ${span(hours)}. ${late ? 'The estimate was' : 'The estimate is'} ${span(j.hours)}`) : word(STATE, j.state) ?? cap(j.state);
  const issue = j.issue > 0 && link(address(`https://github.com/${view.repo}/issues/${j.issue}`, view.repo), `#${j.issue}`);
  const note = !stops(j) && j.note.replace(/[^.!?]$/, '$&.');
  const from = view.computers.length > 1 ? j.computer : '';
  return [works(j) ? h('p', null, state, note ? h('span', {class: wrong(j) && 'live'}, j.state === 'running' ? `. ${cap(note)}` : `: ${note}`) : '.') : note && h('p', {class: wrong(j) && 'live'}, cap(note)),
    j.progress && h('div', null, bar(...j.progress), h('small', null, `${j.progress[0]} of ${j.progress[1]}`)),
    h('small', null, [issue && ['For ', issue, '. '], j.place ? ['At ', j.place, from && `, sent by ${from}`, '. '] : from && `From ${from}. `,
      !works(j) ? [j.started && `It ran for ${span(hours)}. `, `Ended ${moment(j.ended)}. `, j.files > 0 && `${many(j.files, 'file', 'files')} came back.`]
        : [j.state !== 'running' && `The estimate is ${span(j.hours)}. `, j.most > 0 && `Pulsar ends it after ${span(j.most)}.`], seen && ` Last seen ${ago(seen)}.`]),
    talked(j.say, j.thinking && 'The agent reads the log of the job.'), j.why && !j.thinking && h('p', {class: 'bad'}, j.why), choices(app, act, j)];
}

// The two things that a person can do with a job. One is open at a time.
function choices(app, act, j) {
  const {ui} = app, id = `job ${j.key}`, open = ui.job?.key === j.key && ui.job.what, set = (what, to) => { ui.job = what && {key: j.key, what}; act.redo(to); };
  if (open === 'ask') return h('div', {class: 'ask', key: 'ask'}, field(app, id, 'Your question', 2, {maxlength: 2000, placeholder: 'For example: will it end in time?'}),
    acts(press('Send', () => written(ui.text[id], v => act.askJob(j, v, id)), 'go'), press('Cancel', () => set(null))));
  if (open === 'stop' && works(j) && !stops(j)) return h('div', {class: 'ask', key: 'stop'}, h('p', {tabindex: -1}, 'Stop this job? Pulsar does not start it again.'),
    acts(press('Yes, stop it', () => act.stopJob(j), 'halt'), press('No', () => set(null))));
  return acts(!j.thinking && press('Ask about it', () => set('ask', '#answer'), null, {'aria-label': `Ask about ${j.name}`}),
    works(j) && !stops(j) && press('Stop', () => set('stop', '.ask p'), 'halt', {'aria-label': `Stop ${j.name}`}));
}
