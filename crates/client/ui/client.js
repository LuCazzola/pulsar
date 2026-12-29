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
const door = (title, small, to, key = to, first = () => {}) => {
  const one = made("li", "", {className: "door"}), whole = button(key, "", () => { first(); go(to); }, {className: "to"}), about = made("span");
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

// The places for jobs. `chosen` is the place whose own screen is open.
let chosen = "", changed;
const kinds = {here: "This computer", ssh: "SSH", slurm: "Slurm"}, units = {jobs: "jobs", hours: "hours", gpus: "GPUs", cpus: "CPUs", memory_gb: "GB", gpu_hours_week: "hours", disk_gb: "GB", result_gb: "GB"};
const sentence = text => text.charAt(0).toUpperCase() + text.slice(1), several = text => text.split(/\s+/).filter(Boolean);
const limitOf = (place, name) => place.limits.find(one => one.name === name)?.value ?? "";
// One act on a place, then the screen `to` with what the program said. A test goes on alone, and the screens show its lines.
async function onPlace(asked, to = "place") {
  const done = await wait(() => ask("place", asked), "Pulsar asks the place.");
  if (!done) return;
  await go(to);
  if (done.done) tell(done.done);
}
// The lines of the test that runs, or of the last one.
function lines(work, meanwhile = "It runs. A test can wait in the queue of a cluster.") {
  if (!work) return [];
  if (work.ok === null) soon();
  const now = words(work.ok === null ? meanwhile : work.ok ? "Done." : "It did not work.");
  now.setAttribute("role", "status");
  return [made("h2", work.title), now, ...work.lines.length ? [made("pre", work.lines.join("\n"))] : []];
}
function placeTest(place) {
  const gpus = input("gpus", "GPUs to test with", "text", "0"), typed = input("typed", `Type ${place.name} to allow the network`, "text");
  question("place", `Test ${place.name}?`, ["A small job runs there, and tries each lock of its box.",
    ...place.network ? ["This place gives its jobs the network. A job can then send away what it reads.", typed] : [], gpus],
  "Test", () => onPlace({act: "test", name: place.name, gpus: gpus.value(), typed: typed.value()}));
}
function placeLimits(place) {
  const fields = place.limits.map(one => [one, input(one.name, `${sentence(one.meaning)}${one.missing ? " · missing" : ""}`, "text", String(one.value ?? ""))]);
  // Only what the person changed goes.
  question("place", `Limits of ${place.name}`, fields.map(([, field]) => field), "Save", () => onPlace({act: "limit", name: place.name,
    limits: fields.filter(([one, field]) => field.value() !== String(one.value ?? "")).map(([one, field]) => `${one.name}=${field.value()}`)}));
}
function placeShare(place, project = "", jobs = limitOf(place, "jobs"), hours = limitOf(place, "gpu_hours_week")) {
  const which = input("project", "Repository as owner/name", "text"), many = input("jobs", "Jobs at the same time", "text", String(jobs)), gpu = input("hours", "GPU hours in 7 days", "text", String(hours));
  question("place", project ? `${project} at ${place.name}` : `Allow a repository at ${place.name}`, [...project ? [] : [which], many, gpu], "Save",
    () => onPlace({act: "share", name: place.name, project: project || which.value(), jobs: many.value(), gpu_hours_week: gpu.value()}));
}
function job(one) {
  const small = [[one.repo, one.issue ? `#${one.issue}` : "", one.stopping ? "stopping" : one.state].filter(Boolean).join(" · "), one.note];
  return row(one.name, small, ...one.active && !one.stopping ? [button(`stop ${one.id}`, "Stop", () =>
    question("place", `Stop ${one.name}?`, ["The job ends. Results that it did not save are lost."], "Yes, stop it", () => onPlace({act: "stop", job: one.id})))] : []);
}
// The usual fields first. The others have good values when they stay empty.
function addPlace() {
  const fields = {}, more = made("details", "", {className: "words"}), form = made("div");
  more.append(made("summary", "More"));
  const field = (where, key, label, value = "") => where.append((fields[key] = input(key, label, "text", value)).whole);
  const tick = (where, key, label) => {
    const whole = made("label", "", {className: "words tick"}), box = made("input", "", {type: "checkbox"});
    box.dataset.key = key;
    whole.append(box, label);
    where.append(whole);
    fields[key] = {value: () => box.checked};
  };
  field(form, "name", "Nickname, the only name that agents see");
  field(form, "ssh", "Host of your ~/.ssh/config. Empty: this computer");
  tick(form, "slurm", "It is the login computer of a Slurm cluster");
  field(form, "folder", "Folder there for the jobs alone");
  field(form, "projects", "Repositories that may use it, as owner/name");
  field(form, "jobs", "Jobs at the same time", "1");
  field(form, "hours", "The most hours for one job", "24");
  field(more, "engine", "Box: bwrap, docker, podman or apptainer");
  field(more, "images", "Images as name=pinned");
  field(more, "data", "Data folders as name=path");
  field(more, "programs", "For bwrap: folders with programs");
  field(more, "gpus", "GPUs to test with", "0");
  field(more, "about", "One line for the agents, with no private name");
  field(more, "hide", "Words that no agent reads");
  field(more, "account", "Slurm account");
  field(more, "partition", "Slurm partition");
  field(more, "qos", "Slurm QOS");
  tick(more, "network", "Jobs reach the network, and can send away what they read");
  field(more, "typed", "With the network: type the nickname again");
  question("places", "Add a place", [form, more, "Put a space between two values. Pulsar then tests the place with a small job."], "Add and test", () => {
    const asked = Object.fromEntries(Object.entries(fields).map(([key, one]) => [key, one.value()]));
    for (const key of ["projects", "images", "data", "programs", "hide"]) asked[key] = several(asked[key]);
    return onPlace({act: "add", ...asked}, "places");
  });
}
const tests = {never: "Not tested.", failed: "The last test failed.", passed: "The last test passed.", changed: "The file changed since the last test."};

// Each screen: its title, and its parts.
const screens = {
  home: async () => {
    const [{repos}, {version}] = await Promise.all([ask("repositories"), ask("version")]);
    at("version").textContent = `Version ${version}`;
    return ["", made("h2", "Repositories"),
      list(...repos.length ? repos.map(repository) : [row("None yet", "In the folder of your project, run: pulsar setup")]),
      made("h2", "This computer"), list(door("Phones", "Sign in, and lock a lost one out", "phones"), door("Accounts", "Logins, and what was spent", "accounts"), door("Places", "Computers and clusters for jobs", "places"), door("Health", "Check the setup, and repair it", "health"))];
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
  places: async () => {
    const {list: all, faults, damaged, work} = await ask("places");
    const shown = all.map(one => door(one.name, `${kinds[one.kind] ?? one.kind} · ${one.state}${one.active ? ` · ${one.active} now` : ""}`, "place", `place ${one.name}`, () => { chosen = one.name; }));
    return ["Places", list(...shown.length ? shown : [row("None yet", "Jobs of your squads run at a place, such as a computer with a GPU")]),
      ...faults.map(one => words(`${one.name} is not used: ${one.why}`)), ...damaged.map(words), button("add", "Add a place", addPlace, {disabled: work?.ok === null}), ...lines(work)];
  },
  place: async () => {
    const {list: all, work} = await ask("places"), place = all.find(one => one.name === chosen);
    if (!place) return [chosen, words("This place is gone.")];
    const most = limitOf(place, "gpu_hours_week"), wrong = place.verdict.filter(([held]) => !held).map(([, what]) => what);
    const state = row(sentence(place.state), [[kinds[place.kind] ?? place.kind, place.engine, place.network ? "with the network" : "no network"].join(" · "), place.about, place.why && `It takes no job: ${place.why}`,
      `GPU hours in 7 days: ${place.used.toFixed(1)}${most ? ` of ${most}` : ""}`]);
    if (place.login) state.firstChild.append(made("small", "It needs a login. In a terminal, run:"), made("code", place.login));
    return [place.name, list(state, row("Test", [tests[place.tested], ...wrong.map(what => `Failed: ${what}`)], button("test", "Test", () => placeTest(place), {disabled: work?.ok === null}))), ...lines(work),
      ...place.jobs.length ? [made("h2", "Jobs"), list(...place.jobs.map(job))] : [],
      made("h2", "Limits"), list(...place.limits.map(one => row(sentence(one.meaning), one.value == null ? "Missing" : `${one.value} ${units[one.name] ?? ""}`))), button("limits", "Change the limits", () => placeLimits(place)),
      made("h2", "Repositories"), list(...place.shares.map(one => row(one.project, `${one.jobs} jobs at once · ${one.used.toFixed(1)} of ${one.gpu_hours_week} GPU hours in 7 days`, button(`share ${one.project}`, "Change", () => placeShare(place, one.project, one.jobs, one.gpu_hours_week)))),
        ...place.unallowed.map(one => row(one, "Not allowed yet", button(`share ${one}`, "Allow", () => placeShare(place, one))))), button("allow", "Allow a repository", () => placeShare(place)),
      button("remove", "Remove this place", () => question("place", `Remove ${place.name}?`, ["Jobs no longer go there. A place with a job that runs stays."], "Yes, remove it", () => onPlace({act: "remove", name: place.name}, "places")))];
  },
  versions: async () => {
    const now = await ask("versions"), {work, found} = now, runs = work?.ok === null, newer = found?.newer;
    if (work) changed = work;
    // The program that answers is the old one still. The next question starts the new one, which knows no lines of before.
    if (work && !runs && now.installed && now.installed !== now.running) setTimeout(() => { say("renew"); look(); });
    at("version").textContent = `Version ${now.installed ?? now.running}`;
    const about = newer ? `Version ${newer} is there` : found ? "This is the newest version" : "Each release has the owner's seal, which Pulsar checks";
    const next = newer ? button("next", `Update to ${newer}`, () => act(["change", {act: "update"}]), {disabled: runs})
      : button("next", "Look for an update", () => act(["change", {act: "look-for-update"}]), {disabled: runs});
    const back = now.back && button("before", `Go back to ${now.back}`, () => question("versions", `Go back to ${now.back}?`,
      ["Your repositories, phones and places stay as they are.", "An older version may not know this window. The way forward again then stands here, as a command for a terminal."],
      "Yes, go back", async () => { if (await wait(() => ask("change", {act: "go-back"}))) go("versions"); }), {disabled: runs});
    return ["Updates", list(row(`Version ${now.installed ?? now.running}`, about)), ...newer ? found.news.map(words) : [], next, ...back ? [back] : [], ...lines(changed, "It runs.")];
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
function input(key, label, type, value = "") {
  const whole = made("label", label, {className: "words"}), field = made("input", "", {type, value, autocomplete: "off", spellcheck: false});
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
  if (to !== "question") up = to === "place" ? "places" : "home";
  at("main").scrollTop = 0;
  // The keyboard starts at the way back, which changes nothing, or at the first field.
  return look().then(() => (at("main").querySelector("input") ?? at("main").querySelector("button"))?.focus());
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

at("updates").onclick = () => { if (!busy) go("versions"); };
at("minimize").onclick = at("close").onclick = () => say("hide");
document.querySelector("header").onpointerdown = event => {
  if (event.button === 0 && !event.target.closest("button")) say("drag");
};
document.onkeydown = event => { if (event.key === "Escape") here === "home" ? say("hide") : busy || go(up); };
document.oncontextmenu = event => { if (event.target.tagName !== "INPUT") event.preventDefault(); }; // a token is pasted
look();
