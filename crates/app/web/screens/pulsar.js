// The screen Pulsar: the version, an update and the way back, and the health check. What runs says its lines here. Each
// text of this computer, of a release or of GitHub becomes text on the page, never markup.
addScreen("Pulsar", pulsarScreen);

function pulsarScreen(screen) {
  const said = element("div"), out = element("div");
  said.tabIndex = -1;
  said.setAttribute("aria-live", "polite");
  screen.append(said, out);
  let drawn = "", buttons = [], timer;

  const part = (title, ...parts) => {
    const made = element("section");
    made.className = "part";
    made.append(element("h3", title), ...parts);
    return made;
  };
  const button = (text, label, act) => {
    const made = control(text, label, act);
    buttons.push(made);
    return made;
  };
  const row = (...parts) => {
    const made = element("div");
    made.className = "row";
    made.append(...parts);
    return made;
  };
  // What the last act said stands under the part that started it, and it stays until the next one.
  const lines = (work, titles) => !work || !titles.includes(work.title) ? [] :
    [element("h4", work.title), element("pre", work.lines.join("\n")),
      element("p", work.ok === null ? "It runs. You can leave this screen." : work.ok ? "Done." : "It did not work. The line above says what to do next.")];

  const version = (data) => {
    const made = [element("p", "This app runs version " + data.running + ".")];
    if (data.installed && data.installed !== data.running) {
      made.push(element("p", "Version " + data.installed + " is installed. Close this tab, and run `pulsar open` to use it."));
    }
    return part("Version", ...made);
  };
  const update = (data, busy) => {
    const made = [element("p", "An update takes the plugin of the account in " + data.account + ".")];
    const look = button("Look for an update", "Look for an update", () => ask("look-for-update"));
    look.disabled = busy;
    made.push(row(look));
    const found = data.found;
    if (found && !found.newer) made.push(element("p", "There is no newer version than " + found.there + "."));
    if (found && found.newer) {
      const take = button("Update to " + found.newer, "Update to " + found.newer, () => ask("update"));
      take.disabled = busy;
      made.push(element("p", "Version " + found.newer + " is new."), element("pre", found.news.join("\n")), row(take),
        element("p", "A run that goes on keeps its version."));
    }
    return part("Update", ...made, ...lines(data.work, ["Look for an update", "Update"]));
  };
  const back = (data, busy) => {
    const made = [];
    if (data.back) {
      const go = button("Go back to " + data.back, "Go back to version " + data.back, () => ask("go-back"));
      go.disabled = busy;
      made.push(row(go));
    } else {
      made.push(element("p", "There is no version before this one on this computer, so there is no way back."));
    }
    return part("Way back", ...made, ...lines(data.work, ["Go back"]));
  };
  // A repair is the one of the start screen. It does only what a check found.
  const repair = async (item) => {
    said.replaceChildren(element("p", "Repair in " + item.repo + " …"));
    const short = new Map(await json("/repositories")).get(item.repo);
    const end = await json(about("/repair", {repo: short, act: item.repair}), {method: "POST"});
    said.replaceChildren(element("p", end.ok ? "Repaired: " + item.name + ". Run the health check again to see it." : end.text));
  };
  const item = (one) => {
    const made = element("li");
    const words = element("div");
    const word = {good: "Good", note: "Note", wrong: "Wrong"}[one.found];
    words.append(element("strong", word + ": " + one.name), element("p", one.repo + (one.words ? ". " + one.words : "")));
    made.append(words);
    if (one.repair) {
      made.append(button("Repair", "Repair in " + one.repo + ": " + one.name, () => repair(one).catch(gone)));
    }
    return made;
  };
  const health = (data) => {
    const check = button("Run the health check", "Run the health check", () => ask("health"));
    const now = data.health;
    check.disabled = !!(now && now.running);
    const made = [row(check)];
    if (now) {
      // What is wrong stands first, and the rest stays in the order in which it came.
      const items = element("ul");
      items.className = "rows";
      items.append(...[...now.items.filter((one) => one.found === "wrong"), ...now.items.filter((one) => one.found !== "wrong")].map(item));
      const wrong = now.items.filter((one) => one.found === "wrong").length;
      made.push(element("p", now.running ? "It runs …" : now.items.length ? wrong + " wrong." : "No repository is linked on this computer."), items);
    }
    return part("Health check", ...made);
  };

  const draw = (data) => {
    const text = JSON.stringify(data);
    if (text === drawn) return; // the focus stays where nothing changed
    drawn = text;
    const at = document.activeElement;
    const held = buttons.includes(at) ? at.getAttribute("aria-label") : null;
    buttons = [];
    const busy = !!(data.work && data.work.ok === null);
    out.replaceChildren(version(data), update(data, busy), back(data, busy), health(data));
    const again = held && buttons.find((one) => one.getAttribute("aria-label") === held);
    if (again) again.focus();
  };
  // The app stops after a time with no request, and an open tab does not see it: each request can find nobody there.
  const gone = () => {
    said.replaceChildren(element("p", "The app does not answer. Open it with its icon, or run `pulsar open`."));
  };
  const look = async () => {
    clearTimeout(timer);
    const data = JSON.parse(await window.get("/pulsar"));
    draw(data);
    const runs = (data.work && data.work.ok === null) || (data.health && data.health.running);
    if (runs && out.isConnected) timer = setTimeout(() => look().catch(gone), 500);
  };
  const ask = async (act) => {
    try {
      const answer = await window.send({act});
      said.replaceChildren(...(answer.ok ? [] : [element("p", answer.lines.join(" "))]));
      await look();
    } catch {
      gone();
    }
  };
  look().catch(gone);
}
