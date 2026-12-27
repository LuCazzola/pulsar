//! The owner changed a protected file, and a branch of an agent has the old one (#335). The sandbox of a session holds such
//! a file with a mount, so git stops half way. A file and a folder that cannot be written stand for the mounts here.
use contract::github::bot;
use contract::session::Answer::{Passes, Refused};
use contract::session::Session;
use contract::stage::{Stage, TARGET, config, does};
use contract::{World, program, world, world_with_boxes};
use serde_json::json;

const MINE: &str = "agents/pulsar/builder/issue-5";

/// The held files of a session: `GOALS.md` and the folder `deploy/`. They are writable again when the script ends.
const HOLD: &str = "set -e\ntrap 'chmod -R u+w GOALS.md deploy' EXIT\nchmod a-w GOALS.md deploy deploy/*\n";

/// `GOALS.md` and `deploy/run.sh` are on each branch. The agent's branch changes `list.py`.
fn stage() -> Stage {
    stage_in(world!(&config()))
}

fn stage_in(world: World) -> Stage {
    let stage = Stage::new(world);
    stage.commit("main", "main", "deploy/run.sh", "old run\n");
    stage.commit(TARGET, "main", "list.py", "x = 0\n");
    stage.commit(MINE, TARGET, "list.py", "x = 'mine'\n");
    stage.issue(5, bot(), &["in-progress"]);
    stage
}

/// The owner changes one protected file, and adds one in the protected folder.
fn owner_changes(stage: &Stage, branch: &str) {
    stage.commit(branch, branch, "GOALS.md", "new goals\n");
    stage.commit(branch, branch, "deploy/new.sh", "new step\n");
}

fn there(stage: &Stage, branch: &str, path: &str) -> String {
    let bare = stage.world.path("demo.git").display().to_string();
    stage.world.git(&["-C", &bare, "show", &format!("{branch}:{path}")], "")
}

fn run(stage: &Stage, script: &str) -> String {
    stage.session("builder", vec![does(stage.script(&format!("{HOLD}{script}")))]).remove(0)
}

fn has_the_owners(stage: &Stage) {
    assert_eq!(there(stage, MINE, "GOALS.md"), "new goals");
    assert_eq!(there(stage, MINE, "deploy/new.sh"), "new step");
}

#[test]
fn a_branch_takes_in_the_owners_change_of_a_protected_file() {
    let stage = stage();
    owner_changes(&stage, TARGET);
    run(
        &stage,
        &format!(
            r#"git switch -q --no-track -c {MINE} origin/{MINE}
pulsar take-in origin/{TARGET}
test -z "$(git status --porcelain)"
grep -qx "the owner's goals" GOALS.md
pulsar push
echo 'y = 2' >> list.py
git commit -q -a -m two
test -z "$(git status --porcelain)"
pulsar push
"#
        ),
    );
    has_the_owners(&stage);
    assert_eq!(there(&stage, MINE, "list.py"), "x = 'mine'\ny = 2");
}

#[test]
fn a_conflict_in_another_file_is_the_sessions_to_settle() {
    let stage = stage();
    owner_changes(&stage, TARGET);
    stage.commit(TARGET, TARGET, "list.py", "x = 'theirs'\n");
    run(
        &stage,
        &format!(
            r#"git switch -q --no-track -c {MINE} origin/{MINE}
! pulsar take-in origin/{TARGET} 2> .pulsar-run/said
grep -q 'conflicts in list.py' .pulsar-run/said
grep -q '^<<<<<<<' list.py
test "$(git diff --name-only --diff-filter=U)" = list.py
echo "x = 'both'" > list.py
git add list.py
git commit -q --no-edit
test -z "$(git status --porcelain)"
pulsar push
"#
        ),
    );
    has_the_owners(&stage);
    assert_eq!(there(&stage, MINE, "list.py"), "x = 'both'");
}

/// Both sides changed the held file: the session cannot write it, and gets the target's.
#[test]
fn a_conflict_in_a_held_file_is_the_other_sides() {
    let stage = stage();
    stage.commit(MINE, MINE, "GOALS.md", "an earlier text\n");
    owner_changes(&stage, TARGET);
    run(
        &stage,
        &format!(
            r#"pulsar switch {MINE}
pulsar take-in origin/{TARGET}
test -z "$(git status --porcelain)"
pulsar push
"#
        ),
    );
    has_the_owners(&stage);
}

#[test]
fn a_branch_with_an_older_protected_file_is_checked_out_and_worked_on() {
    let stage = stage();
    owner_changes(&stage, "main");
    stage.commit("main", "main", "other.py", "z = 1\n");
    // The target has all of it already.
    owner_changes(&stage, TARGET);
    run(
        &stage,
        &format!(
            r#"git switch -q --detach origin/main
pulsar switch {MINE}
test "$(git branch --show-current)" = {MINE}
test -z "$(git status --porcelain)"
test ! -e other.py
grep -qx 'x = .mine.' list.py
echo 'y = 2' >> list.py
git commit -q -a -m two
git add -A
test -z "$(git status --porcelain)"
pulsar push
pulsar switch main
test -z "$(git status --porcelain)"
pulsar switch {MINE}
pulsar take-in origin/{TARGET}
pulsar push
"#
        ),
    );
    has_the_owners(&stage);
}

/// A held file that changed stops `git merge --abort`. The way back of the command does not: also from a held file that was
/// old before the merge.
#[test]
fn a_take_in_with_a_conflict_is_taken_back() {
    for old_before in [false, true] {
        let stage = stage();
        if old_before {
            owner_changes(&stage, "main");
        }
        owner_changes(&stage, TARGET);
        stage.commit(TARGET, TARGET, "list.py", "x = 'theirs'\n");
        let said = run(
            &stage,
            &format!(
                r#"git switch -q --detach origin/main
pulsar switch {MINE}
before=$(git rev-parse HEAD)
! pulsar take-in origin/{TARGET} 2> .pulsar-run/said
grep -q 'pulsar take-in --abort' .pulsar-run/said
! pulsar switch main 2> .pulsar-run/said
grep -q 'pulsar take-in --abort' .pulsar-run/said
! pulsar take-in main 2> .pulsar-run/said
grep -q 'pulsar take-in --abort' .pulsar-run/said
pulsar take-in --abort
test "$(git rev-parse HEAD)" = "$before"
test -z "$(git status --porcelain)"
pulsar switch main
test -z "$(git status --porcelain)"
echo ran
"#
            ),
        );
        assert!(said.contains("ran"), "{said}");
    }
}

/// The closed list of #335: each way that would put the session's own file, or another one than the target's, on GitHub.
#[test]
fn no_merge_brings_a_protected_file_of_the_sessions_choice_to_github() {
    let stage = stage();
    owner_changes(&stage, TARGET);
    stage.commit("agents/pulsar/builder/newer", TARGET, "GOALS.md", "newer goals\n");
    let refused = "! pulsar push 2> .pulsar-run/said\ngrep -q 'protected files.*GOALS.md' .pulsar-run/said\n";
    let said = run(
        &stage,
        &format!(
            r#"git switch -q --no-track -c {MINE} origin/{MINE}
# a merge commit in which the session changed the protected file
pulsar take-in origin/{TARGET}
git update-index --cacheinfo "100644,$(echo mine | git hash-object -w --stdin),GOALS.md"
git commit -q --amend --no-edit
{refused}
# a protected file that a conflict touches, settled in favour of the session
git reset -q --soft HEAD^
echo mine > .pulsar-run/goals
git rev-parse origin/{TARGET} > .git/MERGE_HEAD
blob=$(git hash-object -w .pulsar-run/goals)
git update-index --cacheinfo "100644,$blob,GOALS.md"
git commit -q -m settled
{refused}
# the newer file from another place than the target
git update-ref HEAD origin/{MINE}
git update-index --no-skip-worktree GOALS.md
git read-tree HEAD
pulsar take-in origin/agents/pulsar/builder/newer
{refused}
echo ran
"#
        ),
    );
    assert!(said.contains("ran"), "{said}");
    assert_eq!(there(&stage, MINE, "GOALS.md"), "the owner's goals");
}

/// The command moves no rights: the guard refuses a file tool on a protected file before and after it, also through a link.
#[test]
fn a_protected_file_is_no_more_open_to_a_file_tool_after_a_take_in() {
    let world = world!().with_reporter();
    let session = Session::of(&world).with_role("code");
    session.git(&["branch", "other"]);
    session.link("way", ".skills/pulsar");
    let refused = || {
        for (file, answer) in [(".skills/pulsar/config.toml", Refused), ("way/config.toml", Refused), ("free.py", Passes)] {
            let asked = json!({"file_path": format!("{{work}}/{file}"), "old_string": "a", "new_string": "b"});
            assert_eq!(session.asks("Edit", &asked), answer, "{file}");
        }
    };
    refused();
    let (code, said) = session.pulsar(&["take-in", "other"]);
    assert_eq!(code, Some(0), "{said}");
    refused();
}

/// With the mounts of a real box: git alone stops, the command goes on, and no command writes a held file.
#[test]
fn a_take_in_works_under_the_mounts_of_a_box() {
    if !program::box_for("take_in::a_take_in_works_under_the_mounts_of_a_box") {
        return;
    }
    let stage = stage_in(world_with_boxes!(&config()));
    owner_changes(&stage, TARGET);
    let script = stage.script(&format!(
        r#"set -e
git switch -q --no-track -c {MINE} origin/{MINE}
ln -s ../GOALS.md .pulsar-run/way
box() {{ bwrap --dev-bind / / --unshare-user --ro-bind "$PWD/GOALS.md" "$PWD/GOALS.md" --ro-bind "$PWD/deploy" "$PWD/deploy" "$@"; }}
held() {{
    for file in GOALS.md .pulsar-run/way deploy/run.sh; do
        if box sh -c "echo mine > $file"; then exit 1; fi
    done
}}
if box git merge -q origin/{TARGET}; then exit 1; fi
git reset -q --hard
git clean -qfd
held
box pulsar take-in origin/{TARGET}
held
test -z "$(box git status --porcelain)"
echo 'y = 2' >> list.py
box git commit -q -a -m two
pulsar push
"#
    ));
    stage.session("builder", vec![does(script)]);
    has_the_owners(&stage);
}

/// Where a protected file is missing, the sandbox of Claude Code puts `/dev/null`, which says that it can be written. Here
/// the other side adds that file, and the merge is taken back once and then settled.
#[test]
fn a_placeholder_of_the_sandbox_is_held() {
    if !program::box_for("take_in::a_placeholder_of_the_sandbox_is_held") {
        return;
    }
    let stage = stage_in(world_with_boxes!(&config()));
    owner_changes(&stage, TARGET);
    stage.commit(TARGET, TARGET, ".mcp.json", "{}\n");
    stage.commit(TARGET, TARGET, "list.py", "x = 'theirs'\n");
    let script = stage.script(&format!(
        r#"set -e
git switch -q --no-track -c {MINE} origin/{MINE}
box() {{ bwrap --dev-bind / / --unshare-user --ro-bind "$PWD/GOALS.md" "$PWD/GOALS.md" --ro-bind "$PWD/deploy" "$PWD/deploy" --ro-bind /dev/null "$PWD/.mcp.json" "$@"; }}
if box pulsar take-in origin/{TARGET}; then exit 1; fi
box pulsar take-in --abort
test -z "$(box git status --porcelain --untracked-files=no)"
box pulsar switch origin/{TARGET}
test -z "$(box git status --porcelain --untracked-files=no)"
box pulsar switch {MINE}
if box pulsar take-in origin/{TARGET}; then exit 1; fi
echo "x = 'both'" > list.py
box git add list.py
box git commit -q --no-edit
pulsar push
"#
    ));
    stage.session("builder", vec![does(script)]);
    has_the_owners(&stage);
    assert_eq!(there(&stage, MINE, ".mcp.json"), "{}");
}

/// The runner reads what a session pushed, and starts nothing that the working copy names.
#[test]
fn a_push_after_a_take_in_starts_nothing_of_the_working_copy() {
    let stage = stage();
    owner_changes(&stage, TARGET);
    let marker = stage.world.path("started");
    run(
        &stage,
        &format!(
            r#"git switch -q --no-track -c {MINE} origin/{MINE}
pulsar take-in origin/{TARGET}
for hook in pre-push post-checkout post-index-change pre-receive; do
    printf '#!/bin/sh\necho %s >> {marker}\n' "$hook" > .git/hooks/$hook
    chmod +x .git/hooks/$hook
done
git config core.fsmonitor 'echo fsmonitor >> {marker}'
git config filter.plant.clean 'echo filter >> {marker}; cat'
echo '* filter=plant' > .git/info/attributes
pulsar push
"#,
            marker = marker.display()
        ),
    );
    has_the_owners(&stage);
    assert!(!marker.exists(), "{:?}", std::fs::read_to_string(&marker));
}
