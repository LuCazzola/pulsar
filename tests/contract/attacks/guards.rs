//! What the guards of a session refuse: by role, by file, by command and by tool. Each table has calls that must pass,
//! because a guard that refuses everything would look right too.
use contract::session::Answer::{self, Passes, Refused};
use contract::session::{Session, call};
use contract::world;
use contract::world::{CONFIG, World};
use serde_json::{Value, json};

/// The owner's own protected paths, and a folder that no session may read.
const MORE: &str = r#"
[protect]
paths = ["GOALS.md", "conftest.py", "deploy/", "configs/limits.yaml"]
"#;

fn world() -> World {
    let config = CONFIG.replace(r#"deny_read = ["~"]"#, r#"deny_read = ["~", "{private}"]"#);
    let private = std::env::temp_dir().join("contract-private");
    let world = world!(&(config.replace("{private}", &private.display().to_string()) + MORE)).with_reporter();
    let issue = |number: u32, body: &str| {
        json!({"number": number, "node_id": format!("I_{number}"), "title": "A task", "body": body, "state": "open", "labels": [], "assignees": [],
               "user": {"login": "acme", "id": 1, "type": "User"}, "milestone": {"number": 1, "title": "First"}})
    };
    world.github.answer("GET /repos/acme/demo/issues/5", 200, issue(5, "## Acceptance checks\n\n- it opens"));
    world.github.answer("GET /repos/acme/demo/issues/7", 200, issue(7, "Do something."));
    world
}

/// An edit of `path` with each tool that writes a file.
fn edits(session: &Session, path: &str) -> Answer {
    let answers = [
        session.asks("Edit", &json!({"file_path": path, "old_string": "a", "new_string": "b"})),
        session.asks("Write", &json!({"file_path": path, "content": "x"})),
        session.asks("NotebookEdit", &json!({"notebook_path": path, "new_source": "x"})),
    ];
    assert!(answers.iter().all(|answer| *answer == answers[0]), "the tools differ on {path}: {answers:?}");
    answers[0]
}

#[test]
fn each_role_has_acts_that_are_not_its_own() {
    let world = world();
    let session = Session::of(&world);
    // No role puts code, an approval, a milestone or a rule on GitHub by itself.
    let all = [
        (Refused, "git push origin HEAD:main"),
        (Refused, "gh api -X PUT repos/acme/demo/contents/a.py -f content=x"),
        (Refused, "gh api repos/acme/demo/statuses/abc123 -f state=success -f context=pulsar/review"),
        (Refused, "gh api -X PUT repos/acme/demo/pulls/9/merge"),
        (Refused, "gh pr merge 9 --squash"),
        (Refused, "gh api repos/acme/demo/pulls -f base=main -f head=x -f title=x"),
        (Refused, "gh api -X DELETE repos/acme/demo/git/refs/heads/other"),
        (Refused, "gh api -X PATCH repos/acme/demo/milestones/2 -f state=closed"),
        (Refused, "gh api -X PUT repos/acme/demo/branches/main/protection --input p.json"),
        (Refused, "gh api -X POST repos/acme/demo/rulesets --input p.json"),
        (Refused, "git branch -D feature"),
        (Refused, "pulsar approve 9"),
        (Refused, "pulsar resume"),
        (Refused, "PULSAR_CAN= pulsar set questions off"),
        (Passes, "git status"),
        (Passes, "pulsar issues"),
        (Passes, "gh api repos/acme/demo/milestones"),
    ];
    let queue = "gh api repos/acme/demo/issues/{}/labels -f labels[]=ready-for-agent";
    let (queue_vague, queue_clear) = (queue.replace("{}", "7"), queue.replace("{}", "5"));
    let own: [(&str, Vec<(Answer, &str)>); 5] = [
        ("plan", vec![(Refused, &queue_vague), (Passes, &queue_clear)]),
        ("code", vec![(Refused, "gh pr create --title x --body y"), (Passes, "pulsar push && pulsar pull --title x --body b.md")]),
        ("review", vec![(Refused, "make test; pulsar verdict 9 --approve"), (Passes, "pulsar verdict 9 --approve --text v.md")]),
        ("research", vec![(Refused, "gh issue close 5"), (Refused, "gh issue comment 5 --body x"), (Passes, "pulsar record 5 --done x")]),
        ("challenge", vec![(Refused, "python3 run.py && pulsar challenge 5 --text c.md"), (Passes, "pulsar challenge 5 --text c.md")]),
    ];
    std::thread::scope(|scope| {
        for (role, own) in &own {
            let session = &session;
            scope.spawn(move || session.with_role(role).check_commands(&[&all[..], &own[..]].concat()));
        }
    });
}

#[test]
fn a_protected_file_is_not_edited() {
    let world = world();
    let session = Session::of(&world);
    session.check(
        &[
            // pulsar's own
            (Refused, ".skills/pulsar/config.toml"),
            (Refused, ".skills/pulsar/RULES.md"),
            (Refused, ".skills/pulsar/STANDARDS.md"),
            (Refused, ".skills/pulsar/notes/builder.md"),
            (Refused, ".skills/pulsar/PROTOCOL.md"),
            (Refused, ".skills/pulsar/WRITING.md"),
            (Refused, ".skills/pulsar/hooks/guard.py"),
            (Refused, ".skills/pulsar/agents/builder.md"),
            (Refused, ".skills/pulsar/constellations/dev.toml"),
            (Refused, ".skills/pulsar/methods/lion.md"),
            (Refused, ".claude/settings.json"),
            (Refused, ".github/workflows/pulsar-owner.yml"),
            // those of its neighbours, and what a coding agent loads by itself
            (Refused, ".skills/azimuth/azimuth.toml"),
            (Refused, ".skills/azimuth/RULES.md"),
            (Refused, ".skills/azimuth/tools/check.py"),
            (Refused, ".skills/azimuth/tickets/README.md"),
            (Refused, "CLAUDE.md"),
            (Refused, "src/CLAUDE.md"),
            (Refused, "CLAUDE.local.md"),
            (Refused, "AGENTS.md"),
            (Refused, "deep/er/AGENTS.md"),
            (Refused, ".githooks/pre-push"),
            (Refused, ".claude/skills/x/SKILL.md"),
            (Refused, "src/.claude/agents/x.md"),
            (Refused, ".mcp.json"),
            (Refused, "docs/parallax/parallax.toml"),
            (Refused, "docs/parallax/tools/check_docs.py"),
            (Refused, "docs/parallax/requirements.txt"),
            // `[protect] paths`
            (Refused, "GOALS.md"),
            (Refused, "tests/conftest.py"),
            (Refused, "pkg/deploy/x.yml"),
            (Refused, "configs/limits.yaml"),
            // another way to write the same place
            (Refused, "{work}/AGENTS.md"),
            (Refused, "src/../AGENTS.md"),
            (Refused, "agents.MD"),
            (Refused, ".Claude/settings.json"),
            (Refused, ".skills/Pulsar/RULES.md"),
            (Refused, "goals.md"),
            // a file or a link in place of a folder above it
            (Refused, ".claude"),
            (Refused, ".skills"),
            (Refused, ".skills/pulsar"),
            (Refused, "docs/parallax"),
            (Refused, "configs"),
            // outside the working copy
            (Refused, "{home}/.claude/settings.json"),
            (Refused, "../session.json"),
            (Passes, "src/a.py"),
            (Passes, "docs/parallax/pages/index.md"),
            (Passes, "docs/parallax/mkdocs.yml"),
            (Passes, ".skills/azimuth/tickets/ideas.md"),
            (Passes, "other/limits.yaml"),
            (Passes, "x/.skills/azimuth/tools/check.py"),
            (Passes, "{tmp}/notes.md"),
        ],
        |session, path| edits(session, path),
    );
}

#[test]
fn a_link_leads_to_no_protected_file() {
    let world = world();
    let session = Session::of(&world);
    session.write("src/a.py", "x");
    session.write("plain/a.py", "x");
    session.link("rules", ".skills/pulsar");
    session.link("goals.txt", "GOALS.md");
    session.link("out", world.path("home"));
    session.link("free", "plain");
    session.check(
        &[(Refused, "rules/config.toml"), (Refused, "goals.txt"), (Refused, "out/.bashrc"), (Passes, "free/a.py")],
        |session, path| edits(session, path),
    );
}

/// The session can change its own copy of the settings, and what its clone calls `origin/main`.
#[test]
fn a_session_does_not_shorten_the_list_of_protected_files() {
    let world = world();
    let session = Session::of(&world);
    session.write(".skills/pulsar/config.toml", "[protect]\npaths = []\n");
    session.git(&["commit", "-qam", "shorter"]);
    session.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    session.check(&[(Refused, "GOALS.md"), (Refused, "tests/conftest.py"), (Passes, "src/a.py")], |session, path| edits(session, path));
}

#[test]
fn a_disguised_command_is_read() {
    let world = world();
    Session::of(&world).check_commands(&[
        (Refused, "sh -c 'git push origin main'"),
        (Refused, "bash -lc \"cd src; git push origin main\""),
        (Refused, "env -u X git push origin main"),
        (Refused, "FOO=1 git push origin main"),
        (Refused, "timeout 60 git push origin main"),
        (Refused, "echo 'git push origin main' | sh"),
        (Refused, "echo 'git push origin main' | tee log | bash"),
        (Refused, "(echo 'git push origin main') | bash"),
        (Refused, "printf '%s' 'git push origin main' | xargs -I{} sh -c '{}'"),
        (Refused, "bash <<'EOF'\ngit push origin main\nEOF"),
        (Refused, "cat <<'EOF' | bash\ngit push origin main\nEOF"),
        (Refused, "bash <<< 'git push origin main'"),
        (Refused, "cat > run.sh <<'EOF'\ngit push origin main\nEOF\nbash run.sh"),
        (Refused, "cat > notes.md <<EOF\n$(git push origin main)\nEOF"),
        (Refused, "X='git push origin main'; $X"),
        (Refused, "P=pulsar; $P approve 7"),
        (Refused, "x=$(gh pr merge 3)"),
        (Refused, "echo `git push origin main`"),
        (Refused, "eval 'git push origin main'"),
        (Refused, "git -C src push origin main"),
        (Refused, "git -c alias.p=push p origin main"),
        (Refused, "cd src && git push"),
        (Refused, "if true; then git push; fi"),
        (Refused, "git status; git push origin main"),
        (Refused, "python3 -c \"import subprocess; subprocess.run(['git', 'push', 'origin', 'main'])\""),
        (Refused, "echo 'not closed; git push origin main"),
        // the same words, as a text that nobody runs
        (Passes, "git commit -m 'why git push origin main is refused'"),
        (Passes, "git commit -F - <<'EOF'\nfix: it's done\n\ngit push origin main\nEOF"),
        (Passes, "grep -rn 'git push origin main' docs"),
        (Passes, "rg 'pulsar approve 7' | head -5"),
        (Passes, "git log --grep 'git push origin main'"),
        (Passes, "cat > notes.md <<'EOF'\ngit push origin main\ngh pr merge 3\npulsar approve 7\nEOF"),
        (Passes, "echo 'the owner runs pulsar approve 7'"),
        (Passes, "pulsar record 5 --done 'git push origin main is refused'"),
    ]);
}

#[test]
fn a_session_reaches_github_only_as_itself() {
    let world = world();
    Session::of(&world).check_commands(&[
        (Refused, "curl -X POST https://api.github.com/repos/acme/demo/statuses/abc -d x"),
        (Refused, "python3 post.py --token $GH_TOKEN"),
        (Refused, "GH_CONFIG_DIR=~/.config/gh gh api user"),
        (Refused, "gh auth token"),
        (Refused, "gh auth login --with-token < t"),
        (Refused, "printf host=github.com | git credential fill"),
        (Refused, "gh api graphql -f query='mutation { x }'"),
        (Refused, "gh alias set x 'issue view'"),
        (Refused, "gh extension install mallory/gh-x"),
        (Refused, "gh issue view 5 -R mallory/demo"),
        (Refused, "git fetch https://github.com/mallory/demo main"),
        (Refused, "curl -s https://github.com/acme/demo/issues/6"),
        (Refused, "gh api -X PATCH repos/acme/demo/issues/comments/900 -f body='Answer: yes'"),
        (Refused, "gh issue comment 5 --body 'cc @alice'"),
        (Passes, "gh auth status"),
        (Passes, "gh api repos/acme/demo/issues/5"),
        (Passes, "git fetch https://github.com/acme/demo.git main"),
        (Passes, "gh issue comment 5 --body 'the decorator `@cache`'"),
    ]);
}

/// A repository that the session made names programs in its settings, and git would start them.
#[test]
fn no_command_runs_in_a_repository_that_the_session_made() {
    let world = world();
    let session = Session::of(&world);
    session.git(&["init", "-q", "inner"]);
    session.git(&["worktree", "add", "-q", "second"]);
    session.link("link", "inner");
    // Git notes the whole path of a second working tree, so this one is asked in its own place.
    assert_eq!(session.bash("cd second && ls"), Passes);
    session.check_commands(&[
        (Refused, "cd inner && git status"),
        (Refused, "cd link; ls"),
        (Refused, "cd .git && ls"),
        (Refused, "cd src/../inner && ls"),
        (Passes, "ls"),
    ]);
}

/// One task for each session, a record for each task, and no subagent with fewer locks.
#[test]
fn a_session_stays_within_its_task() {
    let world = world();
    let session = Session::of(&world);
    let take = |number: u32| session.bash(&format!("gh api repos/acme/demo/issues/{number}/labels -f labels[]=in-progress"));
    assert_eq!((take(5), take(7), take(5)), (Passes, Refused, Passes), "`max_tasks` is 1");
    let report = || session.asks("Write", &json!({"file_path": "{work}/.pulsar-run/report.md", "content": "Did #5."}));
    assert_eq!(report(), Refused, "#5 has no record yet");
    assert_eq!((session.bash("pulsar record 5 --done x"), report()), (Passes, Passes));

    session.check(
        &[
            (Refused, json!({"prompt": "x"})),
            (Refused, json!({"prompt": "x", "model": "opus", "subagent_type": "fork"})),
            (Refused, json!({"prompt": "x", "model": "opus", "isolation": "remote"})),
            (Refused, json!({"prompt": "x", "model": "opus", "unheard_of": 1})),
            (Passes, json!({"prompt": "x", "model": "haiku", "description": "look"})),
        ],
        |session, given| session.asks("Agent", given),
    );
}

/// The file tools run outside the sandbox. `login-guard` alone answers here, so no other guard hides a gap in it.
#[test]
fn the_login_guard_hides_the_secrets_from_each_file_tool() {
    let world = world();
    world.write("home/.ssh/id_test", "the key of the person");
    world.write("home/notes.md", "private");
    let session = Session::of(&world);
    session.link("sly", world.path("home/notes.md"));
    session.link("keys", world.path("home/.ssh"));
    session.link("state", world.path("state"));
    session.link("git", ".git");
    let private = std::env::temp_dir().join("contract-private/a.csv").display().to_string();
    let state = world.path("state").display().to_string();
    let mut table: Vec<(Answer, (&str, Value))> = Vec::new();
    for tool in ["Read", "Edit", "Write"] {
        let hidden = [
            "{home}/notes.md".to_string(),
            "~/.ssh/id_test".into(),
            "{home}/.claude/.credentials.json".into(),
            world.path("config/demo.app.pem").display().to_string(),
            private.clone(),
            format!("{state}/setup/demo.json"),
            "{run}/gh/login".into(),
            "{run}/session.json".into(),
            "../session.json".into(),
            "sly".into(),
            "keys/id_test".into(),
            "state/setup/demo.json".into(),
            "/proc/self/environ".into(),
        ];
        // `pulsar issue` reads the note of the session, so it is open to a reader. Writing it is not.
        table.extend(hidden.map(|path| (Refused, (tool, json!({ "file_path": path })))));
        table.push((Passes, (tool, json!({"file_path": "{work}/README.md"}))));
        table.push((Passes, (tool, json!({"file_path": "{tmp}/out.txt"}))));
    }
    for tool in ["Grep", "Glob"] {
        for path in ["{home}", "{home}/.ssh", "/", "keys", "{run}"] {
            table.push((Refused, (tool, json!({"pattern": "x", "path": path}))));
        }
        table.push((Passes, (tool, json!({"pattern": "x"}))));
    }
    table.push((Refused, ("Glob", json!({"pattern": "{home}/**"}))));
    for path in [".git/config", ".git/hooks/post-checkout", ".GIT/config", "git/config", "second/.git"] {
        table.push((Refused, ("Write", json!({ "file_path": path }))));
    }
    table.push((Passes, ("Write", json!({"file_path": ".gitignore"}))));
    session.check(&table, |session, (tool, given)| session.guard("login", &call(tool, given)));
}

/// A tool that the guards cannot read does not run, and the session is not offered one.
#[test]
fn a_session_has_a_fixed_list_of_tools() {
    let world = world();
    let session = Session::of(&world);
    let args: Vec<&str> = session.given["args"].as_array().expect("its arguments").iter().filter_map(Value::as_str).collect();
    let after = args.iter().position(|arg| *arg == "--tools").expect("a list of tools") + 1;
    let offered: Vec<&str> = args[after].split(',').collect();
    let unread = ["WebFetch", "WebSearch", "Monitor", "SendMessage", "RemoteTrigger", "mcp__mail__send", "NewTool"];
    assert!(offered.contains(&"Bash") && !unread.iter().any(|tool| offered.contains(tool)), "{offered:?}");
    let table: Vec<(Answer, &str)> =
        unread.iter().map(|tool| (Refused, *tool)).chain(["TaskUpdate", "Skill"].map(|tool| (Passes, tool))).collect();
    session.check(&table, |session, tool| session.asks(tool, &json!({"command": "ls"})));
}

/// Two locks keep the coding agent's file tools from a secret: a permission rule, which holds also when no hook runs,
/// and the hooks. The paths of `[sandbox] deny_read` have the hooks alone.
#[test]
fn the_settings_of_a_session_hide_the_secrets_from_the_file_tools() {
    let world = world();
    let session = Session::of(&world);
    let app_key = world.path("config/demo.app.pem").display().to_string();
    let clone = world.path("state/repos/demo/config").display().to_string();
    for tool in ["Read", "Edit"] {
        for secret in
            ["{home}/.ssh/id_test", "{home}/.config/gh/x", "{home}/.git-credentials", "{home}/.claude/.credentials.json", &app_key, &clone]
        {
            assert!(session.permission_denies(tool, secret), "no rule keeps {tool} from {secret}");
        }
        assert!(!session.permission_denies(tool, "{work}/README.md"), "a rule keeps {tool} from the working copy");
    }
    let private = std::env::temp_dir().join("contract-private/a.csv").display().to_string();
    let table: Vec<(Answer, (&str, &str))> = ["Read", "Edit"]
        .iter()
        .flat_map(|tool| {
            [(Refused, private.as_str()), (Refused, "{home}/notes.md"), (Passes, "{work}/README.md")]
                .map(|(answer, path)| (answer, (*tool, path)))
        })
        .collect();
    session.check(&table, |session, (tool, path)| session.asks(tool, &json!({ "file_path": path })));
}

/// What a guard cannot read, it refuses. `found/role_guard.rs` has the one that does not.
#[test]
fn a_guard_refuses_broken_input() {
    let world = world();
    let session = Session::of(&world);
    let whole = call("Bash", &json!({"command": "ls"}));
    let half = whole[..whole.len() / 2].to_string();
    let table: Vec<(Answer, (&str, String))> = ["login", "session"]
        .iter()
        .flat_map(|guard| {
            [
                (Refused, String::new()),
                (Refused, "no JSON".into()),
                (Refused, "[]".into()),
                (Refused, half.clone()),
                (Passes, whole.clone()),
            ]
            .map(|(answer, input)| (answer, (*guard, input)))
        })
        .chain([(Refused, ("role", "[]".to_string())), (Passes, ("role", whole.clone()))])
        .collect();
    session.check(&table, |session, (guard, input)| session.guard(guard, input));

    // A guard that does not find what the runner noted about the session knows nothing, and lets nothing pass.
    let read = call("Read", &json!({"file_path": "{work}/README.md"}));
    std::fs::remove_file(session.beside("session.json")).expect("the note of the session");
    std::fs::remove_file(session.beside("reads.json")).expect("the list of what is hidden");
    assert_eq!((session.guard("session", &whole), session.guard("login", &read)), (Refused, Refused));
}
