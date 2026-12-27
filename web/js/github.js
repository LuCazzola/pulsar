// The one way out: GitHub's API, for the one small repository where the page and the computer meet.
import {newest} from './logic.js';
import {isSealed, keys, nameOf, open, seal} from './sealed.js';

export const API = 'https://api.github.com';
export const STATE_REPO = 'pulsar-state';
export const TOKENS = 'https://github.com/settings/personal-access-tokens';

// Pulsar's own public repository, asked without a token: [stars, forks], or null.
export const SOURCE = 'LuCazzola/pulsar';
export async function counts() {
  try {
    const r = await fetch(`${API}/repos/${SOURCE}`, {credentials: 'omit', referrerPolicy: 'no-referrer'}), is = r.ok && await r.json(), n = [is.stargazers_count, is.forks_count];
    return n.every(Number.isInteger) ? n : null;
  } catch { return null; }
}

// The newest release of pulsar, as "0.3.20", or "". Asked without a token too.
export async function release() {
  try {
    const r = await fetch(`${API}/repos/${SOURCE}/git/matching-refs/tags/v`, {credentials: 'omit', referrerPolicy: 'no-referrer'}), refs = r.ok && await r.json();
    return newest(refs.map(x => String(x?.ref).replace('refs/tags/v', '')));
  } catch { return ''; }
}

// `kind`: plain (a state that is not sealed, on a device that has the secret), sealed (changed or moved), nosecret (sealed, and this device has no secret), offline, token (wrong or ended), wide (it opens another private repository too), missing (no such repository for this token), readonly, limit, github (anything else).
export class Problem extends Error {
  constructor(kind, wait = 0) { super(kind); this.kind = kind; this.wait = wait; }
}

// What this device names itself by in a request, as `Mark::of` in crates/page/src/seal.rs makes it. It is a hash of the token, and no proof.
export const markOf = async token => Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(`pulsar device ${token}`))).slice(0, 8), b => b.toString(16).padStart(2, '0')).join('');
const base64 = bytes => btoa(Array.from(bytes, b => String.fromCharCode(b)).join(''));
const pause = ms => new Promise(done => setTimeout(done, ms));

// The computer that a state names, for the words about one that the page does not show. Only a plain name comes through.
const nameIn = bytes => {
  try {
    const name = JSON.parse(new TextDecoder().decode(bytes)).computers.find(c => c.serves === true).name;
    return /^[\p{L}\p{N}_][\p{L}\p{N}_ .-]{0,39}$/u.test(name) ? name : '';
  } catch { return ''; }
};

// `first`: this token is new here, so what it opens is looked at. `secret`: the code of the secret, "" or none from a computer with an older pulsar.
export async function connect(token, first, secret) {
  const opens = secret ? await keys(secret) : null, device = await markOf(token);
  async function call(path, {method = 'GET', etag, raw, body, last} = {}) {
    let r;
    try {
      r = await fetch(API + path, {
        method, body: body && JSON.stringify(body), cache: 'no-store', credentials: 'omit', referrerPolicy: 'no-referrer', keepalive: !!last,
        headers: {Authorization: `Bearer ${token}`, Accept: raw ? 'application/vnd.github.raw+json' : 'application/vnd.github+json', 'X-GitHub-Api-Version': '2022-11-28',
          ...(etag && {'If-None-Match': etag})},
      });
    } catch { throw new Problem('offline'); }
    if (r.status === 401) throw new Problem('token');
    if (r.status === 429 || (r.status === 403 && (r.headers.get('retry-after') || r.headers.get('x-ratelimit-remaining') === '0'))) {
      const until = r.headers.get('retry-after') * 1e3 || r.headers.get('x-ratelimit-reset') * 1e3 - Date.now();
      throw new Problem('limit', Math.min(Math.max(until || 0, 6e4), 36e5));
    }
    return r;
  }
  const json = async r => { try { return await r.json(); } catch { throw new Problem('github'); } };

  const who = await call('/user');
  if (!who.ok) throw new Problem(who.status === 403 ? 'token' : 'github');
  const me = String((await json(who)).login), home = `/repos/${encodeURIComponent(me)}/${STATE_REPO}`;
  if (first) {
    const r = await call('/user/repos?visibility=private&per_page=100');
    if (!r.ok) throw new Problem('github');
    const listed = await json(r);
    if (!Array.isArray(listed)) throw new Problem('github');
    if (listed.some(x => x?.private !== false && String(x?.full_name).toLowerCase() !== `${me}/${STATE_REPO}`.toLowerCase())) throw new Problem('wide');
  }
  const file = path => `${home}/contents/${path.split('/').map(encodeURIComponent).join('/')}`;

  return {
    me,
    sealed: !!opens,
    // The projects, each with its places: one folder of the state repository for each computer that works on it, `<owner>.<id of the computer>/<name>`.
    // A computer with pulsar 0.2 writes to `<owner>/<name>`.
    async projects() {
      const r = await call(`${home}/git/trees/main?recursive=1`);
      if (r.status === 403) throw new Problem('missing');
      if (r.status === 404 || r.status === 409) {
        // The repository can be there and still be empty.
        if (!(await call(home)).ok) throw new Problem('missing');
        return {};
      }
      if (!r.ok) throw new Problem('github');
      const tree = (await json(r)).tree;
      const found = (Array.isArray(tree) ? tree : []).map(x => /^([\w-]+)(\.[0-9a-f]{32})?(\/(?!\.+\/)[\w.-]+)\/state\.json$/.exec(x?.path)).filter(Boolean);
      return Object.fromEntries([...new Set(found.map(m => m[1] + m[3]))].sort().map(repo => [repo, found.filter(m => m[1] + m[3] === repo).map(m => m[1] + (m[2] ?? '') + m[3]).sort()]));
    },
    // The state, or null when it is as before.
    async read(place, etag) {
      const r = await call(file(`${place}/state.json`) + '?ref=main', {etag, raw: true});
      if (r.status === 304) return null;
      if (r.status === 404 || r.status === 403) throw new Problem('missing');
      if (!r.ok) throw new Problem('github');
      let bytes = new Uint8Array(await r.arrayBuffer());
      if (isSealed(bytes)) {
        if (!opens) throw new Problem('nosecret');
        bytes = await open(opens, 'state', place, '', bytes);
        if (!bytes) throw new Problem('sealed');
      } else if (opens) throw Object.assign(new Problem('plain'), {computer: nameIn(bytes)});
      try { return {etag: r.headers.get('etag'), raw: JSON.parse(new TextDecoder().decode(bytes))}; } catch { throw new Problem('github'); }
    },
    // A picture or a video. Its name has passed `read` in logic.js.
    async media(place, name) {
      const r = await call(file(`${place}/media/${opens ? await nameOf(opens, name) : name}`) + '?ref=main', {raw: true});
      if (!r.ok) throw new Problem('missing');
      let bytes = new Uint8Array(await r.arrayBuffer());
      if (opens) bytes = await open(opens, 'media', place, name, bytes);
      if (!bytes) throw new Problem('missing');  // changed, moved or plain
      const is = Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', bytes)), b => b.toString(16).padStart(2, '0')).join('');
      if (is !== name.split('.')[0]) throw new Problem('missing');  // somebody put another picture under this name
      return new Blob([bytes]);
    },
    // The file of a request, sealed: a request never goes out plain. It is made once, so that a second try sends the same bytes.
    // `marked`: the computer there takes the mark of the device.
    async seal(place, body, marked) {
      if (!opens) throw new Problem('nosecret');
      return base64(await seal(opens, place, body.id, new TextEncoder().encode(JSON.stringify(marked ? {...body, device} : body))));
    },
    // One new file in one commit. The same request can be sent again: its name is its id, and the computer runs an id once.
    async send(place, id, content, last) {
      const path = file(`${place}/requests/${id}.json`);
      for (let turn = 0; ; turn++) {
        const r = await call(path, {method: 'PUT', last, body: {message: 'request', branch: 'main', content}});
        if (r.ok) return;
        if (r.status === 409 && turn < 5) { await pause(300 * 2 ** turn * (1 + Math.random())); continue; }
        if (r.status === 422 && (await call(path + '?ref=main')).ok) return;
        throw new Problem(r.status === 403 || r.status === 404 ? 'readonly' : 'github');
      }
    },
  };
}
