# The control page

`web/` is the page you open on your phone or computer. It shows what needs you, and it sends your answers. It is plain files: no build, no server, no project data in them.

Look at it first: <https://lucazzola-pulsar.github.io/?demo>. The example speaks with nobody.

## Where it is

**<https://lucazzola-pulsar.github.io>. Everybody uses this one page, so you host nothing.** You need a GitHub account.

- What you see comes from your own private repository, `pulsar-state`, with your own token. Your browser speaks to GitHub, and to no other server.
- What your computers write there, and what you ask from the page, is [sealed](#the-sealed-page): GitHub, and somebody who has the token alone, cannot read it, and orders nothing.
- Several repositories are on the same page. Run `pulsar page` in each one, then choose at the top. Each has its own constellations, questions and "Pause".
- Several computers can work on one repository. The page shows the project once, and the agents of each computer under its name, with their own switches.
- You choose that name at `pulsar page`; `--name` changes it. People who can read the project can read it. `--off` takes this computer off the page.
- Who can change the page's files could read your token. For this page, that is pulsar's author. Host your own page when you do not want that.
- Once a day, your computer compares the page that you use with the files of the pulsar that is installed. If they differ, it looks again after an hour. Then it tells you on the page, in `pulsar status` and in `pulsar doctor`.
  - It cannot compare a page of another version. `pulsar doctor` says so. Who changes the page can give it another version, so this check does not stop everybody.
  - It compares what your computer gets, not what your phone gets.
  - Without a connection it says nothing, and tries again.

### A page of your own

The browser shares its storage between all pages of one address. So give your page an address that holds nothing else.

`pulsar page --site <organization>` does it, with GitHub Pages:

1. [Make a free organization](https://github.com/account/organizations/new?plan=free) for the page alone. GitHub lets only a person do this.
2. Run the command. It makes the public repository `<organization>/<organization>.github.io` and puts the page there. It holds no project data.

- It refuses your own account, and an organization with another site. `pulsar doctor` checks this again.
- Each project shows its computers and the version of pulsar on each. When one is behind the newest release, the page names it, and the command to run there. The page itself cannot update a computer: a stolen phone could then install code. It asks GitHub for the releases without your sign-in.
- After an update of pulsar, your page gets the files of the new version by itself. Only the installed pulsar does that. A copy of the code that you run by hand publishes nothing, unless you type `pulsar page --site`.

Any other static host works too: put the folder `web/` there, then run `pulsar page --address <url>`. On a sub-path, or at a `github.io` address that pulsar did not make, that page keeps nothing. You sign in each time. `pulsar page --address ""` goes back to the shared page.

## Sign in

1. On your computer, run `pulsar page` in the repository, or use the screen Phones of [the local app](app.md#phones). After your yes, pulsar makes the private repository `pulsar-state`.
2. Give the device a nickname, such as `phone`. The token is then named `pulsar-page-phone`, so you know later which one to delete.
3. It opens GitHub's form for a token. At "Repository access", choose "Only select repositories", then `pulsar-state`. The rest is filled in.
4. Generate the token, and paste it in the terminal. It does not show.
5. Scan the QR code with your phone. Type the 12 characters that stand under it, and choose a password. The code brings the token and the [secret of the page](#the-sealed-page).

- The computer tries the token first. It refuses one that opens another private repository, may change another repository of yours, or has more permissions. It says why.
- It tries each public repository of your account, up to 500. With more, it refuses the token.
- Your login must own the repository, or stand in `[trust] control` of its `config.toml`. A name in `[trust] people` answers on GitHub, and gets no page.
- The computer does not keep the token. It keeps the day on which the token ends.
- No phone at hand? Type `here` under the code, and the page opens on this computer. It asks for the 12 characters too.
- The QR code and the link hold the token and the secret encrypted, because a browser keeps each address in its history. They open nothing without the 12 characters, so do not keep the two together.
- A token lives 90 days. The page warns you 10 days before. Then run `pulsar page` again, and scan the new code.
- When you lose the phone, or to end a sign-in everywhere, delete the token on [GitHub](https://github.com/settings/personal-access-tokens).
- `pulsar page --devices` lists the devices that signed in from this computer: the nickname, the day of the sign-in, the last day of the token and the time of its last request. A device that sent nothing shows "no request yet". One that signed in before pulsar noted requests shows "not known". Only a request counts, such as an answer or a pause: a device that only reads leaves no sign. It also lists the computers on the page, with their last sign of life. A device that signed in from another computer is not in this list.
- Each request names its device by a mark: 16 signs of a hash of the device's token. It travels inside the seal. The computer takes GitHub's time of the push as the time of the request. A page sends the mark only to a computer whose state says that it takes it, so an older pulsar still gets its requests.
- A nickname of a device that is signed in is refused, with a free one as the offer. A device that must sign in again, or has ended, takes its own name once more. GitHub takes each token name once, so delete the old token first.
- `pulsar page --lock-out <nickname>` shuts a lost device out. It says what follows, and after your yes it makes a new secret. You delete the token `pulsar-page-<nickname>` on GitHub: pulsar cannot.
- [The local app](app.md#phones) does the same three things on its screen Phones: add a phone, see the devices, and lock one out.
- The page takes no bare token. Paste a token in the terminal only: there, the computer checks it first.

**As an app.** On Android: the browser's menu, then "Add to Home screen". On an iPhone, the app has a storage of its own. Scan the code, add the page to the home screen, tap "Copy the sign-in", and paste it in the app. The copy is encrypted too.

## The sealed page

A computer encrypts `state.json` and each picture before it pushes them: AES-256-GCM, with a key from a secret of 128 random bits. The secret is made at your first `pulsar page`, lies in `~/.config/pulsar/page.key`, and never goes to GitHub. No agent session reads that folder.

- Each file is bound to its folder and its kind. A device with the secret shows nothing of a file that was changed, moved, or is not sealed, and says so. Of a state that is not sealed, it takes only the computer's name.
- A picture has a name there that says nothing about it: an HMAC of its name here.
- All repositories and computers of yours have one secret. A second computer asks for it once, at `pulsar page` in a terminal or on the screen Phones of the local app. `pulsar page --code` shows it on a computer that has it.
- Each request is sealed too, for one computer and one id, with a key of its own. A computer opens the seal before it reads anything of the request. A plain, changed or moved one is refused.
- Without the secret, or with a damaged file of it, a computer writes nothing and does no request of the page. `pulsar status` and `pulsar doctor` say why.
- After a lost device, `pulsar page --new-secret` in a terminal makes a new secret and shows the code that signs a device in. It leaves a note, sealed with the old secret, in `changed/`. Each other computer that reads it gives its old secret up and does nothing until you type the new code at `pulsar page`. The computer that made the new secret runs `pulsar page` as before. A new sign-in takes no request along that still waited on the device: the page says how many were not sent.
- What stays visible there: the names of the folders, which hold the names of your repositories, the sizes and the times.

**When you come from an older pulsar.** On each computer, run `pulsar update`, then `pulsar page`. Then scan the new code on each device: a sign-in from before has no secret. Until then the page says what to run. A page of an older version sends plain requests, which are refused: load the page again. The first sealed state takes the plain files away. GitHub replaces the history of `pulsar-state` at most writes, but it is not known how long it keeps the old commits. Who must be sure deletes the repository, and runs `pulsar page` again.

## The password

- It has 12 characters or more. Four words that do not belong together are good, and your phone's password manager can keep it.
- The page asks for it at each new load, after 15 minutes without use, and after "Lock".
- 10 wrong tries delete the sign-in from the device. A reload does not start the count again.
- "Forget this device" deletes it at once.
- A PIN from before 0.3.2 still opens its sign-in. Scan a new code to choose a password.

The page keeps the token encrypted: AES-256-GCM, with a key from the password by a million rounds of PBKDF2-SHA-256. The password itself is stored nowhere.

What it stops: a person who picks up your phone, and a person who copies its storage. The second one can try passwords without a count, so the password must be strong.

What it does not stop:

- A program on the phone that reads the screen or the keys.
- A changed page: see [Where it is](#where-it-is).

## What the browser keeps

The page sets no cookies and tracks nobody. It keeps three things in the browser's local storage, and only because the sign-in needs them:

| Name | What it is | Until |
|---|---|---|
| `pulsar.box` | the sign-in, encrypted | you forget the device, or ten wrong passwords |
| `pulsar.tries` | the count of wrong passwords | the right password |
| `pulsar.kept` | your answers that wait, your drafts, the project you chose and the ids and hashes of your last requests, encrypted | you forget the device |

"Forget this device" deletes all of them. GitHub delivers the page, so its [privacy statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement) holds for what GitHub sees, such as your internet address.

## The branch of a goal

A goal under "Work" says on which branch its work is collected, and how many changes that branch is ahead of where it goes next. Its page draws the way to your default branch, and says when you are asked to merge. A tap on "The changes that are ahead" lists them. "Tasks in progress" and a constellation at work name the branch too.

"Change" beside the branch opens three choices: the branch `agents/pulsar/<name>` that collects the work, the one that it goes into next, and when you are asked. An empty field is the usual one. The second field shows only for a goal with a branch of its own: the usual branch goes into your default branch only, and a `Next:` without such a branch is refused. Before you save, the page says what will be different. Tasks at work keep their branch. Your computer refuses a branch that is the default branch or is not under `agents/pulsar/`, and writes nothing.

- A change is a merged pull request. Goals that share a branch show the same count.
- When GitHub does not say how far a branch is ahead, such as before the branch is made, the page says "not known".
- A line of a milestone that cannot be read shows on its goal, with the lines as they stand. Its tasks wait until you save the three choices again.

In a terminal, `pulsar status` prints the same for each goal, and `pulsar milestone way <number> --branch agents/pulsar/<name> --next usual --ask "each change"` changes them. What you leave out stays.

## The supervisor

- Under a question, "The supervisor advises" says what [the supervisor](supervisor.md) found and what it would choose. The choices stay yours. "Take it back" removes the advice from the page and deletes its comment on GitHub.
- While a supervisor is on, you can write to it under "Constellations". It reads a message within 2 minutes, and its reply shows there. With none on, the page says so and takes no message.
- Under "Constellations", each computer has a row for its [supervisor](supervisor.md). While it is on, the row says until when, and "Turn off" ends it. The page cannot switch it on: you do that at that computer, in the [local app](app.md#repositories) or with `pulsar supervisor on`.
- "Turn off" goes to the one computer of its row. It names the time that you saw, so a late or doubled request never ends one that you switched on since. A computer with an older pulsar sends no row.

## With the keyboard

Each view works with the keyboard alone. A press can take its own button away, such as "Stop" or "Remove". The keyboard then goes to what took its place, to the next thing of the list, or to the heading of the new view. New data that arrives by itself never moves it.

The CI checks the views of the example page in a Chrome, at 320 and 1440 pixels. Tab and Shift+Tab reach each control in the order in which you see it, each shows its mark, and each has a name. Nothing leaves the screen, and text has a contrast of 4.5 to 1, by day and by night. Not tried for real: no person has used the page by keyboard or with a screen reader.

## A card of a constellation

A card says when it runs: the next start, how the last run ended, how many tasks are ready for it, and the sessions and merged changes of the last 24 hours. A row with nothing to say is left out. With a computer on an older pulsar, "Last" and "Today" are left out.

## When a goal is done, and the last week

A milestone with open tasks says about when they end, as a span such as "Done in 1 to 3 days". The pace is that of the tasks of this goal that merged in the last 7 days, counted from the first of them, and at least over 2 days. The span is that pace, more or less by the square root of the count of tasks. With fewer than 3 merged tasks, one more or less moves the end too much, and the page says that it is too little to say. A task that waits for you is not counted as work of the squads: the line says that it waits.

Under the report of the last 24 hours, "Last week" says for each open goal what was merged, how often it was sent back, what it cost and how long questions waited for you. No model writes it.

- Only merged pull requests of the agents count. A question about a merge is not counted as waiting.
- A goal has the cost of the sessions that noted one of its tasks. Reviews and plans note no task. Their cost and that of the other sessions of no open goal stand on a line of their own.
- A cost that is not known is named so, and is never 0. A session that was stopped from outside has none. Each computer knows the cost of its own sessions only.
- One look at GitHub asks 20 merged changes how often they were sent back. Until each was asked, the line says how many are not counted.
- A list of GitHub is read up to 1000 entries. A week that has more says that its numbers are too low.

## A merge

The question comes when a goal says so: at its end, at each change, or never. A milestone says it in a line `Ask:`, and without one it is at the end.

"Not now" holds until there is new work. Where a goal asks at each change, "Not until the goal is done" writes that choice into its milestone.

The page never merges. "OK" opens the pull request on GitHub, in a new tab, and you merge it there. The page goes to the next question at once. A line below it stays until your computer has seen the merge. After 10 minutes without one, the page asks again.

## What it does when

| | |
|---|---|
| You answer a question | A tap selects, and "Confirm" sends at once. The answer names the question as you saw it. When that changed since, the computer refuses it, and you read it again. |
| You change a setting | The request waits 5 seconds for "Undo". If you leave the page, it goes out at once. |
| You tap the switch of a constellation | With a timer, on means that it runs at its times. By hand, on starts a run now, and the switch goes off when the run has ended. Off ends the run after its present session, and also stops a timer. |
| A switch is in the middle | Your computer does not have the request yet. A ring turns, and the card says "Turning on" or "Turning off". After a minute it says when your computer was last seen. A tap takes the request back. The Restless switch does the same. |
| You start "Restless" with one task | "What it works on" has the open tasks that a squad can take. The squad takes that task alone, and ends with it (`pulsar restless --task`). |
| You tick "Stay until the time is over" | The squad waits where it would end for lack of work, and the card says for what (`--stay`). |
| You tap "Put a team together" | You tick agents of this project, choose one task and an end. The page says when the team has no reviewer. The team has its own card with its task, end and stop, and goes away with its run. Its last line with the cost is under "Runs" (`--team`). |
| Your computer refuses one of these | The page says why, and nothing starts: a task that is closed, a stranger's, held by another squad or waiting for you, an agent that is not there, a pause, a spent budget or a usage limit. With an older Pulsar on the computer the page offers none of the three, and says to update. |
| You tap plus or minus at "Copies at work" | Plus starts one more copy, with the end and the priority of the first. A run with no end gives it tomorrow at 08:00. Minus stops the newest copy after its session. At the limit the card says why plus is off, and the page cannot change the limit (`copies` in `~/.config/pulsar/<repo>.toml`). With an older Pulsar on the computer it names the update. |
| A constellation has copies | They share its card, each with its letter, end, priority, task and stop. A stop names the run by its start, so a late one never stops a later copy with the same letter. A copy that ended leaves the card, and its runs stay in the report under its letter. |
| You make, change or remove a constellation | It holds for one computer, in `~/.config/pulsar/<repo>.toml`. No file of the repository changes. One that runs must stop first. |
| A constellation has lines | Its map shows the agent that chooses, and one way for each line with the tasks that wait there. The line at work is bright. A line without a task runs no session, and says "Nothing to do". |
| You tap a line | It shows its tasks. "To Research" gives a task another label on GitHub, so the other line takes it. A task that an agent works on stays. |
| A task has a label that nobody takes | The page says how many wait. They stay in the queue until a constellation with that line is on. |
| A time of the supervisor is over | Its run says how long it was on, what it cost, and the cost for each hour. `pulsar status` says the same. A cost that no session told is named as not told, and never shown as 0. With "Phone messages" on, your phone gets one message with its report and these numbers. |
| A session reached the usage limit | When the message names the end, the top says until when the agents wait. After that moment it says nothing. The page reads it from `waits_until` in `state.json`, which is there only while the account waits. |
| The first goal with open work is held back, or moves | The first screen says it in one sentence, with the time since when it holds, and `pulsar status` prints the same. A cause that waits for you has a link. When GitHub does not answer, the last sentence stays and is marked as old. The page reads it from `goal` in `state.json`, which is null where no goal has open work. |
| You switch Restless off | The agents of this round finish, then no new round starts. The run ends. |
| You switch a constellation off during a run | The run ends when the present session is done. |
| An end is planned | The card says which one. "Undo", or the Restless switch, lets the run go on to its old end time. When the run has ended already, the page says so. |
| There is no connection | The request waits, and goes out by itself when the connection is back. A switch stays in the middle until then. |
| A job runs or waits | One line on the first screen leads to "Jobs" under "Work". There is each job of all your computers: its state, progress, time, estimate and limit, and what is wrong. Jobs that ended stay for 7 days. |
| You stop a job | The page asks once, then the request goes out. No agent takes part, and it works in a pause too. |
| You ask about a job | An agent reads its record and the end of its log, and answers in a few sentences. This uses your plan, so it does not work in a pause or over the budget. When your message clearly tells it to stop the job, Pulsar stops it. |
| You connected a place | "Jobs" shows its nickname, and whether it is free, busy or needs a login. Without a place and a job, the page shows nothing of this. |
| You tap "Take it back" at a merged change of the report | The page says what follows and asks for your reason. The second tap sends it. The task opens again with your reason, and waits. At the next pass the runner opens a pull request that undoes that one change, for the usual review. |
| Later work stands on the change | The page lists it before the second tap. No pull request opens: a builder undoes the change by hand. So it is too when the reviewer sends the undoing one back. |
| The change is in your main branch | Pulsar never changes it there. A link leads to GitHub. The computer refuses a request for it, whatever the page showed. |
| You open "Told to the squads" under "Work" | One list of your `pulsar tell` lines and your `pulsar order` orders that hold: who gave each, when, for which squad or task, and its text. A line that a session has already says so, and names the changes of that task that were merged since. What ended in the last 7 days stands below, with its end. Older lines are gone. |
| A computer cannot read its file of `pulsar tell` lines | It sends no list, and never an empty one. A note on top names the file and the error. The rest of the page works as before. |
| You tap "Take it back" there | A second tap sends it. Your computer does what `pulsar told --back` or `pulsar order --undo` does, with the same words. A line of the supervisor says why. For its filed task it closes the issue, if nobody claimed it. For its team or started squad it stops the run at the next safe point. A line that ended meanwhile is not taken back, and the page says why. No code is undone: "Take it back" at a merged change does that. |
| You ask about a result | The next planner session answers, on GitHub and in the report. For a video, the question keeps the moment. |
| A result has a picture or a video | It loads when it comes into view. Videos have no sound, and do not start alone if your device asks for less motion. |
| The computer is off | The request waits on GitHub for 24 hours, and runs when the computer is back. After 3 minutes the page says that nobody answered. |
| The page is open | It reads each 20 seconds, and each 5 seconds during an interview or a request. |
| The page is hidden | It reads nothing. |
| The state is older than 20 minutes | It says "Last seen …", and names the computer that may be off. |
| You want to see what was asked | "Last requests" under "Work" shows each one, its time and its result. One that this device did not send is marked. |
| A state was changed, moved, or is not sealed | The page shows nothing of it, and names the computer that needs an update. What waited for that computer is told as not done. |
| Somebody else changed the state | A push of your computer that fails does not count. Your computer writes its own again within a minute, and the page says so for 3 days. |
| Something stopped | It says what, why, and since when. The note goes when it works again. |
| Something happened and is over, such as settings that this computer took | It is under "News", apart from what stopped. "Close" closes it on each device, and it goes by itself after a few days. |

## How it stays safe

- A Content-Security-Policy lets the page load its own files and speak to `api.github.com`, and nothing else.
- All data becomes text nodes. Trusted Types makes the browser refuse markup from a string (in browsers that have it).
- A link from the data must lead to `https://github.com/`. The page makes the address of a merge itself.
- A file is shown only if its name is a hash with the ending of a picture or a video, and its content has that hash. The page opens no SVG and no HTML from the data.
- The sign-in in the QR code is encrypted with the 12 characters (60 bits): AES-256-GCM, with a key from them by a million rounds of PBKDF2-SHA-256 and a new salt. The page still opens the code of a computer with an older pulsar, which brings no secret.
- The page takes the sign-in out of the address and the tab's history before anything else loads. What follows the `#` never goes to a server.
- What waits to be sent is kept encrypted too.
- Inside another page, it shows nothing and takes no sign-in. A static host cannot send the header `frame-ancestors`, so the check is in the page.
- A page that opened this one can close it or send it elsewhere, but not read it. A sign-in that somebody else sends you shows whose it is, before you choose a password.

What a thief of the token can do is in [safety.md](safety.md#if-somebody-steals-the-pages-token).
