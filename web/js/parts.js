// The small parts that more than one screen uses.
import {h, safe} from './dom.js';
import {icon} from './sky.js';

export const out = {target: '_blank', rel: 'noopener noreferrer'};
// GitHub's mark stands behind each link that leads there. With the class `btn` it is a button: black, with the mark.
export const gh = () => h('span', {class: 'gh', 'aria-hidden': 'true'}, icon('cat'));
export const link = (url, text, more, mark = true) => safe(url) && h('a', {href: url, ...out, ...more}, text, mark && gh());
export const number = x => link(x.url, `#${x.number}`) || `#${x.number}`;
export const head = text => h('h2', {tabindex: -1}, text);
export const dim = (...kids) => h('p', {class: 'dim'}, kids);
export const live = text => h('span', {class: 'live'}, text);
export const acts = (...kids) => h('div', {class: 'act'}, kids);
// A menu for what does not fit in its row. `name`: what a screen reader says of it.
export const menu = (name, kids, more) => h('details', {class: 'more', ...more}, h('summary', {'aria-label': name}, 'More'), h('div', null, kids));
export const press = (text, onclick, cls, more) => h('button', {type: 'button', class: cls, onclick, ...more}, text);

export function select(list, now, change, more) {
  if (now && !list.some(x => x[0] === now)) list = [...list, [now, now]];
  return h('select', {value: now, onchange: e => change(e.target.value), ...more}, list.map(([id, name]) => h('option', {key: id, value: id}, name)));
}
// A screen or a part of it with nothing to show, and why.
export const empty = (title, why) => h('div', {class: 'one', key: 'none'}, head(title), why && dim(why));

// What a person writes stays under its `id` until it is sent.
export const field = (app, id, label, rows, more) => h('textarea', {id: 'answer', rows, maxlength: 4000, 'aria-label': label, placeholder: label, value: app.ui.text[id] ?? '',
  oninput: e => { app.ui.text[id] = e.target.value; app.act.redo(); }, ...more});
export const written = (text, send) => { if (text?.trim()) send(text.trim()); else document.getElementById('answer')?.focus(); };

// Which computer, when there are several.
export const on = (view, x) => view.computers.length > 1 && x.computer ? ` on ${x.computer}` : '';

// What was asked about a thing, and what an agent answered. `wait`: what stands under a question that has no answer yet.
export const talked = (say, wait) => say.length > 0 && h('div', {class: 'say'}, say.map(s => h('p', {class: s.who === 'person' ? 'me' : 'it'}, s.text)), say.at(-1).who === 'person' && wait && h('small', null, wait));

export const bar = (done, total) => h('span', {class: 'bar'}, h('i', {'width%': total ? Math.min(100, done / total * 100) : 0}));
// Before the title of each screen that lies inside another one. `to` is an address, or what the tap does.
export const back = (to, text) => { const more = {class: 'to', key: 'to', 'aria-label': `Back to ${text}`}, arrow = h('svg', {viewBox: '0 0 12 20', 'aria-hidden': 'true'}, h('path', {d: 'M10 2L2 10l8 8'}));
  return typeof to === 'string' ? h('a', {href: `#${to}`, ...more}, arrow) : h('button', {type: 'button', onclick: to, ...more}, arrow); };
