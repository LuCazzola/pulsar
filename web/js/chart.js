// A chart from numbers. One series can stand out; each has its name beside its mark, so there is no legend.
import {h} from './dom.js';
import {cut} from './logic.js';

const MAIN = '#c26a00', REST = '#aab4dc', INK = '#4c537c', STRONG = '#8a4b00', AXIS = '#c3cbea';
const text = (x, y, s, more) => h('text', {x, y, fill: INK, ...more}, s);
const say = v => String(Number(v.toPrecision(3)));

export function chart(c, alt) {
  const series = c.series.map(s => ({...s, main: s.main || c.series.length === 1})), unit = c.unit && ` ${c.unit}`;
  const all = series.flatMap(s => s.values).filter(v => v != null);
  if (!all.length) return null;
  const say1 = v => say(v) + unit, low = Math.min(...all), high = Math.max(...all);
  return (c.type === 'bar' ? bars : lines)({...c, series}, low, high, say1, alt);
}

function lines(c, low, high, say1, alt) {
  // Zero is on the axis when the numbers are near it.
  const from = low >= 0 && low < high * .6 ? 0 : low, span = high - from || 1, L = 10, R = 290, T = 34, B = 168;
  const n = Math.max(...c.series.map(s => s.values.length)), X = i => L + (R - L) * (n > 1 ? i / (n - 1) : .5), Y = v => B - (B - T) * (v - from) / span;
  const path = values => values.map((v, i) => v == null ? '' : `${i && values[i - 1] != null ? 'L' : 'M'}${X(i).toFixed(1)} ${Y(v).toFixed(1)}`).join('');
  const last = s => { const i = s.values.findLastIndex(v => v != null); return i < 0 ? null : Y(s.values[i]); };
  // Names at the ends of the lines, at least one line of text apart. Many quiet lines share one name.
  const quiet = c.series.filter(s => !s.main && last(s) != null), many = quiet.length > 3;
  const names = [...c.series.filter(s => s.main && last(s) != null).map(s => ({name: s.name, y: last(s), main: true})),
    ...(many ? [{name: 'Others', y: quiet.reduce((a, s) => a + last(s), 0) / quiet.length}] : quiet.map(s => ({name: s.name, y: last(s)})))].filter(x => x.name).sort((a, b) => a.y - b.y);
  names.forEach((x, i) => { if (i) x.y = Math.max(x.y, names[i - 1].y + 19); });
  for (let i = names.length - 1, most = B; i >= 0; i--, most -= 19) names[i].y = Math.min(names[i].y, most);
  const lead = c.series.find(s => s.main), top = lead ? Math.max(...lead.values.filter(v => v != null)) : null, at = lead ? lead.values.indexOf(top) : -1;
  return h('svg', {class: 'ch', viewBox: '0 0 410 200', role: 'img', 'aria-label': alt},
    h('path', {d: `M${L} ${B}H${R}`, stroke: AXIS}),
    [...c.series].sort((a, b) => a.main - b.main).map(s => h('path', {d: path(s.values), fill: 'none', stroke: s.main ? MAIN : REST, 'stroke-width': s.main ? 3.5 : 2, 'stroke-linejoin': 'round', 'stroke-linecap': 'round'})),
    at >= 0 && [h('circle', {cx: X(at), cy: Y(top), r: 5, fill: MAIN, stroke: '#fff', 'stroke-width': 2}),
      text(Math.min(Math.max(X(at), 34), R - 20), Y(top) - 12, say1(top), {fill: STRONG, 'text-anchor': 'middle'})],
    names.map(x => text(R + 10, x.y + 4, cut(x.name, 12), {fill: x.main ? STRONG : INK})),
    c.x.length > 0 && text(L, B + 24, cut(c.x[0], 20)), c.x.length > 1 && text(R, B + 24, cut(c.x.at(-1), 20), {'text-anchor': 'end'}),
    text(R + 10, B + 24, `from ${say1(from)}`));
}

const MOST = 12;
function bars(c, low, high, say1, alt) {
  const from = Math.min(0, low), span = Math.max(0, high) - from || 1, L = 120, R = 310, X = v => L + (R - L) * (v - from) / span, n = c.series.length;
  const rows = c.x.length ? c.x : c.series[0].values.map((_, i) => String(i + 1)), shown = rows.slice(0, MOST), tall = n * 20 + 10;
  const H = shown.length * tall + (rows.length > MOST ? 26 : 6);
  return h('svg', {class: 'ch', viewBox: `0 0 410 ${H}`, role: 'img', 'aria-label': alt},
    shown.map((name, i) => [text(L - 10, i * tall + n * 10 + 10, cut(name, 14), {'text-anchor': 'end'}),
      c.series.map((s, k) => {
        const v = s.values[i], y = i * tall + k * 20 + 6;
        if (v == null) return null;
        const a = X(Math.min(0, v)), b = X(Math.max(0, v));
        return [h('rect', {x: a, y, width: Math.max(2, b - a), height: 16, rx: 3, fill: s.main ? MAIN : REST}),
          text(b + 7, y + 13, `${say1(v)}${n > 1 && s.name ? ` ${cut(s.name, 9)}` : ''}`, {fill: s.main ? STRONG : INK})];
      })]),
    h('path', {d: `M${X(0)} 2V${shown.length * tall}`, stroke: AXIS}),
    rows.length > MOST && text(L, H - 6, `and ${rows.length - MOST} more`));
}
