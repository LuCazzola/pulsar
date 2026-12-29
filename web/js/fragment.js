// The first file that runs. It takes a sign-in out of the address before anything else loads. What follows the # never goes to a server.
// The browser's history keeps the first address, so the sign-in in it is encrypted. `pulsarSignIn()` gives it to main.js once.
{
  const take = () => {
    const hash = location.hash;
    if (!/^#s\d*=|github_pat_/.test(hash)) return '';
    history.replaceState(null, '', location.pathname + location.search);
    if (/^#s\d+=/.test(hash)) return '?';  // the form of a newer pulsar, which this page cannot open
    return /^#s=([\w-]{60,600})$/.exec(hash)?.[1] ?? '';
  };
  let first = take();
  window.pulsarSignIn = () => { const now = first || take(); first = ''; return now; };
}
