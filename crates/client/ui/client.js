// The page of the window. It asks `pulsar` through its program, and each word that comes back becomes text, never markup.
const at = id => document.getElementById(id), say = word => window.ipc.postMessage(word), open = new Map();
let last = 0;

// One question for `pulsar`. Its answer, or a fault in words.
const ask = (what, more) => new Promise((good, bad) => {
  open.set(++last, {good, bad});
  say(JSON.stringify({id: last, ask: more ? {[what]: more} : what}));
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

// The words of a device, and the one act on it.
const standing = {"signed-in": "Signed in", ended: "Its token has ended", again: "It must scan a new code"};
const device = one => row(one.name, [`${standing[one.standing] ?? "Not known"} · token ends ${one.ends}`, `Last seen: ${one.last}`],
  button(`out ${one.name}`, "Lock out", () => lockOut(one.name)));

async function lockOut(name) {
  const follows = await wait(() => ask("what-follows", {name}));
  if (!follows) return;
  question("phones", `Lock out ${name}?`, [
    "The page gets a new secret. Nothing that this device does counts any more.",
    follows.others.length ? `These must scan a new code: ${follows.others.join(", ")}.` : "",
    "A device that signed in from another computer must scan a new code too.",
    "Each other computer of yours needs the new code. Here, run: pulsar page --code",
    `At the end you delete the token ${follows.token} on GitHub.`,
  ], "Yes, lock it out", async () => {
    const done = await wait(() => ask("lock-out", {name}), `Locking out ${name}. This waits for GitHub.`);
    if (done) question("phones", `${name} is locked out`, [`Now delete the token ${done.token} on GitHub. The page for it opens in your browser:`, done.tokens, ...done.notes]);
  });
}

function onPage(one) {
  const turn = button(`page ${one.repo}`, "", () => one.on
    ? question("phones", `Take ${one.repo} off the page?`, ["The page shows it no more, and sends it no more requests from this computer."], "Yes, take it off",
      async () => { if (await wait(() => ask("take-off", {repo: one.repo}), "This waits for GitHub.")) go("phones"); })
    : putOn(one.repo), {className: "switch"});
  turn.setAttribute("role", "switch");
  turn.setAttribute("aria-checked", String(one.on));
  turn.setAttribute("aria-label", `${one.repo} is on the page`);
  return row(one.repo, one.on ? "On the page" : "Not on the page", turn);
}
async function putOn(repo, create = "", code = "") {
  const done = await wait(() => ask("put-on", {repo, create, code}), "This waits for GitHub, and can take some minutes.");
  if (!done) return;
  if (done.needs === "repository") {
    return question("phones", "Make a private repository?", [`Pulsar makes ${done.repository} on your GitHub account. It holds what the page shows, sealed.`],
      "Yes, make it", () => putOn(repo, done.repository, code));
  }
  if (done.needs === "code") {
    const typed = input("code", "The code of your other computer", "password");
    return question("phones", "Another computer seals the page", ["On that computer, run: pulsar page --code", done.why, typed], "Use this code", () => putOn(repo, create, typed.value()));
  }
  go("phones");
}

// The characters that open the code are made here, so no answer of the program holds them. 256 is 8 times 32.
const LETTERS = "23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
const newLetters = () => Array.from(crypto.getRandomValues(new Uint8Array(12)), byte => LETTERS[byte % 32]).join("");
// Black on white, with a quiet zone of 4 around it.
function drawCode(rows) {
  const drawing = (name, more) => {
    const one = document.createElementNS("http://www.w3.org/2000/svg", name);
    for (const [key, value] of Object.entries(more)) one.setAttribute(key, value);
    return one;
  };
  const size = rows.length + 8, whole = drawing("svg", {viewBox: `0 0 ${size} ${size}`, role: "img", "aria-label": "The code that your phone scans", "shape-rendering": "crispEdges"});
  const dark = rows.flatMap((row, y) => [...row].map((one, x) => one === "1" ? `M${x + 4} ${y + 4}h1v1h-1z` : "")).join("");
  whole.append(drawing("rect", {width: size, height: size, fill: "#fff"}), drawing("path", {d: dark, fill: "#000"}));
  whole.classList.add("code");
  return whole;
}
function addPhone() {
  const name = input("name", "Nickname, such as my-phone", "text"), token = input("token", "Token from GitHub", "password");
  const form = button("form", "Make the token on GitHub", async () => {
    const made = await wait(() => ask("form", {name: name.value()}));
    if (made) tell(`GitHub's form is open in your browser. At “Repository access” choose only ${made.repository}.`);
  });
  question("phones", "Add a phone", [name, form, token], "Show the code", async () => {
    const letters = newLetters(), pasted = token.value();
    token.clear(); // the token leaves the field at once
    const made = await wait(() => ask("add-phone", {name: name.value(), token: pasted, letters}), "Pulsar tries what the token may do. This can take some minutes.");
    if (!made) return;
    const typed = Object.assign(words(letters.replace(/(.{4})(?=.)/g, "$1-")), {className: "letters"});
    question("phones", "Scan it with your phone", [drawCode(made.code), "Then type these 12 characters on the phone. Show them to nobody else.", typed]);
  });
}

// Each screen: its title, and its parts.
const screens = {
  home: async () => {
    const [{repos}, {version}] = await Promise.all([ask("repositories"), ask("version")]);
    at("version").textContent = `Version ${version}`;
    return ["", made("h2", "Repositories"),
      list(...repos.length ? repos.map(repository) : [row("None yet", "In the folder of your project, run: pulsar setup")]),
      made("h2", "This computer"), list(door("Phones", "Sign in, and lock a lost one out", "phones"), door("Accounts", "Logins, and what was spent", "accounts"), door("Health", "Check the setup, and repair it", "health"))];
  },
  phones: async () => {
    const [page, {devices, unnamed}] = await Promise.all([ask("page"), ask("phones")]);
    const known = [...devices.map(device), ...unnamed ? [row("Not known", `Signed in before pulsar kept this list · token ends ${unnamed.ends}`)] : []];
    const repos = page.repos.length ? list(...page.repos.map(onPage)) : words("No repository is linked yet.");
    if (!page.set_up) return ["Phones", words("The control page shows your squads on your phone. What it shows is sealed, so GitHub cannot read it. First, put a repository on the page."), repos];
    return ["Phones", list(...known.length ? known : [row("None yet", "No phone signed in from this computer")]),
      button("add", "Add a phone", addPhone), made("h2", "Repositories on the page"), repos];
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

// One thing to say or to ask, over the screen `from`. It stays as it is until the person acts.
function question(from, title, parts, yes, act) {
  const shown = parts.filter(Boolean).map(part => typeof part === "string" ? words(part) : part.whole ?? part);
  const last = button("yes", yes ?? "Done", act ?? (() => go(from)));
  screens.question = async () => [title, ...shown, last];
  up = from;
  go("question");
}
// A field with its name. Return presses the last button.
function input(key, label, type) {
  const whole = made("label", label, {className: "words"}), field = made("input", "", {type, autocomplete: "off", spellcheck: false});
  field.dataset.key = key;
  field.onkeydown = event => { if (event.key === "Enter") document.querySelector("[data-key=yes]").click(); };
  whole.append(field);
  return {whole, value: () => field.value.trim(), clear: () => { field.value = ""; }};
}
// Ask while the controls rest. Nothing comes back after a fault, which the window shows.
async function wait(asks, meanwhile = "") {
  if (busy) return;
  busy = true;
  tell(meanwhile);
  document.body.classList.add("busy");
  let fault = "";
  try { return await asks(); } catch (why) { fault = why.message; } finally {
    busy = false;
    document.body.classList.remove("busy");
    tell(fault);
  }
}

let here = "home", up = "home", drawn = 0, busy = false, timer;
const go = to => {
  here = to;
  if (to !== "question") up = "home";
  at("main").scrollTop = 0;
  // The keyboard starts at the way back, which changes nothing, or at the first field.
  look().then(() => (at("main").querySelector("input") ?? at("main").querySelector("button"))?.focus());
};
const soon = () => { clearTimeout(timer); timer = setTimeout(look, 500); };
async function look() {
  const mine = ++drawn, was = here;
  try {
    const [title, ...parts] = await screens[was]();
    if (mine !== drawn) return; // a newer look draws
    const held = document.activeElement?.dataset.key;
    const back = title ? [button("back", "‹ Back", () => { if (!busy) go(up); }, {className: "back"}), made("h2", title)] : [];
    at("screen").replaceChildren(...back, ...parts);
    if (held) [...document.querySelectorAll("[data-key]")].find(one => one.dataset.key === held)?.focus();
    tell("");
  } catch (why) { if (mine === drawn) tell(why.message); }
}
async function act(asked) {
  if (busy) return;
  const done = await wait(() => ask(...asked)), fault = done === undefined && at("fault").textContent;
  await look();
  if (fault) tell(fault);
}
// The program calls this each time the window comes back.
window.shown = () => { if (!busy) look(); };

at("minimize").onclick = at("close").onclick = () => say("hide");
document.querySelector("header").onpointerdown = event => {
  if (event.button === 0 && !event.target.closest("button")) say("drag");
};
document.onkeydown = event => { if (event.key === "Escape") here === "home" ? say("hide") : busy || go(up); };
document.oncontextmenu = event => { if (event.target.tagName !== "INPUT") event.preventDefault(); }; // a token is pasted
look();
