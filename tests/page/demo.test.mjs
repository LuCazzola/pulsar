// The example page's computer, without a browser: each of its kinds opens, and what it does there holds.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {describe, it} from 'node:test';
import {module} from './module.mjs';

const {connect} = await module('demo.js');
const {read} = await module('logic.js');

// The kinds that the first lines of demo.js name, and the plain example.
const head = readFileSync(new URL('../../web/js/demo.js', import.meta.url), 'utf8').split('\nimport ')[0];
const named = head.match(/can also be: ([^]*)\.$/)[1].replace(/ \([^)]*\)/g, '').split(', ');

async function open(kind) {
  const page = await connect(kind);
  const projects = await page.projects();
  const places = Object.values(projects).flat();
  const states = await Promise.all(places.map(async place => read((await page.read(place)).raw)));
  return {page, place: places[0], states};
}

describe('the example page', () => {
  it('names its kinds', () => assert.ok(named.includes('trouble') && named.includes('lost'), String(named)));

  for (const kind of ['', ...named]) it(`opens ${kind || 'the plain kind'}`, async () => {
    assert.ok((await open(kind)).states.length);
  });

  it('switches the supervisor off', async () => {
    const {page, place} = await open('');
    const on = async () => read((await page.read(place)).raw).supervisor;
    const {started} = await on();
    assert.equal((await on()).on, true);
    await page.send(place, 'one', await page.seal(place, {id: 'one', do: 'supervisor-off', started}));
    await new Promise(done => setTimeout(done, 1000));
    assert.equal((await on()).on, false);
  });

  it('stops a team', async () => {
    const {page, place} = await open('');
    const team = async () => read((await page.read(place)).raw).teams[0];
    const {id, running} = await team();
    await page.send(place, 'one', await page.seal(place, {id: 'one', do: 'copy-stop', constellation: id, started: running.run, undo: false}));
    await new Promise(done => setTimeout(done, 1000));
    assert.equal((await team()).running.stops, 'session');
  });

  it('closes a news of the trouble kind', async () => {
    const {page, place} = await open('trouble');
    const news = async () => (await page.read(place)).raw.troubles.map(x => x.news);
    assert.deepEqual(await news(), ['settings-taken']);
    await page.send(place, 'one', await page.seal(place, {id: 'one', do: 'news-close', news: 'settings-taken'}));
    // The example's computer answers a request after a moment.
    await new Promise(done => setTimeout(done, 1000));
    assert.deepEqual(await news(), []);
  });
});
