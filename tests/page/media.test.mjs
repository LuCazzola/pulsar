// web/js/media.js alone, without Chrome: what it does with the reports of its two observers. A slow machine hands over
// several reports of one element in one delivery.
import assert from 'node:assert/strict';
import {copyFileSync, mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {after, test} from 'node:test';
import {pathToFileURL} from 'node:url';

// Node takes a .js file for a module only beside a package.json that says so, and the page has none.
const folder = mkdtempSync(join(tmpdir(), 'pulsar-media-'));
after(() => rmSync(folder, {recursive: true, force: true}));
writeFileSync(join(folder, 'package.json'), '{"type": "module"}');
for (const name of ['media.js', 'logic.js']) copyFileSync(new URL(`../../web/js/${name}`, import.meta.url), join(folder, name));

const observers = [], held = new Set();
let made = 0, copies = 0;
globalThis.matchMedia = () => ({matches: false});
globalThis.IntersectionObserver = class {
  constructor(tell) { this.tell = tell; observers.push(this); }
  observe() {}
  unobserve() {}
};
URL.createObjectURL = () => { const url = `blob:${++made}`; held.add(url); return url; };
URL.revokeObjectURL = url => held.delete(url);

// A picture or a clip on a page of its own, with a fresh copy of the module. `report` hands both observers one delivery,
// and `near` only the one that loads and pauses: a short scroll reaches no other.
async function shown(tagName = 'IMG') {
  observers.length = 0;
  held.clear();
  const {tend} = await import(`${pathToFileURL(join(folder, 'media.js'))}?${++copies}`);
  const heard = {};
  const el = {tagName, isConnected: true, src: '', dataset: {file: tagName === 'IMG' ? 'a.png' : 'a.mp4'}, parentElement: {dataset: {}}, style: {},
    addEventListener(name, call) { heard[name] = call; }, removeAttribute(name) { this[name] = ''; },
    paused: true, play() { this.paused = false; return Promise.resolve(); }, pause() { this.paused = true; }, load() {}};
  tend({querySelectorAll: () => [el]}, async () => new Blob(['x']));
  const hand = async (to, seen) => {
    for (const observer of to) observer.tell(seen.map(isIntersecting => ({target: el, isIntersecting})));
    await new Promise(done => setImmediate(done));
  };
  // The module makes `near` first.
  return {el, heard, report: (...seen) => hand(observers, seen), near: (...seen) => hand(observers.slice(0, 1), seen)};
}

test('a file that left the view and came back in one delivery is loaded', async () => {
  const {el, report} = await shown();
  await report(false, true);
  assert.ok(held.has(el.src), `no source: ${JSON.stringify(el.src)}`);
});

test('a file that came into view and left it in one delivery is not held', async () => {
  const {el, report} = await shown();
  await report(true, false);
  assert.deepEqual([el.src, [...held]], ['', []]);
});

test('a loaded file that left the view and came back in one delivery stays', async () => {
  const {el, report} = await shown();
  await report(true);
  const url = el.src;
  await report(false, true);
  assert.deepEqual([el.src, [...held]], [url, [url]]);
});

test('a clip that the person paused stays paused after a short scroll', async () => {
  const {el, heard, report, near} = await shown('VIDEO');
  await report(true);
  heard.loadeddata();
  assert.equal(el.paused, false, 'it plays when it has loaded');
  el.pause();
  await near(false, true);
  assert.equal(el.paused, true);
});
