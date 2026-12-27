// The whole suite of the control page, with no Python: node tests/page/suite.mjs
// It runs tests/page/, then lets the page and the Rust program do two requests (tests/contract/tests/page_live.rs).
// It needs Node, Cargo and Chrome or Chromium: CHROME=<path> names one. It fails when Chrome is missing or a case was skipped.
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';

// By its whole name: the file of this case has others, which `cargo test` runs.
const CASE = 'page_live::the_page_in_chrome_and_the_rust_program_do_an_answer_and_a_setting';
const done = spawnSync('cargo', ['test', '--locked', '--workspace', '--', '--exact', CASE], {
  cwd: fileURLToPath(new URL('../..', import.meta.url)), env: {...process.env, PULSAR_PAGE: '1'}, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'], maxBuffer: 64 << 20,
});
process.stdout.write(done.stdout ?? '');
const ran = /test result: ok\. 1 passed/.test(done.stdout ?? '');
if (done.status !== 0 || !ran) {
  console.error(done.status ? 'The suite of the control page failed.' : 'The case of page and program did not run.');
  process.exit(1);
}
