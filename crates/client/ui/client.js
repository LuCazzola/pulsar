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

const words = repo => !repo.paused ? "Active on this computer" : repo.reason ? `Paused by Pulsar: ${repo.reason}` : "Paused";
function row(repo) {
  const row = made("li"), about = made("span"), turn = made("button");
  about.append(made("b", repo.repo), made("small", words(repo)));
  turn.className = "switch";
  turn.dataset.repo = repo.repo;
  turn.setAttribute("role", "switch");
  turn.setAttribute("aria-checked", String(!repo.paused));
  turn.setAttribute("aria-label", `${repo.repo} is active`);
  turn.onclick = () => act(repo.paused ? ["resume", {repo: repo.repo, reason: repo.reason}] : ["pause", {repo: repo.repo}]);
  row.append(about, turn);
  return row;
}

let busy = false;
async function act(asked) {
  if (busy) return;
  busy = true;
  let fault = "";
  try { await ask(...asked); } catch (why) { fault = why.message; }
  busy = false;
  await look();
  if (fault) tell(fault);
}
async function look() {
  try {
    const [{repos}, {version}] = await Promise.all([ask("repositories"), ask("version")]);
    const held = document.activeElement?.dataset.repo;
    at("list").replaceChildren(...repos.length ? repos.map(row) : [made("li", "None yet. In the folder of your project, run: pulsar setup")]);
    if (held) [...document.querySelectorAll(".switch")].find(one => one.dataset.repo === held)?.focus();
    at("version").textContent = `Version ${version}`;
    tell("");
  } catch (why) { tell(why.message); }
}
// The program calls this each time the window comes back.
window.shown = () => { if (!busy) look(); };

at("minimize").onclick = at("close").onclick = () => say("hide");
document.querySelector("header").onpointerdown = event => {
  if (event.button === 0 && !event.target.closest("button")) say("drag");
};
document.onkeydown = event => { if (event.key === "Escape") say("hide"); };
document.oncontextmenu = event => event.preventDefault();
look();
