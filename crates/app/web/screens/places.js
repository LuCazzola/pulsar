// The places for jobs: each computer and cluster, its test, its limits and its jobs. All that changes something goes to
// the program as one act, and the screen shows the lines that the program says.
addScreen("Places", placesScreen);

function placesScreen(screen) {
  // The answer to the person's last act, and under it the lines of the long act: a running one never writes over an answer.
  const answered = region(), work = region(), list = element("div"), add = element("div");
  screen.append(answered, work, list, add);
  let timer;

  const tell = (where, title, lines, note) => {
    where.replaceChildren(element("h3", title), element("pre", lines.join("\n")));
    if (note) where.append(element("p", note));
  };
  // The app stops after a time with no request, and an open tab does not see it: each request can find nobody there.
  const silent = (where, title, lines, what) => {
    tell(where, title, lines, "The app does not answer. " + what + " Open it with its icon, or run `pulsar open`.");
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
    for (const place of places.list) list.append(card(place, act));
    if (!places.list.length) list.append(element("p", "No place yet."));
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

const warning = (text) => {
  const made = element("p", text);
  made.className = "warning";
  return made;
};

const under = (node) => [node, ...[...node.children].flatMap(under)];

// One input with its name. `of` says which place it belongs to, so that each control has a name of its own. A `note`
// can change from one look to the next, so the input is found again without it.
function field(label, value, of, type, note = "") {
  const wrap = element("label", label + note), input = element("input");
  input.type = type || "text";
  if (input.type === "checkbox") input.checked = Boolean(value);
  else input.value = value;
  input.key = label + " of " + of;
  input.was = input.value;
  if (of) input.setAttribute("aria-label", label + note + " of " + of);
  wrap.append(input);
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

function row(...parts) {
  const made = element("div");
  made.className = "row";
  made.append(...parts);
  return made;
}

function card(place, act) {
  const name = place.name, made = element("article");
  made.append(element("h3", name), element("p", [place.kind, place.engine, place.state, place.network ? "with the network" : "no network"].join(" · ")));
  if (place.about) made.append(element("p", place.about));
  if (place.why) made.append(warning("It takes no job: " + place.why));
  if (place.login) made.append(warning("It needs a login. Run this in a terminal:"), element("code", place.login));
  made.append(testPart(place, act), jobsPart(place, act), limitsPart(place, act), sharesPart(place, act));
  made.append(row(button("Remove", name, () => act({act: "remove", name}))));
  return made;
}

function testPart(place, act) {
  const made = element("section"), name = place.name;
  const words = {never: "Not tested.", failed: "The last test failed.", passed: "The last test passed.",
                 changed: "The file changed since the last test."};
  made.append(element("h4", "Test"), element("p", words[place.tested]));
  const verdict = element("ul");
  for (const [held, what] of place.verdict) verdict.append(element("li", (held ? "pass: " : "FAIL: ") + what));
  made.append(verdict);
  const gpus = field("GPUs to test with", "0", name, "number");
  const typed = field("To allow the network, type the nickname", "", name);
  const line = row(gpus.wrap);
  if (place.network) line.append(typed.wrap);
  line.append(button("Test", name, () =>
    act({act: "test", name, gpus: gpus.input.value, typed: typed.input.value}, [gpus.input, typed.input])));
  made.append(line);
  return made;
}

function jobsPart(place, act) {
  const made = element("section");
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
  const made = element("section"), name = place.name, inputs = [];
  made.append(element("h4", "Limits"), element("p", "GPU hours used in the last 7 days: " + place.used.toFixed(1)));
  for (const limit of place.limits) {
    const one = field(limit.name + " (" + limit.meaning + ")", limit.value ?? "", name, "text", limit.missing ? " · missing" : "");
    one.input.inputMode = "decimal";
    inputs.push([limit, one.input]);
    made.append(one.wrap);
  }
  // Only what the person changed goes: an unchanged one needs no rewrite of the file.
  made.append(row(button("Save limits", name, () => act({act: "limit", name,
    limits: inputs.filter(([limit, input]) => input.value !== String(limit.value ?? "")).map(([limit, input]) => limit.name + "=" + input.value.trim())},
    inputs.map(([, input]) => input)))));
  return made;
}

function sharesPart(place, act) {
  const made = element("section"), name = place.name;
  made.append(element("h4", "Repositories"));
  const share = (project, jobs, hours, used) => {
    const of = (project || "a new repository") + " at " + name;
    const which = field("Repository as owner/name", project, of);
    const many = field("Jobs at the same time", jobs, of);
    const gpu = field("GPU hours in 7 days", hours, of, "text", used === undefined ? "" : " (" + used.toFixed(1) + " used)");
    which.input.readOnly = Boolean(project);
    made.append(row(which.wrap, many.wrap, gpu.wrap, button(project ? "Save share" : "Add repository", of, () =>
      act({act: "share", name, project: which.input.value, jobs: many.input.value, gpu_hours_week: gpu.input.value},
        [which.input, many.input, gpu.input]))));
  };
  for (const one of place.shares) share(one.project, one.jobs, one.gpu_hours_week, one.used);
  const limit = (wanted) => place.limits.find((one) => one.name === wanted).value ?? "";
  for (const project of place.unallowed) share(project, limit("jobs"), limit("gpu_hours_week"));
  share("", limit("jobs"), limit("gpu_hours_week"));
  return made;
}

function addForm(act) {
  const made = element("details"), title = element("summary", "Add a computer or a cluster");
  made.append(title);
  const inputs = {};
  const one = (key, label, value, type) => {
    const got = field(label, value, "the new place", type);
    inputs[key] = got.input;
    made.append(got.wrap);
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
  made.append(row(button("Add and test", "", () => {
    const request = {act: "add"};
    for (const [key, input] of Object.entries(inputs)) request[key] = input.type === "checkbox" ? input.checked : input.value.trim();
    for (const key of ["projects", "images", "data", "programs", "hide"]) request[key] = words(request[key]);
    act(request);
  })));
  return made;
}
