// A module of web/js, for a test without a browser.
import {webcrypto} from 'node:crypto';
import {copyFileSync, mkdtempSync, readdirSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';

globalThis.crypto ??= webcrypto;  // Node 18 has it under its own name only
// Node takes a .js file for a module only beside a package.json that says so, and the page has none.
const folder = mkdtempSync(join(tmpdir(), 'pulsar-module-'));
process.on('exit', () => rmSync(folder, {recursive: true, force: true}));
writeFileSync(join(folder, 'package.json'), '{"type": "module"}');
for (const name of readdirSync(new URL('../../web/js/', import.meta.url))) copyFileSync(new URL(`../../web/js/${name}`, import.meta.url), join(folder, name));

export const module = name => import(pathToFileURL(join(folder, name)).href);
