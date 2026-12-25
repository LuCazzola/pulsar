//! The start and the end of a session, with a script in place of Claude Code. No real session is started.
mod helpers;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use base::{Computer, Result, State};
use helpers::Place;
use serde_json::{Value, json};
use session::agent::{Checked, CodingAgent, Conversation, Guarantee, Model};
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

/// `fixed/start.json` has what the Python connector gave Claude Code for the same three sessions, at commit 76a505a.
#[test]
fn claude_code_gets_the_same_start_as_from_the_version_before() {
    let place = Place::new();
    place.program("claude", NOTES);
    let other = place.path("home/.claude-work");
    fs::create_dir(&other).expect("another account");
    let rust = place.path("rust");
    let root = place.path("").display().to_string();
    let uid = rustix::process::getuid().as_raw().to_string();
    let fixed = include_str!("fixed/start.json").replace("@ROOT@", root.trim_end_matches('/')).replace("@UID@", &uid);
    let fixed: Vec<Value> = serde_json::from_str(&fixed).expect("JSON");
    let (new, again) = ("11111111-1111-4111-8111-111111111111", "22222222-2222-4222-8222-222222222222");
    let cases = [
        (place.path("home/.claude"), Conversation::New(new.into()), false),
        (other, Conversation::Again(again.into()), false),
        (place.path("home/.claude"), Conversation::Again(again.into()), true),
    ];
    assert_eq!(fixed.len(), cases.len());
    // Both programs hide this folder of Claude Code only on a computer that has it.
    let shared = format!("/tmp/claude-{uid}");
    for ((account, conversation, reads_only), mut fixed) in cases.into_iter().zip(fixed) {
        let at = rust.display().to_string();
        let more = [("PULSAR_SEEN", at.as_str()), ("LANG", "C"), ("CLAUDE_CODE_USE_VERTEX", "1"), ("CLAUDE_CONFIG_DIR", "/x")];
        let mut session = Session { account, conversation, ..place.session(place.env(&more)) };
        session.policy.reads_only = reads_only;
        let end = run(&place, &session).expect("it runs");
        assert!(matches!(&end, End::Ended(one) if one.text == "done" && one.cost_usd == Some(0.5) && !one.failed), "{end:?}");
        let (args, mut env) = seen(&rust);
        // The shell of the stand-in sets these variables.
        ["PULSAR_SEEN", "PWD", "OLDPWD", "SHLVL", "_"].iter().for_each(|name| drop(env.remove(*name)));
        let settings = args.iter().position(|arg| arg == "--settings").expect("the settings") + 1;
        let mut words: Vec<Value> = args.iter().map(|arg| json!(arg)).collect();
        words[settings] = serde_json::from_str(&args[settings]).expect("JSON");
        if !Path::new(&shared).is_dir() {
            let hidden = fixed["args"][settings]["sandbox"]["filesystem"]["denyRead"].as_array_mut().expect("the hidden folders");
            hidden.retain(|folder| *folder != shared.as_str());
        }
        assert_eq!(json!({"args": words, "env": env}), fixed);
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

/// Claude Code, but it holds only these guarantees, and it may tell no cost.
struct Lame(ClaudeCode, &'static [Guarantee], bool);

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
    fn tells_cost(&self) -> bool {
        self.2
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
        let agent = Lame(ClaudeCode::at(&place.path("temp")), holds, true);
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
fn an_agent_that_tells_no_cost_starts_no_session_under_a_budget() {
    let place = Place::new();
    place.program("claude", NOTES);
    let at = place.path("seen");
    let session = place.session(place.env(&[("PULSAR_SEEN", at.to_str().expect("a path"))]));
    let start = |tells: bool, budget: bool| {
        let agent = Lame(ClaudeCode::at(&place.path("temp")), &Guarantee::ALL, tells);
        Fit::of(&agent)?.within(budget)?.run(&place.computer, &session)
    };
    let fault = start(false, true).expect_err("its sessions would never reach the budget").to_string();
    assert_eq!(fault, "Lame Agent does not tell what a session costs, so the repository's `[budget]` cannot hold");
    assert!(!at.with_extension("args").exists(), "a session started");
    for (tells, budget) in [(false, false), (true, true)] {
        assert!(matches!(start(tells, budget), Ok(End::Ended(_))), "{tells} {budget}");
    }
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
