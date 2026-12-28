// An invented GitHub with one small state repository, and the sign-in as the computer makes it.
import {createCipheriv, createDecipheriv, createHmac, hkdfSync, pbkdf2, randomBytes} from 'node:crypto';
import {promisify} from 'node:util';

export const TOKEN = `github_pat_${'x1'.repeat(20)}`, CODE = 'ABCD2345EFGH';
const API = 'https://api.github.com', HOME = '/repos/me/pulsar-state';

// What follows the # in the QR code of a computer with an older pulsar. `unwrap` in web/js/vault.js still opens it.
export async function seal(text, code = CODE, salt = Buffer.from('0123456789abcdef')) {
  const keys = await promisify(pbkdf2)(code, salt, 1e6, 64, 'sha256'), mac = (key, data) => createHmac('sha256', key).update(data).digest();
  const data = Buffer.from(text).map((byte, i) => byte ^ mac(keys.subarray(0, 32), Buffer.from([0, 0, 0, i >> 5]))[i % 32]), body = Buffer.concat([salt, data]);
  return Buffer.concat([body, mac(keys.subarray(32), body).subarray(0, 16)]).toString('base64url');
}

// The code of a secret of the page: 26 letters with its bits, and 4 that the page does not read.
export const SECRET = 'ABCDEFGHJKLMNPQRSTUVWXYZ2A2345';
const LETTERS = '23456789ABCDEFGHJKLMNPQRSTUVWXYZ';

// AES-256-GCM as `crates/page` does it: the nonce, then the sealed text with its tag.
const gcm = (key, data, additional, iv = randomBytes(12)) => {
  const cipher = createCipheriv('aes-256-gcm', key, iv).setAAD(Buffer.from(additional));
  return Buffer.concat([iv, cipher.update(data), cipher.final(), cipher.getAuthTag()]);
};

// What follows the # in the QR code. `crates/page/src/seal.rs` says how.
export async function sealLink(text, code = CODE, salt = Buffer.from('0123456789abcdef')) {
  const key = await promisify(pbkdf2)(code, salt, 1e6, 32, 'sha256');
  return Buffer.concat([salt, gcm(key, text, 'pulsar sign-in 2')]).toString('base64url');
}

// The keys of a secret, as `crates/page/src/secret.rs` makes them.
function keysOf(code) {
  let bits = 0n;
  for (const letter of code.slice(0, 26)) bits = bits << 5n | BigInt(LETTERS.indexOf(letter));
  const secret = Buffer.from((bits >> 2n).toString(16).padStart(32, '0'), 'hex');
  const key = info => Buffer.from(hkdfSync('sha256', secret, Buffer.alloc(0), info, 32));
  return {files: key('pulsar page state 1'), names: key('pulsar page names 1'), requests: key('pulsar page requests 1')};
}
export const sealFile = (kind, place, name, data, code = SECRET) => Buffer.concat([Buffer.from('PSL1'), gcm(keysOf(code).files, data, `pulsar ${kind}\n${place}\n${name}`)]);
export const nameOf = (name, code = SECRET) => createHmac('sha256', keysOf(code).names).update(name).digest('hex');

// What is in the sealed file of a request, as the computer of the folder `place` opens it. It throws for any other.
export function openRequest(place, id, file, code = SECRET) {
  if (file.subarray(0, 4).toString() !== 'PSL1') throw new Error('a request went out plain');
  const open = createDecipheriv('aes-256-gcm', keysOf(code).requests, file.subarray(4, 16)).setAAD(Buffer.from(`pulsar request\n${place}\n${id}`)).setAuthTag(file.subarray(-16));
  return Buffer.concat([open.update(file.subarray(16, -16)), open.final()]);
}

const stamp = () => new Date().toISOString().replace(/\.\d+/, '');

export const question = {id: 'issue-12', kind: 'yes-no', title: 'May we?', context: ['We tried it.'], media: null, matter: 'protected', options: [{text: 'Yes', effect: 'It goes on.'}, {text: 'No', effect: 'It stops.'}], best: 0,
  url: 'https://github.com/me/app/issues/12', asked: stamp(), head: 'a'.repeat(40)};
const agent = {id: 'builder', harness: 'h1', model: 'm1', effort: 'high', method: 'lion', methods: ['lion', 'duo'], max_minutes: 120, max_tasks: 3};

// A small state.json, with each field of the contract.
export const state = more => ({
  v: 1, written: stamp(), repo: 'me/app', runner: '0.3.22', paused: false,
  available: {agents: [{id: 'h1', name: 'Harness One', ready: true, why_not: '', models: [{id: 'm1', name: 'Model One'}, {id: 'm2', name: 'Model Two'}], efforts: ['high', 'low']}], accounts: [{id: 'a1', name: 'personal'}]},
  asks: [question],
  constellations: [{id: 'nightly', does: 'Builds.', on: true, by_hand: false, schedule: '*-*-* 22:30:00', timezone: '', next: '', rounds: 3, loop: ['builder', 'reviewer'], agents: [agent, {...agent, id: 'reviewer', methods: ['lion']}], running: null}],
  milestones: [{number: 7, short: 'Fast', title: '', plain: 'It is fast.', done_when: ['It is.'], done: 1, total: 2, due: '2027-02-21', url: 'https://github.com/me/app/milestone/7'}],
  tasks: [], merged: [], runs: [], talks: [], report: [], results: [], ...more,
});

// A state with something in each list, so that each screen has all its parts.
export function full() {
  const say = [{who: 'agent', text: 'a', when: 'a'}], url = 'a', option = {text: 'a', effect: 'a'};
  const goal = {cause: 'you', text: 'a', since: 'a', url, old: true};
  const chart = {kind: 'chart', alt: 'a', chart: {type: 'line', unit: 'a', x: ['a', 'a'], series: [{name: 'a', values: [1, 2], main: true}]}};
  const result = {id: 'r1', title: 'a', text: 'a', state: 'a', number: 5, url, media: chart, say}, task = {number: 1, title: 'a', state: 'a', when: 'a', url};
  const small = state(), running = {agent: 'a', since: 'a', does: 'a', url, restless_until: 'a', stops: 'a', branch: 'a'};
  const way = {branch: 'a', next: 'a', main: 'a', usual: 'a', ask: 'never', set_branch: 'a', set_next: 'a', ahead: 1, changes: [{number: 1, title: 'a', url}], fault: ''};
  return {...small, goal,
    constellations: [{...small.constellations[0], running}],
    asks: ['yes-no', 'choice', 'text', 'merge'].map(kind => ({...question, kind, options: [option], media: chart, advice: {text: 'a', when: 'a'}})),
    supervisor: {on: true, messages: [{text: 'a', when: 'a', reply: 'a'}, {text: 'a', when: 'a', reply: null}]},
    milestones: [{...small.milestones[0], way, ends: {waits: 1, few: false, low: 1, high: 3}}],
    week: {partial: true, goals: [{number: 7, count: 2, merged: [{number: 1, url}], sent_back: 1, uncounted: 1, cost_usd: 1, cost_partial: true, questions: 1, waited_hours: 3}]},
    tasks: [{...task, branch: 'a'}], merged: [task],
    runs: [{constellation: 'a', started: 'a', ended: 'a', outcome: 'a', line: 'a', cost_usd: 1, sessions: [{agent: 'a', line: 'a', cost_usd: 1}]}],
    talks: ['asking', 'draft', 'failed', 'thinking'].map(status => ({id: 'a', about: 'a', wish: 'a', status, count: 1, why: 'a', ask: {kind: 'choice', title: 'a', options: [option], best: 0}, draft: {short: 'a', plain: 'a', done_when: ['a'], due: 'a', tasks: 1}})),
    report: [{constellation: 'nightly', line: 'a', items: [result, {...result, id: 'r2', media: {kind: 'image', alt: 'a', file: 'a'}}]}],
    standing: ['tell', 'order'].map((kind, k) => ({id: `a${k}`, kind, by: 'a', when: 'a', squad: 'a', task: 1, text: 'a', heard: true, merged: [{number: 1, url}], end: k ? {when: 'a', how: 'a'} : null})),
    results: [true, false].map(ok => ({id: 'a', ok, text: 'a', when: 'a', do: 'a', by: 'a'})),
    jobs: ['running', 'failed'].map(now => ({id: 'j0000000a', name: 'a', issue: 5, place: 'a', state: now, note: 'a', gpus: 1, progress: [4, 10], asked: 'a', started: 'a', ended: 'a', hours: 4, most: 6, files: 0, stopping: false, say, thinking: false, why: 'a'})),
    places: [{name: 'a', kind: 'ssh', about: 'a', jobs: 0, jobs_most: 1, gpus: [], away: 'a', needs_login: false, ready: true}],
  };
}

// The part of GitHub's API that the page may use. Anything else is noted in `wrong`.
export class GitHub {
  requests = []; to = []; wrong = []; edition = 0; reads = 0; publicHeads = [];
  token = TOKEN; login = 'me'; private = ['me/pulsar-state']; readOnly = false;
  others = {};  // the folders of more computers, each with its state
  files = {};  // pictures and clips, by name
  sealed = true;  // whether the computers seal what they write, with SECRET
  offline = false;  // whether a request gets no connection
  raw = {};  // what a folder's state.json holds instead, as bytes
  constructor(first = state()) { this.state = first; }

  change(more) { Object.assign(this.state, {written: stamp()}, more); this.edition++; }
  // The computer says what became of the last request.
  result(ok, text, more) { this.change({results: [{id: this.requests.at(-1).id, ok, text}], ...more}); }

  answer({method, url, headers, postData}) {
    if (!url.startsWith(`${API}/`)) return null;
    const path = url.slice(API.length), heads = Object.fromEntries(Object.entries(headers).map(([name, value]) => [name.toLowerCase(), value]));
    const say = (status, body = {}, more) => ({status, body: JSON.stringify(body), headers: {'Content-Type': 'application/json', 'Access-Control-Allow-Origin': '*', 'Access-Control-Expose-Headers': 'ETag', ...more}});
    if (method === 'OPTIONS') return say(200, {}, {'Access-Control-Allow-Headers': 'authorization, content-type, if-none-match, x-github-api-version', 'Access-Control-Allow-Methods': 'GET, PUT'});
    if (method === 'GET' && path.startsWith('/repos/LuCazzola/pulsar')) { this.publicHeads.push(heads); return say(404); }  // pulsar's own public numbers, asked without a token
    if (heads.authorization !== `Bearer ${this.token}`) return say(401);
    if (method === 'PUT' && this.offline) return null;
    const states = {'me/app': this.state, ...this.others};
    if (method === 'GET') {
      if (path === '/user') return say(200, {login: this.login});
      if (path === '/user/repos?visibility=private&per_page=100') return say(200, this.private.map(full_name => ({full_name, private: true})));
      if (path === `${HOME}/git/trees/main?recursive=1`) return say(200, {tree: Object.keys(states).map(at => ({path: `${at}/state.json`}))});
      const [, at] = /\/contents\/([\w.]+\/app)\/state\.json\?ref=main$/.exec(path) || [];
      if (states[at]) {
        this.reads++;
        const etag = `"${this.edition}"`;
        if (heads['if-none-match'] === etag) return {...say(304, {}, {ETag: etag}), body: ''};
        const bytes = this.raw[at] ?? (this.sealed && sealFile('state', at, '', JSON.stringify(states[at])));
        return bytes ? {...say(200, {}, {ETag: etag}), body: bytes} : say(200, states[at], {ETag: etag});
      }
      const [, file] = /\/contents\/me\/app\/media\/([\w.]+)\?ref=main$/.exec(path) || [];
      const name = this.sealed ? Object.keys(this.files).find(name => nameOf(name) === file) : file;
      if (this.files[name]) return {...say(200), body: this.sealed ? sealFile('media', 'me/app', name, this.files[name]) : this.files[name]};
    }
    const [, place, name] = method === 'PUT' && /^\/repos\/me\/pulsar-state\/contents\/([\w.]+\/app)\/requests\/([0-9a-f-]{36})\.json$/.exec(path) || [];
    if (name) {
      if (this.readOnly) return say(403);
      const sent = JSON.parse(postData), body = JSON.parse(openRequest(place, name, Buffer.from(sent.content, 'base64')));
      if (sent.branch !== 'main' || 'sha' in sent || body.id !== name) this.wrong.push(sent);
      this.requests.push(body);
      this.to.push(place);
      return say(201);
    }
    this.wrong.push(`${method} ${path}`);
    return say(404);
  }
}
