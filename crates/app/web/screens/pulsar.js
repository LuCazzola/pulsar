// The screen Pulsar: the version, an update and the way back, and the health check. What runs says its lines here. Each
// text of this computer, of a release or of GitHub becomes text on the page, never markup.
addScreen("Pulsar", pulsarScreen);

function pulsarScreen(screen) {
  // The parts stay, so that a screen reader reads each change of what an act says. Only what is inside them is drawn anew.
  const said = region(), version = element("div"), update = element("div"), back = element("div"), health = element("div");
  const updated = region(), went = region(), checked = region(), found = element("div");
  version.append(classed(element("p", "Reading the version. This takes a moment."), "state"));
  const part = (title, ...parts) => box("section", "box", element("h3", title), ...parts);
  // The two cards that belong together are one column, so no short card stands alone below a long one.
  screen.append(said, box("div", "cards", box("div", "column", part("Version", version), part("Update", update, updated)),
    part("Way back", back, went)),
    box("section", "part", element("h3", "Health check"), health, checked, found));
  let drawn = "", buttons = [], timer;
  // The acts that were sent and have no answer yet, and those that run. The buttons of both wait.
  const sent = new Set(), running = {work: false, health: false};
  const kind = (act) => (act === "health" ? "health" : "work");
  const mark = () => {
    for (const made of buttons) if (made.kind) waits(made, sent.has(made.kind) || running[made.kind]);
  };
  // The acts whose end the screen did not show yet, with the region that says it.
  const ends = new Map();

  // `of`: the kind of act that the button waits for.
  const button = (text, label, act, of) => {
    const made = control(text, label, act);
    made.kind = of;
    buttons.push(made);
    return made;
  };
  const acts = (...parts) => box("div", "act", ...parts);
  // What the last act said stands under the part that started it, and it stays until the next one.
  const lines = (where, work, titles) => {
    const made = !work || !titles.includes(work.title) ? [] : [element("h4", work.title), element("pre", work.lines.join("\n")),
      element("p", work.ok === null ? "It runs. You can leave this screen." : work.ok ? "Done." : "It did not work. The line above says what to do next.")];
    const text = JSON.stringify(made.map((one) => one.textContent));
    if (where.was !== text) where.replaceChildren(...made);
    where.was = text;
  };

  // An entry of what is new is one of a list, and each other line is a sentence of its own.
  const news = (lines) => {
    const made = [];
    let list = null;
    for (const line of lines) {
      if (!line.startsWith("- ")) {
        list = null;
        made.push(prose("p", line));
        continue;
      }
      if (!list) made.push(list = element("ul"));
      list.append(prose("li", line.slice(2)));
    }
    return made;
  };
  const versionPart = (data) => {
    const made = [element("p", "This app runs version " + data.running + ".")];
    if (data.installed && data.installed !== data.running) {
      made.push(prose("p", "Version " + data.installed + " is installed. " + (data.again
        ? "It is older than this app, and may have no app of its own. To use this version again, run this in a terminal:"
        : "Close this tab, and run `pulsar open` to use it.")));
      if (data.again) {
        const shown = command(data.again);
        buttons.push(shown.children[1]); // its Copy button keeps the keyboard when the part is drawn again
        made.push(shown);
      }
    }
    version.replaceChildren(...made);
  };
  const updatePart = (data) => {
    const made = [element("p", "An update takes the plugin of the account in " + data.account + ".")];
    const look = button("Look for an update", "Look for an update", () => ask("look-for-update"), "work");
    made.push(acts(look));
    const last = data.found;
    if (last && !last.newer) made.push(element("p", "There is no newer version than " + last.there + "."));
    if (last && last.newer) {
      const take = button("Update to " + last.newer, "Update to " + last.newer, () => ask("update"), "work");
      take.className = "go"; // the main act, once there is a newer version
      made.push(element("p", "Version " + last.newer + " is new."), ...news(last.news), acts(take),
        element("p", "A run that goes on keeps its version."));
    }
    update.replaceChildren(...made);
    lines(updated, data.work, ["Look for an update", "Update"]);
  };
  const backPart = (data) => {
    if (data.back) {
      const go = button("Go back to " + data.back, "Go back to version " + data.back, () => ask("go-back"), "work");
      back.replaceChildren(acts(go));
    } else {
      back.replaceChildren(element("p", "There is no version before this one on this computer, so there is no way back."));
    }
    lines(went, data.work, ["Go back"]);
  };
  // A repair is the one of the start screen. It does only what a check found.
  const repair = async (item) => {
    said.replaceChildren(element("p", "Repair in " + item.repo + " …"));
    const short = new Map(await json("/repositories")).get(item.repo);
    const end = await json(about("/repair", {repo: short, act: item.repair}), {method: "POST"});
    said.replaceChildren(prose("p", end.ok ? "Repaired: " + item.name + ". Run the health check again to see it." : end.text));
  };
  const item = (one) => {
    const made = element("li");
    const words = element("div");
    const word = {good: "Good", note: "Note", wrong: "Wrong"}[one.found];
    words.append(element("strong", word + ": " + one.name), prose("p", one.repo + (one.words ? ". " + one.words : "")));
    made.append(words);
    if (one.repair) {
      made.append(acts(button("Repair", "Repair in " + one.repo + ": " + one.name, () => repair(one).catch(gone))));
    }
    return made;
  };
  const healthPart = (data) => {
    const check = button("Run the health check", "Run the health check", () => ask("health"), "health");
    const now = data.health;
    health.replaceChildren(acts(check));
    let count = "";
    found.replaceChildren();
    if (now) {
      // What is wrong stands first, and the rest stays in the order in which it came.
      const items = element("ul");
      items.className = "rows";
      items.append(...[...now.items.filter((one) => one.found === "wrong"), ...now.items.filter((one) => one.found !== "wrong")].map(item));
      const wrong = now.items.filter((one) => one.found === "wrong").length;
      count = now.running ? "It runs …" : now.items.length ? wrong + " wrong." : "No repository is linked on this computer.";
      found.append(items);
    }
    if (checked.was !== count) checked.replaceChildren(...(count ? [element("p", count)] : []));
    checked.was = count;
  };

  // The keyboard is nowhere when its button went away, or waits for the end of its act.
  const nowhere = () => !document.activeElement || document.activeElement === document.body;
  const draw = (data) => {
    running.work = !!(data.work && data.work.ok === null);
    running.health = !!(data.health && data.health.running);
    const text = JSON.stringify(data);
    if (text !== drawn) { // the focus stays where nothing changed
      drawn = text;
      const at = document.activeElement;
      const held = buttons.includes(at) ? at : null;
      // A button that is gone leaves the keyboard to what its part says.
      const says = !held ? null : update.contains(held) ? updated : back.contains(held) ? went : health.contains(held) || found.contains(held) ? checked : said;
      buttons = [];
      versionPart(data);
      updatePart(data);
      backPart(data);
      healthPart(data);
      mark();
      const again = held && buttons.find((one) => one.getAttribute("aria-label") === held.getAttribute("aria-label"));
      if (again) again.focus();
      else if (held) says.focus();
    }
    mark();
    // The end of an act comes at no click: it takes the keyboard from nowhere, or from the button that started the act.
    for (const [act, {region, label}] of ends) {
      if (running[act]) continue;
      ends.delete(act);
      const at = document.activeElement, stayed = buttons.includes(at) && at.getAttribute("aria-label") === label;
      if (nowhere() || (stayed && region.children.length)) region.focus();
    }
  };
  // The app stops after a time with no request, and an open tab does not see it: each request can find nobody there.
  const gone = () => {
    said.replaceChildren(prose("p", "The app does not answer. Open it with its icon, or run `pulsar open`."));
    if (nowhere()) said.focus();
  };
  const look = async () => {
    clearTimeout(timer);
    const data = JSON.parse(await window.get("/pulsar"));
    draw(data);
    const runs = (data.work && data.work.ok === null) || (data.health && data.health.running);
    if (runs && said.isConnected) timer = setTimeout(() => look().catch(gone), 500);
  };
  const ask = async (act) => {
    if (sent.has(kind(act))) return;
    const label = document.activeElement?.getAttribute?.("aria-label"); // of the button that was pressed
    sent.add(kind(act));
    mark();
    try {
      const answer = await window.send({act});
      said.replaceChildren(...(answer.ok ? [] : [prose("p", answer.lines.join(" "))]));
      const region = act === "health" ? checked : act === "go-back" ? went : updated;
      if (answer.ok) ends.set(kind(act), {region, label});
      await look();
    } catch {
      gone();
    } finally {
      sent.delete(kind(act));
      mark();
    }
  };
  look().catch(gone);
}
