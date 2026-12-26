// What the page opens of the state repository, without Chrome: web/js/github.js against the invented GitHub.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {test} from 'node:test';
import {GitHub, nameOf, sealFile, SECRET, state, TOKEN} from './github.mjs';
import {module} from './module.mjs';

const {connect} = await module('github.js');
const PLACE = 'me/app', OTHER = 'ABCDEFGHJKLMNPQRSTUVWXY3332345';
const PICTURE = Buffer.from('a picture'), NAME = `${createHash('sha256').update(PICTURE).digest('hex')}.png`;

// The page's client with the secret, or without one, and the GitHub that it asks.
async function client(secret = SECRET, more = {}) {
  const github = Object.assign(new GitHub(), {sealed: true}, more);
  globalThis.fetch = async (url, {method = 'GET', headers, body} = {}) => {
    const answer = github.answer({method, url, headers, postData: body});
    return new Response(answer.status === 304 ? null : answer.body, {status: answer.status, headers: answer.headers});
  };
  return {github, page: await connect(TOKEN, false, secret)};
}
const refused = (promise, kind, computer) => assert.rejects(promise, e => {
  assert.equal(e.kind, kind);
  if (computer !== undefined) assert.equal(e.computer, computer);
  return true;
});

test('a sealed state opens with the secret', async () => {
  const {page} = await client();
  assert.equal((await page.read(PLACE)).raw.repo, 'me/app');
});

test('a changed state is refused', async () => {
  const file = sealFile('state', PLACE, '', JSON.stringify(state()));
  file[file.length - 20] ^= 1;
  const {page} = await client(SECRET, {raw: {[PLACE]: file}});
  await refused(page.read(PLACE), 'sealed');
});

test('a moved state, a picture in the place of a state, and a state of another secret are refused', async () => {
  const text = JSON.stringify(state());
  for (const file of [sealFile('state', 'me.other/app', '', text), sealFile('media', PLACE, '', text), sealFile('state', PLACE, '', text, OTHER)]) {
    const {page} = await client(SECRET, {raw: {[PLACE]: file}});
    await refused(page.read(PLACE), 'sealed');
  }
});

test('a plain state is refused on a device with the secret, and only the name of its computer comes through', async () => {
  const plain = name => Buffer.from(JSON.stringify(state({computers: [{serves: true, name}]})));
  for (const [name, shown] of [['Rigel', 'Rigel'], ['<img src=x>', ''], ['x'.repeat(41), '']]) {
    const {page} = await client(SECRET, {raw: {[PLACE]: plain(name)}});
    await refused(page.read(PLACE), 'plain', shown);
  }
});

test('a device without the secret reads a computer with an older pulsar, and no sealed one', async () => {
  const old = await client('', {sealed: false});
  assert.equal(old.page.sealed, false);
  assert.equal((await old.page.read(PLACE)).raw.repo, 'me/app');
  const {page} = await client('');
  await refused(page.read(PLACE), 'nosecret');
});

test('a picture has a name that says nothing, and only the right one at its place opens', async () => {
  const {page, github} = await client(SECRET, {files: {[NAME]: PICTURE}});
  const asked = [], answer = github.answer.bind(github);
  github.answer = request => { asked.push(request.url); return answer(request); };
  assert.equal(Buffer.from(await (await page.media(PLACE, NAME)).arrayBuffer()).toString(), 'a picture');
  assert.ok(asked.at(-1).includes(`/media/${nameOf(NAME)}`) && !asked.at(-1).includes(NAME.slice(0, 64)), asked.at(-1));
  for (const file of [PICTURE, sealFile('media', 'me.other/app', NAME, PICTURE), sealFile('media', PLACE, `${'0'.repeat(64)}.png`, PICTURE), sealFile('media', PLACE, NAME, 'another')]) {
    github.answer = () => ({status: 200, body: file, headers: {}});
    await refused(page.media(PLACE, NAME), 'missing');
  }
});
