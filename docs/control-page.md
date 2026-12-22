# The control page

`web/` is the page you open on your phone or computer. It shows what needs you, and it sends your answers. It is plain files: no build, no server, no project data in them.

Look at it first: `python3 -m http.server -d web`, then open <http://localhost:8000/?demo>. The example speaks with nobody.

## Where it is

**<https://lucazzola-pulsar.github.io>. Everybody uses this one page, so you host nothing.** You need a GitHub account.

- The page is the same files for everybody. What you see comes from your own private repository, `pulsar-state`, with your own token.
- Nobody else sees it: your browser speaks to GitHub, and to no other server.
- Several repositories are on the same page. Choose one at the top. An answer goes only to the repository that you see.
- One computer serves the page of a repository. A second one is refused, with the name of the first. `pulsar page --take-over` moves the page. `pulsar page --off` leaves the place free.
- Who can change the page's files could read your token. For this page, that is pulsar's author. Host your own page when you do not want that.

### A page of your own

The browser shares its storage between all pages of one address. So give your page an address that holds nothing else.

`pulsar page --site <organization>` does it, with GitHub Pages:

1. [Make a free organization](https://github.com/account/organizations/new?plan=free) for the page alone. GitHub lets only a person do this.
2. Run the command. It makes the public repository `<organization>/<organization>.github.io` and puts the page there. It holds no project data.

- It refuses your own account, and an organization with another site. `pulsar doctor` checks this again.
- After an update of pulsar, your page gets the new files by itself.

Any other static host works too: put the folder `web/` there, then run `pulsar page --address <url>`. On a sub-path or on `github.io`, that page keeps the token only until you close it, but for a check mark on the sign-in screen. `pulsar page --address ""` goes back to the shared page.

## Sign in

1. On the page, tap "Open GitHub". The form is filled in.
2. At "Repository access", choose "Only select repositories", then `pulsar-state`.
3. Generate the token, and paste it into the page.

- The token has one permission: Contents, read and write, for that one repository. GitHub adds Metadata, read.
- It stays in that browser. The page sends it to `api.github.com` and to nobody else.
- "Sign out" deletes it from the browser. To end it everywhere, delete it on GitHub.
- It ends after a year. The page then asks for a new one.

On a phone, choose "Add to Home Screen" first, and sign in there: the app can have a storage of its own.

## What it does when

| | |
|---|---|
| You answer a question | A tap selects, and "Confirm" sends at once. |
| You change a setting | The request waits 5 seconds for "Undo". If you leave the page, it goes out at once. |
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
- A selection holds for one commit. If a merge gets a new commit, nothing is selected any more.
- The page does not open inside another page.
- Who has the token can do what the page can do, a merge into the default branch too. Lock your phone.
