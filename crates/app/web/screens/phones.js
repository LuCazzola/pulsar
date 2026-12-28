// The screen of the phones: set the phone page up, add a phone with a code on the screen, see each device, lock a lost
// one out.
const LETTERS = "23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
const NICKNAME = /^[a-z0-9]+(-[a-z0-9]+)*$/;

// The characters that open the code are made here, so no answer of the program holds them. 256 is 8 times 32.
const newLetters = () => Array.from(crypto.getRandomValues(new Uint8Array(12)), (byte) => LETTERS[byte % 32]).join("");

const phoneTell = (place, text) => place.replaceChildren(prose("p", text));
const phoneButton = (text, click, type = "button") => {
  const made = element("button", text);
  made.type = type;
  if (click) onPress(made, click);
  return made;
};
const phoneField = (label, type) => {
  const whole = element("label", label);
  const input = element("input");
  input.type = type;
  input.autocomplete = "off";
  input.spellcheck = false;
  input.required = true;
  whole.append(input);
  return [whole, input];
};
async function phones(method, address, headers) {
  const answer = JSON.parse(await (method === "GET" ? window.get(address, headers) : window.post(address, headers)));
  if (answer.fault) throw new Error(answer.fault);
  return answer;
}

// Black on white in any color scheme, with the quiet zone of 4 around it.
function drawCode(rows) {
  const ns = "http://www.w3.org/2000/svg", size = rows.length + 8;
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("viewBox", "0 0 " + size + " " + size);
  svg.setAttribute("role", "img");
  svg.setAttribute("aria-label", "The code that your phone scans");
  svg.setAttribute("shape-rendering", "crispEdges");
  const white = document.createElementNS(ns, "rect");
  for (const [name, value] of [["width", size], ["height", size], ["fill", "#fff"]]) white.setAttribute(name, String(value));
  const dark = document.createElementNS(ns, "path");
  let drawn = "";
  rows.forEach((row, y) => {
    for (let x = 0; x < row.length; x++) if (row[x] === "1") drawn += "M" + (x + 4) + " " + (y + 4) + "h1v1h-1z";
  });
  dark.setAttribute("d", drawn);
  dark.setAttribute("fill", "#000");
  svg.append(white, dark);
  return svg;
}

const STANDING = {"signed-in": "signed in", ended: "its token has ended", again: "must sign in again"};

function deviceList(found, lock) {
  const list = element("ul");
  for (const one of found.devices) {
    const item = element("li");
    const out = phoneButton("Lock out", () => lock(one.name));
    out.className = "halt single";
    out.setAttribute("aria-label", "Lock out " + one.name);
    item.append(
      element("strong", one.name),
      element("span", "token ends " + one.ends + " · " + (STANDING[one.standing] || "not known")),
      element("span", "last sign of life: " + one.last),
      out,
    );
    list.append(item);
  }
  if (found.unnamed) {
    const item = element("li");
    item.append(
      element("strong", "not known"),
      element("span", "signed in before pulsar kept this list · token ends " + found.unnamed.ends + " · " + (STANDING[found.unnamed.standing] || "not known")),
      element("span", "last sign of life: not known"),
    );
    list.append(item);
  }
  if (!list.children.length) return element("p", "No phone or browser has signed in from this computer. Add one with the form.");
  return list;
}

function computerList(found) {
  const list = element("ul");
  for (const one of found.computers) {
    const item = element("li");
    item.append(element("strong", one.name), element("span", "last sign of life: " + (one.seen || "not known")));
    list.append(item);
  }
  return list;
}

// Which linked repositories are on the page. Each act asks what the command asks at a terminal, and then tries again.
function onThePage(found, draw) {
  const whole = element("div"), asked = element("div"), list = element("ul"), buttons = [];
  asked.setAttribute("aria-live", "polite");
  asked.tabIndex = -1;
  const [nameLabel, name] = phoneField("This computer’s name on the page (optional)", "text");
  name.required = false;
  name.value = found.name;
  const holdAll = (held) => {
    for (const button of buttons) waits(button, held);
  };
  const send = async (address, headers, says) => {
    holdAll(true);
    // A "yes" under the list is gone while it waits, so the keyboard goes to what the app says.
    const inside = asked.contains(document.activeElement);
    phoneTell(asked, says);
    if (inside) asked.focus();
    const encoded = Object.fromEntries(Object.entries(headers).map(([key, value]) => [key, encodeURIComponent(value)]));
    try {
      return await phones("POST", address, encoded);
    } catch (fault) {
      phoneTell(asked, fault.message);
      return null;
    } finally {
      holdAll(false);
    }
  };
  // A question with its two answers. The keyboard starts at the one that changes nothing, when it is still on `from`.
  const confirm = (from, title, text, yesWords, noWords, act) => {
    const yes = phoneButton(yesWords, act), no = phoneButton(noWords, () => asked.replaceChildren());
    const here = stillOn(from, asked);
    asked.replaceChildren(element("h3", title), element("p", text), box("div", "act", yes, no));
    if (here) no.focus();
  };
  // `said`: what to tell when it is done, where "is on the page" is no news.
  const put = async (repo, create, code, said) => {
    const from = document.activeElement;
    const answer = await send("/phones/page/on", {"X-Repo": repo, "X-Name": name.value, "X-Create": create, "X-Page-Code": code},
      "Putting " + repo + " on the page. This waits for GitHub and can take some minutes.");
    if (!answer) return;
    if (answer.needs === "repository") {
      confirm(from, "Make a private repository?",
        "Pulsar makes the private repository " + answer.repository + " on your GitHub account. It holds what the page shows.",
        "Yes, make it", "No, make nothing", () => put(repo, answer.repository, code, said));
    } else if (answer.needs === "code") {
      const form = element("form");
      const [label, typed] = phoneField("The code of your other computer", "password");
      form.append(
        prose("p", "Another computer of yours seals the page. On that computer, run `pulsar page --code` in a terminal, and type the code here."),
        label,
        phoneButton("Use this code", null, "submit"),
      );
      if (answer.why) form.append(prose("p", answer.why));
      form.addEventListener("submit", (event) => {
        event.preventDefault();
        const given = typed.value.trim();
        typed.value = "";
        return put(repo, create, given, said);
      });
      const here = stillOn(from, asked);
      asked.replaceChildren(form);
      if (here) typed.focus();
    } else {
      await draw([said || answer.done, answer.note], from, asked);
    }
  };
  const takeOff = async (repo) => {
    const from = document.activeElement;
    const answer = await send("/phones/page/off", {"X-Repo": repo}, "Taking " + repo + " off the page. This waits for GitHub.");
    if (answer) await draw([answer.done, answer.note], from, asked);
  };
  for (const {repo, on} of found.repos) {
    const act = phoneButton(on ? "Take off" : "Put on the page", () => on
      ? confirm(act, "Take " + repo + " off the page?", "The page shows " + repo + " no more, and sends it no more requests from this computer.",
        "Yes, take it off", "No, keep it", () => takeOff(repo))
      : put(repo, "", ""));
    act.className = "single";
    act.setAttribute("aria-label", on ? "Take " + repo + " off the page" : "Put " + repo + " on the page");
    buttons.push(act);
    const item = element("li");
    item.append(element("strong", repo), element("span", on ? "on the page" : "not on the page"), act);
    list.append(item);
  }
  if (found.set_up) {
    whole.append(element("h3", "Repositories on the page"));
  } else {
    whole.append(element("h3", "Set up the phone page"), element("p",
      "The phone page shows your squads on your phone. What it shows goes to one private repository of yours on GitHub, sealed so that GitHub cannot read it. Put a repository on the page, then add your phone."));
  }
  if (found.repos.length) {
    whole.append(nameLabel, element("p", "Leave it empty, and pulsar takes a free name. People who can read the project see it."));
    // A repository on the page has no "Put on the page" that would take the name or the code along, so these try it again.
    const shown = found.repos.find((one) => one.on);
    const again = (text, said) => {
      const made = phoneButton(text, () => put(shown.repo, "", "", said));
      made.className = "single";
      buttons.push(made);
      return made;
    };
    if (shown) {
      whole.append(again("Save the name", "The name is saved."));
      if (!found.secret) {
        whole.append(
          element("p", "This computer does not have the secret of the page, so it does no request and writes no state. Take the code of your other computer."),
          again("Type the code", "This computer has the secret of the page now."),
        );
      }
    }
    whole.append(list, asked);
  } else {
    whole.append(element("p", "No repository is linked on this computer. Link one on the screen Repositories first."));
  }
  return whole;
}

async function showPhones(place) {
  const whole = classed(element("div"), "phones");
  place.append(whole);
  // `said`: what the act that led here did. `from`: where its press left the keyboard.
  const draw = async (said = [], ...from) => {
    let found;
    try {
      found = await phones("GET", "/phones/page");
    } catch (fault) {
      phoneTell(whole, fault.message);
      return;
    }
    const news = element("div");
    news.setAttribute("role", "status");
    news.append(...said.filter(Boolean).map((text) => prose("p", text)));
    const page = classed(onThePage(found, draw), "box");
    news.tabIndex = -1;
    // The button that had the keyboard is gone, so it goes on from the news. Where the person moved it, it stays.
    const here = said.length && stillOn(...from);
    anew(whole, news, () => whole.replaceChildren(news, page));
    if (here) news.focus();
    if (found.set_up) await showDevices(whole, page);
  };
  await draw();
}

// Once the page is set up: add a phone, the devices, and the computers.
async function showDevices(whole, page) {
  const adding = element("div"), asked = element("div"), devices = element("div"), computers = element("div");
  devices.setAttribute("aria-live", "polite");
  asked.setAttribute("aria-live", "polite");
  devices.tabIndex = asked.tabIndex = -1;

  const reload = async () => {
    try {
      const found = await phones("GET", "/phones");
      anew(devices, devices, () => devices.replaceChildren(deviceList(found, lock)));
    } catch (fault) {
      phoneTell(devices, fault.message);
    }
  };

  const lock = async (name) => {
    let follows;
    try {
      follows = await phones("GET", "/phones/what-follows", {"X-Name": name});
    } catch (fault) {
      phoneTell(asked, fault.message);
      return;
    }
    const steps = element("ul");
    steps.append(
      element("li", "The page gets a new secret. No old device and no old request does anything here any more."),
      element("li", follows.others.length ? "These devices must scan a new code: " + follows.others.join(", ") + "." : "No other device in this list has to scan a new code."),
      element("li", "A device that signed in from another computer must scan a new code too."),
      prose("li", "Each other computer of yours needs the new code: run `pulsar page --code` here, and type it on this screen there."),
      element("li", "You delete the token " + follows.token + " on GitHub. Pulsar cannot delete it."),
    );
    const keep = phoneButton("No, keep it", () => asked.replaceChildren());
    keep.setAttribute("aria-label", "No, keep " + name);
    const yes = phoneButton("Yes, lock out", async () => {
      waits(yes, true);
      waits(keep, true);
      asked.append(element("p", "Locking out " + name + ". This waits for GitHub."));
      // What the app says takes the place of the question, and of the keyboard that is still on it.
      const tell = (...said) => {
        const here = stillOn(yes, keep);
        asked.replaceChildren(...said);
        if (here) (said[1] ?? asked).focus();
      };
      try {
        const done = await phones("POST", "/phones/lock-out", {"X-Name": name});
        tell(
          element("p", name + " is locked out. Now delete the token " + done.token + " on GitHub."),
          githubLink("Open the tokens on GitHub", done.tokens),
          ...done.notes.map((note) => element("p", note)),
        );
      } catch (fault) {
        tell(prose("p", fault.message));
      }
      await reload();
    });
    yes.className = "halt";
    yes.setAttribute("aria-label", "Yes, lock out " + name);
    asked.replaceChildren(element("h3", "Lock out " + name + "?"), steps, box("div", "act", yes, keep));
    keep.focus();
  };

  const form = element("form");
  const [nameLabel, name] = phoneField("Nickname of the device, such as my-phone", "text");
  const [tokenLabel, token] = phoneField("The token from GitHub", "password");
  const link = element("p"), shown = element("div");
  shown.setAttribute("aria-live", "polite");
  const good = () => {
    const fits = NICKNAME.test(name.value) && name.value.length <= 28;
    if (!fits) phoneTell(shown, "A nickname has 28 signs at most: small letters, digits and -, such as my-phone.");
    return fits;
  };
  const make = phoneButton("Make the token on GitHub", async () => {
    link.replaceChildren();
    shown.replaceChildren();
    if (!good()) return;
    try {
      const made = await phones("POST", "/phones/form", {"X-Name": name.value});
      link.replaceChildren(
        githubLink("Open GitHub’s form", made.form),
        element("span", " At “Repository access” choose “Only select repositories”, then " + made.repository + ". Then make the token and paste it below."),
      );
    } catch (fault) {
      phoneTell(shown, fault.message);
    }
  });
  const show = phoneButton("Show the code", null, "submit");
  form.append(nameLabel, make, link, tokenLabel, show, shown);
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (waiting(show) || !good()) return;
    const letters = newLetters(), pasted = token.value.trim(), device = name.value;
    // The token leaves the field at once.
    token.value = "";
    waits(show, true);
    phoneTell(shown, "Pulsar tries what the token may do. This can take some minutes.");
    try {
      // A header holds no other signs, and a token has none.
      if (!/^[A-Za-z0-9_]+$/.test(pasted)) throw new Error("That is not a fine-grained token. It starts with github_pat_.");
      const made = await phones("POST", "/phones/add", {"X-Name": device, "X-Token": pasted, "X-Letters": letters});
      shown.replaceChildren(
        element("p", "Scan it with your phone’s camera. Then type these 12 characters there. Keep them here until you are in. Nobody else may see them."),
        drawCode(made.code),
        element("p", letters.replace(/(.{4})(?=.)/g, "$1-")),
        phoneButton("Done, hide the code", () => shown.replaceChildren()),
      );
      shown.children[2].className = "letters";
      await reload();
    } catch (fault) {
      phoneTell(shown, fault.message);
    }
    waits(show, false);
  });
  adding.append(element("h3", "Add a phone"), form);

  // The part with the repositories moves into the cards, and keeps the keyboard.
  const at = document.activeElement, held = page.contains(at);
  whole.append(box("div", "cards", classed(adding, "box"),
    box("div", "box", element("h3", "Phones and browsers"), devices, asked), page,
    box("div", "box", element("h3", "Computers on the page"), computers)));
  if (held) at.focus();
  phoneTell(devices, "Reading the phones. This takes a moment.");
  phoneTell(computers, "Asking GitHub…");
  await reload();
  try {
    computers.replaceChildren(computerList(await phones("GET", "/phones/computers")));
  } catch (fault) {
    phoneTell(computers, "The computers on the page are not known: " + fault.message);
  }
}

addScreen("Phones", showPhones);
