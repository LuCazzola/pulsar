# The control page

`web/` is the page you open on your phone or computer. It shows what needs you, and it sends your answers. It is plain files: no build, no server, no project data in them.

Look at it first: `python3 -m http.server -d web`, then open <http://localhost:8000/?demo>. The example speaks with nobody.

## Host it

**Give the page an address of its own.** The browser shares its storage between all pages of one address. Another page there could read your token.

The easiest free way:

1. Open Cloudflare Pages and make a project with "Direct Upload".
2. Drag the folder `web/` onto it.
3. Your page is at `https://<name>.pages.dev`. Put nothing else in that project.

Any other static host works, also from a sub-path. Two things to know:

- **GitHub Pages:** all sites of one account share one address, your docs sites too. Use a free organisation that holds only this page.
- On a sub-path or on `github.io`, the page keeps the token only until you close it. A check mark on the sign-in screen changes this. Set it only if nothing else is at that address. This lowers the risk; it does not remove it.

To update the page, upload the folder again.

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
| The computer is off | The request waits on GitHub for 24 hours. After 3 minutes the page says that nobody answered. |
| The page is open | It reads each 20 seconds, and each 5 seconds during an interview or a request. |
| The page is hidden | It reads nothing. |
| The state is older than 20 minutes | It says "Last seen …": your computer may be off. |

## How it stays safe

- A Content-Security-Policy lets the page load its own files and speak to `api.github.com`, and nothing else. Pictures and videos come from there too.
- All data becomes text nodes. Trusted Types makes the browser refuse markup from a string (in browsers that have it).
- A link from the data must lead to `https://github.com/`.
- A file is shown only if its name is a hash with the ending of a picture or a video. The page opens no SVG and no HTML from the data.
- A selection holds for one commit. If a merge gets a new commit, nothing is selected any more.
- The page does not open inside another page.
- Who has the token can do what the page can do, a merge into the default branch too. Lock your phone.
