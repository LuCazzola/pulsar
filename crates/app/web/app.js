"use strict";
// The frame of the app: a menu with one place for each screen. Each screen adds itself from a file of its own. Text from
// this computer becomes text on the page, never markup.
const screens = [];
const addScreen = (title, show) => screens.push({title, show});
// Shows a screen of the menu, from a button on another one. `start` sets it.
let openScreen = () => {};
const element = (tag, text) => {
  const made = document.createElement(tag);
  if (text !== undefined) made.textContent = text;
  return made;
};
// Text of this computer that can name a command: the command stands as code, with no raw signs around it.
const prose = (tag, text) => {
  const parts = String(text).split("`");
  if (parts.length < 3) return element(tag, text);
  const made = element(tag);
  made.append(...parts.map((part, number) => element(number % 2 ? "code" : "span", part)));
  return made;
};
const classed = (made, name) => {
  made.className = name;
  return made;
};
const box = (tag, name, ...children) => {
  const made = classed(element(tag), name);
  made.append(...children);
  return made;
};
// A command that only a terminal can run, with a button that copies it.
const command = (text) => {
  const copy = control("Copy", "Copy " + text, async () => {
    try {
      await navigator.clipboard.writeText(text);
      copy.textContent = "Copied";
    } catch {
      copy.textContent = "Select it";
    }
  });
  return box("div", "cmd", element("code", text), copy);
};
// The buttons of one thing: one row, two at most. What does not fit goes under "More".
const more = (label, ...children) => {
  const summary = element("summary", "More");
  summary.setAttribute("aria-label", label);
  return box("details", "more", summary, box("div", "", ...children));
};
// GitHub's mark, as on the phone page: a test compares the two.
const GITHUB_MARK = "M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27s1.36.09 2 .27c1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.01 8.01 0 0 0 16 8c0-4.42-3.58-8-8-8z";
// A link that leads to GitHub looks like GitHub. Anything else is shown as words.
const githubLink = (text, address) => {
  if (!String(address).startsWith("https://github.com/")) return element("p", text);
  const link = classed(element("a", text), "btn gh");
  Object.assign(link, {href: address, rel: "noopener noreferrer", target: "_blank"});
  if (document.createElementNS) {
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg"), path = document.createElementNS("http://www.w3.org/2000/svg", "path");
    svg.setAttribute("viewBox", "0 0 16 16");
    svg.setAttribute("aria-hidden", "true");
    path.setAttribute("d", GITHUB_MARK);
    svg.append(path);
    link.append(svg);
  }
  return link;
};
// The letters and the logo of the page. A file comes only with the session, so no style and no image can name one.
async function dress(logo) {
  if (typeof FontFace === "undefined") return;
  const file = (name) => window.call(about("/web", {file: name}));
  if (logo) logo.src = URL.createObjectURL(new Blob([await (await file("icons/icon.svg")).arrayBuffer()], {type: "image/svg+xml"}));
  const faces = (await (await file("page.css")).text()).matchAll(
    /@font-face\{font-family:"([^"]+)";font-weight:([^;]+);[^}]*url\((fonts\/[\w-]+\.woff2)\)[^}]*unicode-range:([^;}]+)/g);
  for (const [, family, weight, name, unicodeRange] of faces) {
    document.fonts.add(new FontFace(family, await (await file(name)).arrayBuffer(), {weight, unicodeRange}));
  }
}

const json = async (address, how) => (await window.call(address, how)).json();
const about = (address, values) => address + "?" + Object.entries(values).map(([k, v]) => k + "=" + encodeURIComponent(v)).join("&");
// A button that waits for an answer is not switched off: the browser would take the keyboard from it. It says that it
// waits, looks switched off, and takes no press.
const waits = (button, on) => {
  if (on) button.setAttribute("aria-disabled", "true");
  else button.removeAttribute("aria-disabled");
};
const waiting = (button) => button.getAttribute("aria-disabled") === "true";
const onPress = (button, act) => button.addEventListener("click", (event) => {
  if (!waiting(button)) act(event);
});
// The button waits while `work` goes on.
const hold = async (button, work) => {
  waits(button, true);
  try {
    return await work();
  } finally {
    waits(button, false);
  }
};
// Whether an answer can move the keyboard: it is nowhere, or still on one of `places`. Where the person moved it, it stays.
const stillOn = (...places) => !document.activeElement || document.activeElement === document.body || places.includes(document.activeElement);
const nameOf = (one) => one.getAttribute("aria-label") || one.textContent;
// Draws what is inside `part` anew. The keyboard that was in it goes to the control of the same name, or to `other`.
const anew = (part, other, draw) => {
  const at = document.activeElement, held = at && part.contains(at) ? nameOf(at) : null;
  draw();
  if (held === null) return;
  const again = [...part.querySelectorAll("button, summary, a, input, select, textarea")].find((one) => nameOf(one) === held);
  if (again) {
    const closed = again.closest("details");
    if (closed && again.tagName !== "SUMMARY") closed.open = true;
    again.focus();
  } else if (stillOn()) other.focus();
};
const control = (text, label, act) => {
  const made = element("button", text);
  made.type = "button";
  made.setAttribute("aria-label", label);
  onPress(made, act);
  return made;
};

// A part that says what happened. A screen reader reads each change.
const region = () => {
  const made = element("div");
  made.className = "said";
  made.tabIndex = -1;
  made.setAttribute("aria-live", "polite");
  return made;
};

// How many screens the menu shows on a narrow window, before "More".
const FIRST = 4;

// The squads of a repository are the phone page itself. It takes the whole window, with its own style.
function squads(repo) {
  sessionStorage.setItem("squads", repo);
  location.reload();
}

// How old the answers of GitHub can get while the squads are open.
const RENEW = 60000;

// A client of the phone page that asks this program instead of GitHub. Nothing is sealed: nothing leaves this computer.
function localClient(repositories, repo) {
  const short = new Map(repositories), ends = new Map(), asked = new Map();
  const of = (place) => short.get(place) || "";
  // Ask GitHub again, without waiting for it: the next read shows what it said.
  const renew = (repo) => {
    asked.set(repo, Date.now());
    window.call(about("/refresh", {repo}), {method: "POST"}).catch(() => {});
  };
  return {
    local: true,
    me: "",
    sealed: true,
    wanted: (repositories.find(([, one]) => one === repo) || [""])[0],
    start() {
      sessionStorage.removeItem("squads");
      location.reload();
    },
    projects: async () => Object.fromEntries(repositories.map(([full]) => [full, [full]])),
    async read(place) {
      if (!(Date.now() - asked.get(of(place)) < RENEW)) renew(of(place));
      const raw = await json(about("/look", {repo: of(place)}));
      // A request here has no sealed file, so no hash of one is compared.
      const results = (raw.results || []).map((r) => ({...r, sum: ""}));
      return {etag: null, raw: {...raw, results: [...results.filter((r) => !ends.has(r.id)), ...ends.values()]}};
    },
    async media(place, name) {
      return new Blob([await (await window.call(about("/media", {repo: of(place), name}))).blob()]);
    },
    seal: async (place, body) => btoa(Array.from(new TextEncoder().encode(JSON.stringify(body)), (b) => String.fromCharCode(b)).join("")),
    async send(place, id, file) {
      const body = new TextDecoder().decode(Uint8Array.from(atob(file), (c) => c.charCodeAt(0)));
      const end = await json(about("/request", {repo: of(place)}), {method: "POST", body});
      // A refusal can come before anything is written down, so what came of it is kept here too.
      ends.set(id, {id, ok: end.ok, text: end.text, when: new Date().toISOString(), do: JSON.parse(body).do, by: "this computer", sum: ""});
      if (end.ok) renew(of(place));
    },
  };
}

// The files of the phone page, as modules that the browser loads from memory: each import names the one before it.
async function phonePage(repo) {
  const made = new Map();
  const load = async (name) => {
    if (!made.has(name)) {
      made.set(name, (async () => {
        let text = await window.get(about("/web", {file: "js/" + name}));
        for (const [whole, needed] of [...text.matchAll(/from '\.\/([\w-]+\.js)'/g)]) {
          text = text.replace(whole, "from '" + (await load(needed)) + "'");
        }
        return URL.createObjectURL(new Blob([text], {type: "text/javascript"}));
      })());
    }
    return made.get(name);
  };
  const nonce = document.querySelector("script[nonce]").nonce;
  const run = (src, type) => new Promise((done, fail) => {
    const script = document.createElement("script");
    Object.assign(script, {src, type, nonce, onload: done, onerror: fail});
    document.head.append(script);
  });
  const style = document.querySelector("style");
  style.textContent = await window.get(about("/web", {file: "page.css"}));
  document.getElementById("app").replaceWith(Object.assign(element("div"), {id: "page"}));
  dress().catch(() => {}); // without them the page has the letters of this computer
  window.pulsarLocal = localClient(await json("/repositories"), repo);
  await run(URL.createObjectURL(new Blob([await window.get(about("/web", {file: "js/fragment.js"}))], {type: "text/javascript"})), "text/javascript");
  await run(await load("main.js"), "module");
}

async function start() {
  const chosen = sessionStorage.getItem("squads");
  if (chosen !== null) return phonePage(chosen);
  const state = JSON.parse(await window.get("/state"));
  document.title = "Pulsar";
  const menu = classed(element("nav"), "menu");
  const place = classed(element("section"), "board");
  const wider = control("More", "More screens", () => {
    menu.className = menu.className === "menu" ? "menu open" : "menu";
    wider.setAttribute("aria-expanded", String(menu.className !== "menu"));
  });
  wider.className = "wider";
  wider.setAttribute("aria-expanded", "false");
  const buttons = [];
  const show = (chosen) => {
    const pressed = document.activeElement;
    place.replaceChildren(element("h2", chosen.title));
    chosen.show(place, state);
    menu.className = "menu";
    wider.setAttribute("aria-expanded", "false");
    for (const button of buttons) button.setAttribute("aria-current", String(button.textContent === chosen.title));
    // A screen under "More" is named by it while the menu is closed.
    wider.setAttribute("aria-current", String(screens.indexOf(chosen) >= FIRST));
    // The button that chose the screen can be gone, or hidden with the menu: the keyboard goes to what names the screen.
    if (pressed && pressed !== document.body && (!pressed.isConnected || !pressed.getClientRects().length)) {
      const own = buttons[screens.indexOf(chosen)];
      (own.getClientRects().length ? own : wider).focus();
    }
  };
  openScreen = show;
  for (const [number, one] of screens.entries()) {
    const button = control(one.title, one.title, () => show(one));
    if (number >= FIRST) button.className = "later";
    buttons.push(button);
  }
  // "More" stands before what it opens, so the Tab key goes through the menu as it is seen.
  menu.append(...buttons.slice(0, FIRST), wider, ...buttons.slice(FIRST));
  const logo = element("img");
  logo.alt = "";
  const top = box("div", "in top", logo, element("b", "Pulsar"), element("small", "version " + state.version));
  document.getElementById("app").replaceChildren(box("header", "sky", top), menu, place);
  dress(logo).catch(() => {}); // without them the app has the letters of this computer
  show(screens[0]);
}
