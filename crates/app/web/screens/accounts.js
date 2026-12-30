// The account of each linked repository: its login, what was spent, and how long it waits for its usage limit. A change
// goes to the program as one act, and the screen shows what the program says.
addScreen("Accounts", accountsScreen);

function accountsScreen(screen) {
  const said = classed(element("div"), "said box"), list = classed(element("div"), "cards"), meaning = element("div");
  said.tabIndex = -1;
  said.setAttribute("aria-live", "polite");
  list.append(classed(element("p", "Reading the accounts. This takes a moment."), "state"));
  screen.append(said, list, meaning);

  const draw = async () => {
    const {repos} = JSON.parse(await window.get("/accounts"));
    list.replaceChildren(...repos.map((repo) => accountCard(repo, act)));
    if (!repos.length) list.append(element("p", "No repository is linked on this computer yet. Link one on the screen Repositories."));
    // What an amount means stands once, and not in each card.
    meaning.replaceChildren(...[...new Set(repos.map((repo) => repo.meaning).filter(Boolean))].map((text) => classed(element("p", text), "state")));
  };
  // The app stops after a time with no request, and an open tab does not see it: each request can find nobody there.
  const silent = (what) =>
    box("div", "", element("p", "The app does not answer. " + what + " Open it with its icon, or run this:"), command("pulsar open"));
  const noAnswer = (what) => {
    said.replaceChildren(element("h3", "No answer"), silent(what));
    said.focus();
  };
  const act = async (request) => {
    let answer;
    try {
      answer = await window.send(request);
    } catch {
      return noAnswer("It is not known whether it was done.");
    }
    said.replaceChildren(element("h3", answer.ok ? "Done" : "Not done"), prose("p", answer.lines.join(" ")));
    try {
      await draw();
    } catch {
      said.append(silent("The accounts are not shown as they are now."));
    }
    said.focus();
  };
  draw().catch(() => {
    list.replaceChildren();
    noAnswer("The accounts are not shown.");
  });
}

const accountWarning = (text) => classed(prose("p", text), "warning");

// A login step is words, then the command after the first ": ". The command stands in its box, as elsewhere.
const loginStep = (step) => {
  const [words, ...rest] = String(step).split(": ");
  return rest.length ? [accountWarning(words + ":"), command(rest.join(": "))] : [accountWarning(step)];
};

function accountButton(text, of, click) {
  const made = element("button", text);
  made.type = "button";
  made.setAttribute("aria-label", text + " of " + of);
  made.addEventListener("click", click);
  return made;
}

function accountCard(one, act) {
  const made = element("article"), head = box("div", "head", element("h3", one.repo));
  made.append(head);
  if (one.fault) {
    made.append(accountWarning(one.fault));
    return made;
  }
  head.append(classed(element("span", one.logged_in ? "Logged in" : "Not logged in"), one.logged_in ? "tag good" : "tag bad"));
  made.append(element("p", one.word + ": " + one.folder + (one.usual ? " (the usual one)" : "")));
  if (!one.logged_in) made.append(...loginStep(one.login_step));
  if (one.others.length) {
    const label = element("label", "Another " + one.word), choice = element("select");
    choice.setAttribute("aria-label", "Another " + one.word + " for " + one.repo);
    for (const folder of one.others) {
      const option = element("option", folder);
      option.value = folder;
      choice.append(option);
    }
    choice.value = one.others[0];
    label.append(choice);
    const move = accountButton("Move to it", one.repo, () => act({act: "account", repo: one.repo, folder: choice.value}));
    move.className = "single";
    made.append(label, move);
  }
  made.append(spentPart(one), waitPart(one, act));
  return made;
}

function spentPart(one) {
  const made = element("section"), spending = one.spending;
  made.append(element("h4", "Spent"));
  if (spending.fault) {
    made.append(accountWarning(spending.fault));
    return made;
  }
  const table = element("table"), head = element("tr");
  head.append(element("th", ""), element("th", "Today"), element("th", "7 days"));
  table.append(head);
  for (const row of spending.rows) {
    const line = element("tr");
    line.append(element("th", row.name), element("td", row.today), element("td", row.week));
    table.append(line);
  }
  made.append(spending.rows.length ? table : element("p", "No session has run here yet."));
  if (spending.budget) made.append(element("p", spending.budget));
  if (spending.budget_usd > 0 && spending.today_usd != null) {
    const used = element("progress");
    used.max = spending.budget_usd;
    used.value = spending.today_usd;
    used.setAttribute("aria-label", "Spent today of the budget of " + one.repo);
    made.append(used);
  }
  return made;
}

function waitPart(one, act) {
  const made = element("section"), wait = one.wait;
  if (!wait) return made;
  made.append(element("h4", "Usage limit"));
  if (wait.fault) {
    made.append(accountWarning(wait.fault));
    return made;
  }
  made.append(accountWarning("A session reached the usage limit. The " + one.word + " " + one.folder + " waits until " + wait.until + "."));
  made.append(element("p", "Waiting for it here: " + wait.repos.join(", ")));
  made.append(element("p", "End the wait only when the " + one.word + " can work again, such as after you bought more use."));
  const end = accountButton("End the wait", one.repo, () => act({act: "wait", repo: one.repo}));
  end.className = "single";
  made.append(end);
  return made;
}
