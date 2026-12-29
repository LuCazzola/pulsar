// The page can say a few fixed words to its program, and nothing else.
const say = word => window.ipc.postMessage(word);
document.getElementById("minimize").onclick = document.getElementById("close").onclick = () => say("hide");
document.querySelector("header").onpointerdown = event => {
  if (event.button === 0 && !event.target.closest("button")) say("drag");
};
document.onkeydown = event => { if (event.key === "Escape") say("hide"); };
document.oncontextmenu = event => event.preventDefault();
