// The account of each linked repository: its login, what was spent, and how long it waits for its usage limit. A change
// goes to the program as one act, and the screen shows what the program says.
addScreen("Accounts", accountsScreen);

function accountsScreen(screen) {
  const said = element("div"), list = element("div");
  said.tabIndex = -1;
  said.setAttribute("aria-live", "polite");
  screen.append(said, list);

  const draw = async () => {
    const {repos} = JSON.parse(await window.get("/accounts"));
    list.replaceChildren(...repos.map((repo) => accountCard(repo, act)));
    if (!repos.length) list.append(element("p", "No repository is linked on this computer yet."));
  };
  // The app stops after a time with no request, and an open tab does not see it: each request can find nobody there.
  const silent = (what) =>
    element("p", "The app does not answer. " + what + " Open it with its icon, or run `pulsar open`.");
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
    said.replaceChildren(element("h3", answer.ok ? "Done" : "Not done"), element("p", answer.lines.join(" ")));
    try {
      await draw();
    } catch {
      said.append(silent("The accounts are not shown as they are now."));
    }
    said.focus();
  };
  draw().catch(() => noAnswer("The accounts are not shown."));
}

const accountWarning = (text) => {
  const made = element("p", text);
  made.className = "warning";
  return made;
};

function accountButton(text, of, click) {
  const made = element("button", text);
  made.type = "button";
  made.setAttribute("aria-label", text + " of " + of);
  made.addEventListener("click", click);
  return made;
}

function accountCard(one, act) {
  const made = element("article");
  made.append(element("h3", one.repo));
  if (one.fault) {
    made.append(accountWarning(one.fault));
    return made;
  }
  made.append(element("p", one.word + ": " + one.folder + (one.usual ? " (the usual one)" : "")));
  if (one.logged_in) made.append(element("p", "Logged in."));
  else made.append(accountWarning("Not logged in."), element("code", one.login_step));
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
    const line = element("div");
    line.className = "row";
    line.append(label, accountButton("Move to it", one.repo, () => act({act: "account", repo: one.repo, folder: choice.value})));
    made.append(line);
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
  const list = element("ul");
  for (const row of spending.rows) list.append(element("li", row.name + ": " + row.today + " today, " + row.week + " in the last 7 days"));
  made.append(spending.rows.length ? list : element("p", "No session has run here yet."));
  if (spending.budget) made.append(element("p", spending.budget));
  made.append(element("p", one.meaning));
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
  made.append(accountButton("End the wait", one.repo, () => act({act: "wait", repo: one.repo})));
  return made;
}
