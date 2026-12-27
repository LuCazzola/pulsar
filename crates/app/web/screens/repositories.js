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
  const whole = element("div"), said = element("div"), form = element("form"), link = element("div"), list = element("div");
  whole.className = "repos";
  said.tabIndex = -1;
  said.setAttribute("aria-live", "polite");
  link.setAttribute("aria-live", "polite");
  const label = element("label", "Folder of your project, from /"), folder = element("input");
  folder.type = "text";
  folder.required = true;
  folder.spellcheck = false;
  label.append(folder);
  const submit = element("button", "Link it");
  submit.type = "submit";
  form.append(element("h3", "Link a repository"), label, submit);
  whole.append(said, form, link, element("h3", "Linked here"), list);
  screen.append(whole);

  const tell = (title, text) => {
    said.replaceChildren(element("h3", title), element("p", text));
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
    list.replaceChildren(...repos.map((repo) => repoCard(repo, act, open)));
    if (!repos.length) list.append(element("p", "No repository is linked on this computer yet."));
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
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    try {
      await repoAsk("POST", "/link/start", {folder: folder.value});
      tell("Started", "The link runs. Its steps come below.");
      seen = "";
      await follow();
    } catch (fault) {
      tell("Not done", fault.message);
    }
  });
  draw().then(follow).catch((fault) => tell("No answer", fault.message));
}

function repoCard(one, act, open) {
  const made = element("article"), panel = element("div");
  made.append(element("h3", one.repo));
  const state = !one.paused ? "Active" : one.reason ? "Stopped by pulsar: " + one.reason : "Paused by you";
  made.append(element("p", state));
  made.append(element("p", one.squads.length ? "Squads: " + one.squads.join(", ") : "No squad runs here."));
  const account = one.account;
  made.append(element("p", account.fault || account.word + ": " + account.folder + (account.logged_in ? "" : " (not logged in)")));
  const row = element("div");
  row.className = "row";
  row.append(
    one.paused
      ? repoButton("Resume", one.repo, () => act("/repositories/resume", {repo: one.repo, reason: one.reason}))
      : repoButton("Pause", one.repo, () => act("/repositories/pause", {repo: one.repo})),
    repoButton("Changed settings", one.repo, () =>
      open("/repositories/look", {repo: one.repo}, (look) => lookPart(panel, look, act, open))),
    repoButton("Take it off this computer", one.repo, () =>
      open("/repositories/what-goes", {repo: one.repo}, ({text, seen}) => {
        const list = element("pre", text);
        panel.replaceChildren(
          list,
          repoButton("Yes, take it off", one.repo, () => act("/repositories/remove", {repo: one.repo, seen})),
          repoButton("Keep it", one.repo, () => panel.replaceChildren()),
        );
      })),
  );
  made.append(row, panel);
  return made;
}

// The changed settings: each one is opened by itself, and only then there is a yes.
function lookPart(panel, look, act, open) {
  if (!look.changes.length && !look.branch) {
    panel.replaceChildren(element("p", "No setting waits for your yes."));
    return;
  }
  const waiting = new Set(look.changes.map((_, number) => number));
  const yes = repoButton(
    look.branch ? "Use these settings and the branch " + look.branch : "Use these settings",
    look.repo,
    () => act("/repositories/accept", {look: look.look, branch: look.branch}),
  );
  yes.disabled = waiting.size > 0;
  const changes = look.changes.map((name, number) => {
    const item = element("div"), more = element("div");
    item.append(
      repoButton("Open " + name, look.repo, () =>
        open("/repositories/open", {look: look.look, change: number}, (one) => {
          if (one.text !== undefined) more.replaceChildren(element("pre", one.text));
          else
            more.replaceChildren(
              element("p", one.sentence || one.name),
              element("p", "Before: " + (one.before ?? "not set")),
              element("p", "After: " + (one.after ?? "not set")),
            );
          waiting.delete(number);
          yes.disabled = waiting.size > 0;
        })),
      more,
    );
    return item;
  });
  const head = [element("p", "Settings at commit " + look.commit + ". Open each one before you say yes.")];
  if (look.branch) {
    head.push(element("p", "GitHub's default branch is " + look.branch + " now, and it was " + look.old_branch + ". Say yes only when you made this change."));
  }
  panel.replaceChildren(...head, ...changes, yes);
}

const LINK_STATES = {pass: "Done", todo: "To do", you: "Your turn", FAIL: "Failed", wait: "Waits"};

// The steps of a link, and the question that waits.
function linkPart(place, now, act, open) {
  if (!now.running && !now.steps.length && !now.fault) {
    place.replaceChildren();
    return;
  }
  const steps = element("ul");
  for (const step of now.steps) {
    const item = element("li");
    if (step.kind === "gate") item.append(element("strong", (LINK_STATES[step.state] || step.state) + ": " + step.name), element("span", " " + step.words));
    else if (step.kind === "merge") item.append(element("span", "Merge the pull request: " + step.address + ". The link goes on by itself after it."));
    else if (step.kind === "can-go") item.append(element("strong", "You can go now."), element("span", " The checks run, then the timers are made."));
    else if (step.kind === "command") item.append(element("span", "Run this in a terminal, because " + step.words + ":"));
    else if (step.kind === "end") item.append(element("strong", step.passed === step.of ? "All gates pass." : step.passed + " of " + step.of + " gates pass."),
      element("span", step.yours.length ? " Waiting for you: " + step.yours.join(", ") + ". Link it again after that." : ""));
    else if (step.kind === "skills") item.append(element("span", step.command ? "Run in a terminal:" : "The coding agent has pulsar's skills."));
    else if (step.kind === "milestone") item.append(element("span", "The agents work on milestones only: write the first one."));
    else item.append(element("span", step.words || step.address));
    if (step.command) item.append(element("code", step.command));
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
        element("p", "What was merged is not what you said yes to. Read it here and say yes. Then press Yes below, and the link goes on."),
        repoButton("Show the settings", question.repo, () =>
          open("/repositories/look", {repo: question.repo}, (look) => lookPart(panel, look, act, open))),
        panel,
      );
    }
    if (question.command) made.push(element("pre", question.command));
    const answer = (yes) => act("/link/answer", {question: question.number, yes});
    made.push(repoButton("Yes", "the link", () => answer("yes")), repoButton("No", "the link", () => answer("no")));
  }
  if (now.running) made.push(repoButton("Stop waiting", "the link", () => act("/link/stop", {})));
  if (now.fault) {
    const fault = element("p", now.fault);
    fault.className = "warning";
    made.push(fault);
  }
  place.replaceChildren(...made);
}
