// The start screen: what needs the person now in all repositories, and below it what works.
const PAUSE = 5000, FRESH_EVERY = 12;
const squadsOf = (repo) => control("Open squads", "Open the squads of " + repo, () => squads(repo));
const entry = (title, note, ...acts) => {
  const made = element("li");
  const words = element("div");
  words.append(element("strong", title), element("p", note));
  made.append(words, ...acts);
  return made;
};
// The words of one repository come first, so a person who reads by ear hears whose it is.
const list = (title, rows, none) => {
  const made = element("section");
  made.className = "part";
  made.append(element("h3", title));
  const items = element("ul");
  items.className = "rows";
  items.append(...rows);
  made.append(rows.length ? items : element("p", none));
  return made;
};
// A link only to GitHub, as on the phone page. Anything else is a command, shown as words.
const next = (text) => {
  if (!/^https:\/\/github\.com\//.test(text)) return element("code", text);
  const link = element("a", "Open on GitHub");
  Object.assign(link, {href: text, rel: "noreferrer", target: "_blank"});
  return link;
};
const request = async (repo, body) => {
  const made = {v: 1, id: crypto.randomUUID(), made: new Date().toISOString(), ...body};
  return json(about("/request", {repo}), {method: "POST", body: JSON.stringify(made)});
};

addScreen("Needs you", (place) => {
  const out = element("div");
  const said = element("p");
  said.setAttribute("role", "status");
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
    const repairs = data.repairs.map((r) => entry(r.repo, r.words,
      control("Repair", "Repair in " + r.repo + ": " + r.words, () => act("Repair", () => json(about("/repair", {repo: r.repo, act: r.act}), {method: "POST"})))));
    const needs = data.needs.map((n) => entry(n.repo, n.text, next(n.next), squadsOf(n.repo)));
    const news = data.news.map((n) => entry(n.repo, n.text,
      control("Close", "Close the news of " + n.repo + ": " + n.text, () => act("Close", () => request(n.repo, {do: "news-close", news: n.news, since: n.since})))));
    const works = data.repos.map((r) => entry(r.name,
      [r.paused ? "Paused" : r.on + " of " + r.constellations + " squads on", r.at_work.length ? "at work: " + r.at_work.join(", ") : "",
        r.waits_until ? "waits for its usage limit" : "", ...r.faults].filter(Boolean).join(". "), squadsOf(r.name)));
    out.replaceChildren(
      list("Needs you now", [...repairs, ...needs], "Nothing waits for you."),
      list("News", news, "No news."),
      list("What works", works, "No repository is linked. Link one with `pulsar setup` in a terminal."),
      ...data.unread.map((file) => element("p", "Cannot be read: " + file)));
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
  let repositories;
  try {
    repositories = await json("/repositories");
  } catch (fault) {
    const said = element("p", fault.message);
    said.setAttribute("role", "alert");
    place.append(said);
    return;
  }
  place.append(list("Repositories", repositories.map(([full, short]) => entry(full, "All that the phone page does, with no wait for GitHub.",
    control("Open", "Open the squads of " + full, () => squads(short)))), "No repository is linked. Link one with `pulsar setup` in a terminal."));
});
