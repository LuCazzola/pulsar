// The first file that runs. It takes a sign-in out of the address and out of this tab's history, before anything else loads.
// What follows the # never goes to a server. `pulsarSignIn()` gives it to main.js once.
{
  const take = () => {
    const hash = location.hash;
    if (!/^#t=|github_pat_/.test(hash)) return null;
    history.replaceState(null, '', location.pathname + location.search);
    const m = /^#t=(github_pat_\w{20,240})(?:&e=(\d{4}-\d\d-\d\d))?$/.exec(hash);
    return m && {token: m[1], ends: m[2] ?? ''};
  };
  let first = take();
  window.pulsarSignIn = () => { const now = first ?? take(); first = null; return now; };
}
