// An earlier look at the control page's browser cases, where no Chrome starts: node tests/page/quick.mjs. Node alone.
// It runs page.test.mjs and keyboard.test.mjs with the stand-in (standin.mjs). It is no proof: the CI runs each case in a real Chrome.
// It ends with 0 only when the cases in LEFT fail, and each other case passes.
import {mkdtempSync, readFileSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {run} from 'node:test';
import {fileURLToPath} from 'node:url';

// What the stand-in cannot answer: it has no layout, no colour, no frame and not the browser's own policy.
const LEFT = [
  'the list of what the squads were told reads at 320 and at 1440 pixels, by day and by night',
  'the sentence on the first goal reads at 320 pixels, by day and by night',
  'what a question is about reads at 320 and at 1440 pixels, by day and by night',
  'the row of a supervisor that is on reads at 320 and at 1440 pixels, by day and by night',
  'the advice of the supervisor and what is written to it read at 320 and 1440 pixels, by day and by night, with the keyboard alone',
  'a goal with long branch names reads at 320 pixels, in the list and on its page with the form open',
  'an address that other pages can share keeps nothing, and a frame gets no sign-in',
  'the policy blocks all other ways out, and no file makes markup or names another host',
  'the actions at the end of the page stay where they are when the line at the bottom goes',
  'the buttons of each group stand on one line, at 320, 390 and 1200 pixels',
  'text and buttons have a contrast of 4.5 to 1, by day and by night, and switches and More work with the keyboard',
  'the forms of restless and of a team read at 320 and at 1440 pixels, by day and by night, and start with the keyboard alone',
  'the Enter key opens a list on the work view, which has its rows then',
  'a press waits until its button stands still, and names a button that never does',
  'each view of the demo works by keyboard alone and reads, at 320 and 1440 pixels, by day and by night',
];

const folder = mkdtempSync(join(tmpdir(), 'pulsar-quick-'));
const unknown = join(folder, 'unknown');
process.env.CHROME = fileURLToPath(new URL('standin.mjs', import.meta.url));
process.env.PULSAR_STANDIN_UNKNOWN = unknown;

// A run that ends before its report must not pass.
process.exitCode = 1;
const passed = new Set(), failed = new Map(), wrong = [];
let printed = '';
const cases = run({files: ['page.test.mjs', 'keyboard.test.mjs'].map(name => fileURLToPath(new URL(name, import.meta.url)))});
for (const kind of ['test:pass', 'test:fail']) cases.on(kind, ({name, details, skip, todo}) => {
  const error = details.error, why = String(error?.cause?.message ?? error?.cause ?? error?.message ?? '');
  // A suite fails when a case in it fails. It says more only when its own start or end fails.
  if (details.type === 'suite') { if (error && error.failureType !== 'subtestsFailed') wrong.push(`${name}: ${why}`); }
  else if (skip !== undefined || todo !== undefined) wrong.push(`skipped, so not run: ${name}`);
  else if (error) failed.set(name, why);
  else passed.add(name);
});
cases.on('test:stderr', ({message}) => { printed += message; });
cases.on('end', () => {
  for (const [name, why] of failed) if (!LEFT.includes(name)) wrong.push(`failed: ${name}\n    ${why.split('\n').slice(0, 3).join('\n    ')}`);
  for (const name of LEFT) if (!failed.has(name)) wrong.push(`${passed.has(name) ? 'passes' : 'is not there'}, so take it out of LEFT in tests/page/quick.mjs: ${name}`);
  let noted = '';
  try { noted = readFileSync(unknown, 'utf8'); } catch { /* nothing was noted */ }
  wrong.unshift(...new Set(noted.split('\n').filter(Boolean)));  // first: it is often the reason for what follows
  rmSync(folder, {recursive: true, force: true});

  for (const line of wrong) console.log(line);
  // A file that does not load has its reason only there.
  if (wrong.length && !passed.size) console.log(printed);
  console.log(`\n${passed.size} browser cases pass with the stand-in for Chrome. ${wrong.length ? `${wrong.length} things are wrong, listed above.` : 'Nothing is wrong that it can see.'}`);
  console.log(`Left to the CI, which has a real Chrome:\n${LEFT.map(name => `  - ${name}`).join('\n')}`);
  console.log('The stand-in does not see a covered button, but for the one that .rank .open::after in page.css covers.');
  process.exitCode = wrong.length ? 1 : 0;
});
cases.resume();  // the stream ends only when somebody reads it
