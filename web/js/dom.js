// Builds the page from plain data. Text becomes a text node, always: there is no way here to make markup from a string.
const SVG = 'http://www.w3.org/2000/svg';

// An address from the data may only lead to github.com.
export function safe(url) {
  try {
    const u = new URL(url);
    return u.protocol === 'https:' && u.hostname === 'github.com' && !u.username && !u.port ? u.href : '';
  } catch { return ''; }
}

export const h = (tag, props, ...kids) => ({tag, props: props || {}, kids: kids.flat(Infinity).filter(k => k != null && k !== false && k !== '')});

function set(el, name, value, old) {
  if (name === 'key') return;
  if (/^on/i.test(name)) { if (typeof value === 'function' || value == null) el[name] = value ?? null; return; }
  if (name === 'value') {
    // A value the person is typing stays: only a new value from the data replaces it.
    if (value !== old) el.value = value ?? '';
    return;
  }
  if (name === 'width%') { el.style.width = `${Number(value) || 0}%`; return; }
  if (value == null || value === false) { el.removeAttribute(name); return; }
  if (name === 'href' && !/^[#?][\w=&/-]*$/.test(value) && !safe(value)) { el.removeAttribute(name); return; }
  el.setAttribute(name, value === true ? '' : value);
}

function make(v, ns) {
  if (typeof v !== 'object') return document.createTextNode(String(v));
  const space = v.tag === 'svg' ? SVG : ns;
  const el = space ? document.createElementNS(space, v.tag) : document.createElement(v.tag);
  fill(el, v, space, {});
  return el;
}

function fill(el, v, ns, old) {
  for (const name in old) if (!(name in v.props)) set(el, name, null, old[name]);
  for (const name in v.props) if (name !== 'value' && v.props[name] !== old[name]) set(el, name, v.props[name], old[name]);
  kids(el, v.kids, ns);
  if ('value' in v.props) set(el, 'value', v.props.value, old.value);
  el.made = v;
}

const same = (node, v) => typeof v !== 'object' ? node.nodeType === 3 : !!node.made && node.made.tag === v.tag && node.made.props.key === v.props.key;

// Goes through the children in order. Something new goes in before what is there, so the element with the focus is never moved.
function kids(el, list, ns) {
  list.forEach((v, i) => {
    let now = el.childNodes[i];
    if (now && !same(now, v)) {
      let later = null;
      if (v.props?.key != null) for (later = now.nextSibling; later && !same(later, v);) later = later.nextSibling;
      if (later) while (el.childNodes[i] !== later) el.childNodes[i].remove();
      now = later;
    }
    if (!now) el.insertBefore(make(v, ns), el.childNodes[i] ?? null);
    else if (typeof v !== 'object') { if (now.data !== String(v)) now.data = String(v); }
    else fill(now, v, v.tag === 'svg' ? SVG : ns, now.made.props);
  });
  while (el.childNodes.length > list.length) el.lastChild.remove();
}

// Makes `el` hold `list`, and changes only what differs: the focus and a half-written text stay.
export const show = (el, ...list) => kids(el, list.flat(Infinity).filter(k => k != null && k !== false && k !== ''), null);
