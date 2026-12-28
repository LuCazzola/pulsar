// The whole of one repository, as `pulsar board` reads it: who struggles, what waits for the person, who works on what,
// and the handover of a task to another squad. GitHub is asked when the screen opens and when the person says so, never
// by itself. Text from GitHub becomes text on the page.
addScreen("Board", boardScreen);

function boardScreen(screen) {
  const repos = element("select"), when = classed(element("p"), "state"), said = classed(element("div"), "said box");
  const out = element("div"), label = element("label", "Repository");
  repos.setAttribute("aria-label", "Repository of the board");
  label.append(repos);
  const again = control("Look again", "Look again at GitHub", () => look());
  again.className = "single";
  said.tabIndex = -1;
  said.setAttribute("aria-live", "polite");
  when.setAttribute("role", "status");
  screen.append(box("div", "box", label, again, when), said, out);

  // An answer for a repository that is no longer chosen, or an older one, is dropped.
  let turn = 0, shown = "", full = "";
  const look = async () => {
    const asked = ++turn, repo = repos.value;
    if (repo !== shown) out.replaceChildren();
    again.disabled = true;
    when.textContent = "Asking GitHub. This can take a while.";
    let view;
    try {
      view = await json(about("/board", {repo}));
    } catch (fault) {
      view = {fault: fault.message};
    }
    if (asked !== turn) return;
    again.disabled = false;
    if (view.fault) {
      // What was there stays, with its own time.
      when.textContent = "No new look: " + view.fault;
      return;
    }
    shown = repo;
    when.textContent = "As of " + new Date(view.when).toLocaleString() + ".";
    const [name] = full.find(([, short]) => short === repo);
    out.replaceChildren(...boardParts(view, "https://github.com/" + name, (task, squad, why) => move(repo, task, squad, why)));
  };

  const move = async (repo, task, squad, why) => {
    said.replaceChildren(element("p", "Handing over #" + task + " …"));
    said.focus();
    let answer;
    try {
      answer = await json(about("/handover", {repo}),
        {method: "POST", headers: {"X-Task": task, "X-Squad": encodeURIComponent(squad), "X-Why": encodeURIComponent(why)}});
    } catch (fault) {
      said.replaceChildren(element("h3", "No answer"), element("p", fault.message + " It is not known whether #" + task + " moved."));
      said.focus();
      return;
    }
    said.replaceChildren(element("h3", answer.ok ? "Done" : "Not done"), ...answer.lines.map((line) => prose("p", line)));
    said.focus();
    if (repos.value === repo) await look();
  };

  repos.addEventListener("change", () => {
    said.replaceChildren();
    look();
  });
  (async () => {
    try {
      full = await json("/repositories");
    } catch (fault) {
      when.textContent = fault.message;
      return;
    }
    if (!full.length) {
      label.hidden = again.hidden = true;
      when.textContent = "No repository is linked. Link one on the screen Repositories.";
      return;
    }
    for (const [name, short] of full) {
      const option = element("option", name);
      option.value = short;
      repos.append(option);
    }
    repos.value = full[0][1];
    await look();
  })();
}

// The parts of the board, what struggles first. `move` hands a task over.
function boardParts(view, address, move) {
  const board = view.board, missing = board.missing;
  const to = (number) => githubLink("#" + number + " on GitHub", address + "/issues/" + number);
  const change = (number) => githubLink("Change #" + number + " on GitHub", address + "/pull/" + number);
  // An empty part of a board that is not whole is not known, and never "nothing".
  const part = (title, rows, none) => list(title, rows, missing.length ? "Not known: see what GitHub did not give." : none);
  const row = (...children) => {
    const made = element("li");
    made.append(...children);
    return made;
  };
  const made = [];
  if (missing.length) {
    const warning = box("section", "box", element("h3", "Not complete"), ...missing.map((one) => classed(element("p", one), "warning")));
    made.push(warning);
  }
  made.push(part("Who struggles", view.struggling.map((line) => {
    const task = /^#(\d+):/.exec(line);
    return row(element("p", line), ...(task ? [to(task[1])] : []));
  }), "Nothing struggles."));
  if (view.repeating.length) made.push(list("What repeats", view.repeating.map((line) => row(element("p", line))), ""));
  made.push(part("Questions that wait for you",
    board.questions.map((one) => row(element("strong", "#" + one.number), element("p", one.title), to(one.number))), "No question waits."));

  // Who has a task: each agent with a work branch for it.
  const holders = (number) => board.agents.filter((agent) => agent.tasks.includes(number));
  const named = (agent) => agent.name + (agent.squads.length ? " (" + agent.squads.join(", ") + ")" : "");
  const goals = board.goals.map((goal) => {
    const tasks = goal.tasks.map((task) => {
      const held = holders(task.number);
      const made = row(element("strong", "#" + task.number + " " + task.state), element("p", task.title),
        ...(held.length ? [element("p", "Held by " + held.map(named).join(", "))] : []), to(task.number));
      if (held.length) made.append(handOver(view, task.number, held[0], move));
      return made;
    });
    const title = goal.title || "(no goal)";
    return box("section", "part", element("h4", title), tasks.length ? box("ul", "rows", ...tasks) : classed(element("p",
      missing.length ? "Not known: see what GitHub did not give." : "No open task."), "state"));
  });
  made.push(box("section", "part", element("h3", "Goals"), ...goals,
    ...(goals.length ? [] : [classed(element("p", missing.length ? "Not known: see what GitHub did not give." : "No goal and no open task."), "state")])));

  made.push(part("Who works on what", board.agents.map((agent) => {
    const has = [["tasks", agent.tasks], ["changes", agent.changes]].filter(([, all]) => all.length)
      .map(([what, all]) => what + " " + all.map((number) => "#" + number).join(", "));
    return row(element("strong", named(agent)), element("p", has.join("; ")));
  }), "No agent has a task."));
  made.push(part("What waits", board.waits.map((wait) => row(element("p", wait.says), to(wait.task))), "Nothing waits."));
  made.push(part("Changes that share files", board.shared.map((pair) => row(
    element("strong", "#" + pair.first + " and #" + pair.second), element("p", pair.files.join(", ")),
    element("p", "Merge #" + pair.first + " before #" + pair.second + ": " + pair.why), change(pair.first), change(pair.second))), "None."));
  made.push(part("Open changes", board.changes.map((one) => row(element("strong", "#" + one.number + (one.draft ? ", draft" : "")),
    element("p", one.title), element("p", "by " + one.author + ", " + one.branch + " into " + one.into), change(one.number))), "No open change."));

  const notes = board.unseen.map((text) => classed(element("p", text), "state"));
  if (board.left_out.length) {
    notes.push(classed(element("p", "Left out, by people who are not trusted: " + board.left_out.map((n) => "#" + n).join(", ")), "state"));
  }
  return [...made, ...notes];
}

// "Hand over" for a task that `holder` has: the other squads that can build, a reason, and what moves, before the yes.
function handOver(view, task, holder, move) {
  const made = element("div");
  const others = view.builders.filter((one) => one.agent !== holder.name);
  const changes = view.board.changes.filter((one) => one.branch === "agents/pulsar/" + holder.name + "/issue-" + task);
  const start = control("Hand over", "Hand over #" + task, () => open());
  start.className = "single";
  const close = () => {
    made.replaceChildren(start);
    start.focus();
  };
  const open = () => {
    const keep = control("Keep it", "Keep #" + task + " where it is", close);
    if (!others.length) {
      made.replaceChildren(element("p", "No other squad on this computer can build it."), keep);
      keep.focus();
      return;
    }
    const squad = element("select"), why = element("input"), moves = element("p"), no = element("p");
    squad.setAttribute("aria-label", "Squad that gets #" + task);
    for (const one of others) {
      const option = element("option", one.squad);
      option.value = one.squad;
      squad.append(option);
    }
    squad.value = others[0].squad;
    why.type = "text";
    why.maxLength = 200;
    why.setAttribute("aria-label", "Reason to hand over #" + task);
    const tell = () => {
      const agent = others.find((one) => one.squad === squad.value).agent;
      moves.textContent = "What moves: #" + task + " goes from " + holder.name + " to " + agent + " of the squad " + squad.value
        + ", with its branch" + (changes.length ? ", the open change " + changes.map((one) => "#" + one.number).join(", ")
          + " and its review rounds. A new change takes its place, and the old one closes." : " and its review rounds.");
    };
    squad.addEventListener("change", tell);
    tell();
    no.setAttribute("role", "alert");
    const yes = control("Yes, hand over", "Yes, hand over #" + task, async () => {
      if (!why.value.trim()) {
        no.textContent = "Give the reason in one line.";
        why.focus();
        return;
      }
      if (yes.disabled) return;
      yes.disabled = true;
      await move(task, squad.value, why.value.trim());
    });
    const fields = [element("label", "Squad"), element("label", "Reason")];
    fields[0].append(squad);
    fields[1].append(why);
    made.replaceChildren(...fields, moves, no, box("div", "act", yes, keep));
    why.focus();
  };
  made.className = "handover";
  made.append(start);
  return made;
}
