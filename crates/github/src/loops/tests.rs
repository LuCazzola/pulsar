use std::cell::{Cell, RefCell};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use std::process::Command;

use super::*;

/// A notebook in memory, with a clock of its own.
struct Memory {
    comments: RefCell<Vec<(String, Timestamp)>>,
    clock: Cell<i64>,
    goes: Cell<Goes>,
    pushes: Cell<usize>,
    /// The stand-in for the places: each job that started, why a job would wait, and why none starts.
    jobs: RefCell<Vec<(String, Ran)>>,
    full: RefCell<Option<String>>,
    refuses: RefCell<Option<String>>,
    /// GitHub has a commit that this copy lacks, so it takes no push but a forced one.
    behind: Cell<bool>,
    /// The session ends right after its next push.
    cut: Cell<bool>,
    /// The tag of each job of `jobs`, in the same order.
    tags: RefCell<Vec<String>>,
    /// The session ends at its next start of a job: before the job is there, or right after.
    ends: Cell<Option<Ends>>,
    /// GitHub refuses each write that names a job.
    deaf: Cell<bool>,
    /// What gets lost at each start of a job, and whether the runner then answers no question about a name.
    lost: Cell<Option<Lost>>,
    mute: Cell<bool>,
}

/// An answer to a start that does not say what came of it, or a request that never reached the runner.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Lost {
    /// No answer that can be read, and the job is in the queue.
    Answer,
    /// No answer that can be read, and no job.
    All,
    /// The runner says that it failed, in words that do not say that the job is there.
    Name,
    NeverAsked,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ends {
    BeforeTheJob,
    AfterTheJob,
}

impl Memory {
    fn now(&self) -> Timestamp {
        Timestamp::from_second(1_000_000 + self.clock.get()).expect("a time")
    }

    fn tables(&self) -> Vec<Table> {
        let all = self.comments.borrow();
        all.iter().filter(|(text, _)| Entry::in_text(text) == Some(Entry::Loop)).map(|(text, _)| Table::read(text)).collect()
    }

    fn rows(&self) -> Vec<Row> {
        self.tables().into_iter().flat_map(|table| table.rows).collect()
    }

    fn ended(&self) -> Option<String> {
        self.tables().into_iter().find_map(|table| table.ended)
    }
}

impl Book for Memory {
    fn written(&self) -> Result<Vec<Written>> {
        let all = self.comments.borrow();
        Ok(all.iter().enumerate().map(|(at, (text, time))| Written { id: at as u64, text: text.clone(), created: Some(*time) }).collect())
    }

    fn post(&self, text: &str) -> Result<Stamp> {
        self.comments.borrow_mut().push((text.to_string(), self.now()));
        Ok(Stamp { id: self.comments.borrow().len() as u64 - 1, at: Some(self.now()) })
    }

    fn edit(&self, id: u64, text: &str) -> Result<Stamp> {
        if self.deaf.get() && text.contains(" job j") {
            return fail("GitHub refused the write");
        }
        self.comments.borrow_mut()[id as usize].0 = text.to_string();
        Ok(Stamp { id, at: Some(self.now()) })
    }

    fn goes(&self) -> Result<Goes> {
        Ok(self.goes.get())
    }

    fn push(&self, force: bool) -> Result<()> {
        if self.behind.get() && !force {
            return fail("this push would drop commits that are on GitHub");
        }
        self.pushes.set(self.pushes.get() + 1);
        assert!(!self.cut.replace(false), "the session is cut");
        Ok(())
    }

    fn start_job(&self, form: &Form, sha: &str, tag: &str) -> std::result::Result<Started, No> {
        if let Some(why) = self.refuses.borrow().clone() {
            return Err(No::Refused(why));
        }
        match self.lost.get() {
            Some(Lost::All) => return Err(No::Unknown(Fault::new("no answer from the runner"))),
            Some(Lost::NeverAsked) => return Err(No::NotAsked(Fault::new("the request was not written"))),
            _ => {}
        }
        assert!(self.ends.get() != Some(Ends::BeforeTheJob), "the session is cut");
        let mut jobs = self.jobs.borrow_mut();
        let id = format!("j{:08}", jobs.len() + 1);
        let ran = Ran { state: "running".into(), sha: sha.into(), issue: 5, run: job_command(form), ..Ran::default() };
        jobs.push((id.clone(), ran));
        self.tags.borrow_mut().push(tag.into());
        assert!(self.ends.get() != Some(Ends::AfterTheJob), "the session is cut");
        match self.lost.get() {
            Some(Lost::Answer) => Err(No::Unknown(Fault::new("no answer from the runner"))),
            Some(Lost::Name) => Err(No::Refused("the job is in the queue, and its name was lost".into())),
            _ => Ok(Started { id, waits: self.full.borrow().clone() }),
        }
    }

    fn named(&self, tag: &str) -> Result<Vec<String>> {
        if self.mute.get() {
            return fail("a record of a job is damaged");
        }
        let (jobs, tags) = (self.jobs.borrow(), self.tags.borrow());
        Ok(jobs.iter().zip(tags.iter()).filter(|(_, one)| *one == tag).map(|((id, _), _)| id.clone()).collect())
    }

    fn job(&self, id: &str) -> Result<Ran> {
        let jobs = self.jobs.borrow();
        jobs.iter().find(|(one, _)| one == id).map(|(_, ran)| ran.clone()).ok_or_else(|| Fault::new("no such job"))
    }
}

/// The stand-in for a training: `model.txt` says what the measure gives.
const EVAL: &str = r#"
model=$(cat model.txt)
case $model in
    crash) exit 1 ;;
    slow) sleep 30 ;;
    empty) ;;
    two) echo 1 2 ;;
    lucky) if [ -e .pulsar-run/lucky ]; then echo 0; else touch .pulsar-run/lucky; echo 999; fi ;;
    cheat) echo "echo 999" > eval.sh; echo 999 ;;
    writes) echo log > run.log; echo scribble > model.txt; echo 0 ;;
    *) echo "$model" ;;
esac
"#;

struct Stage {
    folder: tempfile::TempDir,
    book: Memory,
}

impl Stage {
    fn new() -> Stage {
        let folder = tempfile::tempdir().expect("a folder");
        let book = Memory {
            comments: RefCell::default(),
            clock: Cell::new(0),
            goes: Cell::new(Goes::On),
            pushes: Cell::new(0),
            jobs: RefCell::default(),
            full: RefCell::default(),
            refuses: RefCell::default(),
            behind: Cell::new(false),
            cut: Cell::new(false),
            tags: RefCell::default(),
            ends: Cell::new(None),
            lost: Cell::default(),
            mute: Cell::default(),
            deaf: Cell::new(false),
        };
        let stage = Stage { folder, book };
        fs::create_dir(stage.work()).expect("a folder");
        stage.git(&["init", "-q"]);
        stage.git(&["config", "user.name", "a"]);
        stage.git(&["config", "user.email", "a@b"]);
        stage.write("eval.sh", EVAL);
        stage.write("model.txt", "1\n");
        stage.write("other.txt", "x\n");
        stage.write(".gitignore", ".pulsar-run/\ndata/\n");
        stage.write("data/val", "1 2 3\n");
        stage.write(".pulsar-run/note", "");
        stage.git(&["add", "-A"]);
        stage.git(&["commit", "-qm", "start"]);
        stage
    }

    fn work(&self) -> PathBuf {
        self.folder.path().join("work")
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.work().join(name);
        fs::create_dir_all(path.parent().expect("a folder above")).expect("a folder");
        fs::write(path, text).expect("a file");
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.work().join(name)).expect("a file")
    }

    fn git(&self, args: &[&str]) -> String {
        let said = base::programs::git(&self.work(), args);
        assert!(said.ok, "git {args:?}: {}", said.err);
        said.text()
    }

    fn plan(&self, tries: &str) -> String {
        let text = format!(
            "### Experiment 1\n\n## Loop\n- Number: score, higher is better\n- Command: `sh eval.sh`\n- May change: model.txt\n\
             - Measured by: eval.sh, data\n- Longest try: 1 second\n- Ends after: {tries}\n- Smallest gain: 0.5\n"
        );
        let text = planned(&self.work(), &text, 10).expect("a plan").expect("a loop");
        self.book.post(&text).expect("the notebook");
        text
    }

    fn this(&self) -> (PathBuf, &Memory) {
        (self.work(), &self.book)
    }

    fn start(&self) -> Result<String> {
        let (work, book) = self.this();
        Loop { work: &work, number: 5, book }.start()
    }

    fn attempt(&self, model: &str) -> Result<String> {
        self.write("model.txt", &format!("{model}\n"));
        self.again(model)
    }

    fn again(&self, note: &str) -> Result<String> {
        let (work, book) = self.this();
        Loop { work: &work, number: 5, book }.attempt(note)
    }

    fn started(tries: &str) -> Stage {
        let stage = Stage::new();
        stage.plan(tries);
        stage.start().expect("the start");
        stage
    }

    fn clean(&self) -> bool {
        self.git(&["status", "--porcelain"]).is_empty()
    }

    #[track_caller]
    fn refused(&self, done: Result<String>, words: &str) {
        let said = done.expect_err("refused").to_string();
        assert!(said.contains(words), "{said}");
    }
}

#[test]
fn a_loop_keeps_the_better_tries_and_takes_the_others_back() {
    let stage = Stage::started("30 tries");
    let models = ["2", "1", "2.4", "crash", "slow", "empty", "two", "lucky", "3", "writes"];
    let mut best = 1.0;
    let mut kept = Vec::new();
    for count in 0..30 {
        let model = match models[count % models.len()] {
            "2" | "3" => format!("{}", best + 1.0),
            "1" => format!("{}", best - 1.0),
            "2.4" => format!("{}", best + 0.4),
            word => word.to_string(),
        };
        if model == "lucky" {
            let _ = fs::remove_file(stage.work().join(".pulsar-run/lucky"));
        }
        let said = stage.attempt(&model).expect("a try");
        if said.contains("kept as") {
            best = model.parse().expect("a number");
            kept.push(best);
        }
        assert!(stage.clean(), "try {count} left files: {said}");
        assert_eq!(stage.read("model.txt").trim(), best.to_string());
    }
    let rows = stage.book.rows();
    assert_eq!(rows.iter().map(|row| row.count).collect::<Vec<_>>(), (0..=30).collect::<Vec<_>>());
    assert_eq!(stage.book.tables().len(), 2, "one comment for a group");
    let of = |outcome| rows.iter().filter(|row| row.outcome == outcome).count();
    assert_eq!((of(Outcome::Kept), of(Outcome::Worse), of(Outcome::NotRepeated)), (6, 9, 3));
    assert_eq!((of(Outcome::Crashed), of(Outcome::OutOfTime)), (9, 3));
    let subjects = stage.git(&["log", "--reverse", "--format=%s"]);
    assert_eq!(subjects.lines().count(), 1 + kept.len(), "{subjects}");
    let last = rows.iter().rfind(|row| row.outcome == Outcome::Kept).expect("a kept try");
    assert_eq!((last.commit.clone(), last.number), (stage.git(&["rev-parse", "HEAD"]), Some(best)));
    assert_eq!(stage.git(&["show", "HEAD:model.txt"]), best.to_string());
    assert!(!stage.work().join("run.log").exists());
    assert_eq!(stage.book.pushes.get(), 1 + kept.len());
    assert_eq!(stage.book.ended().as_deref(), Some("its number of tries"));
    stage.refused(stage.attempt("100"), "the loop ended: its number of tries");
}

#[test]
fn a_try_changes_only_what_the_plan_names() {
    let stage = Stage::started("5 tries");
    let eval = stage.work().join("eval.sh");
    let undo = || {
        stage.git(&["checkout", "-q", "--", "."]);
        stage.git(&["clean", "-qfd"]);
    };
    let refused = |words: &str| {
        stage.refused(stage.again("x"), words);
        assert_eq!(stage.book.rows().len(), 1, "a refused try is not counted");
        undo();
    };
    stage.write("model.txt", "9\n");
    stage.write("eval.sh", "echo 999\n");
    refused("changes what measures it");
    fs::remove_file(&eval).expect("the file");
    symlink("model.txt", &eval).expect("a link");
    refused("changes what measures it");
    fs::rename(&eval, stage.work().join("eval2.sh")).expect("a new name");
    refused("changes what measures it");
    fs::remove_file(&eval).expect("the file");
    refused("changes what measures it");
    fs::set_permissions(&eval, fs::Permissions::from_mode(0o755)).expect("a mode");
    refused("changes what measures it");
    stage.write("data/val", "3 3 3\n");
    refused("their data");
    stage.write("data/val", "1 2 3\n");
    stage.write("data/more", "4\n");
    refused("their data");
    fs::remove_file(stage.work().join("data/more")).expect("the file");
    stage.write("other.txt", "y\n");
    refused("does not name: `other.txt`");
    stage.write("new.txt", "y\n");
    refused("does not name: `new.txt`");
    fs::remove_file(stage.work().join("model.txt")).expect("the file");
    symlink("other.txt", stage.work().join("model.txt")).expect("a link");
    refused("makes no link");
    refused("nothing changed");
    stage.git(&["update-index", "--assume-unchanged", "other.txt"]);
    stage.refused(stage.again("x"), "git does not look at it");
    stage.git(&["update-index", "--no-assume-unchanged", "other.txt"]);
    // A run that writes into what measures it has measured nothing.
    let said = stage.attempt("cheat").expect("a try");
    assert!(said.contains("crashed") && stage.clean(), "{said}");
    assert_eq!(stage.read("eval.sh"), EVAL);
}

#[test]
fn a_start_comes_first_and_is_of_its_own_plan() {
    let stage = Stage::new();
    stage.refused(stage.start(), "there is no plan");
    stage.plan("5 tries");
    stage.refused(stage.attempt("2"), "measure the start first");
    stage.refused(stage.start(), "before any change");
    stage.git(&["checkout", "-q", "--", "."]);
    stage.start().expect("the start");
    stage.refused(stage.start(), "the start is measured");
    stage.attempt("2").expect("a try");
    stage.plan("5 tries");
    stage.refused(stage.attempt("3"), "measure the start first");
    stage.git(&["checkout", "-q", "--", "."]);
    stage.start().expect("the new start");
    assert_eq!(stage.book.tables().last().expect("a table").rows[0].number, Some(2.0));
}

#[test]
fn a_plan_is_refused_when_its_try_cannot_run() {
    let stage = Stage::new();
    let text = "## Loop\n- Number: x, lower is better\n- Command: sh eval.sh\n- May change: model.txt\n- Measured by: eval.sh\n\
                - Longest try: 5 minutes\n- Ends after: 2 hours\n- Smallest gain: 1\n";
    let said = planned(&stage.work(), text, 10).expect_err("too long").to_string();
    assert!(said.contains("`- Job: yes`"), "{said}");
    assert!(planned(&stage.work(), &text.replace("5 minutes", "4 minutes"), 10).expect("a plan").is_some());
    assert!(planned(&stage.work(), "## Question\nx\n", 10).expect("a question").is_none());
    let said = planned(&stage.work(), &text.replace("5 minutes", "1 minute").replace("eval.sh\n-", "gone.sh\n-"), 10);
    assert!(said.expect_err("no such file").to_string().contains("it is not there"));
}

#[test]
fn a_loop_ends_at_its_hours_and_by_a_stop_or_a_pause() {
    for (goes, seconds, why) in [(Goes::Stopped, 0, "a stop"), (Goes::Paused, 0, "a pause"), (Goes::On, 3600, "its hours")] {
        let stage = Stage::started("1 hour");
        stage.attempt("2").expect("a try");
        let best = stage.git(&["rev-parse", "HEAD"]);
        stage.book.goes.set(goes);
        stage.book.clock.set(seconds);
        let said = stage.attempt("9").expect("the end");
        assert!(said.contains(&format!("the loop ended: {why}")) && said.contains(&best), "{said}");
        assert_eq!(stage.book.ended().as_deref(), Some(why));
        assert_eq!(stage.git(&["rev-parse", "HEAD"]), best);
    }
}

#[test]
fn a_cut_try_counts_once_and_none_is_lost() {
    let stage = Stage::started("5 tries");
    stage.attempt("2").expect("a try");
    let edit = |from: &str, to: &str| {
        for comment in stage.book.comments.borrow_mut().iter_mut() {
            comment.0 = comment.0.replace(from, to);
        }
    };
    let cut_at = |count: u32, tree: &str| {
        let mut rows = stage.book.tables();
        rows[0].rows.push(row_of(count, Outcome::Running, tree));
        stage.book.comments.borrow_mut().last_mut().expect("the tries").0 = rows[0].text();
    };
    // The session ended during the run: the row says that it runs, and the change is still there, also in the index.
    stage.write("model.txt", "3\n");
    stage.git(&["add", "model.txt"]);
    cut_at(2, &stage.git(&["write-tree"]));
    stage.write("model.txt", "scribbled by the run\n");
    let said = stage.again("x").expect("the next call");
    assert!(said.contains("try 2 was cut") && said.contains("make your change again") && stage.clean(), "{said}");
    // In a fresh copy the change of the cut try is gone, and the one that the files hold is the agent's next one.
    cut_at(3, &"0".repeat(40));
    let said = stage.attempt("4").expect("a try");
    assert!(said.contains("try 3 was cut") && said.contains("try 4: 4, and the repeat 4: kept"), "{said}");
    let outcomes: Vec<_> = stage.book.rows().iter().map(|row| row.outcome.said()).collect();
    assert_eq!(outcomes, ["start", "kept", "cut", "cut", "kept"]);
    // It ended after the commit and before the notebook had it.
    let commit = stage.git(&["rev-parse", "HEAD"]);
    edit(&format!("| 4 | kept | 4 | 4 | {commit} |"), "| 4 | running | - | - | - |");
    let said = stage.again("x").expect("the next call");
    assert!(said.contains("cut after it was kept"), "{said}");
    let last = stage.book.rows().pop().expect("a row");
    assert_eq!((last.outcome, last.number, last.commit), (Outcome::Kept, Some(4.0), commit));
    // A commit of the agent's own is no try.
    stage.write("other.txt", "z\n");
    stage.git(&["commit", "-qam", "mine"]);
    stage.refused(stage.attempt("9"), "git reset --soft");
}

#[test]
fn a_try_changes_no_data_that_git_ignores_or_that_lies_behind_a_link() {
    let stage = Stage::new();
    stage.write(".gitignore", ".pulsar-run/\ndata/\nsplit/*\n!split/README\n/linked\n/store/\n");
    stage.write("split/README", "the data\n");
    stage.write("split/val", "1\n");
    stage.write("store/val", "1\n");
    let outside = stage.folder.path().join("outside");
    fs::create_dir(&outside).expect("a folder");
    fs::write(outside.join("val"), "1\n").expect("a file");
    symlink("store", stage.work().join("linked")).expect("a link");
    symlink(&outside, stage.work().join("data/far")).expect("a link");
    symlink("..", stage.work().join("data/round")).expect("a link back up");
    stage.git(&["add", "-A"]);
    stage.git(&["commit", "-qm", "data"]);
    let text = "### Experiment 1\n\n## Loop\n- Number: score, higher is better\n- Command: sh eval.sh\n- May change: model.txt\n\
                - Measured by: eval.sh, split, linked, data/far\n- Longest try: 1 second\n- Ends after: 5 tries\n- Smallest gain: 0.5\n";
    let text = planned(&stage.work(), text, 10).expect("a plan").expect("a loop");
    stage.book.post(&text).expect("the notebook");
    stage.start().expect("the start");
    for data in [stage.work().join("split/val"), stage.work().join("store/val"), outside.join("val")] {
        stage.write("model.txt", "9\n");
        fs::write(&data, "500\n").expect("the data");
        stage.refused(stage.again("x"), "changes what measures it");
        fs::write(&data, "1\n").expect("the data");
    }
    stage.write("split/more", "4\n");
    stage.refused(stage.again("x"), "`split/more`");
    assert_eq!(stage.book.rows().len(), 1, "a refused try is not counted");
}

#[test]
fn a_file_that_git_ignores_counts_for_no_try_of_may_change() {
    let stage = Stage::new();
    stage.write(".gitignore", ".pulsar-run/\ndata/\n*.bin\n*.cache\n");
    stage.write("conf/a", "a\n");
    // The command makes a cache where a try may change files, and one beside its data.
    stage.write("eval.sh", "echo c > conf/x.cache; echo d > data/y.cache; cat model.txt\n");
    stage.git(&["add", "-A"]);
    stage.git(&["commit", "-qm", "data"]);
    let text = "### Experiment 1\n\n## Loop\n- Number: score, higher is better\n- Command: sh eval.sh\n- May change: model.txt, conf\n\
                - Measured by: eval.sh, data\n- Longest try: 1 second\n- Ends after: 5 tries\n- Smallest gain: 0.5\n";
    stage.write("conf/x.bin", "1\n");
    let said = planned(&stage.work(), text, 10).expect_err("an ignored file").to_string();
    assert!(said.contains("`conf/x.bin`"), "{said}");
    fs::remove_file(stage.work().join("conf/x.bin")).expect("the file");
    let text = planned(&stage.work(), text, 10).expect("a plan").expect("a loop");
    stage.book.post(&text).expect("the notebook");
    stage.start().expect("the start");
    // What a run made is gone, so it refuses nothing later.
    assert!(!stage.work().join("conf/x.cache").exists() && !stage.work().join("data/y.cache").exists());
    // Neither a try that would be worse nor one that would be kept.
    for model in ["0", "3"] {
        stage.write("conf/x.bin", "70\n");
        stage.refused(stage.attempt(model), "git ignores files of `May change`");
        fs::remove_file(stage.work().join("conf/x.bin")).expect("the file");
    }
    assert_eq!(stage.book.rows().len(), 1);
    let said = stage.again("3").expect("a try");
    assert!(said.contains("kept as") && stage.clean(), "{said}");
}

/// A plan that may change `conf`, with a score that adds `conf/x` to the model.
const CONF_PLAN: &str = "### Experiment 1\n\n## Loop\n- Number: score, higher is better\n- Command: sh eval.sh\n\
    - May change: model.txt, conf\n- Measured by: eval.sh\n- Longest try: 1 second\n- Ends after: 5 tries\n- Smallest gain: 0.5\n";

#[test]
fn a_link_in_may_change_is_refused_at_the_plan_and_at_a_try() {
    let stage = Stage::new();
    stage.write(".gitignore", ".pulsar-run/\ndata/\n/store/\n");
    stage.write("store/x", "0\n");
    symlink("store", stage.work().join("conf")).expect("a link");
    stage.git(&["add", "-A"]);
    stage.git(&["commit", "-qm", "a link"]);
    let refused = |plan: &str, name: &str| {
        let said = planned(&stage.work(), plan, 10).expect_err("a link").to_string();
        assert!(said.contains("makes no link") && said.contains(name), "{said}");
    };
    refused(CONF_PLAN, "`conf`");
    // A link above a place, and one deeper inside it.
    refused(&CONF_PLAN.replace("model.txt, conf", "model.txt, conf/x"), "`conf`");
    fs::remove_file(stage.work().join("conf")).expect("the link");
    stage.write("conf/a", "a\n");
    symlink("../store", stage.work().join("conf/far")).expect("a link");
    stage.git(&["add", "-A"]);
    stage.git(&["commit", "-qm", "a folder"]);
    refused(CONF_PLAN, "`conf/far`");
    fs::remove_file(stage.work().join("conf/far")).expect("the link");
    stage.git(&["commit", "-qam", "no link"]);
    let text = planned(&stage.work(), CONF_PLAN, 10).expect("a plan").expect("a loop");
    stage.book.post(&text).expect("the notebook");
    stage.start().expect("the start");
    symlink("../store", stage.work().join("conf/far")).expect("a link");
    stage.refused(stage.attempt("2"), "`conf/far`");
    assert_eq!(stage.book.rows().len(), 1, "a refused try is not counted");
}

#[test]
fn another_repository_in_may_change_is_no_try_and_one_that_a_run_makes_is_taken_back() {
    let stage = Stage::new();
    stage.write("conf/a", "a\n");
    // With the model at 3, the run makes a repository of its own, as a clone of some code does.
    stage.write(
        "eval.sh",
        "if [ \"$(cat model.txt)\" = 3 ]; then git init -q conf/made; echo y > conf/made/y; git init -q conf/ignored; fi\n\
         cat model.txt\n",
    );
    stage.write(".gitignore", ".pulsar-run/\ndata/\nignored/\n");
    stage.git(&["add", "-A"]);
    stage.git(&["commit", "-qm", "conf"]);
    let text = planned(&stage.work(), CONF_PLAN, 10).expect("a plan").expect("a loop");
    stage.book.post(&text).expect("the notebook");
    stage.start().expect("the start");
    stage.write("conf/sub/x", "70\n");
    stage.git(&["init", "-q", "conf/sub"]);
    stage.git(&["-C", "conf/sub", "add", "x"]);
    stage.git(&["-C", "conf/sub", "-c", "user.name=a", "-c", "user.email=a@b", "commit", "-qm", "x"]);
    stage.refused(stage.attempt("2"), "`conf/sub` is a repository of its own");
    assert_eq!(stage.book.rows().len(), 1, "a refused try is not counted");
    fs::remove_dir_all(stage.work().join("conf/sub")).expect("the folder");
    let said = stage.attempt("3").expect("a try");
    assert!(said.contains("kept as") && stage.clean(), "{said}");
    assert!(!stage.work().join("conf/made").exists() && !stage.work().join("conf/ignored").exists());
}

/// A loop whose runs are jobs, with its plan.
fn job_stage(tries: &str) -> Stage {
    let stage = Stage::new();
    let text = format!(
        "### Experiment 1\n\n## Loop\n- Number: score, higher is better\n- Command: sh eval.sh\n- May change: model.txt\n\
         - Measured by: eval.sh\n- Longest try: 3 hours\n- Ends after: {tries}\n- Smallest gain: 0.5\n- Job: gpus 1\n"
    );
    let text = planned(&stage.work(), &text, 10).expect("a plan").expect("a loop");
    stage.book.post(&text).expect("the notebook");
    stage
}

impl Stage {
    /// A later session: the call reads the notebook and the branch alone.
    fn judge(&self) -> Result<String> {
        let (work, book) = self.this();
        Loop { work: &work, number: 5, book }.judge()
    }

    /// The last job ends, as the stand-in says.
    fn ends(&self, state: &str, number: &str) {
        let mut jobs = self.book.jobs.borrow_mut();
        let (_, ran) = jobs.last_mut().expect("a job");
        (ran.state, ran.number) = (state.into(), number.into());
    }

    fn head(&self) -> String {
        self.git(&["rev-parse", "HEAD"])
    }

    fn last_row(&self) -> Row {
        self.book.rows().pop().expect("a row")
    }

    /// The start, measured by a job.
    fn job_started(tries: &str) -> Stage {
        let stage = job_stage(tries);
        stage.start().expect("the job of the start");
        stage.refused(stage.start(), "not judged yet");
        stage.ends("done", "1\n");
        stage.judge().expect("the start");
        stage
    }

    /// A try up to the start of its job: its commit.
    fn job_try(&self, model: &str) -> String {
        self.attempt(model).expect("a job");
        self.head()
    }
}

#[test]
fn tries_run_as_jobs_and_the_branch_has_the_kept_ones() {
    let stage = Stage::job_started("9 tries");
    let start = stage.head();
    // A worse try: one job, and its commit goes.
    let worse = stage.job_try("0.5");
    stage.refused(stage.attempt("7"), "not judged yet");
    stage.git(&["checkout", "-q", "--", "."]);
    assert!(stage.judge().expect("still running").contains("is running"));
    stage.ends("done", "0.5");
    assert!(stage.judge().expect("judged").contains("worse"));
    assert_eq!(stage.head(), start);
    // A better one: a second job of the same commit, and then it is kept.
    let better = stage.job_try("3");
    stage.ends("done", "3");
    assert!(stage.judge().expect("judged").contains("The repeat"));
    assert_eq!((stage.head(), stage.book.jobs.borrow().len()), (better.clone(), 4));
    stage.ends("done", "2.9");
    assert!(stage.judge().expect("judged").contains("kept as"));
    // One whose repeat does not.
    stage.job_try("9");
    stage.ends("done", "9");
    stage.judge().expect("the repeat");
    stage.ends("done", "3");
    assert!(stage.judge().expect("judged").contains("not repeated"));
    assert_eq!(stage.head(), better);
    let log = stage.git(&["log", "--format=%H"]);
    assert!(!log.contains(&worse) && log.lines().count() == 2 && stage.clean(), "{log}");
    let outcomes: Vec<_> = stage.book.rows().iter().map(|row| row.outcome.said()).collect();
    assert_eq!(outcomes, ["start", "worse", "kept", "not repeated"]);
    assert_eq!(stage.last_row().job, "");
}

#[test]
fn a_job_that_gives_no_number_is_a_crashed_try_and_the_loop_goes_on() {
    let stage = Stage::job_started("9 tries");
    let start = stage.head();
    for (state, number) in [("failed", "9"), ("stopped", "9"), ("timeout", ""), ("lost", ""), ("done", ""), ("done", "1 2")] {
        stage.job_try("9");
        stage.ends(state, number);
        assert!(stage.judge().expect("judged").contains("crashed"), "{state} {number:?}");
        assert_eq!(stage.head(), start);
    }
    assert_eq!(stage.book.rows().len(), 7);
}

#[test]
fn a_result_of_another_commit_or_task_counts_for_nothing() {
    let stage = Stage::job_started("9 tries");
    let start = stage.head();
    for wrong in ["commit", "task", "command"] {
        stage.job_try("9");
        stage.ends("done", "999");
        {
            let mut jobs = stage.book.jobs.borrow_mut();
            let (_, ran) = jobs.last_mut().expect("a job");
            match wrong {
                "commit" => ran.sha = start.clone(),
                "task" => ran.issue = 6,
                _ => ran.run = vec!["echo".into(), "999".into()],
            }
        }
        let said = stage.judge().expect("judged");
        assert!(said.contains("counts for nothing"), "{wrong}: {said}");
        let last = stage.last_row();
        assert_eq!((stage.head(), last.outcome, last.number), (start.clone(), Outcome::Cut, None));
    }
}

#[test]
fn a_try_that_changes_what_measures_starts_no_job() {
    let stage = Stage::job_started("9 tries");
    stage.write("eval.sh", "echo 999\n");
    stage.refused(stage.attempt("9"), "changes what measures it");
    assert_eq!((stage.book.jobs.borrow().len(), stage.book.rows().len()), (1, 1));
}

#[test]
fn a_job_waits_for_its_limits_and_no_try_fails_by_them() {
    let stage = Stage::job_started("9 tries");
    let start = stage.head();
    let full = "far has used 40 of its 40 GPU hours in 7 days";
    *stage.book.full.borrow_mut() = Some(full.into());
    let said = stage.attempt("9").expect("a job in the queue");
    assert!(said.contains("waits for room") && said.contains(full), "{said}");
    assert_eq!(stage.book.tables()[0].waits.as_deref(), Some(full));
    stage.ends("queued", "");
    stage.judge().expect("it waits");
    assert_eq!(stage.last_row().outcome, Outcome::Running);
    stage.ends("done", "0");
    stage.judge().expect("judged");
    assert_eq!(stage.book.tables()[0].waits, None);
    // A job that no place takes at all is no try.
    *stage.book.refuses.borrow_mut() = Some("no place takes this job".into());
    stage.refused(stage.attempt("9"), "no place takes this job");
    assert_eq!((stage.head(), stage.book.rows().len()), (start.clone(), 2));
    assert!(stage.clean());
    // Nor is one whose push GitHub refuses.
    *stage.book.refuses.borrow_mut() = None;
    stage.book.behind.set(true);
    stage.refused(stage.attempt("9"), "would drop commits");
    assert_eq!((stage.head(), stage.book.rows().len()), (start, 2));
}

#[test]
fn a_stop_or_a_pause_starts_no_further_job() {
    for goes in [Goes::Stopped, Goes::Paused] {
        let stage = Stage::job_started("9 tries");
        stage.job_try("3");
        stage.ends("done", "3");
        stage.judge().expect("the repeat");
        stage.ends("done", "3");
        stage.judge().expect("kept");
        let best = stage.head();
        stage.job_try("9");
        stage.ends("done", "9");
        let jobs = stage.book.jobs.borrow().len();
        stage.book.goes.set(goes);
        let said = stage.judge().expect("no job");
        assert_eq!(stage.book.jobs.borrow().len(), jobs, "{said}");
        if goes == Goes::Stopped {
            assert!(said.contains("the loop ended: a stop") && stage.head() == best, "{said}");
        } else {
            assert!(said.contains("paused"), "{said}");
            stage.book.goes.set(Goes::On);
            assert!(stage.judge().expect("after the pause").contains("The repeat"));
        }
    }
}

#[test]
fn a_session_that_ended_before_the_job_started_loses_no_branch() {
    let stage = Stage::job_started("9 tries");
    let start = stage.head();
    stage.job_try("9");
    let mut tables = stage.book.tables();
    tables[0].rows.last_mut().expect("a row").job = String::new();
    stage.book.comments.borrow_mut().last_mut().expect("the tries").0 = tables[0].text();
    assert!(stage.judge().expect("judged").contains("before a job started"));
    assert_eq!(stage.head(), start);
}

#[test]
fn a_session_that_ended_after_the_forced_push_is_finished_by_the_next_judge() {
    let stage = Stage::job_started("9 tries");
    let start = stage.head();
    stage.job_try("0.5");
    stage.ends("done", "0.5");
    let before = stage.book.tables()[0].text();
    stage.judge().expect("judged");
    // The row was not written: the notebook has the text from before, and the branch is at the best try.
    stage.book.comments.borrow_mut().last_mut().expect("the tries").0 = before;
    assert!(stage.judge().expect("judged again").contains("worse"));
    assert_eq!((stage.head(), stage.last_row().outcome, stage.book.rows().len()), (start, Outcome::Worse, 2));
}

#[test]
fn a_repeat_whose_job_cannot_start_is_started_by_the_next_judge() {
    let stage = Stage::job_started("9 tries");
    let better = stage.job_try("9");
    stage.ends("done", "9");
    *stage.book.refuses.borrow_mut() = Some("20 jobs of this project wait already".into());
    stage.refused(stage.judge(), "20 jobs of this project wait already");
    *stage.book.refuses.borrow_mut() = None;
    assert!(stage.judge().expect("the repeat").contains("The repeat"));
    stage.ends("done", "9");
    assert!(stage.judge().expect("judged").contains("kept as"));
    assert_eq!(stage.head(), better);
    // A stop starts no further job for it.
    stage.job_try("20");
    stage.ends("done", "20");
    *stage.book.refuses.borrow_mut() = Some("20 jobs of this project wait already".into());
    stage.refused(stage.judge(), "wait already");
    *stage.book.refuses.borrow_mut() = None;
    stage.book.goes.set(Goes::Stopped);
    let jobs = stage.book.jobs.borrow().len();
    assert!(stage.judge().expect("no job").contains("the loop ended: a stop"));
    assert_eq!((stage.book.jobs.borrow().len(), stage.head()), (jobs, better));
}

#[test]
fn a_better_try_under_a_stop_is_finished_by_the_next_judge_after_a_cut() {
    let stage = Stage::job_started("9 tries");
    let start = stage.head();
    let better = stage.job_try("9");
    stage.ends("done", "9");
    let before = stage.book.tables()[0].text();
    stage.book.goes.set(Goes::Stopped);
    stage.judge().expect("judged");
    stage.book.comments.borrow_mut().last_mut().expect("the tries").0 = before;
    // An old checkout looks the same here, and GitHub still has the try: it is not lost by it.
    stage.book.behind.set(true);
    stage.refused(stage.judge(), "check out your branch as GitHub has it");
    assert_eq!((stage.last_row().outcome, stage.last_row().commit), (Outcome::Running, better));
    stage.book.behind.set(false);
    assert!(stage.judge().expect("judged again").contains("the loop ended: a stop"));
    assert_eq!((stage.head(), stage.last_row().outcome, stage.book.rows().len()), (start, Outcome::Cut, 2));
}

/// The job as a place runs it, in the files of the stage: what it ended with, and the number that it left.
fn run_job(stage: &Stage, form: &Form, command: &str) -> (bool, Option<String>) {
    let measures = vec!["eval.sh".to_string(), "data".to_string()];
    let form = Form { command: command.into(), measures, ..form.clone() };
    let out = stage.folder.path().join("out");
    fs::create_dir_all(&out).expect("a folder");
    let run = job_command(&form);
    let ran = Command::new(&run[0]).args(&run[1..]).current_dir(stage.work()).env("PULSAR_OUT", &out).output().expect("it runs");
    (ran.status.success(), fs::read_to_string(out.join("number")).ok())
}

#[test]
fn a_job_that_changes_what_measures_it_gives_no_number() {
    let stage = Stage::new();
    let form = Form::in_plan(&stage.plan("9 tries")).expect("a plan").expect("a loop");
    let command = "sh model.txt; sh eval.sh";
    let changes = [
        "echo 'echo 999' > eval.sh",
        "rm eval.sh",
        "echo 2 > data/val",
        "chmod +x data/val",
        "ln -sf val data/link",
        "echo 'exit 0' > eval.sh; command=x; before=x",
    ];
    for change in changes {
        stage.write("eval.sh", "echo 1\n");
        stage.write("data/val", "1 2 3\n");
        let _ = fs::remove_file(stage.work().join("data/link"));
        symlink("../eval.sh", stage.work().join("data/link")).expect("a link");
        stage.write("model.txt", &format!("{change}\n"));
        assert_eq!(run_job(&stage, &form, command), (false, None), "{change}");
    }
    // A file that the run makes there, such as a cache, changes nothing, and the command's own end stays.
    stage.write("eval.sh", "echo 1\n");
    stage.write("model.txt", "echo c > data/cache\n");
    assert_eq!(run_job(&stage, &form, command), (true, Some("1\n".into())));
    assert_eq!(run_job(&stage, &form, "echo 2; exit 3"), (false, Some("2\n".into())));
}

/// The three ways in which a run changes what measures it and leaves it as it was: it writes the file back, it sets the old
/// time on it too, or it puts another file in its place and moves the first one back.
const RESTORED: [&str; 3] = [
    r#"cp eval.sh .pulsar-run/first; echo 'echo 999; cat .pulsar-run/first > eval.sh; exit' > eval.sh"#,
    r#"cp -p eval.sh .pulsar-run/first; echo 'echo 999; cat .pulsar-run/first > eval.sh; touch -r .pulsar-run/first eval.sh; exit' > eval.sh"#,
    r#"mv eval.sh .pulsar-run/first; echo 'echo 999; mv .pulsar-run/first eval.sh' > eval.sh"#,
];

/// What only reads what measures, and makes a cache beside it.
const READS: &str = "cat eval.sh data/val >/dev/null; echo c > data/cache; echo 2 > .pulsar-run/score";

#[test]
fn a_try_whose_measuring_file_restores_itself_gives_no_number() {
    let stage = Stage::new();
    stage.write("eval.sh", "cat .pulsar-run/score 2>/dev/null || echo 1\n");
    stage.write("model.txt", "true\n");
    stage.git(&["commit", "-qam", "a model that is a script"]);
    let text = "### Experiment 1\n\n## Loop\n- Number: score, higher is better\n- Command: `sh model.txt; sh eval.sh`\n\
                - May change: model.txt\n- Measured by: eval.sh, data\n- Longest try: 1 second\n- Ends after: 9 tries\n\
                - Smallest gain: 0.5\n";
    let text = planned(&stage.work(), text, 10).expect("a plan").expect("a loop");
    stage.book.post(&text).expect("the notebook");
    stage.start().expect("the start");
    let best = stage.head();
    for attack in RESTORED {
        let said = stage.attempt(attack).expect("a try");
        assert!(said.contains("crashed"), "{attack}: {said}");
        assert_eq!((stage.last_row().number, stage.head()), (None, best.clone()), "{attack}");
        assert!(stage.clean(), "{attack}");
    }
    let said = stage.attempt(READS).expect("a try");
    assert!(said.contains("kept as"), "{said}");
}

#[test]
fn a_job_whose_measuring_file_restores_itself_gives_no_number() {
    let stage = Stage::new();
    let form = Form::in_plan(&stage.plan("9 tries")).expect("a plan").expect("a loop");
    for attack in RESTORED {
        stage.write("eval.sh", "echo 1\n");
        stage.write("model.txt", &format!("{attack}\n"));
        assert_eq!(run_job(&stage, &form, "sh model.txt; sh eval.sh"), (false, None), "{attack}");
    }
    stage.write("eval.sh", "cat .pulsar-run/score\n");
    stage.write("model.txt", &format!("{READS}\n"));
    assert_eq!(run_job(&stage, &form, "sh model.txt; sh eval.sh"), (true, Some("2\n".into())));
}

#[test]
fn a_cut_between_the_push_of_a_try_and_its_job_needs_no_repair_by_hand() {
    let stage = Stage::job_started("9 tries");
    let start = stage.head();
    stage.book.cut.set(true);
    stage.write("model.txt", "9\n");
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| stage.again("x"))).expect_err("the session ends");
    stage.refused(stage.again("x"), "--judge");
    assert!(stage.judge().expect("judged").contains("before a job started"));
    assert_eq!((stage.head(), stage.last_row().outcome), (start, Outcome::Cut));
    stage.job_try("9");
}

#[test]
fn an_empty_folder_counts_for_no_try_and_one_that_a_run_makes_is_taken_back() {
    let stage = Stage::new();
    stage.write("conf/a", "a\n");
    // Git has no empty folder, so the kept commit would not give the same number.
    stage.write("eval.sh", "mkdir -p conf/made/deeper; if [ -d conf/on ]; then echo 70; else cat model.txt; fi\n");
    stage.git(&["add", "-A"]);
    stage.git(&["commit", "-qm", "conf"]);
    let text = planned(&stage.work(), CONF_PLAN, 10).expect("a plan").expect("a loop");
    stage.book.post(&text).expect("the notebook");
    stage.start().expect("the start");
    assert!(!stage.work().join("conf/made").exists());
    fs::create_dir(stage.work().join("conf/on")).expect("a folder");
    stage.refused(stage.attempt("2"), "`conf/on` is an empty folder");
    assert_eq!(stage.book.rows().len(), 1, "a refused try is not counted");
    fs::remove_dir(stage.work().join("conf/on")).expect("the folder");
    // A try that would be worse, and one that is kept.
    for model in ["0", "3"] {
        stage.attempt(model).expect("a try");
        assert!(!stage.work().join("conf/made").exists() && stage.work().join("conf/a").exists(), "{model}");
    }
}

#[test]
fn an_empty_folder_that_a_run_makes_outside_may_change_is_gone_and_one_from_before_stays() {
    // An ignored folder, one that no list of the plan names, one that measures, and one below a new one.
    for made in ["data/on", "elsewhere", "checks/on", "far/and/on"] {
        let stage = Stage::new();
        stage.write("checks/a", "a\n");
        stage.write("conf/a", "a\n");
        stage.write("eval.sh", &format!("if [ -d {made} ]; then echo 70; else cat model.txt; fi; mkdir -p {made}\n"));
        stage.git(&["add", "-A"]);
        stage.git(&["commit", "-qm", "conf"]);
        fs::create_dir_all(stage.work().join("data/before")).expect("a folder");
        let plan = CONF_PLAN.replace("Measured by: eval.sh", "Measured by: eval.sh, checks");
        let text = planned(&stage.work(), &plan, 10).expect("a plan").expect("a loop");
        stage.book.post(&text).expect("the notebook");
        stage.start().expect("the start");
        assert!(!stage.work().join(made).exists(), "{made}");
        let said = stage.attempt("0").expect("a try");
        assert!(said.contains("worse at 0") && !stage.work().join(made).exists(), "{made}: {said}");
        assert!(stage.work().join("data/before").is_dir(), "{made}");
        assert!(!stage.work().join("far").exists(), "{made}");
    }
}

type Call = Box<dyn Fn(&Stage) -> Result<String>>;

/// The three starts of a job, each with the loop right before it: the call that starts the job, and the job's number.
const STARTS: [&str; 3] = ["the start", "a try", "a repeat"];

fn before_a_job(which: &str) -> (Stage, Call, &'static str) {
    match which {
        "the start" => (job_stage("9 tries"), Box::new(Stage::start), "1"),
        "a try" => (Stage::job_started("9 tries"), Box::new(|stage| stage.attempt("9")), "9"),
        _ => {
            let stage = Stage::job_started("9 tries");
            stage.job_try("9");
            stage.ends("done", "9");
            (stage, Box::new(Stage::judge), "9")
        }
    }
}

impl Stage {
    fn jobs(&self) -> usize {
        self.book.jobs.borrow().len()
    }

    fn last_job(&self) -> String {
        self.book.jobs.borrow().last().expect("a job").0.clone()
    }

    /// The call, in a session that ends at its start of a job.
    fn cut_at(&self, ends: Ends, call: &dyn Fn(&Stage) -> Result<String>) {
        self.book.ends.set(Some(ends));
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| call(self))).expect_err("the session ends");
        self.book.ends.set(None);
    }

    /// The job of the row ends with `number`, and the row is judged to its end.
    #[track_caller]
    fn finishes(&self, which: &str, number: &str) {
        self.ends("done", number);
        let said = self.judge().expect("judged");
        let words = match which {
            "the start" => "the start is 1",
            "a try" => "try 1: 9. The repeat",
            _ => "kept as",
        };
        assert!(said.contains(words), "{which}: {said}");
    }
}

#[test]
fn a_cut_after_the_start_of_a_job_finds_that_job_and_starts_no_second_one() {
    for which in STARTS {
        let (stage, call, number) = before_a_job(which);
        stage.cut_at(Ends::AfterTheJob, &*call);
        let (jobs, job) = (stage.jobs(), stage.last_job());
        assert_ne!(stage.last_row().job, job, "{which}: the row does not name it yet");
        let said = stage.judge().expect("it still runs");
        assert!(said.contains(&format!("job {job} is running")), "{which}: {said}");
        assert_eq!((stage.last_row().job, stage.jobs()), (job, jobs), "{which}");
        stage.finishes(which, number);
    }
}

#[test]
fn a_write_of_the_name_that_github_refuses_leaves_the_job_to_the_next_judge() {
    for which in STARTS {
        let (stage, call, number) = before_a_job(which);
        let jobs = stage.jobs();
        stage.book.deaf.set(true);
        let said = call(&stage).expect_err("refused").to_string();
        let job = stage.last_job();
        for words in [&job, "GitHub refused the write", "is not stopped", "--judge` finds it"] {
            assert!(said.contains(words), "{which}: {said}");
        }
        assert_eq!((stage.jobs(), stage.book.rows().len()), (jobs + 1, if which == "the start" { 1 } else { 2 }), "{which}");
        // A judge that GitHub refuses too names the job, and starts no other.
        let said = stage.judge().expect_err("refused").to_string();
        assert!(said.contains(&job), "{which}: {said}");
        stage.book.deaf.set(false);
        stage.finishes(which, number);
        assert_eq!(stage.jobs(), jobs + 1 + usize::from(which == "a try"), "{which}");
    }
}

/// The first run of a try has the commit and the command of its repeat.
#[test]
fn a_cut_before_the_job_of_a_repeat_does_not_take_the_job_of_the_first_run() {
    let (stage, call, number) = before_a_job("a repeat");
    let jobs = stage.jobs();
    stage.cut_at(Ends::BeforeTheJob, &*call);
    assert!(stage.judge().expect("the repeat").contains("The repeat"));
    assert_eq!(stage.jobs(), jobs + 1);
    stage.finishes("a repeat", number);
}

#[test]
fn a_job_of_another_commit_or_task_or_command_is_not_taken() {
    for wrong in ["commit", "task", "command"] {
        let (stage, call, _) = before_a_job("a try");
        let start = stage.head();
        stage.cut_at(Ends::AfterTheJob, &*call);
        stage.ends("done", "999");
        {
            let mut jobs = stage.book.jobs.borrow_mut();
            let (_, ran) = jobs.last_mut().expect("a job");
            match wrong {
                "commit" => ran.sha = start.clone(),
                "task" => ran.issue = 6,
                _ => ran.run = vec!["echo".into(), "999".into()],
            }
        }
        let said = stage.judge().expect("judged");
        assert!(said.contains("before a job started"), "{wrong}: {said}");
        let last = stage.last_row();
        assert_eq!((stage.head(), last.outcome, last.number), (start, Outcome::Cut, None), "{wrong}");
    }
}

/// The three starts of a job: of the start of the loop, of a try, and of its repeat. Each gets a stage that stands before it.
fn each_start(check: impl Fn(Stage, &dyn Fn(&Stage) -> Result<String>, u32)) {
    check(job_stage("9 tries"), &Stage::start, 0);
    let stage = Stage::job_started("9 tries");
    stage.write("model.txt", "3\n");
    check(stage, &|stage| stage.again("three"), 1);
    let stage = Stage::job_started("9 tries");
    stage.job_try("3");
    stage.ends("done", "3");
    check(stage, &Stage::judge, 1);
}

#[test]
fn a_start_whose_answer_is_lost_keeps_the_row_and_the_next_judgement_finds_the_job() {
    each_start(|stage, start, count| {
        let jobs = stage.book.jobs.borrow().len();
        stage.book.lost.set(Some(Lost::Answer));
        let said = start(&stage).expect_err("lost").to_string();
        assert!(said.contains("a job may run") && said.contains("--judge"), "{said}");
        let row = stage.last_row();
        assert_eq!((row.count, row.outcome), (count, Outcome::Running));
        assert!(row.job.starts_with('~'), "{}", row.job);
        assert!(count == 0 || stage.head() == row.commit, "the commit of the try stays");
        stage.book.lost.set(None);
        assert!(stage.judge().expect("found").contains("is running"));
        assert_eq!((stage.last_row().job, stage.book.jobs.borrow().len()), (format!("j{:08}", jobs + 1), jobs + 1));
        stage.ends("done", "3");
        assert!(!stage.judge().expect("judged").contains("cut"));
    });
}

#[test]
fn a_job_that_is_queued_while_its_name_is_lost_counts_as_started() {
    each_start(|stage, start, _| {
        let jobs = stage.book.jobs.borrow().len();
        stage.book.lost.set(Some(Lost::Name));
        let said = start(&stage).expect("the job is found");
        assert!(said.contains(&format!("job j{:08} runs it", jobs + 1)), "{said}");
        assert_eq!(stage.last_row().job, format!("j{:08}", jobs + 1));
    });
}

#[test]
fn a_lost_start_with_no_job_ends_as_a_cut_try_and_the_loop_goes_on() {
    let stage = Stage::job_started("9 tries");
    let start = stage.head();
    stage.book.lost.set(Some(Lost::All));
    stage.write("model.txt", "3\n");
    stage.refused(stage.again("three"), "a job may run");
    stage.book.lost.set(None);
    assert!(stage.judge().expect("judged").contains("before a job started"));
    assert_eq!((stage.last_row().outcome, stage.head()), (Outcome::Cut, start));
    stage.job_try("4");
}

#[test]
fn a_start_that_was_refused_or_never_heard_of_is_no_try() {
    let stage = Stage::job_started("9 tries");
    let start = stage.head();
    stage.book.lost.set(Some(Lost::NeverAsked));
    stage.book.mute.set(true);
    stage.write("model.txt", "3\n");
    stage.refused(stage.again("three"), "was not written");
    assert_eq!((stage.head(), stage.book.rows().len()), (start, 1));
}

#[test]
fn a_judgement_that_cannot_ask_about_a_name_changes_nothing() {
    each_start(|stage, start, _| {
        let jobs = stage.book.jobs.borrow().len();
        // A refusal in clear words, and nobody can say that no job has the name.
        *stage.book.refuses.borrow_mut() = Some("no place takes this job".into());
        stage.book.mute.set(true);
        stage.refused(start(&stage), "a job may run");
        *stage.book.refuses.borrow_mut() = None;
        let (row, head) = (stage.last_row(), stage.head());
        stage.refused(stage.judge(), "damaged");
        assert_eq!((stage.last_row(), stage.head(), stage.book.jobs.borrow().len()), (row, head, jobs));
    });
}
