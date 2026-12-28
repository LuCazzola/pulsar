// The start screen: what needs the person now in all repositories, and below it what works.
const PAUSE = 5000, FRESH_EVERY = 12;
const squadsOf = (repo) => control("Open squads", "Open the squads of " + repo, () => squads(repo));
// One thing: whose it is, what is wrong first, then its buttons, two at most.
const entry = (key, title, sentences, acts, commands = []) => {
  const made = element("li");
  made.key = key;
  made.append(element("strong", title), ...sentences.map((sentence) => prose("p", sentence)), ...commands.map(command));
  if (acts.length > 2) acts = [acts[0], more("More for " + title, ...acts.slice(1))];
  if (acts.length) made.append(box("div", "act", ...acts));
  return made;
};
// What a control of a row does: its name, or its words. A repair has other words from one look to the next.
const deed = (made) => (made.textContent === "Repair" ? "Repair" : made.getAttribute("aria-label") || made.textContent);
const controlsOf = (row) => [...row.querySelectorAll("button, summary, a")];
// Draws the rows anew, and keeps what the person did with the old ones: the open "More", and the keyboard. Each row
// has a `key` that names its thing. When that thing is gone, the row at its place gets the keyboard, or `said`.
const redraw = (out, said, parts) => {
  const old = [...out.querySelectorAll("li")], at = document.activeElement;
  const open = new Set(old.filter((row) => [...row.querySelectorAll("details")].some((one) => one.open)).map((row) => row.key));
  const number = old.findIndex((row) => row === at || controlsOf(row).includes(at));
  const held = number < 0 ? null : {key: old[number].key, deed: at === old[number] ? "" : deed(at)};
  out.replaceChildren(...parts);
  const rows = [...out.querySelectorAll("li")];
  for (const row of rows) if (open.has(row.key)) for (const one of row.querySelectorAll("details")) one.open = true;
  if (!held) return; // the keyboard is elsewhere, and stays there
  let row = rows.find((one) => one.key === held.key);
  const again = row && controlsOf(row).find((one) => deed(one) === held.deed);
  if (again) {
    const closed = again.closest("details");
    if (closed && again.tagName !== "SUMMARY") closed.open = true;
    again.focus({preventScroll: true});
    return;
  }
  // A row and not a button of it: Enter must not act on another thing than the person chose.
  row = row || rows[Math.min(number, rows.length - 1)] || said;
  row.setAttribute("tabindex", "-1");
  row.focus();
};
// The words of one repository come first, so a person who reads by ear hears whose it is.
const list = (title, rows, none) => {
  const made = box("section", "part", ...(title ? [element("h3", title)] : []));
  const items = classed(element("ul"), "rows");
  items.append(...rows);
  made.append(rows.length ? items : classed(element("p", none), "state"));
  return made;
};
// The words of a repair where the program names a command: the button does it, so the row says what is wrong.
const TROUBLES = {
  "page-timer": "This computer does not look for the requests of the page.",
  state: "The page has nothing of this computer yet.",
};
const toRepositories = () => control("Repositories", "Open the screen Repositories", () => openScreen(screens.find((one) => one.title === "Repositories")));
const request = async (repo, body) => {
  const made = {v: 1, id: crypto.randomUUID(), made: new Date().toISOString(), ...body};
  return json(about("/request", {repo}), {method: "POST", body: JSON.stringify(made)});
};

// What needs the person: a question is a row of its own. All else that is wrong with a repository is one row.
function needRows(data, act) {
  const questions = [], troubles = new Map();
  const of = (repo) => {
    if (!troubles.has(repo)) troubles.set(repo, {says: [], repairs: [], commands: new Set(), elsewhere: false});
    return troubles.get(repo);
  };
  for (const repair of data.repairs) {
    const trouble = of(repair.repo);
    trouble.repairs.push(repair);
    trouble.says.push(repair.words.includes("`") ? TROUBLES[repair.act] || repair.words.split(":")[0] : repair.words);
  }
  for (const need of data.needs) {
    if (need.next.startsWith("https://github.com/")) {
      // Two questions of one repository differ by their number, also for a person who hears only the names.
      const of = need.repo + " #" + need.next.split("/").pop(), link = githubLink("Open on GitHub", need.next);
      link.setAttribute("aria-label", "Open on GitHub, " + of);
      questions.push(entry("question " + need.next, need.repo, [need.text], [link, more("More for " + of, squadsOf(need.repo))]));
      continue;
    }
    const trouble = of(need.repo);
    trouble.says.push(need.text);
    // A button of another screen does it, or the squads show it. Only the rest is left to a terminal.
    if (/^pulsar (resume|accept) /.test(need.next)) trouble.elsewhere = true;
    else if (!/^pulsar status /.test(need.next)) trouble.commands.add(need.next);
  }
  const rows = [...troubles].map(([repo, trouble]) => {
    const acts = [];
    if (trouble.repairs.length) {
      const words = trouble.repairs.map((one) => one.words).join(", ");
      acts.push(control("Repair", "Repair in " + repo + ": " + words, () => act("Repair", async () => {
        let end;
        for (const one of trouble.repairs) {
          end = await json(about("/repair", {repo, act: one.act}), {method: "POST"});
          if (!end.ok) break;
        }
        return end;
      })));
    }
    if (trouble.elsewhere) acts.push(toRepositories());
    acts.push(squadsOf(repo));
    return entry("trouble " + repo, repo, trouble.says, acts, [...trouble.commands]);
  });
  return [...rows, ...questions];
}

// The squads of one repository as a sentence.
function squadState(one) {
  if (one.paused) return "Paused";
  const on = one.on + " of " + one.constellations + " squads on";
  const waiting = one.at_work.filter((name) => name.endsWith(" (waits)")).map((name) => name.slice(0, -8));
  const working = one.at_work.filter((name) => !name.endsWith(" (waits)"));
  const says = [];
  if (working.length) says.push("the " + working.join(" and the ") + (working.length > 1 ? " are" : " is") + " at work");
  if (waiting.length) says.push("the " + waiting.join(" and the ") + (waiting.length > 1 ? " wait" : " waits"));
  return on + ", " + (says.join(", ") || "nothing runs now");
}

addScreen("Needs you", (place) => {
  const out = element("div");
  const said = element("p");
  said.setAttribute("role", "status");
  out.append(classed(element("p", "Reading what this computer knows. This takes a moment."), "state"));
  place.append(said, out);
  let drawn = "", lost = false;
  const gone = (fault) => {
    lost = true;
    said.textContent = fault.message;
  };
  const draw = (data) => {
    const text = JSON.stringify(data);
    if (text === drawn) return; // the focus stays where nothing changed
    drawn = text;
    const act = async (label, work) => {
      said.textContent = label + " …";
      try {
        const end = await work();
        said.textContent = end.ok ? label + ": done" : end.text;
      } catch (fault) {
        gone(fault);
      }
      await look(false).catch(gone);
    };
    const news = data.news.map((n) => entry(["news", n.repo, n.news, n.since].join(" "), n.repo, [n.text],
      [control("Close", "Close the news of " + n.repo + ": " + n.text, () => act("Close", () => request(n.repo, {do: "news-close", news: n.news, since: n.since})))]));
    const works = data.repos.map((r) => entry("works " + r.name, r.name,
      [[squadState(r), r.waits_until ? "waits for its usage limit" : "", ...r.faults].filter(Boolean).join(". ")], [squadsOf(r.name)]));
    const none = "No repository is linked. Link one on the screen Repositories.";
    redraw(out, said, [
      list("", needRows(data, act), "Nothing waits for you."), // the screen's title says what this is
      list("News", news, "No news."),
      list("What works", works, none),
      ...data.unread.map((file) => element("p", "Cannot be read: " + file))]);
  };
  const look = async (fresh) => {
    if (!place.contains(out)) return; // another screen is shown
    const data = await json(fresh ? "/start?fresh=1" : "/start");
    if (lost) said.textContent = "";
    lost = false;
    draw(data);
  };
  // GitHub can take minutes or say nothing, so nobody waits for it: what this computer knows goes on showing meanwhile.
  const askGitHub = () => {
    if (!place.contains(out)) return;
    window.call("/repairs").catch(gone);
    look(true).catch(gone);
  };
  let turn = 0;
  // A tab that nobody sees asks nothing, so the app can stop. Each minute GitHub is asked again.
  const again = () => {
    if (!place.contains(out)) return;
    setTimeout(() => {
      if (!document.hidden) {
        look(false).catch(gone);
        if (++turn % FRESH_EVERY === 0) askGitHub();
      }
      again();
    }, PAUSE);
  };
  // What this computer knows comes first, then what GitHub says.
  look(false).then(askGitHub, gone).then(again);
});

addScreen("Squads", async (place) => {
  const reading = classed(element("p", "Reading the repositories. This takes a moment."), "state");
  const holder = element("div");
  holder.append(reading);
  place.append(holder);
  let repositories;
  try {
    repositories = await json("/repositories");
  } catch (fault) {
    const said = element("p", fault.message);
    said.setAttribute("role", "alert");
    holder.replaceChildren(said);
    return;
  }
  holder.replaceChildren(list("Repositories", repositories.map(([full, short]) => entry(full, full, ["All that the phone page does, with no wait for GitHub."],
    [control("Open", "Open the squads of " + full, () => squads(short))])), "No repository is linked. Link one on the screen Repositories."));
});
