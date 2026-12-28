// How a view is tried with the keyboard alone, in a real Chrome: the app and the control page use the same.
import assert from 'node:assert/strict';

// What the Tab key can reach now, in the order of the document.
const CONTROLS = `[...document.querySelectorAll('button, a[href], input, select, textarea, summary, [tabindex]:not([tabindex="-1"])')]
  .filter(e => !e.disabled && e.checkVisibility({visibilityProperty: true}))`;
// Parts with a control that do not stand after the part before them: neither below it nor at its right.
const ORDER = `[document.body, ...document.body.querySelectorAll('*')].flatMap(parent => {
  const parts = [...parent.children].filter(part => C.some(c => part.contains(c))).map(part => [part, part.getBoundingClientRect()]).filter(([, r]) => r.width && r.height);
  return parts.slice(1).filter(([, b], i) => b.top < parts[i][1].bottom - 1 && b.left < parts[i][1].right - 1).map(([part]) => part.outerHTML.slice(0, 120));
})`;
const MARKED = `(s => s.outlineStyle !== 'none' && parseFloat(s.outlineWidth) >= 2)(getComputedStyle(document.activeElement))`;

export async function key(page, name, number, {text, shift} = {}) {
  for (const type of ['keyDown', 'keyUp']) {
    await page.call('Input.dispatchKeyEvent', {type, key: name, code: name, windowsVirtualKeyCode: number, modifiers: shift ? 8 : 0, ...(type === 'keyDown' && text && {text})});
  }
}

// Tab goes through each control in the order in which it is seen, Shift+Tab goes back, and each shows where it is.
export async function walk(page, at) {
  const count = await page.js(`(window.C = ${CONTROLS}).length`);
  const all = Array.from({length: count}, (_, number) => number);
  assert.deepEqual(await page.js(ORDER), [], `seen in another order than the Tab key takes: ${at}`);
  const unmarked = new Set();
  const go = async (shift, last) => {
    const stops = [await page.js(`C.indexOf(document.activeElement)`)];
    for (let n = 0; n < 3 * count && stops.at(-1) !== last; n++) {
      await key(page, 'Tab', 9, {shift});
      // A part that scrolls can take the keyboard too: it has its mark, and no number.
      const [number, marked, what] = await page.js(`[C.indexOf(document.activeElement), ${MARKED}, document.activeElement.outerHTML.slice(0, 120)]`);
      if (!marked) unmarked.add(what);
      if (number >= 0) stops.push(number);
    }
    return stops;
  };
  await page.js(`C[0].focus()`);
  assert.deepEqual(await go(false, count - 1), all, `the Tab key: ${at}`);
  assert.deepEqual(await go(true, 0), all.toReversed(), `Shift+Tab: ${at}`);
  assert.deepEqual([...unmarked], [], `no visible mark on the control with the focus: ${at}`);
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
