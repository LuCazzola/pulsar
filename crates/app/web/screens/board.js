// The whole of one repository, as `pulsar board` reads it: who struggles, what waits for the person, who works on what,
// and what the person does about a task: tell a squad, say which goes first, hand it to another squad. GitHub is asked
// when the screen opens, after an act that changed it and when the person says so, never by itself. Text from GitHub
// becomes text on the page.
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
    out.replaceChildren(...boardParts(view, "https://github.com/" + name, actsOn(repo)));
  };

  // Send an act of the person, and show the lines of the command. `unsure` is what is not known without an answer.
  const send = async (doing, unsure, address, how) => {
    said.replaceChildren(element("p", doing));
    said.focus();
    let answer;
    try {
      answer = await json(address, {method: "POST", ...how});
    } catch (fault) {
      said.replaceChildren(element("h3", "No answer"), element("p", fault.message + " " + unsure));
      said.focus();
      return null;
    }
    said.replaceChildren(element("h3", answer.ok ? "Done" : "Not done"), ...answer.lines.map((line) => prose("p", line)));
    said.focus();
    return answer;
  };
  const again_for = async (repo) => {
    if (repos.value === repo) await look();
  };
  const actsOn = (repo) => ({
    async move(task, squad, why) {
      const answer = await send("Handing over #" + task + " …", "It is not known whether #" + task + " moved.", about("/handover", {repo}),
        {headers: {"X-Task": task, "X-Squad": encodeURIComponent(squad), "X-Why": encodeURIComponent(why)}});
      if (answer) await again_for(repo);
    },
    // Nothing changes on GitHub, so it is not asked again.
    async tell(task, squad, text) {
      const answer = await send("Telling " + squad + " …", "It is not known whether the squad was told.", about("/tell", {repo}),
        {headers: {"X-Task": task, "X-Squad": encodeURIComponent(squad)}, body: text});
      return !!answer && answer.ok;
    },
    async order(task, first) {
      const answer = await send("Putting #" + first + " first …", "It is not known whether the order holds.", about("/order", {repo}),
        {headers: {"X-Task": task, "X-First": first}});
      if (!answer || !answer.ok) return false;
      // The list of the squads has the order once pulsar read GitHub again. Without an answer it has it at its next read.
      await window.call(about("/refresh", {repo}), {method: "POST"}).catch(() => {});
      await again_for(repo);
      return true;
    },
  });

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

// The parts of the board, what struggles first. `acts` is what the person does about a task.
function boardParts(view, address, acts) {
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
  const open = board.goals.flatMap((goal) => goal.tasks);
  const goals = board.goals.map((goal) => {
    const tasks = goal.tasks.map((task) => {
      const held = holders(task.number);
      const made = row(element("strong", "#" + task.number + " " + task.state), element("p", task.title),
        ...(held.length ? [element("p", "Held by " + held.map(named).join(", "))] : []), to(task.number),
        taskActs(view, task, open, held, acts));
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
    element("p", "Merge #" + pair.first + " before #" + pair.second + ": " + pair.why), ...pairOrder(board, open, pair, acts),
    change(pair.first), change(pair.second))), "None."));
  made.push(part("Open changes", board.changes.map((one) => row(element("strong", "#" + one.number + (one.draft ? ", draft" : "")),
    element("p", one.title), element("p", "by " + one.author + ", " + one.branch + " into " + one.into), change(one.number))), "No open change."));

  const notes = board.unseen.map((text) => classed(element("p", text), "state"));
  if (board.left_out.length) {
    notes.push(classed(element("p", "Left out, by people who are not trusted: " + board.left_out.map((n) => "#" + n).join(", ")), "state"));
  }
  return [...made, ...notes];
}

// What the person reads before an order, with both titles.
const orderSays = (waits, first) => "#" + waits.number + " “" + waits.title + "” waits until #" + first.number + " “" + first.title + "” is done.";

// The order that `pulsar board` names for two changes that share files, as one button. None where one of the changes
// names no open task in its branch, or both name the same.
function pairOrder(board, open, pair, acts) {
  const taskOf = (number) => {
    const change = board.changes.find((one) => one.number === number);
    const named = change && /\/issue-(\d+)/.exec(change.branch);
    return named && open.find((task) => task.number === Number(named[1]));
  };
  const first = taskOf(pair.first), waits = taskOf(pair.second);
  if (!first || !waits || first === waits) return [];
  const yes = control("Put #" + first.number + " first", "Put #" + first.number + " before #" + waits.number, async () => {
    if (yes.disabled) return;
    yes.disabled = true;
    if (!await acts.order(waits.number, first.number)) yes.disabled = false;
  });
  yes.className = "single";
  return [element("p", orderSays(waits, first)), yes];
}

// The buttons of one task: "Tell the squad", and under "More" "Goes first" and, for a task that an agent holds, the
// handover. A button opens its form in their place.
function taskActs(view, task, open, holders, acts) {
  const made = element("div"), number = task.number;
  made.className = "handover";
  // `back`: the keyboard goes to what opened the form that is gone.
  const start = (back) => {
    const tell = control("Tell the squad", "Tell the squad about #" + number,
      () => tellForm(view, number, holders, made, acts, () => start("tell"), () => start()));
    const under = [control("Goes first", "#" + number + " goes first", () => orderForm(task, open, made, acts, () => start("more")))];
    if (holders.length) {
      under.push(control("Hand over", "Hand over #" + number, () => handOver(view, number, holders[0], made, acts.move, () => start("more"))));
    }
    const rest = more("More for #" + number, ...under);
    made.replaceChildren(box("div", "act", tell, rest));
    if (back) (back === "tell" ? tell : rest.children[0]).focus();
  };
  start();
  return made;
}

// A line for a squad about a task, with the signs that are left of it. `told` puts the buttons back and leaves the
// keyboard at what the app said.
function tellForm(view, task, holders, made, acts, close, told) {
  const no = control("Close", "Close the text about #" + task, close);
  // Those that hold the task first.
  const squads = [...new Set([...holders.flatMap((agent) => agent.squads), ...view.squads])].filter((one) => view.squads.includes(one));
  if (!squads.length) {
    made.replaceChildren(element("p", "No squad of this computer works on this repository."), no);
    no.focus();
    return;
  }
  const squad = element("select"), text = element("textarea"), left = classed(element("p"), "state");
  squad.setAttribute("aria-label", "Squad that hears about #" + task);
  for (const one of squads) {
    const option = element("option", one);
    option.value = one;
    squad.append(option);
  }
  squad.value = squads[0];
  text.rows = 3;
  text.maxLength = 4 * view.most; // room to paste, and then to shorten
  text.setAttribute("aria-label", "What to tell about #" + task);
  left.setAttribute("role", "status");
  // Counted as pulsar counts: in signs, with each run of spaces as one.
  const count = () => {
    const over = [...text.value.trim().replace(/\s+/g, " ")].length - view.most;
    left.textContent = over > 0 ? over + " signs too many" : -over + " signs left";
  };
  text.addEventListener("input", count);
  count();
  const yes = control("Yes, tell", "Yes, tell the squad about #" + task, async () => {
    if (yes.disabled) return;
    yes.disabled = true;
    if (await acts.tell(task, squad.value, text.value)) told();
    else yes.disabled = false;
  });
  const fields = [element("label", "Squad"), element("label", "Text")];
  fields[0].append(squad);
  fields[1].append(text);
  made.replaceChildren(...fields, left, box("div", "act", yes, no));
  text.focus();
}

// The person picks the task that waits for this one, and reads both titles before the yes.
function orderForm(first, open, made, acts, close) {
  const no = control("Keep it", "Keep the order of #" + first.number, close);
  const others = open.filter((one) => one.number !== first.number);
  if (!others.length) {
    made.replaceChildren(element("p", "No other open task can wait for it."), no);
    no.focus();
    return;
  }
  const waits = element("select"), says = element("p");
  waits.setAttribute("aria-label", "Task that waits for #" + first.number);
  for (const one of others) {
    const option = element("option", "#" + one.number + " " + one.title);
    option.value = String(one.number);
    waits.append(option);
  }
  waits.value = String(others[0].number);
  const chosen = () => others.find((one) => String(one.number) === waits.value);
  const read = () => {
    says.textContent = orderSays(chosen(), first);
  };
  waits.addEventListener("change", read);
  read();
  const words = "Yes, #" + first.number + " goes first";
  const yes = control(words, words, async () => {
    if (yes.disabled) return;
    yes.disabled = true;
    if (!await acts.order(chosen().number, first.number)) yes.disabled = false;
  });
  const field = element("label", "Task that waits");
  field.append(waits);
  made.replaceChildren(field, says, box("div", "act", yes, no));
  waits.focus();
}

// "Hand over" for a task that `holder` has: the other squads that can build, a reason, and what moves, before the yes.
function handOver(view, task, holder, made, move, close) {
  const others = view.builders.filter((one) => one.agent !== holder.name);
  const changes = view.board.changes.filter((one) => one.branch === "agents/pulsar/" + holder.name + "/issue-" + task);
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
}
