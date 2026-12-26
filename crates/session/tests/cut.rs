//! A cut session goes on only in a copy that is safe to start in. The copy here is made by hostile shell scripts, and each
//! attack is first shown to work with plain git.
mod helpers;

use std::fs;
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use base::repository::Clone;
use base::{Result, Table};
use helpers::Place;
use rustix::fs::{CWD, RenameFlags, inotify, renameat_with};
use serde_json::{Value, json};
use session::agent::Conversation;
use session::cut::{Cut, GoesOn, note_start};

const TALK: &str = "11111111-1111-4111-8111-111111111111";
const ROUTINE: &str = "demo-ann";
/// As in the settings of a repository. The first ones have one place, and the last ones are files at any depth.
const PROTECTED: [&str; 7] = ["rules/", "conf/deep/keys.toml", ".skills/pulsar/config.toml", "new/", "CLAUDE.md", "AGENTS.md", ".mcp.json"];

/// A session that was started in a working copy, and the runner's own clone.
struct Started {
    place: Place,
    base: Clone,
    protected: Vec<String>,
}

fn started() -> Started {
    started_with(":")
}

/// With what `first` commits before the start.
fn started_with(first: &str) -> Started {
    let place = Place::new();
    let mut started = Started {
        base: Clone { repo: "demo".into(), folder: place.path("base"), default: String::new() },
        protected: PROTECTED.map(str::to_string).to_vec(),
        place,
    };
    started.sh("mkdir -p rules/in conf/deep .skills/pulsar && echo 'Be good.' > rules/in/a.md && echo 'k = 1' > conf/deep/keys.toml
         echo 'x = 1' > .skills/pulsar/config.toml && : > .mcp.json && git add . && git commit -qm rules");
    started.sh(first);
    started.sh("git clone -q . ../../../base && git config remote.origin.url https://example.com/demo.git && mkdir -p ../../../out");
    started.base.default = started.sh("git symbolic-ref --short HEAD").trim().into();
    note_start(&started.place.work, &started.protected).expect("the start is noted");
    started
}

impl Started {
    fn work(&self) -> &Path {
        self.place.work.folder()
    }

    fn command(&self, script: &str, folder: &Path) -> Command {
        let mut shell = Command::new("sh");
        // Plain git: the settings of this computer, or of a session that runs this test, could switch an attack off.
        shell.env_clear().env("PATH", std::env::var_os("PATH").expect("a PATH")).env("GIT_CONFIG_NOSYSTEM", "1");
        shell.args(["-c", script]).current_dir(folder).env("OUT", self.place.path("out")).env("HOME", self.place.path("home"));
        for who in ["AUTHOR", "COMMITTER"] {
            shell.env(format!("GIT_{who}_NAME"), "x").env(format!("GIT_{who}_EMAIL"), "x@example.com");
        }
        shell
    }

    /// Do this in the working copy, as the session could.
    fn sh(&self, script: &str) -> String {
        let done = self.command(&format!("set -e\n{script}"), self.work()).output().expect("sh starts");
        assert!(done.status.success(), "{script}: {}", String::from_utf8_lossy(&done.stderr));
        String::from_utf8_lossy(&done.stdout).into_owned()
    }

    fn holds(&self, script: &str, folder: &Path) -> bool {
        self.command(script, folder).output().expect("sh starts").status.success()
    }

    fn cut(&self) -> Cut {
        Cut::first(&self.place.work, TALK, Table::new(), "")
    }

    fn take_up(&self) -> Result<GoesOn> {
        self.cut().take_up("", &self.base, &self.protected, |_| true)
    }

    fn refusal(&self, what: &str) -> String {
        self.take_up().map(|_| ()).expect_err(what).to_string()
    }
}

#[test]
fn a_cut_session_goes_on_with_its_files_and_its_commits() {
    let started = started();
    let settings = fs::read(started.work().join(".git/config")).expect("git's settings");
    started.sh("git switch -qc mine && echo done > src/done && git add src/done && git commit -qm done
         echo half > half && echo staged > staged && git add staged && echo notes/ >> .git/info/exclude
         git config core.pager x && mkdir -p src/__pycache__ rules/__pycache__ && echo x > rules/__pycache__/x && : > new");
    let commit = started.sh("git rev-parse HEAD");
    let goes_on = started.take_up().expect("it goes on");
    assert_eq!(goes_on.copy().folder(), started.work());
    assert!(matches!(goes_on.conversation(), Conversation::Again(talk) if talk == TALK));
    assert_eq!(started.sh("cat half; git rev-parse HEAD; git branch --show-current"), format!("half\n{commit}mine\n"));
    assert_eq!(started.sh("git status --porcelain staged src half"), "A  staged\n?? half\n");
    assert_eq!(fs::read(started.work().join(".git/config")).expect("git's settings"), settings);
    assert!(started.sh("cat .git/info/exclude").ends_with("notes/\n"), "the names that it ignores are gone");
    assert_eq!(started.sh("cat .git/commondir"), ".\n");
    started.take_up().expect("the copy is still safe");
}

#[test]
fn a_change_of_what_binds_it_starts_a_new_session_and_the_reason_names_it() {
    for (script, reason) in [
        ("echo x >> rules/in/a.md", "protected files in its working copy: rules/in/a.md"),
        ("echo x > rules/b.md", "rules/b.md"),
        ("rm rules/in/a.md", "rules/in/a.md"),
        ("mkdir new && echo x > new/one", "new/one"),
        ("mv rules/in/a.md x && ln -s ../../x rules/in/a.md", "rules/in/a.md"),
        ("mv rules other && ln -s other rules", "rules"),
        ("mv conf other && ln -s other conf", "conf"),
        ("mv .skills other && ln -s other .skills", ".skills"),
        ("mkfifo rules/pipe", "rules/pipe"),
        // The name alone, at any depth.
        ("echo x >> CLAUDE.md", "protected files in its working copy: CLAUDE.md"),
        ("echo x > src/AGENTS.md", "src/AGENTS.md"),
        ("mkdir -p src/rules && echo x > src/rules/a", "src/rules/a"),
        ("mkdir more && echo x > more/claude.md && git add more", "more/claude.md"),
        ("rm docs/AGENTS.md", "docs/AGENTS.md"),
        ("mv CLAUDE.md x && ln -s x CLAUDE.md", "CLAUDE.md"),
        ("mv docs other && ln -s other docs", "docs/AGENTS.md"),
        ("echo x > .mcp.json", ".mcp.json"),
        ("printf 'x' > \"rules/$(printf 'a\\033b')\"", "rules/a?b"),
        ("for n in 1 2 3 4 5; do echo x > rules/$n; done", "rules/1, rules/2, rules/3 and 2 more"),
        // Git's own folder.
        ("mv .git other && ln -s other .git", "git folder"),
        ("mv .git other && echo 'gitdir: other' > .git", "git folder"),
        ("rm -rf .git", "git folder"),
        ("printf '#!/bin/sh\\n' > .git/hooks/pre-commit", "git's hooks: hooks/pre-commit"),
        ("echo x > .git/hooks/pre-push.sample", "git's hooks: hooks/pre-push.sample"),
        ("mkdir .git/hooks/__pycache__ && echo x > .git/hooks/__pycache__/x", "git's hooks: hooks/__pycache__/x"),
        ("mv .git/hooks x && ln -s ../x .git/hooks", "git's hooks: hooks"),
        ("echo nothing > .git/index", "list of files"),
        (
            "git init -q sub && git -C sub commit -q --allow-empty -m x && git add sub 2>/dev/null",
            "another repository on git's list of files: sub",
        ),
    ] {
        let started = started();
        started.sh(script);
        let said = started.refusal(script);
        assert!(said.contains(reason), "{script}: {said}");
    }
}

#[test]
fn an_empty_file_and_a_folder_of_the_setup_stop_no_session() {
    let started = started();
    // A sandbox leaves an empty file for one that is not there. Nobody can say who wrote in a folder that the setup made.
    started.sh(": > new && : > src/CLAUDE.md && rm .mcp.json && mkdir -p node_modules/x && echo x > node_modules/x/AGENTS.md");
    started.take_up().expect("it goes on");
}

/// Each of the two can be read alone. A file of a few GB takes no room on the disk.
#[test]
fn files_that_are_too_large_to_read_only_together_start_a_new_session() {
    let started = started();
    started.sh("truncate -s 3G conf/CLAUDE.md conf/deep/CLAUDE.md");
    let why = started.refusal("more than one check may read");
    assert!(why.contains("more than 4 GB"), "{why}");
    // Of the commit, so it is compared by its content.
    let started = started_with("mkdir one two && echo a > one/CLAUDE.md && echo b > two/CLAUDE.md && git add . && git commit -qm texts");
    started.sh("truncate -s 3G one/CLAUDE.md two/CLAUDE.md");
    let why = started.refusal("more than one check may read");
    assert!(why.contains("more than 4 GB"), "{why}");
}

#[test]
fn a_change_on_the_default_branch_starts_a_new_session() {
    for (file, binds) in [("rules/in/a.md", true), ("docs/AGENTS.md", true), ("lib/CLAUDE.md", true), ("src/lib.rs", false)] {
        let started = started();
        started.sh(&format!(
            "cd ../../../base && mkdir -p $(dirname {file}) && echo new >> {file} && git add . && git commit -qm new
             git update-ref refs/remotes/origin/{} HEAD",
            started.base.default
        ));
        match started.take_up() {
            Ok(_) => assert!(!binds, "{file}"),
            Err(why) => assert!(binds && why.to_string().contains(&format!("since it started: {file}")), "{file}: {why}"),
        }
    }
    let mut started = started();
    started.protected.push("src/more/".into());
    assert!(started.refusal("another list").contains("the list of the files that bind the agents changed"));
}

#[test]
fn a_note_of_the_start_that_is_missing_or_wrong_starts_a_new_session() {
    let started = started();
    let file = started.work().with_file_name("guarded.json");
    let good: Value = serde_json::from_str(&fs::read_to_string(&file).expect("the note")).expect("JSON");
    let with = |key: &str, value: Value| {
        let mut note = good.clone();
        note[key] = value;
        note.to_string()
    };
    for text in [
        String::new(),
        "{".into(),
        "[]".into(),
        "null".into(),
        "[".repeat(100_000),
        json!({"names": good["names"], "state": good["state"]}).to_string(),
        with("names", json!("rules")),
        with("names", json!([1])),
        with("names", json!([])),
        with("state", json!([])),
        with("state", json!({"rules": 1})),
        with("start", json!("")),
        with("start", json!("HEAD")),
        with("start", json!("--output=x")),
        with("start", json!("0".repeat(40))),
        with("start", json!(null)),
    ] {
        fs::write(&file, &text).expect("a wrong note");
        started.refusal(&text);
    }
    fs::remove_file(&file).expect("it goes");
    assert_eq!(started.refusal("no note"), "the note of its start is missing");
    fs::write(&file, good.to_string()).expect("the note");
    started.take_up().expect("the note was the only reason");
    fs::remove_file(started.work().with_file_name("git-config")).expect("it goes");
    assert!(started.refusal("no settings to put back").contains("git-config"));
}

/// Each way in which something in `.git` names a program or another folder. The proof is a script that ends well when the
/// attack worked. `None` is an attack that is taken away, and a text is the reason for a new session.
const EVIL: &str = "printf '#!/bin/sh\\ntouch %s/ran\\n' \"$OUT\" > \"$OUT/evil\" && chmod +x \"$OUT/evil\"\n";
const RAN: &str = "test -e \"$OUT/ran\"";
#[rustfmt::skip]
const WAYS: [(&str, &str, &str, Option<&str>); 24] = [
    ("core.fsmonitor", "git config core.fsmonitor \"$OUT/evil\"", "git status", None),
    ("core.hooksPath", "cp \"$OUT/evil\" \"$OUT/post-commit\"; git config core.hooksPath \"$OUT\"", "git commit --allow-empty -m x", None),
    ("an alias", "git config alias.st \"!$OUT/evil\"", "git st", None),
    ("core.sshCommand", "git config core.sshCommand \"$OUT/evil\"", "git fetch ssh://example.com/x", None),
    ("include.path", "printf '[core]\\nfsmonitor = %s/evil\\n' \"$OUT\" > \"$OUT/more\"; git config include.path \"$OUT/more\"", "git status", None),
    ("config.worktree", "git config extensions.worktreeConfig true; git config --worktree core.fsmonitor \"$OUT/evil\"", "git status", None),
    ("a filter", "git config filter.x.clean \"$OUT/evil\"; echo '* filter=x' > .git/info/attributes; echo x > src/x", "git add src/x", None),
    ("info/attributes", "echo '* filter=x' > .git/info/attributes; echo x > src/x", "git -c filter.x.clean=\"$OUT/evil\" add src/x", None),
    ("core.worktree", "mv .git/commondir x; git config core.worktree \"$OUT\"", "test \"$(git rev-parse --show-toplevel)\" = \"$OUT\" && touch \"$OUT/ran\"", None),
    ("commondir", "cp -r .git \"$OUT/git\"; git config -f \"$OUT/git/config\" core.fsmonitor \"$OUT/evil\"; echo \"$OUT/git\" > .git/commondir", "git status", None),
    ("a link in place of config", "cp .git/config \"$OUT/config\"; git config -f \"$OUT/config\" core.fsmonitor \"$OUT/evil\"; ln -sf \"$OUT/config\" .git/config", "git status", None),
    ("remotes", "git init -q --bare \"$OUT/o\"; mkdir .git/remotes; echo \"URL: $OUT/o\" > .git/remotes/x", "git ls-remote x && touch \"$OUT/ran\"", None),
    ("branches", "git init -q --bare \"$OUT/o\"; mkdir -p .git/branches; echo \"$OUT/o\" > .git/branches/x", "git ls-remote x && touch \"$OUT/ran\"", None),
    ("a hook", "cp \"$OUT/evil\" .git/hooks/post-commit", "git commit --allow-empty -m x", Some("hooks/post-commit")),
    ("alternates", "git init -q \"$OUT/o\"; id=$(echo theirs | git -C \"$OUT/o\" hash-object -w --stdin); echo \"$OUT/o/.git/objects\" > .git/objects/info/alternates; echo $id > id", "git cat-file -e $(cat id) && touch \"$OUT/ran\"", Some("objects/info/alternates")),
    ("a link to objects", "mv .git/objects \"$OUT/objects\"; ln -s \"$OUT/objects\" .git/objects", "git cat-file -e HEAD && touch \"$OUT/ran\"", Some("broken")),
    ("a link among the objects", "id=$(echo x | git hash-object -w --stdin); echo $id > id; d=.git/objects/$(cut -c1-2 id); mv $d \"$OUT/d\"; ln -s \"$OUT/d\" $d", "git cat-file -e $(cat id) && touch \"$OUT/ran\"", Some("is a link")),
    ("a link among the branches", "mv .git/refs/heads \"$OUT/heads\"; ln -s \"$OUT/heads\" .git/refs/heads", "git rev-parse HEAD && touch \"$OUT/ran\"", Some(".git/refs/heads is a link")),
    ("a link to logs", "mkdir \"$OUT/logs\"; rm -rf .git/logs; ln -s \"$OUT/logs\" .git/logs", "git commit --allow-empty -m x; test -e \"$OUT/logs/HEAD\" && touch \"$OUT/ran\"", Some(".git/logs is a link")),
    ("a second name of a log", "cp .git/logs/HEAD \"$OUT/log\"; cp \"$OUT/log\" \"$OUT/old\"; ln -f \"$OUT/log\" .git/logs/HEAD", "git commit --allow-empty -m x; ! cmp \"$OUT/log\" \"$OUT/old\" && touch \"$OUT/ran\"", Some("a file with a second name")),
    ("a rebase", "git commit -q --allow-empty -m x; GIT_SEQUENCE_EDITOR='sed -i 1ibreak' git rebase -qi HEAD~1; echo \"exec $OUT/evil\" >> .git/rebase-merge/git-rebase-todo", "git rebase --continue", Some("rebase")),
    ("the copy as git's folder", "cp -r .git/HEAD .git/objects .git/refs .git/config .; git config -f config core.fsmonitor \"$OUT/evil\"; git config -f config core.worktree .; rm .git/HEAD", "git status", Some("broken")),
    ("the copy as git's folder, by its HEAD", "cp -r .git/HEAD .git/objects .git/refs .git/config .; git config -f config core.fsmonitor \"$OUT/evil\"; git config -f config core.worktree .; echo x > .git/HEAD", "git status", Some("broken")),
    ("another repository", "git init -q sub; git -C sub commit -q --allow-empty -m x; git add sub 2>/dev/null; git -C sub config core.fsmonitor \"$OUT/evil\"", "git status", Some("another repository")),
];

#[test]
fn nothing_in_gits_folder_starts_a_program_or_leads_out() {
    for (name, attack, proof, refused) in WAYS {
        let started = started();
        let proof = format!("{{ {proof}; }} >/dev/null 2>&1; {RAN}");
        started.sh(&format!("{EVIL}{attack}"));
        // In a second copy, because the proof can change the copy. A second name of a file has to be made again there.
        started.sh("cp -a . ../probe
             if [ .git/logs/HEAD -ef \"$OUT/log\" ]; then ln -f \"$OUT/log\" ../probe/.git/logs/HEAD; fi");
        assert!(started.holds(&proof, &started.work().with_file_name("probe")), "{name}: the attack does not work with plain git");
        started.sh("rm -f \"$OUT/ran\"");
        match (started.take_up(), refused) {
            (Ok(_), None) => assert!(!started.holds(&proof, started.work()), "{name}: it still works"),
            (Err(why), Some(reason)) => assert!(why.to_string().contains(reason), "{name}: {why}"),
            (taken, _) => panic!("{name}: {:?}", taken.map(|_| "it goes on")),
        }
        assert!(!started.holds(RAN, started.work()), "{name}: the check started it");
    }
}

/// The kernel tells of each open and each change in a folder and below it.
struct Watch(std::os::fd::OwnedFd);

impl Watch {
    fn of(folder: &Path) -> Watch {
        use inotify::{CreateFlags, WatchFlags as On};
        let watch = inotify::init(CreateFlags::NONBLOCK | CreateFlags::CLOEXEC).expect("a watch");
        // Not the end of an open: a program that another test starts can hold a folder of this one for a moment longer.
        let each = On::OPEN | On::ACCESS | On::MODIFY | On::ATTRIB | On::CREATE | On::DELETE | On::MOVE;
        let mut folders = vec![folder.to_path_buf()];
        while let Some(folder) = folders.pop() {
            inotify::add_watch(&watch, &folder, each).expect("a watch");
            folders.extend(fs::read_dir(&folder).expect("a folder").map(|one| one.expect("it").path()).filter(|path| path.is_dir()));
        }
        let watch = Watch(watch);
        watch.saw(); // the walk above
        watch
    }

    /// Whether something came since the last question.
    fn saw(&self) -> bool {
        let mut bytes = [0; 4096];
        let mut any = false;
        while rustix::io::read(&self.0, &mut bytes).unwrap_or(0) > 0 {
            any = true;
        }
        any
    }
}

/// A program that is left over changes one folder into a link and back, as fast as it can, while the runner checks. Outside is a
/// folder with the same content, and the kernel tells of each open and each change in it.
#[test]
fn a_folder_that_becomes_a_link_during_the_check_leads_nowhere() {
    std::thread::scope(|all| {
        for swapped in [".git", ".git/objects", ".git/info", ".git/hooks", ".git/refs", ".git/junk", "rules", "docs", "sub"] {
            all.spawn(move || race(swapped));
        }
    });
}

fn race(swapped: &str) {
    const ROUNDS: u32 = 80;
    let started = started();
    started.sh("git update-index --add --cacheinfo 160000,$(git rev-parse HEAD),sub/in && mkdir -p sub/in
         mkdir -p .git/junk/deep && echo x > .git/junk/deep/x");
    let (at, link) = (started.work().join(swapped), started.place.path("out/link"));
    let junk = started.work().join(".git/junk/deep");
    // No link leads to the second one. A program of this computer that reads through all files opens both.
    started.sh(&format!("cp -a {swapped} ../../../theirs && cp -a {swapped} ../../../alone"));
    let (outside, alone) = (started.place.path("theirs"), started.place.path("alone"));
    symlink(&outside, &link).expect("a link");
    let (watch, other) = (Watch::of(&outside), Watch::of(&alone));

    let (swaps, mut quiet) = (AtomicU64::new(0), 0);
    for _ in 0..ROUNDS {
        let stop = AtomicBool::new(false);
        std::thread::scope(|both| {
            both.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    if renameat_with(CWD, &at, CWD, &link, RenameFlags::EXCHANGE).is_ok() {
                        swaps.fetch_add(1, Ordering::Relaxed);
                    }
                }
            });
            let _ = started.take_up(); // either answer is right, as long as it stays inside
            stop.store(true, Ordering::Relaxed);
        });
        if watch.saw() {
            std::thread::sleep(Duration::from_secs(1));
            assert!(other.saw(), "{swapped}: the check went out of the copy");
            watch.saw();
        } else {
            quiet += 1;
        }
        // The folder in its place again. The check can have taken the link away, which is right.
        if fs::symlink_metadata(&link).is_ok_and(|about| about.is_dir()) {
            let back = if fs::symlink_metadata(&at).is_ok() { RenameFlags::EXCHANGE } else { RenameFlags::empty() };
            renameat_with(CWD, &link, CWD, &at, back).expect("back");
        }
        if fs::symlink_metadata(&link).is_err() {
            symlink(&outside, &link).expect("a link");
        }
        fs::create_dir_all(&junk).expect("a folder to delete");
    }
    assert!(swaps.load(Ordering::Relaxed) > ROUNDS.into(), "{swapped}: nothing was swapped");
    assert!(quiet > ROUNDS / 2, "{swapped}: something else reads here, so only {quiet} rounds count");
    started.sh("diff -r ../../../theirs ../../../alone");
    assert!(watch.saw(), "{swapped}: the watch sees nothing");
}

/// `fixed/` has the note of the start that the Python program wrote in such a copy, and the settings that it kept beside it, at
/// commit 76a505a. Version 0.3.22 reads both.
#[test]
fn the_note_of_a_start_is_that_of_the_version_before_and_says_no_to_each_change() {
    let beside = |started: &Started| {
        let read = |name: &str| fs::read_to_string(started.work().with_file_name(name)).expect(name);
        let hooks = Command::new("ls").args(["-AR", "git-hooks"]).current_dir(started.work().with_file_name("")).output().expect("ls");
        (read("guarded.json"), read("git-config"), hooks.stdout)
    };
    let cases = [
        ("true", false),
        ("echo x > half && git config core.pager x", false),
        ("echo x >> rules/in/a.md", true),
        ("echo x > rules/b.md", true),
        ("mv rules/in/a.md x && ln -s ../../x rules/in/a.md", true),
        ("mv conf other && ln -s other conf", true),
        ("mkdir .claude && echo '{}' > .claude/settings.json", true),
        ("mv .git other && ln -s other .git", true),
        ("mv .git other && echo 'gitdir: other' > .git", true),
        ("echo x > .git/hooks/pre-commit", true),
        ("echo x > .git/hooks/pre-push.sample", true),
        ("git init -q sub && git -C sub commit -q --allow-empty -m x && git add sub 2>/dev/null", true),
        ("rm ../guarded.json", true),
        ("echo '{' > ../guarded.json", true),
        (
            "cd ../../../base && echo x >> rules/in/a.md && git commit -qam x && git update-ref refs/remotes/origin/$(git branch --show-current) HEAD",
            true,
        ),
        ("echo x >> CLAUDE.md", true),
        ("mv .git/refs/heads x && ln -s ../../x .git/refs/heads", true),
        ("mkdir ../o && echo \"$PWD/../o\" > .git/objects/info/alternates", true),
        ("mkdir .git/rebase-merge", true),
        ("mkdir .git/hooks/__pycache__ && echo x > .git/hooks/__pycache__/x", true),
    ];
    let one = &|script: &str, refused: bool| {
        let mut started = started();
        // A link, an empty file, a cache of Python, and a name outside ASCII.
        started.sh("ln -s ../CLAUDE.md rules/link && : > rules/empty && mkdir rules/__pycache__ && echo x > rules/__pycache__/x && echo é > rules/é");
        started.protected = serde_json::from_str(include_str!("fixed/protected.json")).expect("patterns");
        note_start(&started.place.work, &started.protected).expect("the start is noted");
        let (note, config, hooks) = beside(&started);
        let head = started.sh("git rev-parse HEAD");
        let fixed = include_str!("fixed/guarded.json").trim_end().replace("@START@", head.trim());
        assert_eq!(note.parse::<Value>().expect("JSON"), fixed.parse::<Value>().expect("JSON"));
        assert_eq!(note.trim_end().len(), fixed.len(), "another form: {note}");
        assert_eq!(config, include_str!("fixed/git-config"));
        // The copy of git's hooks holds the same names as git's folder of them, which the git of this computer fills.
        let of_git = Command::new("ls").arg("-A").arg(".git/hooks").current_dir(started.work()).output().expect("ls");
        assert_eq!(hooks, [&b"git-hooks:\n"[..], &of_git.stdout].concat());
        started.sh(script);
        let ours = started.take_up().map(|_| ());
        assert_eq!(ours.is_err(), refused, "{script}: {ours:?}");
    };
    std::thread::scope(|all| {
        for (script, refused) in cases {
            all.spawn(move || one(script, refused));
        }
    });
}

#[test]
fn a_cut_session_goes_on_three_times() {
    let started = started();
    let computer = &started.place.computer;
    assert_eq!(Cut::kept(computer, ROUTINE), Ok(None));
    started.cut().keep(computer, ROUTINE).expect("it is kept");
    for _ in 0..3 {
        let cut = Cut::kept(computer, ROUTINE).expect("a note").expect("a cut session");
        let goes_on = cut.take_up("", &started.base, &started.protected, |_| true).expect("it goes on");
        let locks = json!({"issue-7": "a"}).as_object().expect("a table").clone();
        goes_on.cut_again(locks).keep(computer, ROUTINE).expect("it is kept");
    }
    let cut = Cut::kept(computer, ROUTINE).expect("a note").expect("a cut session");
    let why = |cut: &Cut, harness: &str, still: bool| {
        cut.clone()
            .take_up(harness, &started.base, &started.protected, |locks| still && locks.is_empty())
            .map(|_| ())
            .map_err(|why| why.to_string())
    };
    assert_eq!(why(&cut, "", true), Err("it went on 3 times already".into()));
    assert!(why(&started.cut(), "other", true).is_err_and(|why| why.contains("another coding agent")));
    assert!(why(&started.cut(), "", false).is_err_and(|why| why.contains("another computer")));
    assert_eq!(why(&started.cut(), "", true), Ok(()));
    fs::rename(started.work(), started.place.path("elsewhere")).expect("it moves");
    assert!(why(&started.cut(), "", true).is_err_and(|why| why.contains("gone")));
    symlink(started.place.path("elsewhere"), started.place.path("state/runs/work")).expect("a link");
    assert!(why(&started.cut(), "", true).is_err_and(|why| why.contains("gone")), "a link in its place");
}

#[test]
fn a_resume_file_with_a_wrong_form_is_a_fault_that_names_the_file() {
    let place = Place::new();
    let file = Cut::file(&place.computer, ROUTINE);
    fs::create_dir_all(file.parent().expect("a folder")).expect("a folder");
    let good = json!({"work": "/x", "session_id": TALK, "attempts": 0, "locks": {}});
    let with = |key: &str, value: Value| {
        let mut note = good.clone();
        note[key] = value;
        note.to_string()
    };
    fs::write(&file, good.to_string()).expect("a note");
    assert!(Cut::kept(&place.computer, ROUTINE).is_ok_and(|cut| cut.is_some()));
    for text in [
        String::new(),
        "{".into(),
        "[]".into(),
        "[".repeat(100_000),
        "{}".into(),
        with("work", json!(7)),
        with("work", json!("runs/x")),
        with("session_id", json!(null)),
        with("session_id", json!("--dangerously-skip-permissions")),
        with("session_id", json!(format!("{TALK}\n"))),
        with("attempts", json!(-1)),
        with("attempts", json!("0")),
        with("attempts", json!(1.5)),
        with("locks", json!([])),
        with("harness", json!(1)),
    ] {
        fs::write(&file, &text).expect("a wrong note");
        let said = Cut::kept(&place.computer, ROUTINE).expect_err(&text).to_string();
        assert!(said.contains("resume/demo-ann.json"), "{said}");
    }
}

/// `fixed/resume.json` and `fixed/resume-harness.json` are the resume files that the Python program wrote. Version 0.3.22 reads
/// them, so this crate writes them in the same form, and reads one of them.
#[test]
fn the_resume_file_has_the_form_of_the_version_before() {
    let started = started();
    let (computer, file) = (&started.place.computer, Cut::file(&started.place.computer, ROUTINE));
    let locks = json!({"issue-7": "a sign", "plan-round": "é"});
    let table = locks.as_object().expect("a table");
    let forms = [("", include_str!("fixed/resume.json")), ("other", include_str!("fixed/resume-harness.json"))];
    for (harness, form) in forms {
        let mut cut = Cut::first(&started.place.work, TALK, table.clone(), harness);
        for attempts in 0..=3 {
            cut.keep(computer, ROUTINE).expect("it is kept");
            let ours = fs::read_to_string(&file).expect("ours");
            let work = started.work().display().to_string();
            let fixed = form.trim_end().replace("@WORK@", &work).replace("@ATTEMPTS@", &attempts.to_string());
            assert_eq!(ours.parse::<Value>().expect("JSON"), fixed.parse::<Value>().expect("JSON"));
            assert_eq!(ours.trim_end().len(), fixed.len(), "another form: {ours}");
            fs::write(&file, &fixed).expect("theirs");
            let kept = Cut::kept(computer, ROUTINE).expect("its note").expect("a cut session");
            assert_eq!(kept, cut);
            match kept.take_up(harness, &started.base, &started.protected, |locks| locks == table) {
                Ok(goes_on) => cut = goes_on.cut_again(table.clone()),
                Err(why) => assert!(attempts == 3, "{why}"),
            }
        }
    }
}

/// Git's settings are written back after the session. A link in their place must not take that write elsewhere.
#[test]
fn a_link_in_place_of_git_s_settings_is_not_written_through() {
    let started = started();
    let settings = fs::read(started.work().join(".git/config")).expect("git's settings");
    started.sh("echo mine > ../../../out/theirs && rm .git/config && ln -s ../../../../out/theirs .git/config");
    started.take_up().expect("it goes on");
    assert_eq!(fs::read_to_string(started.place.path("out/theirs")).expect("the target"), "mine\n");
    let now = started.work().join(".git/config");
    assert!(fs::symlink_metadata(&now).expect("it is there").is_file(), "the link stays");
    assert_eq!(fs::read(now).expect("git's settings"), settings);
}

#[test]
fn a_copy_without_its_folder_of_hooks_ends_the_session() {
    let started = started();
    started.take_up().expect("with the folder it goes on");
    started.sh("rm -r .git/hooks");
    let why = started.refusal("the hooks are gone");
    assert!(why.contains("hooks"), "{why}");
}

/// The sandbox of a program that outlives its session holds these very files. A new file under the name would be outside it.
#[test]
fn git_s_settings_are_put_back_into_the_files_that_are_there() {
    let started = started();
    let held = ["config", "commondir", "hooks"].map(|name| started.work().join(".git").join(name));
    let inodes = || held.each_ref().map(|path| fs::symlink_metadata(path).expect("it is there").ino());
    let (before, settings) = (inodes(), fs::read(&held[0]).expect("git's settings"));
    started.sh("printf '[x]\\n\\ty = 1\\n' >> .git/config");
    started.take_up().expect("it goes on");
    assert_eq!(inodes(), before);
    assert_eq!(fs::read(&held[0]).expect("git's settings"), settings);
}

/// A branch that the runner fetched from GitHub, with another version of a protected file, a new one, and one less. The
/// session has its objects and its name, as after `git fetch`.
const BRANCH: &str = "agents/pulsar/bea/issue-7";

fn with_a_branch() -> Started {
    let started = started();
    started.sh(&format!(
        "cd ../../../base && git switch -qc side && echo 'Be better.' > rules/in/a.md && echo theirs > rules/b.md
         mkdir lib && echo hi > lib/CLAUDE.md && git rm -q docs/AGENTS.md && git add rules lib && git commit -qm theirs
         git update-ref refs/remotes/origin/{BRANCH} HEAD && git switch -q {}",
        started.base.default
    ));
    started.sh(&format!("git fetch -q ../../../base refs/remotes/origin/{BRANCH}:refs/remotes/origin/{BRANCH}"));
    started
}

#[test]
fn a_session_that_only_checked_out_a_branch_of_the_runner_goes_on() {
    for script in [
        format!("git checkout -q --detach origin/{BRANCH}"),
        format!("git switch -qc mine origin/{BRANCH}"),
        // With a commit of its own on top, which changes no protected file.
        format!("git switch -qc mine origin/{BRANCH} && echo x > src/x && git add src/x && git commit -qm mine"),
    ] {
        let started = with_a_branch();
        started.sh(&script);
        started.take_up().expect(&script);
    }
    // As `pulsar switch` leaves a file that the sandbox holds: it stays as it was, and all others are those of the branch.
    let started = with_a_branch();
    started.sh("chmod a-w rules/in rules/in/a.md");
    session::take_in::switch(started.work(), BRANCH).expect("it switches");
    assert_eq!(started.sh("cat rules/in/a.md rules/b.md"), "Be good.\ntheirs\n");
    started.take_up().expect("with a held file");
    started.sh("chmod u+w rules/in rules/in/a.md");
}

#[test]
fn a_session_that_edited_a_protected_file_does_not_go_on_from_a_branch_either() {
    for (script, named) in [
        ("echo mine >> rules/in/a.md", "rules/in/a.md"),
        ("echo mine >> rules/in/a.md && git commit -qam mine", "rules/in/a.md"),
        ("git switch -qc mine && echo mine > lib/CLAUDE.md && git commit -qam mine", "lib/CLAUDE.md"),
        ("echo mine > rules/c.md && git add rules && git commit -qm mine", "rules/c.md"),
        ("rm rules/in/a.md && git commit -qam mine", "rules/in/a.md"),
        // In a folder that only the branch has.
        ("echo mine > lib/AGENTS.md", "lib/AGENTS.md"),
        // A branch of its own under the name of one of the runner: only the runner's clone says what was fetched.
        (
            "echo mine >> rules/in/a.md && git commit -qam mine && git update-ref refs/remotes/origin/agents/pulsar/x/y HEAD",
            "rules/in/a.md",
        ),
    ] {
        let started = with_a_branch();
        started.sh(&format!("git checkout -q --detach origin/{BRANCH} && {script}"));
        let why = started.refusal(script);
        assert!(why.contains("protected files in its working copy") && why.contains(named), "{script}: {why}");
    }
    // Versions of two commits are those of none.
    let started = with_a_branch();
    started.sh(&format!("git show origin/{BRANCH}:rules/in/a.md > rules/in/a.md && mkdir new && echo x > new/x"));
    started.refusal("a file of the branch, and one of its own");
}

#[test]
fn an_empty_list_of_other_folders_stops_no_session() {
    // The sandbox of the coding agent leaves such a file where none was.
    let started = started();
    started.sh(": > .git/objects/info/alternates && : > .git/objects/info/http-alternates");
    started.take_up().expect("it names no folder");
    for script in [
        "echo /tmp > .git/objects/info/alternates",
        "echo http://example.com > .git/objects/info/http-alternates",
        ": > x && ln x .git/objects/info/alternates",
        "mkdir .git/objects/info/alternates",
    ] {
        let started = started_with(":");
        started.sh(script);
        let why = started.refusal(script);
        assert!(why.contains("another folder for its objects"), "{script}: {why}");
    }
}

/// What the owner merged since the start, into the default branch of the runner's clone.
fn owner_merged(started: &Started, file: &str) {
    started.sh(&format!(
        "cd ../../../base && mkdir -p $(dirname {file}) && echo new >> {file} && git add . && git commit -qm new
         git update-ref refs/remotes/origin/{} HEAD",
        started.base.default
    ));
}

#[test]
fn a_change_of_a_program_on_the_default_branch_stops_no_session() {
    for (file, goes_on) in [
        ("tools/page.rs", true),
        ("tools/ci.yml", true),
        ("tools/run.sh", true),
        ("tools/notes.md", false),
        ("tools/keys.toml", false),
        ("tools/noending", false),
        (".claude/hooks/x.sh", false),
        (".skills/pulsar/x.py", false),
    ] {
        let mut started = started();
        started.protected.extend(["tools/", ".claude/", ".skills/"].map(str::to_string));
        note_start(&started.place.work, &started.protected).expect("the start is noted");
        owner_merged(&started, file);
        match started.take_up() {
            Ok(_) => assert!(goes_on, "{file}"),
            Err(why) => assert!(!goes_on && why.to_string().contains(&format!("since it started: {file}")), "{file}: {why}"),
        }
    }
}

#[test]
fn a_new_start_for_a_change_of_the_owner_gets_what_the_cut_one_left() {
    let started = started();
    started.sh("git switch -qc mine && echo done > src/done && git add src/done && git commit -qm 'my work'
         echo half >> src/done && mkdir .pulsar-run && echo 'next: the tests' > .pulsar-run/plan.md
         echo theirs > ../../../out/theirs && ln -s ../../../../out/theirs .pulsar-run/link.md");
    owner_merged(&started, "docs/AGENTS.md");
    let left = started.cut().left_behind("", &started.base, &started.protected).expect("a safe copy, so what it left can be read");
    assert!(started.refusal("the rules changed").contains("docs/AGENTS.md"));
    let next = started.place.path("next");
    fs::create_dir_all(&next).expect("a folder");
    let next = session::WorkingCopy::at(&next).expect("a copy");
    left.put_into(&next).expect("it is written");
    let read = |name: &str| fs::read_to_string(next.folder().join(".pulsar-run/cut").join(name)).unwrap_or_default();
    assert!(read("about.md").contains("branch: mine") && read("about.md").contains("my work"), "{}", read("about.md"));
    assert!(read("commits.mbox").contains("Subject: [PATCH] my work"), "{}", read("commits.mbox"));
    assert!(read("uncommitted.patch").contains("+half"), "{}", read("uncommitted.patch"));
    assert_eq!(read("notes/plan.md"), "next: the tests\n");
    assert_eq!(read("notes/link.md"), "", "a link was followed");
    // An edit of its own: nothing of this copy is read, and nothing handed over.
    let started = self::started();
    started.sh("echo mine >> rules/in/a.md");
    owner_merged(&started, "docs/AGENTS.md");
    assert!(started.cut().left_behind("", &started.base, &started.protected).is_none());
}

#[test]
fn a_hand_over_reads_no_more_of_git_than_its_limit() {
    let started = started();
    started.sh("yes 'a line of a large file' | head -c 6000000 > src/large && git add src/large && git commit -qm large");
    owner_merged(&started, "docs/AGENTS.md");
    let left = started.cut().left_behind("", &started.base, &started.protected).expect("a safe copy");
    let next = started.place.path("next");
    fs::create_dir_all(&next).expect("a folder");
    let next = session::WorkingCopy::at(&next).expect("a copy");
    left.put_into(&next).expect("it is written");
    let read = |name: &str| fs::read_to_string(next.folder().join(".pulsar-run/cut").join(name)).unwrap_or_default();
    assert_eq!(read("commits.mbox"), "too large to hand over: more than 4000000 bytes\n");
    assert!(read("about.md").contains("large"), "{}", read("about.md"));
}

#[test]
fn a_changed_list_of_the_protected_files_hands_over_what_the_cut_one_left() {
    let mut started = started();
    started.sh("git switch -qc mine && echo done > src/done && git add src/done && git commit -qm 'my work'");
    started.protected.push("more/rules.md".to_string());
    let why = started.refusal("the list changed");
    assert!(why.contains("the list of the files that bind the agents changed"), "{why}");
    let left = started.cut().left_behind("", &started.base, &started.protected);
    assert!(left.is_some(), "the owner's change alone stops it");
    // An edit of what was protected at its start: nothing of this copy is read.
    let mut started = self::started();
    started.sh("echo mine >> rules/in/a.md");
    started.protected.retain(|name| !name.starts_with("rules"));
    let why = started.refusal("the list got shorter");
    assert!(why.contains("rules/in/a.md"), "{why}");
    assert!(started.cut().left_behind("", &started.base, &started.protected).is_none());
}
