// What this device keeps, and only encrypted: the token, and the requests that still wait. The key comes from the PIN.
// A PIN is short. It stops a person who holds the phone, not a person who has a full copy of its storage.
export const TRIES = 10, DIGITS = 8, ROUNDS = 1e6;
const BOX = 'pulsar.box', COUNT = 'pulsar.tries', KEPT = 'pulsar.kept';
const text = new TextEncoder(), random = n => crypto.getRandomValues(new Uint8Array(n));
const pack = bytes => btoa(Array.from(new Uint8Array(bytes), b => String.fromCharCode(b)).join('')), unpack = s => Uint8Array.from(atob(s), c => c.charCodeAt(0));
const read = name => { try { return localStorage.getItem(name); } catch { return null; } };
const drop = name => { try { localStorage.removeItem(name); } catch { /* nothing was kept */ } };

async function keyOf(pin, salt, rounds) {
  const base = await crypto.subtle.importKey('raw', text.encode(pin), 'PBKDF2', false, ['deriveKey']);
  return crypto.subtle.deriveKey({name: 'PBKDF2', hash: 'SHA-256', salt, iterations: rounds}, base, {name: 'AES-GCM', length: 256}, false, ['encrypt', 'decrypt']);
}
// `what` is part of the seal, so one text cannot take the place of the other.
async function seal(key, what, data) {
  const iv = random(12);
  return {iv: pack(iv), data: pack(await crypto.subtle.encrypt({name: 'AES-GCM', iv, additionalData: text.encode(what)}, key, text.encode(JSON.stringify(data))))};
}
async function unseal(key, what, {iv, data}) {
  return JSON.parse(new TextDecoder().decode(await crypto.subtle.decrypt({name: 'AES-GCM', iv: unpack(iv), additionalData: text.encode(what)}, key, unpack(data))));
}
function box() {
  try {
    const b = JSON.parse(read(BOX));
    return b?.v === 1 && Number.isInteger(b.rounds) && b.rounds >= 1 && b.salt && b.iv && b.data ? b : null;
  } catch { return null; }
}
const tried = () => { const n = read(COUNT); return n === null ? 0 : /^\d+$/.test(n) ? Number(n) : TRIES; };
// One try at a time, in all tabs together.
const alone = f => navigator.locks ? navigator.locks.request('pulsar.pin', f) : f();

export const there = () => !!box();
// Why this PIN is not taken, or ''.
export function weak(pin) {
  if (!/^\d+$/.test(pin)) return 'Use digits only.';
  if (pin.length < DIGITS) return `Use ${DIGITS} digits or more.`;
  const steps = new Set([...pin].slice(1).map((d, i) => (d - pin[i] + 10) % 10));
  return steps.size === 1 || /^(\d{1,4})\1+$/.test(pin) ? 'That PIN is easy to guess. Choose another one.' : '';
}

let turn = 0;
export function clear() { turn++; [BOX, COUNT, KEPT, 'pulsar.token', 'pulsar.waiting', 'pulsar.repo'].forEach(drop); }

// Keeps the token under a new PIN. Returns the key.
export async function make(pin, secret) {
  const salt = random(16), key = await keyOf(pin, salt, ROUNDS), sealed = await seal(key, BOX, secret);
  clear();
  localStorage.setItem(BOX, JSON.stringify({v: 1, rounds: ROUNDS, salt: pack(salt), ...sealed}));
  return key;
}

// {key, secret} for the right PIN, or {left}: how many tries are left. A try counts before it is made, so a reload in the middle does not save it.
export const open = pin => alone(async () => {
  const b = box(), n = tried() + 1;
  if (!b) return {left: 0};
  if (n > TRIES) { clear(); return {left: 0}; }
  localStorage.setItem(COUNT, String(n));
  try {
    const key = await keyOf(pin, unpack(b.salt), b.rounds), secret = await unseal(key, BOX, b);
    drop(COUNT);
    return {key, secret};
  } catch {
    if (n >= TRIES) clear();
    return {left: TRIES - n};
  }
});

export async function keep(key, data) {
  const mine = ++turn, sealed = await seal(key, KEPT, data);
  if (mine === turn) try { localStorage.setItem(KEPT, JSON.stringify(sealed)); } catch { /* full: the requests are kept in memory only */ }
}
export async function kept(key) {
  try { return await unseal(key, KEPT, JSON.parse(read(KEPT))) ?? {}; } catch { return {}; }
}
