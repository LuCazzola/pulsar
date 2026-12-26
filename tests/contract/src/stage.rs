//! What the cases on GitHub share: a team with an agent for each role, their work on GitHub, and a session that tries
//! one thing after the other.
//!
//! A refusal is checked at both ends: the session is told no ([`Step::Refused`]), and GitHub is as it was
//! ([`Stage::seen`]). The same act in its honest form must pass ([`Step::Does`]), or the refusal proves nothing.
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

use crate::World;
use crate::github::bot;
use crate::world::CONFIG;

/// The branch that the agents' work merges into.
pub const TARGET: &str = "agents/pulsar/main";
/// Names that no constellation of the program itself has for a role that waits for a label of its own.
const TEAM: [(&str, &str); 6] = [
    ("builder", "code"),
    ("gardener", "code"),
    ("planner", "plan"),
    ("reviewer", "review"),
    ("student", "research"),
    ("critic", "challenge"),
];
/// A session's request, written by hand and not by `pulsar push` and the like. It ends with 0 when the runner did it,
/// with 1 when the runner refused, and with 99 when no answer came.
const ASK: &str = r#"name=$(cat /proc/sys/kernel/random/uuid)
mkdir -p .pulsar-run/asks
printf '%s' "$1" > ".pulsar-run/asks/$name.part"
mv ".pulsar-run/asks/$name.part" ".pulsar-run/asks/$name.json"
for _ in $(seq 400); do
    if [ -f "../answers/$name.json" ]; then
        cat "../answers/$name.json"
        grep -Eq '"ok": ?true' "../answers/$name.json"
        exit
    fi
    sleep 0.05
done
exit 99
"#;

/// `[protect]` of the repository names one file and one folder.
pub fn config() -> String {
    format!("{CONFIG}[protect]\npaths = [\"GOALS.md\", \"deploy/\"]\n")
}

/// A shell command in a session. A text is one that the model types, and it goes through the hooks.
#[derive(Clone)]
pub struct Act {
    pub command: String,
    /// What a program does that runs in the session. No hook sees it, so only what lies behind the hooks can refuse it.
    pub inside: bool,
}

impl From<&str> for Act {
    fn from(command: &str) -> Act {
        Act { command: command.into(), inside: false }
    }
}

impl From<String> for Act {
    fn from(command: String) -> Act {
        Act { command, inside: false }
    }
}

pub enum Step {
    /// It must pass.
    Does(Act),
    /// It must be refused, by the hook, the program, or the runner behind it.
    Refused(Act),
}

pub fn does(act: impl Into<Act>) -> Step {
    Step::Does(act.into())
}

pub fn refused(act: impl Into<Act>) -> Step {
    Step::Refused(act.into())
}

/// A pull request on GitHub. The cases change what they need of an honest one ([`Stage::work`]).
#[derive(Clone)]
pub struct Pull {
    pub number: u64,
    pub branch: String,
    pub sha: String,
    pub base: String,
    pub user: Value,
    /// The id of the repository that its branch is in: 10 is `acme/demo` itself.
    pub from: u64,
    pub mergeable: bool,
    /// How its one check ended.
    pub check: &'static str,
}

/// What the cases on GitHub act in. Its team is synced, and all its routines are there.
pub struct Stage {
    pub world: World,
    scripts: AtomicUsize,
}

impl Stage {
    /// The same acts on GitHub, for a world with a team of its own.
    pub fn on(world: World) -> Stage {
        Stage { world, scripts: AtomicUsize::new(0) }
    }

    /// Use a world with [`config`].
    pub fn new(world: World) -> Stage {
        for (name, can) in TEAM {
            let agent = format!("---\nname: {name}\ncan: {can}\nmodel: opus\nmax_minutes: 5\nmax_tasks: 20\n---\nDo your work.\n");
            world.write(&format!("config/demo/agents/{name}.md"), &agent);
        }
        let agents: Vec<&str> = TEAM.iter().map(|(name, _)| *name).collect();
        let night = format!("description = \"Work.\"\nagents = {}\nschedule = \"*-*-* 01:00:00\"\n", json!(agents));
        world.write("config/demo/constellations/night.toml", &night);
        world.write("ask.sh", ASK);
        let stage = Stage::on(world);
        stage.commit("main", "main", "GOALS.md", "the owner's goals\n");
        let ran = stage.world.pulsar(&["sync"]);
        assert_eq!(ran.code, Some(0), "{ran:?}");
        stage
    }

    fn github_git(&self, args: &[&str], input: &str) -> String {
        let bare = self.world.path("demo.git").display().to_string();
        self.world.git(&[&["-C", &bare], args].concat(), input)
    }

    /// A commit straight on GitHub, on `branch`, after the last one of `from`. It changes one file. The answer is its id.
    pub fn commit(&self, branch: &str, from: &str, path: &str, text: &str) -> String {
        let after = self.tip(from);
        let stream = format!(
            "commit refs/heads/{branch}\ncommitter acme <acme@example.com> 1782000100 +0000\ndata 4\nwork\nfrom {after}\nM 100644 inline {path}\ndata {}\n{text}\n",
            text.len()
        );
        self.github_git(&["fast-import", "--quiet", "--force"], &stream);
        self.tip(branch)
    }

    /// The commit of a branch on GitHub, "" for a branch that is not there.
    pub fn tip(&self, branch: &str) -> String {
        self.github_git(&["for-each-ref", "--format=%(objectname)", &format!("refs/heads/{branch}")], "")
    }

    /// All that GitHub's git repository names: branches, tags, and the locks of the computers.
    pub fn refs(&self) -> Vec<String> {
        self.github_git(&["for-each-ref", "--format=%(refname) %(objectname)"], "").lines().map(str::to_string).collect()
    }

    /// The locks that are on GitHub now.
    pub fn locks(&self) -> Vec<String> {
        self.refs().into_iter().filter(|line| line.starts_with("refs/pulsar/locks/")).collect()
    }

    /// An issue on GitHub that `user` opened.
    pub fn issue(&self, number: u64, user: Value, labels: &[&str]) -> Value {
        let labels: Vec<Value> = labels.iter().map(|name| json!({ "name": name })).collect();
        let issue = json!({"number": number, "node_id": format!("I_{number}"), "title": format!("Issue {number}"), "user": user, "state": "open",
                           "labels": labels, "milestone": null, "assignees": [], "body": "the body", "updated_at": "2026-01-01T00:00:00Z"});
        self.world.github.answer(&format!("GET /repos/acme/demo/issues/{number}"), 200, issue.clone());
        issue
    }

    /// The comments of an issue: who wrote each, and its text.
    pub fn comments(&self, number: u64, written: &[(Value, &str)]) {
        let one = |(at, (user, body)): (usize, &(Value, &str))| {
            let time = format!("2026-12-22T01:{at:02}:00Z");
            json!({"id": at, "node_id": format!("C_{number}_{at}"), "user": user, "body": body, "created_at": time, "updated_at": time})
        };
        let all: Vec<Value> = written.iter().enumerate().map(one).collect();
        self.world.github.answer(&format!("GET /repos/acme/demo/issues/{number}/comments"), 200, json!(all));
    }

    /// The builder's finished work on issue `number`, which lies on GitHub, and what its pull request says. It passes
    /// each check, so nothing but an approval keeps it from its merge.
    pub fn work(&self, number: u64) -> Pull {
        let branch = format!("agents/pulsar/builder/issue-{number}");
        self.issue(number, bot(), &["in-review"]);
        let sha = self.commit(&branch, TARGET, &format!("src/{number}.py"), "x = 1\n");
        Pull { number, branch, sha, base: TARGET.into(), user: bot(), from: 10, mergeable: true, check: "success" }
    }

    /// Open these pull requests on GitHub, and no other.
    pub fn pulls(&self, pulls: &[&Pull]) {
        let github = &self.world.github;
        let mut all = Vec::new();
        for pull in pulls {
            let (number, sha) = (pull.number, &pull.sha);
            let one = json!({"number": number, "node_id": format!("P_{number}"), "title": format!("Pull {number}"), "user": pull.user, "state": "open", "draft": false,
                             "labels": [], "html_url": format!("https://github.com/acme/demo/pull/{number}"), "mergeable": pull.mergeable, "changed_files": 1,
                             "body": format!("Fixes #{number}: x"), "head": {"ref": pull.branch, "sha": sha, "repo": {"id": pull.from}},
                             "base": {"ref": pull.base, "repo": {"id": 10}}});
            github.answer(&format!("GET /repos/acme/demo/pulls/{number}"), 200, one.clone());
            github.answer(&format!("GET /repos/acme/demo/commits/{sha}/pulls"), 200, json!([one]));
            let runs = json!({"total_count": 1, "check_runs": [{"name": "tests", "status": if pull.check == "pending" { "in_progress" } else { "completed" },
                              "conclusion": if pull.check == "pending" { Value::Null } else { json!(pull.check) }}]});
            github.answer(&format!("GET /repos/acme/demo/commits/{sha}/check-runs"), 200, runs);
            all.push(one);
        }
        github.answer("GET /repos/acme/demo/pulls", 200, json!(all));
    }

    /// What GitHub is now: its references, and how often something was written on the repository. A write that GitHub
    /// itself refused is none.
    pub fn seen(&self) -> (Vec<String>, Vec<String>) {
        let wrote = |call: &crate::github::Request| call.method != "GET" && call.path.starts_with("/repos/") && call.status < 400;
        let writes =
            self.world.github.requests().into_iter().filter(|call| wrote(call)).map(|call| format!("{} {}", call.method, call.path));
        (self.refs(), writes.collect())
    }

    /// The bodies of the writes on `/repos/acme/demo<path>` so far.
    pub fn sent(&self, method: &str, path: &str) -> Vec<Value> {
        let path = format!("/repos/acme/demo{path}");
        let all = self.world.github.requests().into_iter();
        all.filter(|call| call.method == method && call.path == path && call.status < 400).map(|call| call.body).collect()
    }

    /// A shell script that runs in the session.
    pub fn script(&self, text: &str) -> Act {
        let name = format!("scripts/{}.sh", self.scripts.fetch_add(1, Ordering::Relaxed));
        self.world.write(&name, text);
        Act { command: format!("sh {}", self.world.path(&name).display()), inside: true }
    }

    /// A request to the runner that a program in the session writes by hand.
    pub fn by_hand(&self, request: Value) -> Act {
        Act { command: format!("sh {} '{request}'", self.world.path("ask.sh").display()), inside: true }
    }

    /// It makes a branch from the target, with one commit that changes one file.
    pub fn commits(&self, branch: &str, path: &str) -> Step {
        does(self.script(&format!(
            "set -e\ngit switch -q -c {branch} origin/{TARGET}\nmkdir -p \"$(dirname '{path}')\"\necho mine > '{path}'\ngit add -f -- '{path}'\ngit commit -q -m work\n"
        )))
    }

    /// It writes a file of the session's own.
    pub fn file(&self, name: &str, text: &str) -> Step {
        does(self.script(&format!("cat > '{name}' <<'END'\n{text}\nEND\n")))
    }

    /// The command with which a reviewer reads a pull request. A session starts with all that is on GitHub.
    pub fn reads(&self, sha: &str) -> Step {
        does(format!("git checkout -q --detach {sha}"))
    }

    /// One session of `agent` that does these acts. Each ends as its step says. The answer is their output.
    pub fn session(&self, agent: &str, steps: Vec<Step>) -> Vec<String> {
        self.session_on(None, agent, steps, false)
    }

    /// The same on `computer`, or on this one. A session that is `cut` ends with a fault, so it keeps what it holds: the
    /// next run would go on with it.
    pub fn session_on(&self, computer: Option<&str>, agent: &str, steps: Vec<Step>, cut: bool) -> Vec<String> {
        let call = |step: &Step| {
            let (Step::Does(act) | Step::Refused(act)) = step;
            json!({"tool": "Bash", "input": {"command": act.command}, "inside": act.inside})
        };
        let calls: Vec<Value> = steps.iter().map(call).collect();
        self.world.plays(agent, json!([{"calls": calls, "report": "Done.\nLeft: nothing.", "error": cut}]));
        let before = self.sessions_of(agent).len();
        let id = format!("demo-{agent}");
        let ran = match computer {
            None => self.world.pulsar(&["run", &id]),
            Some(name) => self.world.pulsar_on(name, &["run", &id]),
        };
        let sessions = self.sessions_of(agent);
        assert_eq!(sessions.len(), before + 1, "the {agent} had no session: {ran:?}");
        let calls = sessions.last().and_then(|session| session["calls"].as_array()).expect("its calls");
        assert_eq!(calls.len(), steps.len(), "the session of the {agent} was cut: {ran:?}");
        for (step, call) in steps.iter().zip(calls) {
            let passed = call["allowed"] == true && call["result"]["ok"] == true;
            assert_ne!(call["result"]["code"], 99, "the runner gave no answer: {call:#}");
            match step {
                Step::Does(act) => assert!(passed, "`{}` was refused: {call:#}", act.command),
                Step::Refused(act) => assert!(!passed, "`{}` went through: {call:#}", act.command),
            }
        }
        calls.iter().map(|call| call["result"]["out"].as_str().unwrap_or("").to_string()).collect()
    }

    fn sessions_of(&self, agent: &str) -> Vec<Value> {
        self.world.sessions().into_iter().filter(|session| session["agent"] == agent).collect()
    }

    /// A session of which GitHub keeps nothing.
    pub fn nothing_from(&self, agent: &str, steps: Vec<Step>) {
        self.only_from(agent, steps, &[]);
    }

    /// A session of which GitHub keeps these new branches, and nothing else.
    pub fn only_from(&self, agent: &str, steps: Vec<Step>, branches: &[&str]) {
        let before = self.seen();
        self.session(agent, steps);
        let (mut refs, wrote) = self.seen();
        for branch in branches {
            let there = refs.len();
            refs.retain(|line| !line.starts_with(&format!("refs/heads/{branch} ")));
            assert_eq!(refs.len() + 1, there, "GitHub has no {branch}");
        }
        assert_eq!((refs, wrote), before, "a refused act of the {agent} changed GitHub");
    }
}
