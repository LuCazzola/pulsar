# The control page

`web/` is the page you open on your phone or computer. It shows what needs you, and it sends your answers. It is plain files: no build, no server, no project data in them.

Look at it first: `python3 -m http.server -d web`, then open <http://localhost:8000/?demo>. The example speaks with nobody.

## Where it is

**<https://lucazzola-pulsar.github.io>. Everybody uses this one page, so you host nothing.** You need a GitHub account.

- The page is the same files for everybody. What you see comes from your own private repository, `pulsar-state`, with your own token.
- Nobody else sees it: your browser speaks to GitHub, and to no other server.
- Several repositories are on the same page. Choose one at the top. An answer goes only to the repository that you see.
- Several of your computers can work on one repository. The page shows the project once, and the agents of each computer under its name, each with its own switches.
- You choose the name at `pulsar page`; `--name` changes it. People who can read the project can read it. `pulsar page --off` takes this computer off the page.
- Who can change the page's files could read your token. For this page, that is pulsar's author. Host your own page when you do not want that.

### A page of your own

The browser shares its storage between all pages of one address. So give your page an address that holds nothing else.

`pulsar page --site <organization>` does it, with GitHub Pages:

1. [Make a free organization](https://github.com/account/organizations/new?plan=free) for the page alone. GitHub lets only a person do this.
2. Run the command. It makes the public repository `<organization>/<organization>.github.io` and puts the page there. It holds no project data.

- It refuses your own account, and an organization with another site. `pulsar doctor` checks this again.
- After an update of pulsar, your page gets the new files by itself.

Any other static host works too: put the folder `web/` there, then run `pulsar page --address <url>`. On a sub-path, or at a `github.io` address that pulsar did not make, that page keeps nothing: you sign in each time. `pulsar page --address ""` goes back to the shared page.

## Sign in

1. On your computer, run `pulsar page` in the repository. After your yes, it makes the private repository `pulsar-state`.
2. It opens GitHub's form for a token. At "Repository access", choose "Only select repositories", then `pulsar-state`. The rest is filled in.
3. Generate the token, and paste it in the terminal. It does not show.
4. Scan the QR code with your phone. Type the 8 characters that stand under it, and choose a PIN of 8 digits or more.

- The computer tries the token first. It refuses one that opens another private repository, may change another repository, or has more permissions. It says why.
- The computer does not keep the token. It keeps the day on which the token ends.
- For a laptop, type `link` under the code. It needs the 8 characters too.
- The QR code and the link hold the token encrypted, because a browser keeps each address in its history. They open nothing without the 8 characters, so do not keep the two together.
- A token lives 90 days. The page warns you 10 days before. Then run `pulsar page` again, and scan the new code.
- To end a sign-in everywhere, delete the token on [GitHub](https://github.com/settings/personal-access-tokens).
- You can also paste a token in the page by hand. The page then sees only if it opens other private repositories.

**As an app.** On Android: the browser's menu, then "Add to Home screen". On an iPhone, the app has a storage of its own. Scan the code, add the page to the home screen, tap "Copy the sign-in", and paste it in the app. The copy is encrypted too.

## The PIN

- The page asks for it at each new load, after 15 minutes without use, and after "Lock".
- 10 wrong tries delete the sign-in from the device. A reload does not start the count again.
- "Forget this device" deletes it at once.

What it stops: a person who picks up your phone and opens the page.

What it does not stop:

- **A full copy of the phone's data.** The page keeps the token encrypted (AES-GCM, with a key from the PIN by a million rounds of PBKDF2). A PIN of 8 digits has only 100 million forms. A strong computer tries them all in hours, and no count stops it there. A longer PIN helps.
- A program on the phone that reads the screen or the keys.
- A changed page: see [Where it is](#where-it-is).

If you lose the phone, delete the token on GitHub.

## A merge

The page never merges into the default branch. "OK" opens the pull request on GitHub, in a new tab, and you merge it there. The card says "Waiting for your merge", then "Merged" when your computer has seen it.

## What it does when

| | |
|---|---|
| You answer a question | A tap selects, and "Confirm" sends at once. |
| You change a setting | The request waits 5 seconds for "Undo". If you leave the page, it goes out at once. |
| There is no connection | The request waits, and goes out by itself when the connection is back. A switch shows what is true, and what it waits for. |
| You ask about a result | The next planner session answers, on GitHub and in the report. For a video, the question keeps the moment. |
| A result has a picture or a video | It loads when it comes into view. Videos have no sound, and do not start alone if your device asks for less motion. |
| The computer is off | The request waits on GitHub for 24 hours, and runs when the computer is back. After 3 minutes the page says that nobody answered. |
| The page is open | It reads each 20 seconds, and each 5 seconds during an interview or a request. |
| The page is hidden | It reads nothing. |
| The state is older than 20 minutes | It says "Last seen …", and names the computer that may be off. |
| Something stopped | It says what, why, and since when. The note goes when it works again. |

## How it stays safe

- A Content-Security-Policy lets the page load its own files and speak to `api.github.com`, and nothing else. Pictures and videos come from there too.
- All data becomes text nodes. Trusted Types makes the browser refuse markup from a string (in browsers that have it).
- A link from the data must lead to `https://github.com/`.
- A file is shown only if its name is a hash with the ending of a picture or a video. The page opens no SVG and no HTML from the data.
- The sign-in in the QR code is encrypted with 8 random characters (40 bits). PBKDF2-SHA-256, with a million rounds and a new salt, makes two keys from them. One makes an HMAC-SHA-256 stream over the token, the other signs the result (encrypt, then MAC). It is not AES, because Python's standard library has none. A guess costs a million rounds, and the token ends after 90 days.
- The page takes it out of the address and the tab's history before anything else loads. What follows the `#` never goes to a server.
- The page makes the address of a merge itself, from the project and the number, never from the data.
- What waits to be sent is kept encrypted too.
- Inside another page, it shows nothing and takes no sign-in. A static host cannot send the header that forbids the frame itself (`frame-ancestors`), so the check is in the page.
- A page that opened this one in a new window can close it or send it elsewhere. It cannot read it. A sign-in that somebody else sends you shows whose it is, before you choose a PIN.
