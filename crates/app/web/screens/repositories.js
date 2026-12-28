// The screens of the repositories: link one, pause it, take it off this computer, and say yes to changed settings. Each
// word from the computer becomes text, and the program checks each yes.
addScreen("Repositories", repositoriesScreen);

const repoButton = (text, of, click) => {
  const made = element("button", text);
  made.type = "button";
  if (of) made.setAttribute("aria-label", text + " of " + of);
  made.addEventListener("click", click);
  return made;
};

// An answer of the program, or its fault in words. Each word of the request goes in a header, percent-encoded.
async function repoAsk(method, address, words = {}) {
  const headers = {};
  for (const [name, value] of Object.entries(words)) headers["X-" + name] = encodeURIComponent(value);
  const answer = JSON.parse(await (method === "GET" ? window.get(address, headers) : window.post(address, headers)));
  if (answer.fault && method !== "GET") throw new Error(answer.fault);
  return answer;
}

function repositoriesScreen(screen) {
  const whole = element("div"), said = classed(element("div"), "said box"), form = classed(element("form"), "box fields");
  const link = element("div"), list = element("div");
  whole.className = "repos";
  said.tabIndex = -1;
  said.setAttribute("aria-live", "polite");
  link.setAttribute("aria-live", "polite");
  const label = element("label", "Folder of your project, from /"), folder = element("input");
  folder.type = "text";
  folder.required = true;
  folder.spellcheck = false;
  label.append(folder);
  const submit = classed(element("button", "Link it"), "go single");
  submit.type = "submit";
  form.append(label, submit);
  // What "Link a repository" opens: the projects to pick from, and the typed path for one at another place.
  const pick = element("div");
  pick.hidden = true;
  const show = (open) => {
    pick.hidden = !open;
    linkOne.setAttribute("aria-expanded", String(open));
  };
  const linkOne = repoButton("Link a repository", "", () => {
    show(pick.hidden);
    if (!pick.hidden) look().catch((fault) => tell("Not done", fault.message));
  });
  linkOne.className = "go single";
  linkOne.setAttribute("aria-expanded", "false");
  list.append(classed(element("p", "Reading the repositories. This takes a moment."), "state"));
  const near = element("div"), far = element("div");
  near.setAttribute("aria-live", "polite");
  far.setAttribute("aria-live", "polite");
  pick.append(
    box("div", "part", element("h3", "On this computer"), near),
    box("div", "part", element("h3", "Not on this computer yet"), repoButton("From GitHub", "", () => fromGithub()), far),
    box("div", "part", element("h3", "At another place"), form),
  );
  whole.append(said, box("div", "part", linkOne), pick, link, box("div", "part", element("h3", "Linked here"), list));
  screen.append(whole);

  const tell = (title, text) => {
    said.replaceChildren(element("h3", title), prose("p", text));
    said.focus();
  };
  // Each act says how it ended, and the list is drawn again as it is now.
  const act = async (address, words) => {
    try {
      const answer = await repoAsk("POST", address, words);
      if (answer.done) tell("Done", answer.done);
      await draw();
    } catch (fault) {
      tell("Not done", fault.message);
    }
  };

  // The program holds its lock before GitHub has said whether another computer has the supervisor. So a start is watched
  // for some seconds, and its reason is said.
  const supervise = async (repo, hours) => {
    await act("/repositories/supervise", {repo, hours});
    for (let left = 10; left > 0 && whole.isConnected !== false; left--) {
      await new Promise((done) => setTimeout(done, 1000));
      const {repos} = await repoAsk("GET", "/repositories/list").catch(() => ({repos: []}));
      const now = repos.find((one) => one.repo === repo)?.supervisor;
      if (!now?.failed || now.on) continue;
      tell("Not done", now.failed);
      return draw().catch((fault) => tell("No answer", fault.message));
    }
  };

  // What an act shows before its yes.
  const open = async (address, words, show) => {
    try {
      show(await repoAsk("POST", address, words));
    } catch (fault) {
      tell("Not done", fault.message);
    }
  };

  const draw = async () => {
    const {repos, fault} = await repoAsk("GET", "/repositories/list");
    if (fault) throw new Error(fault);
    list.className = "cards";
    list.replaceChildren(...repos.map((repo) => repoCard(repo, act, open, supervise)));
    if (!repos.length) list.append(element("p", "No repository is linked on this computer yet. Press Link a repository."));
  };

  let seen = "", polling = false;
  const follow = async () => {
    const now = await repoAsk("GET", "/link");
    const text = JSON.stringify(now);
    // Drawn only when it changed, so that a question keeps the place of the keyboard.
    if (text !== seen) {
      seen = text;
      linkPart(link, now, act, open);
      if (!now.running && now.steps.length) await draw();
    }
    if (now.running && !polling && whole.isConnected !== false) {
      polling = true;
      setTimeout(() => {
        polling = false;
        follow().catch((fault) => tell("No answer", fault.message));
      }, 1000);
    }
  };
  const begin = async (address, words) => {
    try {
      await repoAsk("POST", address, words);
      show(false);
      tell("Started", "The link runs. Its steps come below.");
      seen = "";
      await follow();
    } catch (fault) {
      tell("Not done", fault.message);
    }
  };
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    await begin("/link/start", {folder: folder.value});
  });

  const state = (text) => classed(element("p", text), "state");
  const look = async () => {
    near.replaceChildren(state("Looking in your home folder."));
    const {projects, stopped} = await repoAsk("POST", "/link/found");
    const rows = projects.map((one) => {
      const button = repoButton("Link it", one.repo + " in " + one.shown, () => begin("/link/start", {folder: one.folder}));
      button.className = "go";
      return box("li", "", element("strong", one.repo), state(one.shown), button);
    });
    near.replaceChildren(rows.length ? box("ul", "rows", ...rows) : state("No project that can be linked was found in your home folder."));
    if (stopped) near.append(state("The search stopped at its limit of depth or time. Type the folder of a project that is not here."));
  };

  // The yes to the folder comes before a clone.
  const where = async (repo, panel) => {
    try {
      const at = await repoAsk("POST", "/link/where", {repo});
      const no = repoButton("Not now", repo, () => panel.replaceChildren());
      if (at.same) {
        panel.replaceChildren(prose("p", at.shown + " is a copy of this repository already."),
          box("div", "act", repoButton("Link it", repo + " in " + at.shown, () => begin("/link/start", {folder: at.folder})), no));
      } else if (at.there) {
        panel.replaceChildren(element("p", at.shown + " is there already, and it is something else. Pulsar does not write into it."));
      } else {
        const yes = repoButton("Clone and link", repo, () => begin("/link/clone", {repo}));
        yes.className = "go";
        panel.replaceChildren(element("p", "Pulsar copies " + repo + " into the new folder " + at.shown + ", then links it."), box("div", "act", yes, no));
      }
    } catch (fault) {
      tell("Not done", fault.message);
    }
  };
  const fromGithub = async () => {
    far.replaceChildren(state("Asking GitHub."));
    try {
      const {repos, login, fault} = await repoAsk("POST", "/link/from-github").catch((error) => ({fault: error.message}));
      if (fault) return far.replaceChildren(classed(prose("p", fault), "warning"));
      if (login) return far.replaceChildren(element("p", "Log in to GitHub first. Run this in a terminal, then press From GitHub again:"), command(login));
      if (!repos.length) return far.replaceChildren(state("GitHub has no other repository that you may administer."));
      const label = element("label", "Filter the repositories"), filter = element("input");
      filter.type = "search";
      label.append(filter);
      const rows = repos.map((repo) => {
        const panel = element("div");
        const item = box("li", "", element("strong", repo), repoButton("Pick", repo, () => where(repo, panel)), panel);
        return {repo, item};
      });
      filter.addEventListener("input", () => {
        for (const {repo, item} of rows) item.hidden = !repo.toLowerCase().includes(filter.value.trim().toLowerCase());
      });
      far.replaceChildren(label, box("ul", "rows", ...rows.map((row) => row.item)));
    } catch (fault) {
      tell("Not done", fault.message);
    }
  };
  draw().then(follow).catch((fault) => {
    list.replaceChildren(classed(element("p", "The repositories are not shown. Open the app again with its icon."), "state"));
    tell("No answer", fault.message);
  });
}

function repoCard(one, act, open, supervise) {
  const made = element("article"), panel = classed(element("div"), "said");
  const active = repoButton("", "", () => (one.paused
    ? act("/repositories/resume", {repo: one.repo, reason: one.reason})
    : act("/repositories/pause", {repo: one.repo})));
  active.className = "sw";
  active.setAttribute("role", "switch");
  active.setAttribute("aria-checked", String(!one.paused));
  active.setAttribute("aria-label", "Active: " + one.repo);
  made.append(box("div", "head", element("h3", one.repo), active));
  const state = !one.paused ? "Active" : one.reason ? "Stopped by pulsar: " + one.reason : "Paused by you";
  made.append(classed(prose("p", state), one.paused ? "tag bad" : "tag good"));
  made.append(element("p", one.squads.length ? "Squads: " + one.squads.join(", ") : "No squad runs here."));
  const account = one.account;
  made.append(classed(prose("p", account.fault || account.word + ": " + account.folder + (account.logged_in ? "" : " (not logged in)")), "state"));
  const off = repoButton("Take it off this computer", one.repo, () =>
    open("/repositories/what-goes", {repo: one.repo}, ({text, seen}) => {
      const keep = repoButton("Keep it", one.repo, () => panel.replaceChildren());
      const yes = repoButton("Yes, take it off", one.repo, () => act("/repositories/remove", {repo: one.repo, seen}));
      yes.className = "halt";
      panel.replaceChildren(element("pre", text), box("div", "act", yes, keep));
    }));
  off.className = "halt";
  made.append(supervisorPart(one, act, supervise));
  const acts = box("div", "act");
  if (one.waits) {
    acts.append(repoButton("Changed settings", one.repo, () =>
      open("/repositories/look", {repo: one.repo}, (look) => lookPart(panel, look, act, open))));
  }
  acts.append(more("More for " + one.repo, off));
  made.append(acts, panel);
  return made;
}

// The supervisor of a repository: on for one of four lengths, until a time, or off. The computer checks each word.
const LENGTHS = [4, 8, 12, 24];
function supervisorPart(one, act, supervise) {
  const {on, ending, until, started, failed} = one.supervisor, lengths = box("div", "lengths");
  const toggle = repoButton("", "", () => {
    if (on) return act("/repositories/supervise-off", {repo: one.repo, started});
    lengths.hidden = !lengths.hidden;
    toggle.setAttribute("aria-expanded", String(!lengths.hidden));
  });
  toggle.className = "sw";
  toggle.setAttribute("role", "switch");
  toggle.setAttribute("aria-checked", String(on));
  toggle.setAttribute("aria-label", "Supervisor: " + one.repo);
  if (!on) toggle.setAttribute("aria-expanded", "false");
  lengths.hidden = true;
  const choice = (hours) => repoButton(hours + " hours", "the supervisor of " + one.repo, () => supervise(one.repo, hours));
  // Two in a row, as each group of buttons of the app is.
  lengths.append(box("div", "act", ...LENGTHS.slice(0, 2).map(choice)), box("div", "act", ...LENGTHS.slice(2).map(choice)));
  const said = on ? "Supervisor: on until " + until
    : ending ? "Supervisor: off. The last time still ends: you can switch it on again in 2 minutes at most." : failed ? "Supervisor: off. The last start failed: " + failed : "Supervisor: off";
  return box("div", "supervisor", box("div", "head", classed(prose("p", said), failed && !on ? "warning" : "state"), toggle), lengths);
}

// The parts of a new value that the old one does not have are marked.
function compared(title, value, other) {
  const shown = element("pre");
  if (value == null) shown.textContent = "not set";
  else if (other === undefined) shown.textContent = value;
  else {
    const had = new Set(String(other ?? "").split(/\n|, /));
    shown.append(...String(value).split(/(\n|, )/).map((part) => element(had.has(part) || part === "\n" || part === ", " ? "span" : "mark", part)));
  }
  return box("div", "", element("strong", title), shown);
}

// The changed settings: each one is opened by itself, and only then there is a yes.
function lookPart(panel, look, act, open) {
  if (!look.changes.length && !look.branch) {
    panel.replaceChildren(element("p", "No setting waits for your yes."));
    return;
  }
  const waiting = new Set(look.changes.map((_, number) => number));
  const yes = repoButton(
    look.branch ? "Use settings and branch" : "Use these settings",
    look.repo,
    () => act("/repositories/accept", {look: look.look, branch: look.branch}),
  );
  yes.className = "go single";
  const why = classed(element("p"), "state");
  const count = () => {
    yes.disabled = waiting.size > 0;
    why.textContent = waiting.size ? "Open " + waiting.size + " more first." : "";
  };
  count();
  const changes = look.changes.map((name, number) => {
    const item = element("div"), more = element("div");
    const show = repoButton("Open", "", () =>
      open("/repositories/open", {look: look.look, change: number}, (one) => {
        if (one.text !== undefined) more.replaceChildren(element("pre", one.text));
        else {
          more.replaceChildren(
            prose("p", one.sentence || one.name),
            element("small", one.name),
            box("div", "sides", compared("Before", one.before), compared("After", one.after, one.before ?? null)),
          );
        }
        waiting.delete(number);
        count();
      }));
    show.setAttribute("aria-label", "Open " + name + " of " + look.repo);
    item.append(box("div", "head", element("small", name), show), more);
    return item;
  });
  const head = [element("p", "Settings at commit " + look.commit + ". Open each one before you say yes.")];
  if (look.branch) {
    head.push(element("p", "GitHub's default branch is " + look.branch + " now, and it was " + look.old_branch + ". Say yes only when you made this change."));
  }
  panel.replaceChildren(box("div", "look", ...head, ...changes, box("div", "last", yes, why)));
}

// The word and the mark of each state of a step.
const LINK_STATES = {pass: ["Done", "✓", "done"], todo: ["To do", "○", ""], you: ["Your turn", "→", "yours"],
  FAIL: ["Failed", "✗", "failed"], wait: ["Waits", "○", ""]};
// What the two answers to a question do.
const ANSWERS = {plan: ["Start the link", "Not now"], command: ["Run it", "Not now"], settings: ["Go on", "Not now"],
  "control-page": ["Set it up", "Not now"]};

// The steps of a link, and the question that waits.
function linkPart(place, now, act, open) {
  place.className = "";
  if (!now.running && !now.steps.length && !now.fault) {
    place.replaceChildren();
    return;
  }
  const steps = classed(element("ul"), "steps");
  for (const step of now.steps) {
    const item = element("li");
    if (step.kind === "gate") {
      const [word, mark, kind] = LINK_STATES[step.state] || [step.state, "○", ""];
      item.className = kind;
      item.append(classed(element("span", mark), "mark"), element("strong", word + ": " + step.name), prose("span", step.words));
    } else if (step.kind === "merge") item.append(prose("span", "Merge the pull request. The link goes on by itself after it."), githubLink("Open on GitHub", step.address));
    else if (step.kind === "can-go") item.append(element("strong", "You can go now."), element("span", " The checks run, then the timers are made."));
    else if (step.kind === "command") item.append(prose("span", "Run this in a terminal, because " + step.words + ":"));
    else if (step.kind === "end") item.append(element("strong", step.passed === step.of ? "All gates pass." : step.passed + " of " + step.of + " gates pass."),
      element("span", step.yours.length ? " Waiting for you: " + step.yours.join(", ") + ". Link it again after that." : ""));
    else if (step.kind === "skills") item.append(element("span", step.command ? "Run in a terminal:" : "The coding agent has pulsar's skills."));
    else if (step.kind === "milestone") item.append(element("span", "The agents work on milestones only: write the first one."));
    else item.append(prose("span", step.words || step.address));
    if (step.kind === "merge" || step.kind === "command") item.className = "yours";
    if (step.command) item.append(command(step.command));
    steps.append(item);
  }
  const made = [element("h3", "Link of " + now.folder), steps];
  const question = now.question;
  if (question) {
    const titles = {plan: "Start with this plan?", command: "Run this command now?", settings: "Settings wait for your yes", "control-page": "Set up the control page?"};
    made.push(element("h4", titles[question.kind]));
    if (question.kind === "control-page") {
      made.push(element("p", "It shows what the agents do, and takes your answers, on your phone too. What it shows is in a private repository: " + question.text + "."));
    } else made.push(element("pre", question.text));
    if (question.kind === "settings") {
      const panel = element("div");
      made.push(
        element("p", "What was merged is not what you said yes to. Read it here and say yes. Then press Go on below, and the link goes on."),
        repoButton("Show the settings", question.repo, () =>
          open("/repositories/look", {repo: question.repo}, (look) => lookPart(panel, look, act, open))),
        panel,
      );
    }
    if (question.command) made.push(command(question.command));
    const [yes, no] = ANSWERS[question.kind] || ["Yes", "No"];
    const answer = (said) => act("/link/answer", {question: question.number, yes: said});
    const first = repoButton(yes, "the link", () => answer("yes"));
    first.className = "go";
    made.push(box("div", "act", first, repoButton(no, "the link", () => answer("no"))));
  }
  if (now.running) made.push(box("div", "apart", repoButton("Stop waiting", "the link", () => act("/link/stop", {}))));
  if (now.fault) {
    const fault = prose("p", now.fault);
    fault.className = "warning";
    made.push(fault);
  }
  place.className = "box";
  place.replaceChildren(...made);
}
