// How a view is tried with the keyboard alone, in a real Chrome: the app and the control page use the same.
import assert from 'node:assert/strict';

// What the Tab key can reach now, in the order of the document.
const CONTROLS = `[...document.querySelectorAll('button, a[href], input, select, textarea, summary, [tabindex]:not([tabindex="-1"])')]
  .filter(e => !e.disabled && e.checkVisibility({visibilityProperty: true}))`;
// Parts with a control that do not stand after the part before them: neither below it nor at its right. In a chart, and
// where one part is laid over another, they overlap: there the middle of the next one is further to the right, or lower.
const ORDER = `[document.body, ...document.body.querySelectorAll('*')].flatMap(parent => {
  const parts = [...parent.children].filter(part => C.some(c => part.contains(c))).map(part => [part, part.getBoundingClientRect()]).filter(([, r]) => r.width && r.height);
  const back = (a, b, part, before) => part.ownerSVGElement || [part, before].some(e => getComputedStyle(e).position === 'absolute') ? b.left + b.width / 2 <= a.left + a.width / 2 + 1 && b.top + b.height / 2 <= a.top + a.height / 2 + 1
    : b.top < a.bottom - 1 && b.left < a.right - 1;
  return parts.slice(1).filter(([part, b], i) => back(parts[i][1], b, part, parts[i][0])).map(([part]) => part.outerHTML.slice(0, 120));
})`;
// An outline, or in a chart a line around the star.
const MARKED = `(e => (s => s.outlineStyle !== 'none' && parseFloat(s.outlineWidth) >= 2)(getComputedStyle(e))
  || [...e.querySelectorAll('.halo, .box')].some(x => (s => s.stroke !== 'none' && parseFloat(s.strokeWidth) >= 2)(getComputedStyle(x))))(document.activeElement)`;

export async function key(page, name, number, {text, shift} = {}) {
  for (const type of ['keyDown', 'keyUp']) {
    await page.call('Input.dispatchKeyEvent', {type, key: name, code: name, windowsVirtualKeyCode: number, modifiers: shift ? 8 : 0, ...(type === 'keyDown' && text && {text})});
  }
}

// Tab goes through each control in the order in which it is seen, Shift+Tab goes back, and each shows where it is.
export async function walk(page, at) {
  const count = await page.js(`(window.C = ${CONTROLS}).length`);
  const all = Array.from({length: count}, (_, number) => number);
  // A bar that sticks to an edge of the window lies over what is near it. It is measured in its own place.
  const order = await page.js(`{const stuck = [...document.querySelectorAll('body *')].filter(e => getComputedStyle(e).position === 'sticky');
    stuck.forEach(e => { e.style.position = 'static'; });
    const found = ${ORDER};
    stuck.forEach(e => { e.style.position = ''; });
    found;}`);
  const unmarked = new Set();
  const go = async (shift, last) => {
    const stops = [await page.js(`C.indexOf(document.activeElement)`)];
    for (let n = 0; n < 3 * count && stops.at(-1) !== last; n++) {
      await key(page, 'Tab', 9, {shift});
      // A part that scrolls can take the keyboard too: it has its mark, and no number.
      // A video has controls of its own, which take the Tab key one by one. The browser draws their mark.
      const [number, marked, what] = await page.js(`[C.indexOf(document.activeElement), document.activeElement.tagName === 'VIDEO' || ${MARKED}, document.activeElement.outerHTML.slice(0, 120)]`);
      if (!marked) unmarked.add(what);
      if (number >= 0 && number !== stops.at(-1)) stops.push(number);
    }
    return stops;
  };
  await page.js(`C[0].focus()`);
  const forth = await go(false, count - 1), back = await go(true, 0);
  // All at once: one run of the CI then says all that is wrong.
  const is = JSON.stringify({order, forth, back, unmarked: [...unmarked]});
  assert.ok(is === JSON.stringify({order: [], forth: all, back: all.toReversed(), unmarked: []}), `the order as seen, Tab, Shift+Tab and the visible mark of ${count} controls, ${at}: ${is}`);
}

// Chrome's own tree of names, as a screen reader gets it.
export async function named(page, at) {
  const buttons = ['button', 'switch', 'DisclosureTriangle'];
  const kinds = [...buttons, 'link', 'textbox', 'searchbox', 'spinbutton', 'checkbox', 'combobox'];
  const found = (await page.call('Accessibility.getFullAXTree')).nodes.filter(node => !node.ignored && kinds.includes(node.role?.value))
    .map(node => ({kind: node.role.value, name: (node.name?.value ?? '').trim()}));
  assert.ok(found.length >= await page.js(`C.length`), `the tree of names misses controls: ${at}`);
  assert.deepEqual(found.filter(one => !one.name), [], `with no name: ${at}`);
  // Buttons with one name must do one thing. These do: they copy that command, or lead to that place.
  const names = found.filter(one => buttons.includes(one.kind) && !/^(Copy |Open the squads of )/.test(one.name)).map(one => one.name);
  assert.deepEqual(names.filter((name, i) => names.indexOf(name) !== i), [], `two buttons with one name: ${at}`);
  assert.deepEqual(await page.js(`[...Map.groupBy(document.querySelectorAll('a[href]'), a => a.getAttribute('aria-label') ?? a.textContent)]
    .filter(([, links]) => new Set(links.map(a => a.href)).size > 1).map(([name]) => name)`), [], `two links with one name: ${at}`);
}

// Opens each fold that fits. A list makes its rows only then, and a fold among them comes with them: so it goes on until none is closed.
export async function openAll(page, fits) {
  const closed = `[...document.querySelectorAll(${JSON.stringify(fits)})].filter(d => !d.open)`;
  for (let turn = 0; turn < 3; turn++) await page.js(`${closed}.forEach(d => { d.open = true; }); new Promise(done => setTimeout(done, 100))`);
  assert.equal(await page.js(`${closed}.length`), 0, `a fold stayed closed: ${fits}`);
}
