// The card of a constellation with copies, without a browser: the views make plain objects, and a tap is a call.
import assert from 'node:assert/strict';
import {describe, it} from 'node:test';
import {module} from './module.mjs';

// Node 18 has no such method, and `join` calls it.
Array.prototype.toSorted ??= function (by) { return [...this].sort(by); };
const {ahead, join, read} = await module('logic.js');
const {stars} = await module('views.js');

const run = (number, more) => ({agent: 'builder', since: '2026-12-27T01:00:00Z', does: `Works on #${number}: Task ${number}`, url: `https://github.com/me/app/issues/${number}`,
  restless_until: '2027-01-01T08:00:00Z', stops: '', branch: 'main', run: `2026-12-27T0${number}:00:00Z`, prefer: '', ...more});
const copy = (letter, number, more) => ({id: `nightly-${letter}`, letter, running: run(number, more)});
const card = more => ({id: 'nightly', does: 'Builds.', on: true, by_hand: true, schedule: '', agents: [{id: 'builder'}], running: run(5), most: 4, copies: [], ...more});

// The screen of the constellations: its words, its buttons by their name or words, and what a tap asked for.
function screen(constellation, waiting = [], ui = {}) {
  const state = read({v: 1, written: new Date().toISOString(), repo: 'me/app', constellations: [constellation]});
  const view = ahead(join([{at: 'me/app', state}]), waiting.map(body => ({body, at: 'me/app', phase: 'sent'})));
  const asked = [], act = new Proxy({}, {get: (_, what) => (...words) => asked.push([what, ...words])});
  // What the page keeps of each request that is on its way, with the switch that it moves.
  const kept = waiting.map(body => ({body, repo: 'me/app', at: 'me/app', phase: 'sent', asked: Date.now(), ...(body.key === 'on' && {keys: ['top me/app nightly'], to: body.value})}));
  const app = {repo: 'me/app', waiting: kept, ui: {draft: [], rest: null, until: '2027-01-01T08:00', prefer: '', agent: null, ...ui}, route: {tab: 'stars', rest: []}, width: 360};
  const all = [];
  const walk = node => { if (Array.isArray(node)) return node.forEach(walk); if (!node?.tag) return; all.push(node); walk(node.kids); };
  walk(stars(app, view, act));
  const text = node => typeof node !== 'object' ? String(node) : node.kids.map(text).join(' ');
  const buttons = Object.fromEntries(all.filter(n => n.tag === 'button').map(n => [n.props['aria-label'] ?? text(n), n]));
  const rows = all.filter(n => n.props.class === 'copy').map(text);
  return {words: text(all[0] ?? '') + all.map(text).join(' '), rows, buttons, asked, view, app};
}

describe('the copies of a constellation', () => {
  it('one copy has no letter and no row, but the count of copies', () => {
    const {rows, buttons, words} = screen(card());
    assert.deepEqual(rows, []);
    assert.ok(!words.includes('Nightly A'));
    for (const name of ['Nightly run', 'Nightly restless', 'One more copy of Nightly']) assert.ok(name in buttons, name);
  });

  it('each copy has its letter, its end, what goes first, its task and its own stop', () => {
    const {rows, buttons, asked} = screen(card({copies: [copy('b', 6, {prefer: 'Export the list'}), copy('c', 7, {stops: 'session'})]}));
    assert.equal(rows.length, 3);
    for (const [row, words] of [['Nightly A', '#5', 'your ranking'], ['Nightly B', '#6', 'first: Export the list'], ['Nightly C', '#7', 'Stops after']].entries()) for (const word of words) assert.ok(rows[row].includes(word), `${word}: ${rows[row]}`);
    assert.ok(rows.every(row => row.includes('Until ')));
    assert.ok('Stop Nightly A' in buttons && 'Undo the stop of Nightly C' in buttons && !('Stop Nightly C' in buttons) && !('Nightly restless' in buttons));
    buttons['Stop Nightly B'].props.onclick();
    assert.deepEqual([asked[0][0], asked[0][2].id], ['stopCopy', 'nightly-b']);
    buttons['Nightly run'].props.onclick();  // the switch at the top ends all of them
    assert.deepEqual([asked[1][0], asked[1][2]], ['flip', false]);
  });

  it('with copies, the card still says what a setting on its way will do', () => {
    const {words} = screen(card({by_hand: false, schedule: '*-*-* 22:30:00', on: true, copies: [copy('b', 6)]}), [{do: 'set', constellation: 'nightly', agent: null, key: 'on', value: false}]);
    assert.ok(words.includes('Turning off'), words);
  });

  it('a copy that waits says so, with no name before it', () => {
    const {rows} = screen(card({copies: [copy('b', 6, {agent: '', url: '', does: 'Waits: the usage limit of its account holds until 27 December, 03:00.'})]}));
    assert.ok(rows[1].includes('Waits: the usage limit'), rows[1]);
  });

  it('a copy whose original ended still shows under its letter', () => {
    const {rows, buttons} = screen(card({running: null, copies: [copy('b', 6)]}));
    assert.equal(rows.length, 1);
    assert.ok(rows[0].includes('Nightly B') && 'Stop Nightly B' in buttons);
  });

  it('the card says why no copy more can start: at the limit, while one starts, and with an older pulsar', () => {
    const off = (constellation, waiting) => {
      const {buttons, words} = screen(constellation, waiting);
      return buttons['One more copy of Nightly'].props.disabled ? words : '';
    };
    assert.equal(off(card()), '');
    assert.match(off(card({most: 2, copies: [copy('b', 6)]})), /2 run at once at most/);
    assert.match(off(card(), [{do: 'another', constellation: 'nightly'}]), /starts one more/);
    assert.match(off(card({most: undefined})), /Update Pulsar on this computer/);
  });

  it('a stop on its way shows on the run that it names, and on no later one with the same letter', () => {
    const c = card({copies: [copy('b', 6)]}), stop = started => [{do: 'copy-stop', constellation: 'nightly-b', started, undo: false}];
    assert.equal(screen(c, stop('2026-12-27T06:00:00Z')).view.constellations[0].copies[0].running.stops, 'session');
    assert.equal(screen(c, stop('2026-12-26T06:00:00Z')).view.constellations[0].copies[0].running.stops, '');
  });
});

describe('with two computers', () => {
  it('a stop shows on the copy of the computer that it names, and not on the other one', () => {
    const state = () => read({v: 1, written: new Date().toISOString(), repo: 'me/app', constellations: [card({copies: [copy('b', 6)]})]});
    const parts = [{at: 'one/app', state: state()}, {at: 'two/app', state: state()}];
    const stop = {do: 'copy-stop', constellation: 'nightly-b', started: '2026-12-27T06:00:00Z', undo: false};
    const view = ahead(join(parts), [{body: stop, at: 'two/app', phase: 'sent'}]);
    assert.deepEqual(view.constellations.map(c => [c.at, c.copies[0].running.stops]), [['one/app', ''], ['two/app', 'session']]);
  });
});

describe('the advice of a supervisor with two computers', () => {
  const state = (advice, written) => read({v: 1, written, repo: 'me/app', asks: [{id: 'issue-5', head: 'abc', title: 'May we?', options: [{text: 'Yes'}], advice}]});
  it('the question keeps it from the computer that has it, and “Take it back” goes there, whoever wrote last', () => {
    const early = new Date(Date.now() - 60e3).toISOString(), late = new Date().toISOString();
    for (const [one, two] of [[late, early], [early, late]]) {
      const view = join([{at: 'one/app', state: state({text: 'I would choose Yes.', when: early}, one)}, {at: 'two/app', state: state(null, two)}]);
      assert.deepEqual(view.asks.map(a => [a.advice?.text, a.advice?.at]), [['I would choose Yes.', 'one/app']]);
    }
  });
});
