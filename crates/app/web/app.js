"use strict";
// The frame of the app: a menu with one place for each screen. Each screen adds itself from a file of its own. Text from
// this computer becomes text on the page, never markup.
const screens = [];
const addScreen = (title, show) => screens.push({title, show});
const element = (tag, text) => {
  const made = document.createElement(tag);
  if (text !== undefined) made.textContent = text;
  return made;
};
const later = (command) => (place) =>
  place.append(element("p", "This screen comes later. Until then, use `" + command + "` in a terminal."));

async function start() {
  const state = JSON.parse(await window.get("/state"));
  document.title = "Pulsar";
  const menu = element("nav");
  const place = element("section");
  const show = (chosen) => {
    place.replaceChildren(element("h2", chosen.title));
    chosen.show(place, state);
    for (const button of menu.children) button.setAttribute("aria-current", String(button.textContent === chosen.title));
  };
  for (const one of screens) {
    const button = element("button", one.title);
    button.type = "button";
    button.addEventListener("click", () => show(one));
    menu.append(button);
  }
  const head = element("header");
  head.append(element("h1", "Pulsar"), element("small", "version " + state.version));
  document.getElementById("app").replaceChildren(head, menu, place);
  show(screens[0]);
}
