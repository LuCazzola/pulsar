// The screen of the phones: add one with a code on the screen, see each device, lock a lost one out.
const LETTERS = "23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
const NICKNAME = /^[a-z0-9]+(-[a-z0-9]+)*$/;

// The characters that open the code are made here, so no answer of the program holds them. 256 is 8 times 32.
const newLetters = () => Array.from(crypto.getRandomValues(new Uint8Array(12)), (byte) => LETTERS[byte % 32]).join("");

const phoneTell = (place, text) => place.replaceChildren(element("p", text));
const phoneButton = (text, click, type = "button") => {
  const made = element("button", text);
  made.type = type;
  if (click) made.addEventListener("click", click);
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
// A link goes to GitHub or nowhere.
const toGitHub = (text, address) => {
  if (!String(address).startsWith("https://github.com/")) return element("p", text);
  const made = element("a", text);
  made.href = address;
  made.target = "_blank";
  made.rel = "noopener noreferrer";
  return made;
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
    item.append(
      element("strong", one.name),
      element("span", "token ends " + one.ends + " · " + (STANDING[one.standing] || "not known")),
      element("span", "last sign of life: " + one.last),
      phoneButton("Lock out " + one.name, () => lock(one.name)),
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
  if (!list.children.length) return element("p", "No phone or browser has signed in from this computer.");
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

async function showPhones(place) {
  const box = element("div");
  box.className = "phones";
  place.append(box);
  const adding = element("div"), asked = element("div"), devices = element("div"), computers = element("div");
  devices.setAttribute("aria-live", "polite");
  asked.setAttribute("aria-live", "polite");

  const reload = async () => {
    try {
      devices.replaceChildren(deviceList(await phones("GET", "/phones"), lock));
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
      element("li", "Each other computer of yours needs the new code: run `pulsar page --code` here."),
      element("li", "You delete the token " + follows.token + " on GitHub. Pulsar cannot delete it."),
    );
    const keep = phoneButton("No, keep " + name, () => asked.replaceChildren());
    const yes = phoneButton("Yes, lock out " + name, async () => {
      yes.disabled = keep.disabled = true;
      asked.append(element("p", "Locking out " + name + ". This waits for GitHub."));
      try {
        const done = await phones("POST", "/phones/lock-out", {"X-Name": name});
        asked.replaceChildren(
          element("p", name + " is locked out. Now delete the token " + done.token + " on GitHub."),
          toGitHub("Open the tokens on GitHub", done.tokens),
          ...done.notes.map((note) => element("p", note)),
        );
        // The button that had the focus is gone, so the keyboard goes on from the next step.
        asked.children[1].focus();
      } catch (fault) {
        phoneTell(asked, fault.message);
      }
      await reload();
    });
    asked.replaceChildren(element("h3", "Lock out " + name + "?"), steps, yes, keep);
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
        toGitHub("Open GitHub’s form", made.form),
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
    if (!good()) return;
    const letters = newLetters(), pasted = token.value.trim(), device = name.value;
    // The token leaves the field at once.
    token.value = "";
    show.disabled = true;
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
    show.disabled = false;
  });
  adding.append(element("h3", "Add a phone"), form);

  box.append(adding, element("h3", "Phones and browsers"), devices, asked, element("h3", "Computers on the page"), computers);
  phoneTell(computers, "Asking GitHub…");
  await reload();
  try {
    computers.replaceChildren(computerList(await phones("GET", "/phones/computers")));
  } catch (fault) {
    phoneTell(computers, "The computers on the page are not known: " + fault.message);
  }
}

addScreen("Phones", showPhones);
