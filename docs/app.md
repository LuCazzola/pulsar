# The local app

`pulsar open` opens pulsar's window for this computer: repositories, phones, accounts, places, health and updates. After `pulsar install`, the app menu has its icon too. The window hides beside the clock. The program has the window inside, so an update brings both, and the way back returns both.

The window needs the web view of your system, WebKitGTK 4.1. On Ubuntu and Debian it is the package `libwebkit2gtk-4.1-0`. Where it is missing, `pulsar open` says so and opens the app in your browser. `pulsar open --browser` always does. The rest of this page is about the app in the browser.

The app starts on what needs you now, runs your squads, and has the screens [Repositories](#repositories), [Phones](#phones), [Board](#board), [Places](#places) and [Pulsar](#pulsar), and your [accounts](#accounts).

The install ends with the next step: the app menu where this computer has a desktop and the icon, else `pulsar setup` in a terminal. Inside a git repository it adds no such line, because the installer goes on with the setup there.

It runs in the background, and stops after 30 minutes without a request. A tab that you see on the start screen or on the squads asks by itself, so close the tabs or hide them. A second `pulsar open --browser` opens one more tab, and the first tab goes on. With no screen, such as in a remote shell, the command says so and ends.

## Keyboard and screen reader

Each screen works with the keyboard alone. When "Needs you" draws new data, the keyboard stays on the button of the same thing, and an open "More" stays open. When that thing is gone, the keyboard goes to the row at its place.

The CI checks the keyboard of each screen in a Chrome, with a stand-in for the program: Needs you, Squads, Repositories, Phones, Board, Places, Accounts and Pulsar. It does so at 320 and 1440 pixels. Tab and Shift+Tab reach each control in the order in which you see it, each shows its mark, and each has a name. The views inside a squad are the page of the phone, which has cases of its own. Not tried for real: no person has used the app by keyboard or with a screen reader.

## Needs you

The first screen shows what needs you now, in all linked repositories. All that is wrong with one repository is one row, and a question of an agent is a row of its own.

- **A squad that stopped** has "What happened". It shows the last 5 runs of the squad: when, how each ended, and its whole summary. "Back" brings you to the rows.
- **A command that a row names** has a button to its screen, when the app can do it: [each command](#each-command). The button only opens the screen.
- **A command of the terminal** can stand under "In a terminal:", with "Copy". Only these do: `pulsar place login`, `pulsar page --code` and `pulsar sync`. A note of pulsar can quote a title that an agent wrote, so each other command stays in its sentence. The summary of a run and the title of a question give no "Copy" at all.

 Below it stand the news, which you close, and what works. A repair that pulsar can do alone is a button. What GitHub said last is there at once, and new answers follow. The look for repairs only asks: it syncs nothing and tries no right of a token. When the app has stopped, each screen says to open it again. Places says it at the next act there.

## Squads

The squads of a repository are the page of [the phone](control-page.md), with the same views. Each of its requests is done on this computer, with no wait for GitHub. A pause and a resume act at once, and each other request keeps its 5 seconds for an Undo. A repository with no phone page works too. Start, at the foot, brings you back.

## Board

The screen Board shows what `pulsar board` shows, for one repository at a time: the two read it with the same function. One part is missing on the screen: [the checks on GitHub](design.md), which `pulsar board` also shows. Choose the repository at the top.

- **The order** is: who struggles, with the cause and whether more hands help. Then come what repeats, the questions for you, each goal with its tasks and who holds them, who works on what, what waits, the changes that share files, and the open changes. Each task, change and question leads to GitHub.
- **When it is from.** The screen says its time. It asks GitHub when you open it, when you choose a repository, after a handover or an order and when you press "Look again". It never asks by itself. GitHub can be slow: the rest of the app answers meanwhile.
- **What GitHub did not give** stands first, under "Not complete". An empty part then says "Not known", never "none".
- **Hand over.** A task that a squad holds has this button, as `pulsar handover`. Choose another squad of this computer that can build, and give a reason in one line. The screen says what moves before your yes. After it, you see the lines of the command. A refusal, such as "a session works on it", stands there in the same words, and nothing has moved.
- **Tell the squad.** Each open task has this button, as `pulsar tell`. The squad that holds the task comes first. A count shows the signs that are left of 500. A new session of the squad hears the text at its start, and one that runs with its next request. A text that still holds is not told twice.
- **Goes first.** Each open task has this button, as `pulsar order`. Pick the task that waits, and read the sentence with both titles before your yes. Where two open changes share files, one button gives the order that the board names. It is there when the branch of each change names an open task.
- **A refusal** of an act, such as a circle or a task that a session works on, stands there in the words of the command. Nothing has changed then. The phone page has neither act.
- **A title** that somebody who is not trusted changed is left out, as in the command. The phone page has no handover.

The CI shows the screen in a Chrome, with a stand-in for the program. It checks the widths of 320, 768 and 1440 pixels, by day and by night, and the keyboard. Not tried for real: no person has looked at the screen, and no task on GitHub was handed over from the app.

## Places

The screen Places does what `pulsar place` does, with the same functions and the same words. It shows each computer and cluster with its kind, its test line by line, its limits and what is used of them, each repository's share, and its jobs. A file of a place with a fault stands there as not used, with the reason.

There you add a place, test it, change its limits and shares, stop a job, and remove a place. The limits, the shares and "Remove" of a place are under "Change". "Remove" asks first. A test of a place with the network needs its nickname: "Test" leads you to that field. A place with a job that runs is not removed, and the app names the job. A test runs beside the app, one at a time, and the screen shows its lines.

The app asks for no passphrase. A place that needs a login shows `pulsar place login <nickname>` to run in a terminal. The real test with a cut line (`pulsar place test <nickname> --real`) stays in the terminal too.

Not tried for real: no real computer over SSH and no cluster was added from the app. The cases use stand-ins.

## Accounts

The screen Accounts shows each linked repository with its account and whether that account has a login. An account without one shows the command to run in a terminal. The app asks for no password.

There you move a repository to another account that pulsar finds on this computer. The next session uses it, and a session that runs keeps its own. A folder at another place stays with `pulsar account <folder>` in the terminal.

It shows what was spent today and in the last 7 days, with the budget of a day beside it. While an account waits for its usage limit, the screen shows until when, and who waits. A button ends the wait.

The CI shows the screen in a Chrome, with a stand-in for the program. It checks the widths of 320, 768 and 1440 pixels, by day and by night. Not tried for real: no person has looked at the screen, and there was no real login and no real usage limit.

## Pulsar

The screen Pulsar does what `pulsar update`, `pulsar update --back` and `pulsar doctor` do, with the same functions. It shows the version that runs, and the installed one when they differ.

- **Look for an update.** It updates the plugin and installs no program. Then it shows the new version with what is new, or says that there is none. It looks only when you ask.
- **Update.** It installs exactly the release that the look found, and shows each line. After a fault, the program that was there stays. One act on the version runs at a time.
- **Go back.** The button names the version before. With none, a line says why there is no button.
- **After either one,** the installed version opens its app in a new tab. Close the old tab. When it does not open, the screen says to run `pulsar open`. A version that is older than the one before can have no app. The screen then names the command that takes the newer version again.
- **Health check.** It checks each linked repository, and shows each item as soon as it is known. What is wrong stands first. A repair that pulsar can do alone is a button. Else the item has the command.

An update takes the plugin of the account of the terminal that started the app. The screen names its folder. An app that you start with its icon uses the usual account. When that account has no plugin of pulsar, the screen names the command that adds it.

Not tried for real: no sealed release was installed from the app, and no browser has shown the screen on this computer.

## How you get in

1. `pulsar open` starts the app on a free port of `127.0.0.1`.
2. It writes a private file `~/pulsar-open-<letters>.html`, and gives the browser the name of that file.
3. The file leads the browser to the app, with a code behind `#`. The browser does not send that part to a server.
4. The page changes the code for a session, within 60 seconds and once. The app then removes the file.
5. The page keeps the session in `sessionStorage`. Each tab has its own, and it ends with the tab.

The file is in your home folder itself, because a browser in a snap reads no hidden folder. Not tried for real: no browser has opened the file, in a snap or not. Say in an issue when yours does not.

[What the sign-in does not cover](safety.md#the-local-app).

## Repositories

- **Each linked repository** stands with its state, its squads and its account.
- **Link one.** Press "Link a repository" and pick a project: [which ones it offers](#which-projects-a-link-offers). The link is the one of `pulsar setup`, with the same questions and the same steps. A command that asks for a password or a login is not run: the app shows it, and you run it in a terminal. Then link the folder again, and it goes on there. When the merge holds other settings than the plan, the link shows them and takes your yes.
- **The wait for your merge** goes on while the app runs. "Stop waiting" ends it, and a second link goes on from there.
- **Pause and resume**, as `pulsar pause` and `pulsar resume`. A pause of pulsar itself shows its reason before you end it. This screen does not end the wait for a usage limit: [Accounts](#accounts) does.
- **Changed settings**, as `pulsar accept`. The button shows when a sync found settings or a new default branch that wait for your yes. So it can show some time after the merge. Open each change, then say yes. When something was merged since you looked, nothing is accepted and you look again.
- **Take it off this computer**, under "More", as `pulsar setup remove`. You see what goes and what stays before the yes.

Each repository has a switch **Supervisor**. It asks how long: 4, 8, 12 or 24 hours. It then starts what `pulsar supervisor on --hours <n>` starts, as a program of its own: it goes on after the app has stopped. The card says until when it is on. When it cannot start, the card says why, such as that another computer has it. Tap the switch again to end it, as `pulsar supervisor off` does. The session then has up to 2 minutes to end. Until then the card says so, and no new time starts. Only you at this computer can switch it on. See [the supervisor](supervisor.md).

### Which projects a link offers

- **On this computer.** The git projects in your home folder that have a GitHub remote and are not linked, each with its folder. Two folders of one repository both show. The search looks 6 folders deep, for 5 seconds at most, and says when it stopped at a limit. It follows no link, and leaves out hidden folders, pulsar's own, and what lies inside a project that it found. It starts no program that the settings of a project name. On 11,010 folders it took 0.2 seconds, on a computer with 20 processors and the folders in memory.
- **From GitHub.** The repositories that your `gh` may administer, without those that are linked or listed above, with a field to filter them. With no login, the screen shows the command for it.
- **After a pick**, the screen names the new folder in your home folder. After your yes, pulsar clones there with `gh repo clone`, and the link goes on. The files get the rights that your shell gives.
- **A folder that is there already** is never written to. When it is a copy of the same repository, the screen offers to link it.
- **A clone that fails or is cut** leaves no folder with your project's name. It is made in `~/.pulsar-clone`, which the next clone removes.
- **A project at another place**, such as on another disk: type the whole path of its folder.

The CI shows the screen in a Chrome, with a stand-in for the program. It checks the widths of 320 and 1440 pixels, by day and by night, and the keyboard. Not tried for real: no person has looked at the screen, no repository on GitHub was linked from the app, and the real `gh` listed and cloned none.

## Phones

The screen does what `pulsar page`, `--off`, `--devices` and `--lock-out` do ([the control page](control-page.md#sign-in)). You need no terminal for it, also after "Not now" during a link.

- **Set the page up.** With no page on this computer, the screen offers it. Put a linked repository on the page. Before pulsar makes the private repository `pulsar-state`, the screen names it and waits for your yes. Then add your first phone below.
- **Put a repository on the page, or take it off.** The screen shows which linked repositories are on the page. Taking one off needs your yes.
- **Name this computer** in the field above the list. "Put on the page" takes the name along. With a repository on the page already, press "Save the name". Leave the field empty, and pulsar keeps the name that it has, or takes a free one.
- **A second computer** asks for the code of the first one. The screen says where to find it: `pulsar page --code` there. A wrong code changes nothing, and you type it again. After a lock-out on another computer, this one gives its old secret up. The screen then says so, and "Type the code" takes the new one.
- **When a condition fails**, such as the login of `gh`, the screen names it and what to do. Click again, and it goes on from there.

- **Add a phone.** Give a nickname: 28 signs at most, small letters, digits and `-`. Make the token on GitHub's form, paste it, and scan the code. Then type the 12 characters on the phone. Your browser makes them, so no answer of the app holds them. The token is checked as `pulsar page` checks it. With many public repositories this takes minutes. The rest of the app answers meanwhile, also while GitHub is asked for the computers or for a lock-out.
- **See each device.** The list has the nickname, the last day of the token and the last request of each phone or browser that signed in from this computer. A device from before the list shows "not known". The screen also lists the computers on the page, with their last sign of life.
- **Lock a lost one out.** The app first says what follows. After your yes it makes a new secret and opens GitHub's tokens, where you delete `pulsar-page-<nickname>`. This works also with no repository on the page.

The CI shows the screen in a Chrome, with a stand-in for the program. It checks the widths of 320 and 1440 pixels, by day and by night, and the keyboard. Not tried for real: no person has looked at the screen, no page on GitHub was set up from the app, and no phone has scanned a code of the app.

## Each command

A command for you is in the app, or stays in the terminal.

| Command | In the app |
|---|---|
| `pulsar install` | Not yet. The first install is a command, because there is no app before it. |
| `pulsar update` | In the app: the place Pulsar, also `--back`. |
| `pulsar sync` | Terminal only: pulsar runs it by itself. |
| `pulsar run` | In the app: the place Squads. |
| `pulsar restless` | In the app: the place Squads. Under "Restless", also one task alone and a squad that stays. "Put a team together" is below the squads. |
| `pulsar review` | Terminal only: you start it to check one pull request. |
| `pulsar open` | It opens the app. Needs you is its first screen. |
| `pulsar list` | In the app: the place Squads. |
| `pulsar logs` | In the app: the place Needs you, under "What happened" at a squad that stopped. The report under Squads says what each run did. |
| `pulsar status` | In the app: the place Needs you. The settings in use stay in the terminal: they are for a person who changes the files that they name. |
| `pulsar pause` | In the app: the places Squads and Repositories. |
| `pulsar resume` | In the app: the places Squads and Repositories. They do not end the wait for a usage limit: the place Accounts does. |
| `pulsar stop` | In the app: the place Squads. |
| `pulsar order` | In the app: Board, "Goes first", and the order of two changes that share files. Under "Work" in Squads, "Take it back". |
| `pulsar tell` | In the app: Board, "Tell the squad". |
| `pulsar told` | In the app: Squads, the list under "Work", with "Take it back". |
| `pulsar set` | In the app: the place Squads. |
| `pulsar accept` | Repositories: open each change, then say yes. |
| `pulsar account` | The place Accounts. A folder that pulsar does not find stays in the terminal. |
| `pulsar available` | Terminal only: it answers another program. |
| `pulsar app` | Repositories: a link makes the app where it is missing. A key from a file stays in the terminal. |
| `pulsar agent` | Terminal only: it checks a file that you write. |
| `pulsar team` | Terminal only: it writes and reads a file for a colleague. |
| `pulsar verify` | Terminal only: it checks a checkout that you work in. |
| `pulsar doctor` | In the app: the place Pulsar. Its repairs that pulsar can do alone are buttons there and in Needs you. |
| `pulsar compare` | Terminal only: the update skill reads it. |
| `pulsar show` | Terminal only: for an agent session. |
| `pulsar page` | Phones: set the page up, put a repository on it or take it off, add a phone, see the devices, lock one out. `--code` and `--new-secret` stay in the terminal: they show the secret, and no answer of the app holds it. `--address` and `--site` stay there too: they are for a person who runs a page of their own. |
| `pulsar publish` | Terminal only: pulsar runs it by itself. |
| `pulsar setup` | Repositories: link one, and take one off. `setup plan` and `setup status` stay in the terminal as commands: a link in the app shows the plan and each step itself. |
| `pulsar constellation` | In the app: the place Squads. |
| `pulsar place` | The place Places. `login`, and the real test of `test --real`, stay in the terminal. |
| `pulsar take-in` | Terminal only: for an agent session. |
| `pulsar switch` | Terminal only: for an agent session. |
| `pulsar places` | Terminal only: for an agent session. |
| `pulsar job` | The place Places lists and stops your jobs. An agent starts them, and the terminal shows their logs. |
| `pulsar issue` | Terminal only: GitHub shows the same in your browser. |
| `pulsar issues` | Terminal only: GitHub shows the same in your browser. |
| `pulsar pulls` | Terminal only: GitHub shows the same in your browser. |
| `pulsar board` | The place [Board](#board). |
| `pulsar handover` | The place [Board](#board): "Hand over" at a task that a squad holds. |
| `pulsar supervisor` | Repositories: the switch "Supervisor" of a repository starts it for 4, 8, 12 or 24 hours, and ends it. |
| `pulsar supervise` | Terminal only: a supervisor session uses it, and a person does not. Its teams stop as each run does. |
| `pulsar runs` | Terminal only: GitHub shows the same in your browser. |
| `pulsar record` | Terminal only: for an agent session. |
| `pulsar unblock` | Terminal only: pulsar runs it by itself. |
| `pulsar ask` | Terminal only: for an agent session. |
| `pulsar reply` | Terminal only: for an agent session. |
| `pulsar milestone` | In the app: the place Squads, under Work. |
| `pulsar notebook` | Terminal only: for an agent session. |
| `pulsar loop` | Terminal only: for an agent session. |
| `pulsar challenge` | Terminal only: for an agent session. |
| `pulsar push` | Terminal only: for an agent session. |
| `pulsar pull` | Terminal only: for an agent session. |
| `pulsar verdict` | Terminal only: for an agent session. |
| `pulsar merge` | Terminal only: for an agent session. |
| `pulsar drop` | Terminal only: for an agent session. |
| `pulsar waiting` | In the app: the place Needs you has what waits for you. |
| `pulsar approve` | Terminal only: it is your own decision on GitHub or at this terminal, never one from a page. |
