// What a computer writes into the state repository, and what a device asks there, is sealed with a secret that GitHub never
// gets. The sign-in brings it to this device. `crates/page/src/secret.rs` is the other side.
const LETTERS = '23456789ABCDEFGHJKLMNPQRSTUVWXYZ', MARK = 'PSL1';
const text = new TextEncoder();

export const isSealed = bytes => String.fromCharCode(...bytes.slice(0, 4)) === MARK;

// The keys of the secret, from its code: 26 letters with its 128 bits, then 4 that find a typing fault.
export async function keys(code) {
  let bits = 0n;
  for (const letter of code.slice(0, 26)) bits = bits << 5n | BigInt(LETTERS.indexOf(letter));
  bits >>= 2n;
  const secret = Uint8Array.from({length: 16}, (_, i) => Number(bits >> BigInt(120 - 8 * i) & 255n));
  const root = await crypto.subtle.importKey('raw', secret, 'HKDF', false, ['deriveKey']);
  const key = (info, to, use) => crypto.subtle.deriveKey({name: 'HKDF', hash: 'SHA-256', salt: new Uint8Array(), info: text.encode(info)}, root, to, false, use);
  return {files: await key('pulsar page state 1', {name: 'AES-GCM', length: 256}, ['decrypt']), names: await key('pulsar page names 1', {name: 'HMAC', hash: 'SHA-256', length: 256}, ['sign']), requests: await key('pulsar page requests 1', {name: 'AES-GCM', length: 256}, ['encrypt'])};
}

// What is in a sealed file of this kind, folder and name, or null: it is plain, changed, moved or of another secret.
export async function open({files}, kind, place, name, bytes) {
  if (!isSealed(bytes)) return null;
  const additionalData = text.encode(`pulsar ${kind}\n${place}\n${name}`);
  try { return new Uint8Array(await crypto.subtle.decrypt({name: 'AES-GCM', iv: bytes.slice(4, 16), additionalData}, files, bytes.slice(16))); } catch { return null; }
}

// The file of the request `id` for the computer of the folder `place`. No other computer and no other id opens it.
export async function seal({requests}, place, id, bytes) {
  const iv = crypto.getRandomValues(new Uint8Array(12)), additionalData = text.encode(`pulsar request\n${place}\n${id}`);
  const sealed = new Uint8Array(await crypto.subtle.encrypt({name: 'AES-GCM', iv, additionalData}, requests, bytes));
  return Uint8Array.from([...text.encode(MARK), ...iv, ...sealed]);
}

// The name of a picture in the state repository.
export const nameOf = async ({names}, name) => Array.from(new Uint8Array(await crypto.subtle.sign('HMAC', names, text.encode(name))), b => b.toString(16).padStart(2, '0')).join('');
