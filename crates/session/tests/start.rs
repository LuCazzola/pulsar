//! The start and the end of a session, with a script in place of Claude Code. No real session is started.
mod helpers;

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use base::{Computer, Result, State};
use helpers::Place;
use serde_json::{Value, json};
use session::agent::{Checked, CodingAgent, Conversation, Guarantee, Kind, Model};
use session::claude_code::ClaudeCode;
use session::{End, Environment, Fit, Session};

/// It writes down its arguments and its environment, and answers as a session that ended well.
const NOTES: &str = r#"for word; do printf '%s\0' "$word"; done > "$PULSAR_SEEN.args"; env -0 > "$PULSAR_SEEN.env"
echo '{"result": " done ", "session_id": "s", "total_cost_usd": 0.5}'"#;

fn run(place: &Place, session: &Session) -> Result<End> {
    let agent = ClaudeCode::at(&place.path("temp"));
    Fit::of(&agent)?.run(&place.computer, session)
}

/// The arguments and the environment that the stand-in saw. The session's own temporary folder is `OWN` in them, because each
/// start makes a new one.
fn seen(at: &Path) -> (Vec<String>, BTreeMap<String, String>) {
    let read = |ending: &str| fs::read_to_string(at.with_extension(ending)).expect("the stand-in ran");
    let env = read("env");
    let own = env.split('\0').find_map(|line| line.strip_prefix("CLAUDE_CODE_TMPDIR=")).expect("its own folder").to_string();
    let (args, env) = (read("args").replace(&own, "OWN"), env.replace(&own, "OWN"));
    let pairs = env.split('\0').filter_map(|line| line.split_once('='));
    (
        args.trim_end_matches('\0').split('\0').map(str::to_string).collect(),
        pairs.map(|(name, value)| (name.into(), value.into())).collect(),
    )
}

/// Python's connector starts the same session. This goes away with the Python program.
fn python(place: &Place, session: &Session, at: &Path) {
    let policy = &session.policy;
    let kind = |kind: &Kind| format!("{kind:?}").to_lowercase();
    let guards = policy.guards.iter().map(|one| json!({"command": one.command, "kinds": one.kinds.iter().map(kind).collect::<Vec<_>>()}));
    let text = |text: &std::ffi::OsString| text.to_string_lossy().into_owned();
    let mut env: BTreeMap<String, String> = session.env.iter().map(|(name, value)| (text(name), text(value))).collect();
    env.insert("PULSAR_SEEN".into(), at.display().to_string());
    // The run of the Python program names the session's login itself, before it calls the connector.
    env.insert("GH_CONFIG_DIR".into(), session.login.display().to_string());
    let (id, resume) = match &session.conversation {
        Conversation::New(id) => (id, false),
        Conversation::Again(id) => (id, true),
    };
    let given = json!({
        "repository": Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("the top"),
        "prompt": session.prompt, "work": session.work.folder(), "env": env, "account": session.account, "id": id, "resume": resume,
        "name": session.name, "model": session.model, "effort": session.effort, "command_minutes": session.command_minutes,
        "errors": place.path("record/python.log"), "read_only": policy.reads_only,
        "policy": {"domains": policy.domains, "allow_write": policy.allow_write, "deny_read": policy.deny_read,
                   "allow_read": policy.allow_read, "deny_write": policy.deny_write, "private": policy.private,
                   "guards": guards.collect::<Vec<_>>()},
    });
    let mut child = Command::new("python3")
        .args(["-B", concat!(env!("CARGO_MANIFEST_DIR"), "/tests/like_python.py")])
        .envs([("HOME", place.path("home")), ("TMPDIR", place.path("temp")), ("PULSAR_HOME", place.path("state"))])
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Python starts");
    child.stdin.take().expect("a pipe").write_all(given.to_string().as_bytes()).expect("it reads");
    let done = child.wait_with_output().expect("it ends");
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
}

#[test]
fn claude_code_gets_the_same_start_from_both_programs() {
    let place = Place::new();
    place.program("claude", NOTES);
    let other = place.path("home/.claude-work");
    fs::create_dir(&other).expect("another account");
    let (rust, theirs) = (place.path("rust"), place.path("python"));
    let (new, again) = ("11111111-1111-4111-8111-111111111111", "22222222-2222-4222-8222-222222222222");
    for (account, conversation, reads_only) in [
        (place.path("home/.claude"), Conversation::New(new.into()), false),
        (other, Conversation::Again(again.into()), false),
        (place.path("home/.claude"), Conversation::Again(again.into()), true),
    ] {
        let at = rust.display().to_string();
        let more = [("PULSAR_SEEN", at.as_str()), ("LANG", "C"), ("CLAUDE_CODE_USE_VERTEX", "1"), ("CLAUDE_CONFIG_DIR", "/x")];
        let mut session = Session { account, conversation, ..place.session(place.env(&more)) };
        session.policy.reads_only = reads_only;
        let end = run(&place, &session).expect("it runs");
        assert!(matches!(&end, End::Ended(one) if one.text == "done" && one.cost_usd == Some(0.5) && !one.failed), "{end:?}");
        python(&place, &session, &theirs);
        let ((mut args, mut env), (mut old_args, mut old_env)) = (seen(&rust), seen(&theirs));
        for (args, env) in [(&mut args, &mut env), (&mut old_args, &mut old_env)] {
            // The order of the keys in the settings says nothing, so it goes. The shell of the stand-in sets the variables.
            let at = args.iter().position(|arg| arg == "--settings").expect("the settings") + 1;
            args[at] = serde_json::from_str::<Value>(&args[at]).expect("JSON").to_string();
            ["PULSAR_SEEN", "PWD", "OLDPWD", "SHLVL", "_"].iter().for_each(|name| drop(env.remove(*name)));
        }
        assert_eq!(args, old_args);
        assert_eq!(env, old_env);
        let tools = args.iter().position(|arg| arg == "--tools").map(|at| args[at + 1].as_str());
        assert_eq!(tools == Some("Read,Grep,Glob"), reads_only, "{tools:?}");
        assert!(args.len() > 20 && env.contains_key("TMPDIR"), "nothing was compared: {args:?}");
    }
}

#[test]
fn no_key_and_no_login_of_the_person_reaches_claude_code() {
    let place = Place::new();
    place.program("claude", NOTES);
    let at = place.path("seen");
    let secrets = "ANTHROPIC_API_KEY ANTHROPIC_AUTH_TOKEN CLAUDE_CODE_API_KEY_HELPER GH_TOKEN GITHUB_TOKEN GH_CONFIG_DIR NPM_TOKEN";
    let mut given = vec![("PULSAR_SEEN", at.to_str().expect("a path"))];
    given.extend(secrets.split(' ').map(|name| (name, "the person's")));
    run(&place, &place.session(place.env(&given))).expect("it runs");
    let (args, env) = seen(&at);
    assert!(!env.values().chain(&args).any(|value| value.contains("the person's")), "{env:?}");
    assert_eq!(env["GH_CONFIG_DIR"], place.path("login").display().to_string(), "without it `gh` takes the person's");
}

/// Claude Code, but it holds only these guarantees.
struct Lame(ClaudeCode, &'static [Guarantee]);

impl CodingAgent for Lame {
    fn program(&self) -> &'static str {
        "lame"
    }
    fn sandbox_tools(&self) -> &'static [(&'static str, &'static str)] {
        &[]
    }
    fn sandbox_problem(&self, _: &Environment) -> Option<String> {
        None
    }
    fn install_command(&self) -> &'static [&'static str] {
        &[]
    }
    fn login_command(&self, _: &Computer, _: &Path) -> Vec<String> {
        Vec::new()
    }
    fn skill_commands(&self) -> &'static [&'static [&'static str]] {
        &[]
    }
    fn id(&self) -> &'static str {
        "lame"
    }
    fn name(&self) -> &'static str {
        "Lame Agent"
    }
    fn holds(&self) -> &'static [Guarantee] {
        self.1
    }
    fn run(&self, computer: &Computer, session: &Session, checked: Checked) -> Result<End> {
        self.0.run(computer, session, checked)
    }
    // The rest is not asked for a start.
    fn account_word(&self) -> &'static str {
        unreachable!()
    }
    fn state(&self, _: &Computer, _: &Environment, _: &Path) -> State {
        unreachable!()
    }
    fn models(&self, _: &Computer, _: &Environment, _: &Path, _: &[String]) -> Vec<Model> {
        unreachable!()
    }
    fn efforts(&self) -> &'static [&'static str] {
        unreachable!()
    }
    fn default_account(&self, _: &Computer) -> PathBuf {
        unreachable!()
    }
    fn account(&self, _: &Computer, _: &str) -> Result<PathBuf> {
        unreachable!()
    }
    fn set_account(&self, _: &Computer, _: &str, _: &Path) -> Result<()> {
        unreachable!()
    }
    fn accounts(&self, _: &Computer) -> Vec<PathBuf> {
        unreachable!()
    }
    fn account_name(&self, _: &Computer, _: &Path) -> String {
        unreachable!()
    }
    fn logged_in(&self, _: &Path) -> bool {
        unreachable!()
    }
    fn login_files(&self, _: &Computer) -> Vec<PathBuf> {
        unreachable!()
    }
    fn own_files(&self, _: &Computer, _: &Path) -> Vec<PathBuf> {
        unreachable!()
    }
    fn shared_temp(&self) -> Vec<PathBuf> {
        unreachable!()
    }
    fn small_model(&self) -> &'static str {
        unreachable!()
    }
    fn login_step(&self, _: &Computer, _: &Path) -> String {
        unreachable!()
    }
    fn instruction_files(&self) -> &'static [&'static str] {
        unreachable!()
    }
    fn skill_files(&self) -> &'static [&'static str] {
        unreachable!()
    }
}

#[test]
fn an_agent_that_lacks_a_guarantee_starts_no_session() {
    use Guarantee::{Guards, Network, Sandbox, Subscription};
    let place = Place::new();
    place.program("claude", NOTES);
    let at = place.path("seen");
    let session = place.session(place.env(&[("PULSAR_SEEN", at.to_str().expect("a path"))]));
    let start = |holds: &'static [Guarantee]| {
        let agent = Lame(ClaudeCode::at(&place.path("temp")), holds);
        Fit::of(&agent)?.run(&place.computer, &session)
    };
    for (lacks, holds) in [
        ("sandbox", &[Network, Guards, Subscription][..]),
        ("network", &[Sandbox, Guards, Subscription]),
        ("guards", &[Sandbox, Network, Subscription]),
        ("subscription", &[Sandbox, Network, Guards]),
    ] {
        let fault = start(holds).expect_err(lacks).to_string();
        assert!(fault.starts_with(&format!("Lame Agent does not hold what pulsar needs: {lacks} (")), "{fault}");
        assert!(!at.with_extension("args").exists(), "a session started without: {lacks}");
    }
    assert!(matches!(start(&Guarantee::ALL), Ok(End::Ended(_))), "only the guarantee held it");
}

#[test]
fn an_account_that_opens_the_sandbox_starts_no_session() {
    let place = Place::new();
    place.program("claude", NOTES);
    let at = place.path("seen");
    let session = place.session(place.env(&[("PULSAR_SEEN", at.to_str().expect("a path"))]));
    for settings in [r#"{"sandbox": {"excludedCommands": ["sh"]}}"#, r#"{"apiKeyHelper": "x"}"#, "{ broken"] {
        fs::write(place.path("home/.claude/settings.json"), settings).expect("the settings of the account");
        let fault = run(&place, &session).expect_err(settings).to_string();
        assert!(fault.contains("settings.json") && !at.with_extension("args").exists(), "{fault}");
    }
}

/// Those of the three programs of the stand-in that still run.
fn alive(place: &Place) -> Vec<String> {
    let noted = fs::read_to_string(place.path("pids")).expect("the stand-in ran");
    let pids: Vec<String> = noted.split_whitespace().map(str::to_string).collect();
    assert_eq!(pids.len(), 3, "{noted}");
    let runs = |pid: &String| fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| !stat.contains(") Z "));
    pids.into_iter().filter(runs).collect()
}

#[test]
fn a_session_ends_with_each_program_that_it_started() {
    let place = Place::new();
    // One of them ignores the first signal, and one left the group of the session.
    let starts = format!(
        r#"echo $$ >> '{0}'
sh -c 'trap "" TERM; echo $$ >> "{0}"; while :; do sleep 0.1; done' &
setsid sh -c 'echo $$ >> "{0}"; while :; do sleep 0.1; done' &
until [ "$(wc -l < '{0}')" -eq 3 ]; do sleep 0.02; done"#,
        place.path("pids").display()
    );
    place.program("claude", &format!("{starts}\nsleep 60"));
    let session = Session { limit: Duration::from_secs(1), ..place.session(place.env(&[])) };
    let begin = Instant::now();
    let end = run(&place, &session);
    assert!(matches!(end, Ok(End::TimedOut)) && begin.elapsed() < Duration::from_secs(15), "{end:?} after {:?}", begin.elapsed());
    assert_eq!(alive(&place), [""; 0], "after its limit of time");
    fs::remove_file(place.path("pids")).expect("the numbers");
    place.program("claude", &format!("{starts}\necho '{{\"result\": \"done\"}}'"));
    assert!(matches!(run(&place, &place.session(place.env(&[]))), Ok(End::Ended(_))));
    assert_eq!(alive(&place), [""; 0], "after its own end");
    let ours = fs::read_dir(place.path("temp")).expect("it").flatten().next().expect("the folder of all sessions");
    assert_eq!(fs::read_dir(ours.path()).expect("it").count(), 0, "a temporary folder stays");
}

#[test]
fn what_claude_code_says_at_its_end_is_told_apart() {
    let place = Place::new();
    let end = |script: &str| {
        place.program("claude", script);
        run(&place, &place.session(place.env(&[]))).expect("it runs")
    };
    let answer = |script: &str| match end(script) {
        End::Ended(answer) => answer,
        other => panic!("{other:?}"),
    };
    let limit = "You have hit your weekly limit";
    let spent = answer(&format!("echo '{{\"result\": \"{limit}\", \"is_error\": true}}'; exit 1"));
    assert!(spent.failed && spent.spent && spent.code == Some(1) && spent.cost_usd.is_none(), "{spent:?}");
    let talks = answer(&format!("echo '{{\"result\": \"the page says: {limit}\"}}'"));
    assert!(!talks.failed && !talks.spent, "a session that only talks of a limit: {talks:?}");
    let cut = answer("echo 'Background tasks still running' >&2; echo '{\"result\": \"x\"}'");
    assert!(cut.cut.is_some() && !cut.failed && cut.conversation.starts_with("1111"), "{cut:?}");
    match end(&format!("echo '{limit}' >&2; exit 1")) {
        End::NotStarted { why, spent, code } => assert_eq!((why.as_str(), spent, code), (limit, true, Some(1))),
        other => panic!("{other:?}"),
    }
    assert_eq!(fs::read_to_string(place.path("record/stderr.log")).expect("it is kept").trim(), limit);
}
