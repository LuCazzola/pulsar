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

// A picture on a page of its own, with a fresh copy of the module. `report` hands both observers one delivery.
async function picture() {
  observers.length = 0;
  held.clear();
  const {tend} = await import(`${pathToFileURL(join(folder, 'media.js'))}?${++copies}`);
  const el = {tagName: 'IMG', isConnected: true, src: '', dataset: {file: 'a.png'}, parentElement: {dataset: {}},
    addEventListener() {}, removeAttribute(name) { this[name] = ''; }};
  tend({querySelectorAll: () => [el]}, async () => new Blob(['x']));
  return {el, async report(...seen) {
    for (const observer of observers) observer.tell(seen.map(isIntersecting => ({target: el, isIntersecting})));
    await new Promise(done => setImmediate(done));
  }};
}

test('a file that left the view and came back in one delivery is loaded', async () => {
  const {el, report} = await picture();
  await report(false, true);
  assert.ok(held.has(el.src), `no source: ${JSON.stringify(el.src)}`);
});

test('a file that came into view and left it in one delivery is not held', async () => {
  const {el, report} = await picture();
  await report(true, false);
  assert.deepEqual([el.src, [...held]], ['', []]);
});

test('a loaded file that left the view and came back in one delivery stays', async () => {
  const {el, report} = await picture();
  await report(true);
  const url = el.src;
  await report(false, true);
  assert.deepEqual([el.src, [...held]], [url, [url]]);
});
