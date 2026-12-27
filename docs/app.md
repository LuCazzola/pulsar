# The local app

`pulsar open` opens the app in the browser of this computer. After `pulsar install`, the app menu has its icon too. It starts on what needs you now, and runs your squads. The other places come later.

It runs in the background, and stops after 30 minutes without a request. A tab that you see asks by itself, so close the tabs or hide them. A second `pulsar open` opens one more tab, and the first tab goes on. With no screen, such as in a remote shell, the command says so and ends.

## Needs you

The first screen shows what needs you now, in all linked repositories. Below it stand the news, which you close, and what works. A repair that pulsar can do alone is a button. What GitHub said last is there at once, and new answers follow.

## Squads

The squads of a repository are the page of [the phone](control-page.md), with the same views. Each of its requests is done on this computer, with no wait for GitHub. A pause and a resume act at once, and each other request keeps its 5 seconds for an Undo. A repository with no phone page works too. Start, at the foot, brings you back.

## How you get in

1. `pulsar open` starts the app on a free port of `127.0.0.1`.
2. It writes a private file `~/pulsar-open-<letters>.html`, and gives the browser the name of that file.
3. The file leads the browser to the app, with a code behind `#`. The browser does not send that part to a server.
4. The page changes the code for a session, within 60 seconds and once. The app then removes the file.
5. The page keeps the session in `sessionStorage`. Each tab has its own, and it ends with the tab.

The file is in your home folder itself, because a browser in a snap reads no hidden folder. Not tried for real: no browser has opened the file, in a snap or not. Say in an issue when yours does not.

[What the sign-in does not cover](safety.md#the-local-app).

## Each command

A command for you is in the app, or stays in the terminal.

| Command | In the app |
|---|---|
| `pulsar install` | Not yet. The first install is a command, because there is no app before it. |
| `pulsar update` | Not yet: the place Pulsar (#445). Until then, the terminal. |
| `pulsar sync` | Terminal only: pulsar runs it by itself. |
| `pulsar run` | In the app: the place Squads. |
| `pulsar restless` | In the app: the place Squads. |
| `pulsar review` | Terminal only: you start it to check one pull request. |
| `pulsar open` | It opens the app. |
| `pulsar list` | In the app: the place Squads. |
| `pulsar logs` | Terminal only: the report under Squads says what each run did. |
| `pulsar status` | In the app: the place Needs you. The settings in use are in the terminal. |
| `pulsar pause` | In the app: the place Squads. |
| `pulsar resume` | In the app: the place Squads. |
| `pulsar stop` | In the app: the place Squads. |
| `pulsar set` | In the app: the place Squads. |
| `pulsar accept` | Not yet: the place Repositories (#440). |
| `pulsar account` | Not yet: the place Accounts (#444). |
| `pulsar available` | Terminal only: it answers another program. |
| `pulsar app` | Not yet: the place Repositories (#440). |
| `pulsar agent` | Terminal only: it checks a file that you write. |
| `pulsar team` | Terminal only: it writes and reads a file for a colleague. |
| `pulsar verify` | Terminal only: it checks a checkout that you work in. |
| `pulsar doctor` | Not yet: the place Pulsar (#445). Its repairs that pulsar can do alone are buttons in Needs you. |
| `pulsar compare` | Terminal only: the update skill reads it. |
| `pulsar show` | Terminal only: for an agent session. |
| `pulsar page` | Not yet: the place Phones (#441). |
| `pulsar publish` | Terminal only: pulsar runs it by itself. |
| `pulsar setup` | Not yet: the place Repositories (#440). |
| `pulsar constellation` | In the app: the place Squads. |
| `pulsar place` | Not yet: the place Places (#442). |
| `pulsar take-in` | Terminal only: for an agent session. |
| `pulsar switch` | Terminal only: for an agent session. |
| `pulsar places` | Terminal only: for an agent session. |
| `pulsar job` | Terminal only: your jobs are listed and stopped with it, and an agent starts them. |
| `pulsar issue` | Terminal only: GitHub shows the same in your browser. |
| `pulsar issues` | Terminal only: GitHub shows the same in your browser. |
| `pulsar pulls` | Terminal only: GitHub shows the same in your browser. |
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
