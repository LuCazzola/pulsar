use std::cell::{Cell, RefCell};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;

use super::*;

/// A notebook in memory, with a clock of its own.
struct Memory {
    comments: RefCell<Vec<(String, Timestamp)>>,
    clock: Cell<i64>,
    goes: Cell<Goes>,
    pushes: Cell<usize>,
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
        self.comments.borrow_mut()[id as usize].0 = text.to_string();
        Ok(Stamp { id, at: Some(self.now()) })
    }

    fn goes(&self) -> Result<Goes> {
        Ok(self.goes.get())
    }

    fn push(&self) -> Result<()> {
        self.pushes.set(self.pushes.get() + 1);
        Ok(())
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
        let book = Memory { comments: RefCell::default(), clock: Cell::new(0), goes: Cell::new(Goes::On), pushes: Cell::new(0) };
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
    assert!(said.contains("cannot be a job yet"), "{said}");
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
