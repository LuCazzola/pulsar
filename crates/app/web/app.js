"use strict";
// The frame of the app: a menu with one place for each screen. Each screen adds itself from a file of its own. Text from
// this computer becomes text on the page, never markup.
const screens = [];
const addScreen = (title, show) => screens.push({title, show});
const element = (tag, text) => {
  const made = document.createElement(tag);
  if (text !== undefined) made.textContent = text;
  return made;
};
const later = (command) => (place) =>
  place.append(element("p", "This screen comes later. Until then, use `" + command + "` in a terminal."));

const json = async (address, how) => (await window.call(address, how)).json();
const about = (address, values) => address + "?" + Object.entries(values).map(([k, v]) => k + "=" + encodeURIComponent(v)).join("&");
const control = (text, label, act) => {
  const made = element("button", text);
  made.type = "button";
  made.setAttribute("aria-label", label);
  made.addEventListener("click", act);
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
  window.pulsarLocal = localClient(await json("/repositories"), repo);
  await run(URL.createObjectURL(new Blob([await window.get(about("/web", {file: "js/fragment.js"}))], {type: "text/javascript"})), "text/javascript");
  await run(await load("main.js"), "module");
}

async function start() {
  const chosen = sessionStorage.getItem("squads");
  if (chosen !== null) return phonePage(chosen);
  const state = JSON.parse(await window.get("/state"));
  document.title = "Pulsar";
  const menu = element("nav");
  const place = element("section");
  const show = (chosen) => {
    place.replaceChildren(element("h2", chosen.title));
    chosen.show(place, state);
    for (const button of menu.children) button.setAttribute("aria-current", String(button.textContent === chosen.title));
  };
  for (const one of screens) {
    const button = element("button", one.title);
    button.type = "button";
    button.addEventListener("click", () => show(one));
    menu.append(button);
  }
  const head = element("header");
  head.append(element("h1", "Pulsar"), element("small", "version " + state.version));
  document.getElementById("app").replaceChildren(head, menu, place);
  show(screens[0]);
}
