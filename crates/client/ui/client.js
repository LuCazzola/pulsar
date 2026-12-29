// The page of the window. It asks `pulsar` through its program, and each word that comes back becomes text, never markup.
const at = id => document.getElementById(id), say = word => window.ipc.postMessage(word), open = new Map();
let last = 0;

// One question for `pulsar`. Its answer, or a fault in words.
const ask = (what, more = {}) => new Promise((good, bad) => {
  open.set(++last, {good, bad});
  say(JSON.stringify({id: last, ask: what, ...more}));
});
// The program calls this with each answer, and with null when `pulsar` is gone.
window.heard = answer => {
  if (answer === null) {
    for (const {bad} of open.values()) bad(new Error("Pulsar does not answer. In a terminal, run: pulsar doctor"));
    return open.clear();
  }
  const waits = open.get(answer.id);
  open.delete(answer.id);
  if (waits) typeof answer.fault === "string" ? waits.bad(new Error(answer.fault)) : waits.good(answer.answer);
};

const made = (name, text = "", more = {}) => Object.assign(document.createElement(name), {textContent: text}, more);
const tell = fault => { at("fault").hidden = !fault; at("fault").textContent = fault; };
// `key` names a control, so that the keyboard is still on it after the screen was drawn again.
const button = (key, text, onclick, more = {}) => {
  const one = made("button", text, {className: "do", onclick, ...more});
  one.dataset.key = key;
  return one;
};
const row = (title, small, ...more) => {
  const one = made("li"), about = made("span");
  about.append(made("b", title), ...[small].flat().filter(Boolean).map(text => made("small", text)));
  one.append(about, ...more);
  return one;
};
// A row that leads to another screen.
const door = (title, small, to) => {
  const one = made("li", "", {className: "door"}), whole = button(to, "", () => go(to), {className: "to"}), about = made("span");
  about.append(made("b", title), made("small", small));
  whole.append(about, made("i", "›"));
  one.append(whole);
  return one;
};
const list = (...rows) => { const one = made("ul"); one.append(...rows); return one; };
const words = text => made("p", text, {className: "words"});

const state = repo => !repo.paused ? "Active on this computer" : repo.reason ? `Paused by Pulsar: ${repo.reason}` : "Paused";
function repository(repo) {
  const turn = button(`turn ${repo.repo}`, "", () =>
    act(repo.paused ? ["resume", {repo: repo.repo, reason: repo.reason}] : ["pause", {repo: repo.repo}]), {className: "switch"});
  turn.setAttribute("role", "switch");
  turn.setAttribute("aria-checked", String(!repo.paused));
  turn.setAttribute("aria-label", `${repo.repo} is active`);
  return row(repo.repo, state(repo), turn);
}

function account(one) {
  if (one.fault) return row(one.repo, one.fault);
  const all = (one.spending.rows ?? [])[0], more = [];
  if (!one.logged_in) {
    // The words before the first ": " say where to run the command that stands after it.
    const [say, ...command] = one.login_step.split(": ");
    more.push(made("small", command.length ? `Logged out. ${say}:` : one.login_step), made("code", command.join(": ")));
  }
  if (one.wait) more.push(made("small", one.wait.fault ?? `At its usage limit until ${one.wait.until}`));
  if (one.wait?.until) more.push(button(`wait ${one.repo}`, "End the wait", () => act(["wait", {repo: one.repo}])));
  if (one.others.length) {
    const pick = made("select");
    pick.dataset.key = `pick ${one.repo}`;
    pick.setAttribute("aria-label", `Account of ${one.repo}`);
    pick.append(...[one.folder, ...one.others].map(folder => new Option(folder, folder)));
    pick.onchange = () => act(["account", {repo: one.repo, folder: pick.value}]);
    more.push(pick);
  }
  const spent = one.spending.fault ?? (all ? `Today ${all.today} · 7 days ${all.week}` : "No session has run here yet");
  const shown = row(one.repo, [...one.others.length ? [] : [one.folder], spent]);
  shown.firstChild.append(...more.filter(part => part.textContent || part.tagName === "SELECT"));
  return shown;
}

const marks = {good: ["✓", "Good"], note: ["i", "Note"], wrong: ["!", "Wrong"]};
function item(one) {
  const [sign, name] = marks[one.found], mark = made("i", sign, {className: one.found}), more = [];
  mark.setAttribute("role", "img");
  mark.setAttribute("aria-label", name);
  if (one.repair) more.push(button(`repair ${one.repo} ${one.repair}`, "Repair", () => act(["repair", {repo: one.repo, act: one.repair}])));
  const shown = row(one.name, [one.repo, one.found === "good" ? "" : one.words], ...more);
  shown.prepend(mark);
  return shown;
}

// Each screen: its title, and its parts.
const screens = {
  home: async () => {
    const [{repos}, {version}] = await Promise.all([ask("repositories"), ask("version")]);
    at("version").textContent = `Version ${version}`;
    return ["", made("h2", "Repositories"),
      list(...repos.length ? repos.map(repository) : [row("None yet", "In the folder of your project, run: pulsar setup")]),
      made("h2", "This computer"), list(door("Accounts", "Logins, and what was spent", "accounts"), door("Health", "Check the setup, and repair it", "health"))];
  },
  accounts: async () => {
    const {repos} = await ask("accounts");
    const meaning = [...new Set(repos.map(one => one.meaning).filter(Boolean))].map(words);
    return ["Accounts", repos.length ? list(...repos.map(account)) : words("No repository is linked yet."), ...meaning];
  },
  health: async () => {
    const now = await ask("health"), check = () => act(["check"]);
    const start = button("check", now ? "Check again" : "Check now", check, {disabled: !!now?.running});
    if (!now) return ["Health", words("The check asks GitHub and this computer. It changes nothing."), start];
    if (now.running) soon();
    const wrong = now.items.filter(one => one.found === "wrong"), rest = now.items.filter(one => one.found !== "wrong");
    const count = words(now.running ? "The check runs …" : wrong.length ? `${wrong.length} wrong` : "All good");
    count.setAttribute("role", "status");
    return ["Health", count, list(...[...wrong, ...rest].map(item)), start];
  },
};

let here = "home", drawn = 0, busy = false, timer;
const go = to => { here = to; at("main").scrollTop = 0; look().then(() => at("main").querySelector("button")?.focus()); };
const soon = () => { clearTimeout(timer); timer = setTimeout(look, 500); };
async function look() {
  const mine = ++drawn, was = here;
  try {
    const [title, ...parts] = await screens[was]();
    if (mine !== drawn) return; // a newer look draws
    const held = document.activeElement?.dataset.key;
    const back = title ? [button("back", "‹ Back", () => go("home"), {className: "back"}), made("h2", title)] : [];
    at("screen").replaceChildren(...back, ...parts);
    if (held) [...document.querySelectorAll("[data-key]")].find(one => one.dataset.key === held)?.focus();
    tell("");
  } catch (why) { if (mine === drawn) tell(why.message); }
}
async function act(asked) {
  if (busy) return;
  busy = true;
  let fault = "";
  try { await ask(...asked); } catch (why) { fault = why.message; }
  busy = false;
  await look();
  if (fault) tell(fault);
}
// The program calls this each time the window comes back.
window.shown = () => { if (!busy) look(); };

at("minimize").onclick = at("close").onclick = () => say("hide");
document.querySelector("header").onpointerdown = event => {
  if (event.button === 0 && !event.target.closest("button")) say("drag");
};
document.onkeydown = event => { if (event.key === "Escape") here === "home" ? say("hide") : go("home"); };
document.oncontextmenu = event => event.preventDefault();
look();
