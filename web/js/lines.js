// The lines of a constellation: its map, with the agent that chooses as the fork, and the tasks of one line.
import {h} from './dom.js';
import {cap, cut, proper, word} from './logic.js';
import {dim, live, number, press} from './parts.js';
import {agent, AMBER, BLUE, dust, GREY, key, map, PALE, path, text, WHITE} from './sky.js';

export const WORDS = {'ready-for-agent': 'Waits for an agent', 'in-progress': 'An agent works on it', 'in-review': 'In review', 'changes-requested': 'Goes back for changes', 'ready-for-human': 'Waits for you', blocked: 'Blocked by another task'};
const WAITS = ['ready-for-agent', 'changes-requested'], TAKEN = ['in-progress', 'in-review'], ORDER = [...TAKEN, ...WAITS];
const wait = (tasks, mark) => tasks.filter(t => t.mark === mark && WAITS.includes(t.state)).length;
const many = n => `${n} ${n === 1 ? 'task' : 'tasks'}`;
// The line that runs now. While one of the first agents works, none does.
const running = c => c.running && !c.first.includes(c.running.agent) ? c.lines.find(l => l.agents.includes(c.running.agent)) : null;

// What stands on a line in the map.
export const load = (view, c) => line => {
  const n = wait(view.tasks, line.mark), now = running(c) === line;
  return {empty: !n && !now, words: now ? `At work${n ? `, ${n} ${n === 1 ? 'waits' : 'wait'}` : ''}` : n ? many(n) : 'Nothing to do'};
};
export const rule = c => dim(c.first.length > 0 && `The ${c.first.at(-1)} chooses. `, c.lines.length > 1 ? 'Only the line with a task runs.' : `${cap(c.lines[0].id)} runs only when it has a task.`);

// Tasks that no constellation takes: their label belongs to a line, and none with that line is on.
export function stray(view) {
  const marks = new Set(view.tasks.map(t => t.mark).filter(m => m && !view.constellations.some(c => c.on && c.lines.some(l => l.mark === m))));
  return [...marks].map(m => [m, wait(view.tasks, m)]).filter(([, n]) => n).map(([m, n]) => h('p', {class: 'dim proc run', key: `stray ${m}`},
    `${many(n)} with the label “${m}” ${n === 1 ? 'waits' : 'wait'}. No constellation that is on takes ${n === 1 ? 'it' : 'them'}.`));
}

const place = l => `line ${l.id}`;  // the name of a line beside those of the agents
export const chosenLine = (c, id) => c.lines.find(l => place(l) === id);
export function tasks(view, act, c, line) {
  const rank = t => (ORDER.indexOf(t.state) + 9) % 9, own = view.tasks.filter(t => t.mark === line.mark).sort((a, b) => rank(a) - rank(b));
  const others = [...c.lines, ...view.constellations.filter(x => x.at === c.at).flatMap(x => x.lines)].filter((l, i, all) => l.mark !== line.mark && all.findIndex(x => x.mark === l.mark) === i);
  return h('div', {class: 'pan', key: place(line)}, h('div', null, h('b', null, `${cap(line.id)} in ${proper(c.id)}`), h('small', null, line.mark ? `Tasks with the label “${line.mark}”` : others.length ? `Tasks without the label ${others.map(l => `“${l.mark}”`).join(' or ')}` : 'All tasks')),
    !own.length && dim('No task is here now.'),
    h('div', null, own.map(t => h('div', {class: 'row task', key: t.number}, h('div', null, h('b', null, t.title), h('small', {class: TAKEN.includes(t.state) && 'live'}, number(t), ` ${word(WORDS, t.state) ?? cap(t.state)}`)),
      !TAKEN.includes(t.state) && others.map(l => press(`To ${cap(l.id)}`, () => act.moveTask(c, t, l), null, {'aria-label': `Move #${t.number} to ${cap(l.id)}`}))))));
}

// Narrow: the fork on top, and one column for each line. Wide: the fork on the left, and one row for each line.
const STEP = 76, PILL = 48;
function layout(c, W) {
  const n = c.lines.length, last = c.first.length - 1, most = Math.max(...c.lines.map(l => l.agents.length));
  if (W < 600) {
    const col = W / n, top = last < 0 ? 0 : 64 + last * 88, pill = top + 46;
    return {H: pill + PILL + 40 + (most - 1) * STEP + 38, first: c.first.map((_, i) => [W / 2, 64 + i * 88]), side: 'right', room: Math.floor((col - 52) / 7.4),
      lines: c.lines.map((l, i) => { const x = i * col, w = Math.min(col - 10, 190), px = x + (col - w) / 2, mid = x + col / 2; return {box: [px, pill, w],
        way: last < 0 ? '' : `M${W / 2} ${top}C${W / 2} ${top + 30} ${mid} ${top + 14} ${mid} ${pill}`, at: l.agents.map((_, k) => [px + 20 + k % 2 * 8, pill + PILL + 40 + k * STEP]), gate: [px + 20, pill + PILL]}; })};
  }
  const ROW = 112, H = Math.max(124, n * ROW + 4), y = i => H / 2 + (i - (n - 1) / 2) * ROW - 8, fork = 74 + last * 130, box = fork + 116, from = box + 170 + 84, step = most > 1 ? Math.min(250, (W - 62 - from) / (most - 1)) : 0;
  return {H, first: c.first.map((_, i) => [74 + i * 130, H / 2 - 8 + (n > 1 ? 0 : 12)]), side: 'below', room: Math.floor(Math.max(step, 96) / 7.4),
    lines: c.lines.map((l, i) => { const m = y(i); return {box: [box, m - PILL / 2, 170], way: last < 0 ? '' : `M${fork} ${H / 2 - 8 + (n > 1 ? 0 : 12)}C${fork + 76} ${H / 2 - 8} ${box - 60} ${m} ${box} ${m}`,
      at: l.agents.map((_, k) => [from + k * step, m + (k % 2 ? 8 : -8)]), gate: [box + 170, m]}; })};
}

function fork(c, width, label, chosen, pick, say) {
  const W = Math.min(900, Math.max(320, width - 24)), {H, first, lines, side, room} = layout(c, W), now = running(c), on = c.running || c.copies?.length || c.on && !c.by_hand;
  const star = (id, at, more) => { const a = c.agents.find(x => x.id === id); return a && agent(c, a, at, {label, chosen, pick, ...more}); };
  const tone = l => {
    const {empty, words} = say(l), live = now === l, bright = live || on && !now && !empty;
    return {words, live, bright, hue: live ? AMBER : bright ? BLUE : GREY};
  };
  return h('svg', {viewBox: `-12 -4 ${W + 24} ${H + 4}`, role: 'group', 'aria-label': `Agents of ${proper(c.id)}`}, dust(W, H),
    first.length > 1 && h('path', {d: path(first), fill: 'none', stroke: on ? BLUE : GREY, 'stroke-width': 1.5}),
    // All ways under all stars. Then the fork, and after it the lines: the Tab key goes through them in that order.
    c.lines.map((l, i) => {
      const {way, at, gate} = lines[i], {live, bright, hue} = tone(l), d = `${way}${way ? 'L' : 'M'}${gate.join(' ')}L${at.map(p => p.join(' ')).join('L')}`;
      return h('g', {key: `way ${l.id}`},
        h('path', {d, fill: 'none', stroke: hue, 'stroke-width': live ? 2.5 : 1.5, 'stroke-dasharray': bright ? null : '2 6'}),
        live && way && h('path', {class: 'comet', d, pathLength: 100}));
    }),
    c.first.map((id, i) => star(id, first[i], {lit: on, side: 'above', room: 20, fork: i === first.length - 1})),
    c.lines.map((l, i) => {
      const {box: [x, y, w], at} = lines[i], {words, live, bright, hue} = tone(l), open = chosen === place(l), go = () => pick(place(l));
      return h('g', {key: l.id},
        h('g', {tabindex: 0, role: 'button', 'aria-expanded': String(open), 'aria-label': `Line ${cap(l.id)} of ${proper(c.id)}: ${words}`, onclick: go, onkeydown: key(go)},
          h('rect', {class: 'halo', x, y, width: w, height: PILL, rx: 14, fill: live ? '#3a2c22' : '#161c44', stroke: open ? WHITE : hue, 'stroke-width': live || open ? 2 : 1.2}),
          text(x + w / 2, y + 20, 15, WHITE, cut(cap(l.id), Math.floor(w / 9)), 1), text(x + w / 2, y + 38, 13, live ? AMBER : PALE, cut(words, Math.floor(w / 6.6)))),
        l.agents.map((id, k) => star(id, at[k], {lit: bright, side, room})));
    }));
}

// The map of any constellation. Without lines it is the one it always was.
export const chart = (c, ci, width, label, chosen, pick, say) => c.lines?.length ? fork(c, width, label, chosen, pick, say) : map(c, ci, width, label, chosen, pick);
