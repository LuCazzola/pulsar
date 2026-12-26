// The person at the page, with the real program on the other side: tests/contract/tests/page_live.rs starts this, and is
// the computer. The state comes from its state repository, and each request of the page goes into a folder for it.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {readFileSync, renameSync, writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {Browser, Page, serve} from './browser.mjs';
import {module} from './module.mjs';
import {CODE, openRequest, sealLink, TOKEN} from './github.mjs';

const sealed = await module('sealed.js');
const [bare, place, spool] = process.argv.slice(2), secret = readFileSync(join(bare, '..', 'config', 'page.key'), 'utf8').trim(), API = 'https://api.github.com', HOME = '/repos/acme/pulsar-state';
const git = (...args) => execFileSync('git', ['-C', bare, ...args], {encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore']});
const file = () => execFileSync('git', ['-C', bare, 'show', `main:${place}/state.json`], {stdio: ['ignore', 'pipe', 'ignore']});
// The computer seals its state. The case reads it as the page does, with the person's secret.
let opened = null, keys = null;
const state = () => opened;
const read = async () => {
  keys ??= await sealed.keys(secret);
  opened = JSON.parse(Buffer.from(await sealed.open(keys, 'state', place, '', new Uint8Array(file()))));
  return opened;
};
const requests = [], wrong = [];

const github = {
  answer({method, url, headers, postData}) {
    if (!url.startsWith(`${API}/`)) return null;
    const path = url.slice(API.length), heads = Object.fromEntries(Object.entries(headers).map(([name, value]) => [name.toLowerCase(), value]));
    const say = (status, body = {}, more) => ({status, body: JSON.stringify(body), headers: {'Content-Type': 'application/json', 'Access-Control-Allow-Origin': '*', 'Access-Control-Expose-Headers': 'ETag', ...more}});
    if (method === 'OPTIONS') return say(200, {}, {'Access-Control-Allow-Headers': 'authorization, content-type, if-none-match, x-github-api-version', 'Access-Control-Allow-Methods': 'GET, PUT'});
    if (path.startsWith('/repos/LuCazzola/pulsar')) return say(404);  // pulsar's own public numbers
    if (heads.authorization !== `Bearer ${TOKEN}`) return say(401);
    if (path === '/user') return say(200, {login: 'acme'});
    if (path === '/user/repos?visibility=private&per_page=100') return say(200, [{full_name: 'acme/pulsar-state', private: true}]);
    if (path === `${HOME}/git/trees/main?recursive=1`) return say(200, {tree: [{path: `${place}/state.json`}]});
    if (method === 'GET' && path === `${HOME}/contents/${place}/state.json?ref=main`) {
      const etag = `"${git('rev-parse', 'main').trim()}"`;
      return heads['if-none-match'] === etag ? {...say(304, {}, {ETag: etag}), body: ''} : {...say(200, {}, {ETag: etag}), body: file()};
    }
    const [, id] = method === 'PUT' && new RegExp(`^${HOME}/contents/${place.replaceAll('.', '\\.')}/requests/([0-9a-f-]{36})\\.json$`).exec(path) || [];
    if (id) {
      const body = Buffer.from(JSON.parse(postData).content, 'base64');
      requests.push(JSON.parse(openRequest(place, id, body, secret)));
      writeFileSync(join(spool, `${id}.tmp`), body);
      renameSync(join(spool, `${id}.tmp`), join(spool, `${id}.json`));  // the computer never reads half a request
      return say(201);
    }
    wrong.push(`${method} ${path}`);
    return say(404);
  },
};

// What the computer says of the request that the page sent last.
async function done(count) {
  for (const end = Date.now() + 40e3; Date.now() < end; await new Promise(next => setTimeout(next, 100))) {
    const result = requests.length === count && (await read()).results.find(row => row.id === requests.at(-1).id);
    if (result) {
      console.log(`page sent ${requests.at(-1).do}; the program says: ok=${result.ok} “${result.text}”`);
      return result;
    }
  }
  throw new Error(`the computer did not say what became of request ${count}: ${JSON.stringify(requests)}`);
}

const site = await serve(fileURLToPath(new URL('../../web', import.meta.url))), chrome = new Browser();
try {
  const page = await Page.open(chrome, `${site.address}/#s=${await sealLink(`${TOKEN} 2099-01-01 ${secret}`)}`, github);
  await page.type('input[name=code]', CODE);
  await page.press('Go on');
  await page.says('You sign in as acme.');
  for (const name of ['password', 'again']) await page.type(`input[name=${name}]`, 'tide pool 47 Lamp');
  await page.press('Save');

  await page.says('May I add a package?');
  await page.press('Yes');
  await page.press('Confirm');
  const answered = await done(1);
  assert.equal(answered.ok, true);
  assert.match(answered.text, /^Your answer is on #5\./);

  await page.js(`location.hash = 'stars'`);
  await page.says('Works as nightly.');
  await page.press('Nightly timer');
  assert.deepEqual(await done(2).then(r => [r.ok, r.text]), [true, 'nightly is off.']);
  assert.equal((await read()).constellations.find(c => c.id === 'nightly').on, false);
  await page.wait(`document.querySelector('.sw[aria-label="Nightly timer"]')?.getAttribute('aria-checked') === 'false'`, 30);
  console.log('the page shows the timer off, as the program said');

  assert.deepEqual([requests.map(r => r.do), wrong, page.errors], [['answer', 'set'], [], []]);
} finally {
  await chrome.close();
  site.close();
}
