// Pictures and videos of the state repository. Each loads when it comes into view, and its memory is free again when it is far away.
import {TYPES} from './logic.js';

const MOST = 9 * 1024 * 1024;

const known = new Map(), still = matchMedia('(prefers-reduced-motion: reduce)');
let fetchFile = null;

const say = (el, state) => { el.parentElement.dataset.state = state; };
const play = el => { if (el.tagName === 'VIDEO' && known.get(el)?.plays) el.play().catch(() => {}); };

async function load(el) {
  const it = known.get(el);
  if (!it || it.url || it.busy) return play(el);
  const turn = it.busy = {};
  try {
    const blob = await fetchFile(el.dataset.file);
    if (known.get(el)?.busy !== turn) return;
    if (!blob.size || blob.size > MOST) throw new Error('size');
    it.url = URL.createObjectURL(new Blob([blob], {type: TYPES[el.dataset.file.split('.')[1]]}));
    if (el.tagName === 'VIDEO') el.muted = true;
    el.src = it.url;
  } catch { if (known.get(el)?.busy === turn) say(el, 'failed'); }
  if (it.busy === turn) it.busy = null;
}

function free(el) {
  const it = known.get(el);
  if (!it) return;
  it.busy = null;
  if (!it.url) return;
  if (el.tagName === 'VIDEO') { it.at = el.currentTime; el.pause(); }
  el.removeAttribute('src');
  if (el.tagName === 'VIDEO') el.load();
  URL.revokeObjectURL(it.url);
  it.url = '';
}

function ready(el) {
  const it = known.get(el), wide = el.videoWidth || el.naturalWidth, high = el.videoHeight || el.naturalHeight;
  if (!it?.url) return;
  if (wide && high) el.style.aspectRatio = `${wide} / ${high}`;
  if (it.at) el.currentTime = it.at;
  say(el, 'here');
  play(el);
}

const near = new IntersectionObserver(list => list.forEach(({target: el, isIntersecting}) => {
  if (isIntersecting) return load(el);
  const it = known.get(el);
  if (it && el.tagName === 'VIDEO' && it.url) { it.plays = !el.paused; el.pause(); }
}));
// A slow machine hands over several reports of an element in one delivery. Only the newest says where it is: an older
// one must not free a file that `near` has just asked for. `near` reads each, because "out of view" notes a paused clip.
const far = new IntersectionObserver(list => new Map(list.map(e => [e.target, e])).forEach(e => { if (!e.isIntersecting) free(e.target); }),
  {rootMargin: '100% 0px'});

// After each drawing: takes care of what is new on the page, and lets go of what has left it.
export function tend(root, get) {
  fetchFile = get;
  for (const el of known.keys()) if (!el.isConnected) { near.unobserve(el); far.unobserve(el); free(el); known.delete(el); }
  for (const el of root.querySelectorAll('[data-file]')) {
    if (known.has(el)) continue;
    known.set(el, {url: '', busy: null, at: 0, plays: !still.matches});
    el.addEventListener(el.tagName === 'VIDEO' ? 'loadeddata' : 'load', () => ready(el));
    el.addEventListener('error', () => { if (known.get(el)?.url) { free(el); say(el, 'failed'); } });
    near.observe(el); far.observe(el);
  }
}
