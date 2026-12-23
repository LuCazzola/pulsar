// The first file that runs. It takes a sign-in out of the address before anything else loads. What follows the # never goes to a server.
// The browser's history keeps the first address, so the sign-in in it is encrypted. `pulsarSignIn()` gives it to main.js once.
{
  const take = () => {
    const hash = location.hash;
    if (!/^#s=|github_pat_/.test(hash)) return '';
    history.replaceState(null, '', location.pathname + location.search);
    return /^#s=([\w-]{60,400})$/.exec(hash)?.[1] ?? '';
  };
  let first = take();
  window.pulsarSignIn = () => { const now = first || take(); first = ''; return now; };
}
