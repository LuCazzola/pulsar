// The places for jobs: each computer and cluster, its test, its limits and its jobs. All that changes something goes to
// the program as one act, and the screen shows the lines that the program says.
addScreen("Places", placesScreen);

function placesScreen(screen) {
  // The answer to the person's last act, and under it the lines of the long act: a running one never writes over an answer.
  const answered = region(), work = region(), list = classed(element("div"), "cards"), add = element("div");
  list.append(classed(element("p", "Reading the places. This takes a moment."), "state"));
  screen.append(answered, work, list, add);
  let timer;
  // The places whose settings are open stay open when they are drawn again.
  const opened_places = new Set();

  const tell = (where, title, lines, note) => {
    where.replaceChildren(element("h3", title), element("pre", lines.join("\n")));
    if (note) where.append(prose("p", note));
  };
  // The app stops after a time with no request, and an open tab does not see it: each request can find nobody there.
  const silent = (where, title, lines, what) => {
    tell(where, title, lines, "The app does not answer. " + what + " Open it with its icon, or run this:");
    where.append(command("pulsar open"));
    where.focus();
  };
  const read = async () => JSON.parse(await window.get("/places"));
  // A look can come at any moment, so what the person typed and did not save stays, and the keyboard stays where it is.
  const draw = (places) => {
    const old = under(list), at = document.activeElement;
    const typed = new Map(old.filter((one) => one.was !== undefined && one.value !== one.was).map((one) => [one.key, one]));
    const held = old.includes(at) ? at : undefined;
    list.replaceChildren();
    for (const damaged of places.damaged) list.append(warning(damaged));
    for (const fault of places.faults) list.append(warning(fault.name + " is not used: " + fault.why));
    for (const place of places.list) list.append(card(place, act, opened_places));
    if (!places.list.length) list.append(element("p", "No place yet. Add one below."));
    for (const one of under(list)) {
      // A value that was saved meanwhile is shown, not an older one that was typed over it.
      const before = typed.get(one.key);
      if (before && before.was === one.was) one.value = before.value;
      if (held && one.key === held.key) {
        one.focus();
        if (held.selectionStart != null) one.setSelectionRange(held.selectionStart, held.selectionEnd);
      }
    }
  };
  // While a long act runs, only its lines change: what the person types elsewhere stays. The places are drawn when the
  // screen opens and when the act ends.
  let running;
  const watch = async (opened) => {
    clearTimeout(timer);
    let places;
    try {
      places = await read();
    } catch {
      if (opened) list.replaceChildren();
      // What ran when the app last answered has no known end.
      return running
        ? silent(work, running.title, running.lines, "What it runs may not have ended.")
        : silent(answered, "No answer", [], "The places are not shown as they are now.");
    }
    const last = places.work;
    running = last && last.ok === null ? last : undefined;
    if (last) tell(work, last.title, last.lines, running ? "It runs. You can leave this screen." : last.ok ? "Done." : "It did not work.");
    if (opened || !running) draw(places);
    if (running && work.isConnected) timer = setTimeout(watch, 500);
    // The end of a long act comes at no click: it takes the keyboard from nowhere else.
    else if (!opened && !running && (!document.activeElement || document.activeElement === document.body)) work.focus();
  };
  const act = async (request, inputs = []) => {
    answered.replaceChildren();
    const sent = inputs.map((input) => [input, input.value]);
    let answer;
    try {
      answer = await window.send(request);
    } catch {
      return silent(answered, "No answer", [], "It is not known whether it was done.");
    }
    // What was sent and taken is no longer unsaved.
    if (answer.ok) for (const [input, value] of sent) input.was = value;
    if (answer.started) return watch();
    tell(answered, answer.ok ? "Done" : "Not done", answer.lines);
    try {
      draw(await read());
    } catch {
      return silent(answered, answer.ok ? "Done" : "Not done", answer.lines, "The places are not shown as they are now.");
    }
    answered.focus();
  };
  add.append(addForm(act));
  watch(true);
}

// A part that says what happened. A screen reader reads each change.
const region = () => {
  const made = element("div");
  made.className = "said";
  made.tabIndex = -1;
  made.setAttribute("aria-live", "polite");
  return made;
};

const warning = (text) => classed(prose("p", text), "warning");

const under = (node) => [node, ...[...node.children].flatMap(under)];

// One input with its name. `of` says which place it belongs to, so that each control has a name of its own. A `note`
// can change from one look to the next, so the input is found again without it. The `unit` stands beside a number.
function field(label, value, of, type, note = "", unit = "") {
  const wrap = element("label", label + note), input = element("input");
  input.type = type || "text";
  if (input.type === "checkbox") input.checked = Boolean(value);
  else input.value = value;
  input.key = label + " of " + of;
  input.was = input.value;
  if (of) input.setAttribute("aria-label", label + note + " of " + of);
  wrap.append(unit ? box("span", "unit", input, element("small", unit)) : input);
  return {wrap, input};
}

function button(text, of, click) {
  const made = element("button", text);
  made.type = "button";
  made.key = text + " " + of;
  if (of) made.setAttribute("aria-label", text + " " + of);
  made.addEventListener("click", click);
  return made;
}

const row = (...parts) => box("div", "fields", ...parts);

// The unit of a limit, by its name in the settings file. The person reads its meaning, never that name.
const UNITS = {jobs: "jobs", hours: "hours", gpus: "GPUs", cpus: "CPUs", memory_gb: "GB", gpu_hours_week: "hours", disk_gb: "GB", result_gb: "GB"};
const sentence = (text) => text[0].toUpperCase() + text.slice(1);

// A card tells its state at a glance. All fields are closed until "Change".
function card(place, act, open) {
  const name = place.name, made = element("article");
  const state = classed(element("span", sentence(place.state)), place.state === "ready" ? "tag good" : "tag bad");
  made.append(box("div", "head", element("h3", name), state));
  made.append(classed(element("p", [place.kind, place.engine, place.network ? "with the network" : "no network"].join(" · ")), "state"));
  if (place.about) made.append(element("p", place.about));
  if (place.why) made.append(warning("It takes no job: " + place.why));
  if (place.login) made.append(warning("It needs a login. Run this in a terminal:"), command(place.login));
  const running = place.jobs.filter((job) => job.active).map((job) => job.name);
  made.append(element("p", running.length ? "Runs now: " + running.join(", ") : "Nothing runs now."), weekPart(place));
  const test = testPart(place, act, () => show(true));
  const settings = classed(element("div"), "apart");
  settings.append(test.fields, limitsPart(place, act), sharesPart(place, act), removePart(place, act));
  settings.hidden = !open.has(name);
  const show = (shown) => {
    settings.hidden = !shown;
    if (shown) open.add(name);
    else open.delete(name);
    change.setAttribute("aria-expanded", String(shown));
  };
  const change = button("Change", name, () => show(settings.hidden));
  change.setAttribute("aria-expanded", String(!settings.hidden));
  made.append(box("div", "act", change, test.button), test.result, jobsPart(place, act), settings);
  return made;
}

function weekPart(place) {
  const most = place.limits.find((one) => one.name === "gpu_hours_week")?.value;
  const made = element("div");
  made.append(element("p", most > 0
    ? "GPU hours in 7 days: " + place.used.toFixed(1) + " of " + most + " hours"
    : "GPU hours in 7 days: " + place.used.toFixed(1) + " hours"));
  if (most > 0) {
    const bar = element("progress");
    bar.max = most;
    bar.value = place.used;
    bar.setAttribute("aria-label", "GPU hours used of " + place.name);
    made.append(bar);
  }
  return made;
}

// `reveal` opens the closed fields, for a test that needs one of them first.
function testPart(place, act, reveal) {
  const name = place.name, result = element("div");
  const words = {never: "Not tested.", failed: "The last test failed.", passed: "The last test passed.",
                 changed: "The file changed since the last test."};
  const verdict = element("ul");
  for (const [held, what] of place.verdict) verdict.append(element("li", (held ? "pass: " : "FAIL: ") + what));
  result.append(classed(element("p", words[place.tested]), "state"), verdict);
  const gpus = field("GPUs to test with", "0", name, "number", "", "GPUs");
  const typed = field("To allow the network, type the nickname", "", name);
  const fields = row(gpus.wrap);
  if (place.network) fields.append(typed.wrap);
  return {result, fields, button: button("Test", name, () => {
    if (place.network && !typed.input.value.trim()) {
      reveal();
      typed.input.focus();
      return;
    }
    act({act: "test", name, gpus: gpus.input.value, typed: typed.input.value}, [gpus.input, typed.input]);
  })};
}

function jobsPart(place, act) {
  const made = element("section");
  if (!place.jobs.length) return made;
  made.append(element("h4", "Jobs: " + place.active + " now"));
  const list = element("ul");
  for (const job of place.jobs) {
    const what = [job.id, job.name, job.state, job.repo, job.issue ? "#" + job.issue : "", job.note].filter(Boolean).join(" · ");
    const item = element("li", what + (job.stopping ? " · stopping" : ""));
    if (job.active && !job.stopping) item.append(button("Stop", job.id, () => act({act: "stop", job: job.id})));
    list.append(item);
  }
  made.append(list);
  return made;
}

function limitsPart(place, act) {
  const made = element("section"), name = place.name, inputs = [], fields = row();
  made.append(element("h4", "Limits"), fields);
  for (const limit of place.limits) {
    const one = field(sentence(limit.meaning), limit.value ?? "", name, "text", limit.missing ? " · missing" : "", UNITS[limit.name]);
    one.input.inputMode = "decimal";
    inputs.push([limit, one.input]);
    fields.append(one.wrap);
  }
  // Only what the person changed goes: an unchanged one needs no rewrite of the file.
  const save = button("Save limits", name, () => act({act: "limit", name,
    limits: inputs.filter(([limit, input]) => input.value !== String(limit.value ?? "")).map(([limit, input]) => limit.name + "=" + input.value.trim())},
    inputs.map(([, input]) => input)));
  save.className = "single";
  made.append(save);
  return made;
}

function sharesPart(place, act) {
  const made = element("section"), name = place.name;
  made.append(element("h4", "Repositories"));
  const share = (project, jobs, hours, used) => {
    const of = (project || "a new repository") + " at " + name;
    const which = field("Repository as owner/name", project, of);
    const many = field("Jobs at the same time", jobs, of, "text", "", "jobs");
    const gpu = field("GPU hours in 7 days", hours, of, "text", used === undefined ? "" : " (" + used.toFixed(1) + " used)", "hours");
    which.input.readOnly = Boolean(project);
    const save = button(project ? "Save share" : "Add repository", of, () =>
      act({act: "share", name, project: which.input.value, jobs: many.input.value, gpu_hours_week: gpu.input.value},
        [which.input, many.input, gpu.input]));
    save.className = "single";
    made.append(row(which.wrap, many.wrap, gpu.wrap), save);
  };
  for (const one of place.shares) share(one.project, one.jobs, one.gpu_hours_week, one.used);
  const limit = (wanted) => place.limits.find((one) => one.name === wanted)?.value ?? "";
  for (const project of place.unallowed) share(project, limit("jobs"), limit("gpu_hours_week"));
  share("", limit("jobs"), limit("gpu_hours_week"));
  return made;
}

// A removal looks like a danger, stands apart, and asks first.
function removePart(place, act) {
  const name = place.name, made = classed(element("section"), "apart");
  const ask = button("Remove", name, () => {
    const yes = button("Yes, remove", name, () => act({act: "remove", name}));
    yes.className = "halt";
    const keep = button("Keep it", name, () => made.replaceChildren(ask));
    made.replaceChildren(element("p", "Remove " + name + "? Jobs no longer go there."), box("div", "act", yes, keep));
    keep.focus();
  });
  ask.className = "halt single";
  made.append(ask);
  return made;
}

function addForm(act) {
  const made = classed(element("details"), "box"), title = element("summary", "Add a computer or a cluster");
  const fields = row();
  made.append(title, fields);
  const inputs = {};
  const one = (key, label, value, type) => {
    const got = field(label, value, "the new place", type);
    inputs[key] = got.input;
    fields.append(got.wrap);
  };
  one("name", "Nickname, the only name that agents see", "");
  one("ssh", "Host of your ~/.ssh/config; empty for this computer", "");
  one("slurm", "It is the login computer of a Slurm cluster", false, "checkbox");
  one("folder", "Folder there for the jobs alone", "");
  one("projects", "Repositories that may use it, as owner/name, with spaces", "");
  one("engine", "Box: bwrap, docker, podman or apptainer; empty for the usual one", "");
  one("images", "Images as name=pinned, with spaces", "");
  one("data", "Data folders as name=path, with spaces", "");
  one("programs", "For bwrap: folders with programs, with spaces", "");
  one("about", "One line for the agents, with no private name", "");
  one("hide", "Words that no agent reads, with spaces", "");
  one("account", "Slurm account", "");
  one("partition", "Slurm partition", "");
  one("qos", "Slurm QOS", "");
  one("jobs", "Jobs at the same time", "1");
  one("hours", "The most hours for one job", "24");
  one("gpus", "GPUs to test with", "0");
  one("network", "Jobs reach the network", false, "checkbox");
  one("typed", "With the network: type the nickname again", "");
  const words = (text) => text.split(/\s+/).filter(Boolean);
  const add = button("Add and test", "", () => {
    const request = {act: "add"};
    for (const [key, input] of Object.entries(inputs)) request[key] = input.type === "checkbox" ? input.checked : input.value.trim();
    for (const key of ["projects", "images", "data", "programs", "hide"]) request[key] = words(request[key]);
    act(request);
  });
  add.className = "go single";
  made.append(add);
  return made;
}
