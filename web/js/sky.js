// The two star maps: all constellations over the page, and one constellation with its agents.
import {h} from './dom.js';
import {cap, cut, place, schedule, proper} from './logic.js';

export const BLUE = '#5eb0ff', AMBER = '#ffb84d', WHITE = '#f4f6ff', PALE = '#cdd4f3', GREY = '#8d97cc';
export const path = p => 'M' + p.map(q => q.join(' ')).join('L');
export const key = go => e => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); go(); } };
export const text = (x, y, size, fill, s, bold, anchor = 'middle') => h('text', {x, y, 'text-anchor': anchor, fill, 'font-size': size, 'font-weight': bold && 600}, s);

export const mark = () => h('svg', {viewBox: '0 0 120 120', 'aria-hidden': 'true'},
  h('defs', null, [['u', 92, 12, BLUE], ['v', 28, 108, AMBER]].map(([id, x2, y2, c]) =>
    h('linearGradient', {id, gradientUnits: 'userSpaceOnUse', x1: 60, y1: 60, x2, y2}, h('stop', {'stop-color': c}), h('stop', {offset: 1, 'stop-color': c, 'stop-opacity': 0})))),
  h('path', {d: 'M65 56 114 7 89-10 61 54z', fill: 'url(#u)'}), h('path', {d: 'M55 64 6 113 31 130 59 66z', fill: 'url(#v)'}),
  h('g', {transform: 'rotate(34 60 60)', fill: 'none', stroke: WHITE, 'stroke-width': 4}, h('path', {d: 'M96 60A36 13 0 0 1 24 60'})),
  h('circle', {cx: 60, cy: 60, r: 10, fill: WHITE}));

const ICONS = {cat: 'M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27s1.36.09 2 .27c1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.01 8.01 0 0 0 16 8c0-4.42-3.58-8-8-8z',
  stars: 'M8 1l2.1 4.5 4.9.6-3.6 3.4.9 4.9L8 12l-4.3 2.4.9-4.9L1 6.1l4.9-.6z',
  forks: 'M5 3.3a1.8 1.8 0 1 0-2.5 1.6v1.3c0 1.2 1 2.2 2.2 2.2h2.5v2.7a1.8 1.8 0 1 0 1.6 0V8.4h2.5c1.2 0 2.2-1 2.2-2.2V4.9a1.8 1.8 0 1 0-1.6 0v1.3c0 .3-.3.6-.6.6H4.7a.6.6 0 0 1-.6-.6V4.9A1.8 1.8 0 0 0 5 3.3z'};
export const icon = name => h('svg', {viewBox: '0 0 16 16', 'aria-hidden': 'true'}, h('path', {d: ICONS[name]}));
// The sky of the pages before the project. The pulsar's two beams turn over all of it.
export const space = () => h('div', {class: 'space', key: 'space', 'aria-hidden': 'true'},
  h('svg', null, Array.from({length: 54}, (_, i) => h('circle', {cx: `${(i * 75.49 + 19) % 100}%`, cy: `${(i * 56.98 + 11) % 100}%`, r: i % 4 ? .9 : 1.6}))));
export const star = () => h('svg', {class: 'core', viewBox: '0 0 120 120', 'aria-hidden': 'true'},
  h('circle', {class: 'pulse', cx: 60, cy: 60, r: 18, fill: AMBER}), h('circle', {cx: 60, cy: 60, r: 26, fill: WHITE, 'fill-opacity': .14}),
  h('g', {transform: 'rotate(34 60 60)', fill: 'none', stroke: WHITE, 'stroke-width': 3}, h('path', {d: 'M106 60A46 16 0 0 1 14 60'})), h('circle', {cx: 60, cy: 60, r: 13, fill: WHITE}));

// Nothing waits: a moon and two stars.
export const moon = () => h('svg', {class: 'moon', viewBox: '0 0 32 32', 'aria-hidden': 'true'}, h('path', {d: 'M15 5a12 12 0 1 0 12 15A10 10 0 0 1 15 5z', fill: AMBER}),
  h('path', {class: 'glint', d: 'M24 3q.8 4.2 5 5-4.2.8-5 5-.8-4.2-5-5 4.2-.8 5-5z', fill: WHITE}), h('circle', {class: 'glint late', cx: 20.5, cy: 15.5, r: 1.2, fill: WHITE}));

export const thinking = () => h('svg', {class: 'think', viewBox: '0 0 120 80', 'aria-hidden': 'true'},
  h('circle', {class: 'pulse', cx: 60, cy: 40, r: 14, fill: AMBER}), h('circle', {cx: 60, cy: 40, r: 8, fill: AMBER}));

// Restless: one light on a way with no end.
export const endless = () => h('svg', {class: 'endless', viewBox: '0 0 28 16', 'aria-hidden': 'true'},
  ['way', 'light'].map(name => h('path', {class: name, pathLength: 24, d: 'M14 8C11.5 4 9.5 2 7 2a6 6 0 0 0 0 12c2.5 0 4.5-2 7-6s4.5-6 7-6a6 6 0 0 1 0 12c-2.5 0-4.5-2-7-6z'})));

// The columns hold two, one, two, one constellations, and so on to the right. The first one stands in the middle of the first three columns.
const PLACES = [[1, 84, 1.25], [0, 44, .9], [2, 44, .9], [0, 152, .9], [2, 152, .9]];
const spot = i => PLACES[i] ?? [3 + 2 * Math.floor((i - 5) / 3) + ((i - 5) % 3 ? 1 : 0), ...[[84, 1.25], [44, .9], [152, .9]][(i - 5) % 3]];
function shape(n, i, c) {
  // The fork on the left, and the agents of each line in a row of its own.
  if (c.lines.length) return c.agents.map(a => {
    const row = c.lines.findIndex(l => l.agents.includes(a.id)), l = c.lines[row], k = c.first.indexOf(a.id);
    return k >= 0 || !l ? [-36 + 14 * k, c.lines.length > 1 ? -7 : 0] : [38 - 44 * (l.agents.length - 1 - l.agents.indexOf(a.id)) / Math.max(1, l.agents.length - 1), c.lines.length > 1 ? -23 + 32 * row / (c.lines.length - 1) : 8];
  });
  if (n <= 1) return [[0, 0]];
  if (n === 2) return i % 2 ? [[-22, 6], [22, -8]] : [[-22, -8], [22, 8]];
  if (n === 3) return [[-34, 8], [0, -16], [34, 10]];
  return Array.from({length: Math.min(n, 7)}, (_, k) => [-38 + 76 * k / (Math.min(n, 7) - 1), k % 2 ? -14 : 8]);
}

export function trace(list, W, go) {
  const n = list.length, H = n > 3 ? 224 : 150;
  // All columns share the width. When they do not fit, the first one that is too much stands on the edge: half of it shows that the sky goes on.
  const columns = Math.max(3, spot(n - 1)[0] + 1), room = Math.max(3, Math.floor(W / 110)), fit = columns <= room;
  const step = fit ? W / columns : (W - 50) / room, left = fit ? step / 2 : 58, wide = fit ? W : Math.round(2 * left + step * (columns - 1));
  return h('div', {id: 'trace'}, h('svg', {role: 'group', 'aria-label': 'Constellations', viewBox: `0 0 ${wide} ${H}`, height: H, width: wide},
    Array.from({length: Math.round(H * wide / W / 6.6)}, (_, i) => h('circle', {cx: (i * 73.7 + 19) % wide, cy: (i * 47.3 + 11) % (H - 4), r: i % 4 ? .8 : 1.4, fill: WHITE, opacity: .35})),
    // In the document from the left to the right, the upper one first: the Tab key reads the sky as the eye does.
    list.map((c, i) => [c, i, spot(i)]).sort(([, , a], [, , b]) => a[0] - b[0] || a[1] - b[1]).map(([c, i, [col, cy, k]]) => {
      const cx = left + step * col, live = !!c.running || c.copies?.length > 0, lit = live || (c.on && !c.by_hand), hue = live ? AMBER : lit ? BLUE : GREY;
      const at = shape(c.agents.length, i, c).map(([x, y]) => [cx + x * k, cy + y * k]), when = schedule(c.schedule);
      const word = live ? 'at work' : c.by_hand ? 'by hand' : !c.on ? 'off' : when ? when.time + place(c.timezone) : 'on';
      return h('g', {key: c.key, tabindex: 0, role: 'link', 'aria-label': `${proper(c.id)}, ${word}`, onclick: () => go(c.key), onkeydown: key(() => go(c.key))},
        h('path', {d: c.lines.length ? c.lines.map(l => path([...c.first, ...l.agents].map(id => at[c.agents.findIndex(a => a.id === id)]).filter(Boolean))).join('') : path(at), fill: 'none', stroke: hue, 'stroke-width': 2, 'stroke-dasharray': lit ? null : '2 5', opacity: lit ? null : .7}),
        at.map(([x, y]) => [live && h('circle', {class: 'pulse', cx: x, cy: y, r: 9, fill: hue}), live && h('circle', {cx: x, cy: y, r: 15, fill: hue, 'fill-opacity': .25}), h('circle', {cx: x, cy: y, r: live ? 7 : 5, fill: hue})]),
        text(cx, cy + 36 * k, live ? 16 : 14, WHITE, cut(proper(c.id), i ? 15 : 18), 1), text(cx, cy + 36 * k + 17, 13, live ? hue : PALE, cut(word, 18)),
        h('rect', {class: 'box', x: cx - 52, y: cy - 30, width: 104, height: 92, rx: 12, fill: 'transparent'}));
    })));
}

// One constellation: its agents in their order, three in a row, and the loop between those that work in rounds.
const YS = [74, 44, 70, 40], DUST = [[14, 16], [92, 14], [204, 22], [300, 30], [22, 112], [132, 116], [246, 104], [308, 96]];
export const dust = (W, H) => Array.from({length: Math.ceil(H / 118)}, (_, r) => DUST.filter(d => d[1] + r * 118 < H).map(([x, y], i) => h('circle', {cx: x / 320 * W, cy: y + r * 118, r: i % 3 ? 1 : 1.6, fill: WHITE, opacity: .4})));
// One agent. `side`: where its name stands. The one that chooses a line, the `fork`, has a star of its own shape.
const GLINT = 'M0-17Q2.6-2.6 17 0 2.6 2.6 0 17-2.6 2.6-17 0-2.6-2.6 0-17z';
export function agent(c, a, [x, y], {lit, label, chosen, pick, side = 'below', room = 13, fork}) {
  const live = c.running?.agent === a.id, on = chosen === a.id, what = label(a), go = () => pick(a.id), fill = live ? AMBER : lit ? WHITE : GREY, r = (live ? 17 : 13) + (fork ? 7 : 0);
  const [tx, ty, anchor] = {below: [x, y + 31, 'middle'], above: [x, y - r - 21, 'middle'], right: [x + 26, y - 2, 'start']}[side];
  return h('g', {key: a.id, tabindex: 0, role: 'button', 'aria-expanded': String(on), 'aria-label': `${cap(a.id)} in ${proper(c.id)}: ${what}${live ? ', at work' : ''}`, onclick: go, onkeydown: key(go)},
    live && h('circle', {class: 'pulse', cx: x, cy: y, r: 13, fill: AMBER}),
    h('circle', {class: 'halo', cx: x, cy: y, r, fill: live ? AMBER : BLUE, 'fill-opacity': live ? .35 : lit ? .22 : .08, stroke: on ? WHITE : null, 'stroke-width': on ? 1.5 : null}),
    fork ? h('path', {d: GLINT, transform: `translate(${x} ${y})`, fill}) : h('circle', {cx: x, cy: y, r: 6, fill}),
    text(tx, ty, 14, WHITE, cut(cap(a.id), room), 1, anchor), text(tx, ty + 16, 13, PALE, cut(what, room + 3), 0, anchor),
    h('rect', side === 'right' ? {x: x - 22, y: y - 26, width: 138, height: 52, fill: 'transparent'} : {x: x - 46, y: side === 'above' ? ty - 14 : y - 22, width: 92, height: 74, fill: 'transparent'}));
}
export function map(c, ci, width, label, chosen, pick) {
  const n = c.agents.length, rows = Math.max(1, Math.ceil(n / 3)), W = Math.min(900, Math.max(320, width - 24)), mid = W / 2;
  const at = c.agents.map((_, i) => {
    const row = Math.floor(i / 3), inRow = Math.min(3, n - row * 3), k = i % 3;
    return [inRow < 2 ? mid : 46 + (W - 92) * k / (inRow - 1), YS[(k + ci + row) % 4] + row * 118];
  });
  const lit = !!c.running || c.copies?.length > 0 || (c.on && !c.by_hand), ends = c.loop.map(id => c.agents.findIndex(a => a.id === id)).filter(i => i >= 0);
  const [p, q] = [at[Math.min(...ends)], at[Math.max(...ends)]];
  return h('svg', {viewBox: `-12 -4 ${W + 24} ${18 + 118 * rows}`, role: 'group', 'aria-label': `Agents of ${proper(c.id)}`},
    dust(W, 118 * rows),
    at.length > 1 && h('path', {d: path(at), fill: 'none', stroke: BLUE, 'stroke-width': 1.5, 'stroke-dasharray': lit ? null : '2 6'}),
    ends.length > 1 && h('path', {d: `M${q[0]} ${q[1] - 12}C${q[0] - 20} ${q[1] - 52} ${p[0] + 20} ${p[1] - 52} ${p[0]} ${p[1] - 14}`, fill: 'none', stroke: AMBER, 'stroke-width': 1.5, 'stroke-dasharray': '4 4'}),
    c.agents.map((a, i) => agent(c, a, at[i], {lit, label, chosen, pick})));
}
