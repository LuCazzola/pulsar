//! What a question is about, which software says and no agent: `work`, `protected`, `fact` or `danger`. It is worked out
//! again wherever it is used, from the question's words and GitHub's facts, and no comment and no session names it.
use std::collections::{BTreeSet, HashSet};
use std::sync::LazyLock;

use base::text::pattern;
use guard::role::touches;
use regex::Regex;
use serde::Serialize;

use super::{EFFECT_CHARS, Kind, OPTION_CHARS, OPTIONS_MOST, PARAGRAPH_CHARS, PARAGRAPHS_MOST, Question, TITLE_CHARS, round};
use crate::data::Comment;
use crate::{Asks, Policy};

/// Only `Work` may ever get an answer that is not the person's. The other three stay with the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Matter {
    /// Pulsar wrote each word of the question, and its facts hold now. The names in the header of its comment are not checked.
    Work,
    /// Its text names a file that only the person changes.
    Protected,
    /// It asks in free words for what the person knows.
    Fact,
    /// Each other one, and a text with more in it than `pulsar ask` can write.
    Danger,
}

/// The most signs that `pulsar ask` can write in one question.
const SIGNS_MOST: usize = TITLE_CHARS + PARAGRAPHS_MOST * PARAGRAPH_CHARS + OPTIONS_MOST * (OPTION_CHARS + EFFECT_CHARS);

/// The first that fits. `comment` is the one that asks `question`, None where no comment does. `protected` has the paths that
/// only the person changes. Where GitHub does not answer, it is `Danger`.
pub fn matter(
    github: &impl Asks,
    policy: &Policy,
    number: u64,
    comment: Option<&Comment>,
    question: &Question,
    protected: &[String],
) -> Matter {
    let form = comment
        .filter(|comment| Question::of(comment).as_ref() == Some(question))
        .map(|comment| round::has_form(github, policy, number, comment));
    match form {
        Some(Ok(true)) => Matter::Work,
        Some(Err(_)) => Matter::Danger,
        _ => match Words::of(question) {
            None => Matter::Danger,
            Some(words) if words.names(protected) => Matter::Protected,
            Some(_) if question.kind == Kind::Text && question.options.is_empty() => Matter::Fact,
            Some(_) => Matter::Danger,
        },
    }
}

/// The words of a question that can be a name, each one time and in small letters. There are never more of them than a
/// question of `pulsar ask` can hold, so the work to compare them has a limit, whoever wrote the text.
struct Words(BTreeSet<String>);

impl Words {
    /// None when the words have more signs than `pulsar ask` can write. A comment in other words can be that long.
    fn of(question: &Question) -> Option<Words> {
        let options = question.options.iter().flat_map(|option| [&option.text, &option.effect]);
        let texts = [&question.title].into_iter().chain(&question.context).chain(options);
        let (mut all, mut signs) = (BTreeSet::new(), 0);
        for word in texts.flat_map(|text| words_in(text)) {
            let length = word.chars().count();
            if all.insert(word) {
                signs += length;
            }
            if signs > SIGNS_MOST {
                return None;
            }
        }
        Some(Words(all))
    }

    /// Whether one of them reads as a protected path, a file of it, or a folder above it.
    fn names(&self, protected: &[String]) -> bool {
        // As `touches` reads two letters that differ in their case only.
        let folded = |text: &str| text.to_uppercase().to_lowercase();
        // A word reads as a path only where one part of it is a part of that path, or its file name without the end. Most
        // words share none, and are not compared with each path.
        let mut parts = HashSet::new();
        for rule in protected {
            let rule = folded(&rule.to_lowercase());
            parts.extend(rule.split('/').map(String::from));
            parts.extend(stem(rule.trim_end_matches('/')).rsplit('/').next().map(String::from));
        }
        let paths: BTreeSet<String> = self.0.iter().flat_map(|word| readings(word)).filter_map(tidy).collect();
        let near = paths.iter().filter(|path| folded(path).split('/').any(|part| parts.contains(part)));
        near.into_iter().any(|path| protected.iter().any(|rule| reads_as(path, rule)))
    }
}

/// The words of a text that have a name in them, not marks alone.
fn words_in(text: &str) -> Vec<String> {
    static UNSEEN: LazyLock<Regex> = LazyLock::new(|| pattern(r"[\p{Cf}\p{Default_Ignorable_Code_Point}]"));
    static BETWEEN: LazyLock<Regex> = LazyLock::new(|| pattern(r#"[\s\p{Cc},;:!?()\[\]{}<>"'`*|=#“”‘’«»…‒–—―]+"#));
    let seen = UNSEEN.replace_all(text, "").to_lowercase().replace(['\\', '／', '∕', '⁄'], "/").replace(['．', '․'], ".");
    BETWEEN.split(&seen).filter(|word| !word.trim_matches(MARKS).is_empty()).map(String::from).collect()
}

/// A word as a path, with no `.` or `..` in it. None when nothing is left.
fn tidy(word: &str) -> Option<String> {
    let word = word.trim_end_matches(['.', '-']);
    let mut parts = Vec::new();
    for part in word.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()),
            part => parts.push(part),
        }
    }
    // A `/` at the end says that it is a folder.
    let folder = if word.ends_with('/') { "/" } else { "" };
    (!parts.is_empty()).then(|| format!("{}{folder}", parts.join("/")))
}

/// The signs at an end of a word that may mark it, on GitHub or in a sentence, or be a part of the name in it.
const MARKS: [char; 5] = ['_', '~', '@', '.', '-'];

/// A word without the marks around it, and with up to three of them on each side: `__init__.py` keeps its own, and
/// `__paths.rs__` loses them.
fn readings(word: &str) -> impl Iterator<Item = &str> {
    let name = word.trim_matches(MARKS);
    let from = word.len() - word.trim_start_matches(MARKS).len();
    let to = from + name.len();
    // Each mark is one byte, so each of these places is between two signs.
    let starts = from - from.min(3)..=from;
    let ends = to..=word.len().min(to + 3);
    starts.flat_map(move |start| ends.clone().map(move |end| &word[start..end]))
}

/// Whether a person would read this word as the protected `rule`, a file of it, or a folder above it. A word with no `.` and no
/// `/` is a word of the language, such as "release" or "docs", and names nothing.
fn reads_as(path: &str, rule: &str) -> bool {
    #[cfg(test)]
    COMPARED.with(|count| count.set(count.get() + 1));
    if !path.contains(['.', '/']) {
        // A name such as `claude_code` is no word of the language: it is the file without its end.
        return path.contains('_') && stem(rule).rsplit('/').next() == Some(path);
    }
    let path = path.trim_end_matches('/');
    let rule = rule.to_lowercase();
    let bare = rule.trim_end_matches('/');
    let whole = |path: &str| format!("/{path}/");
    // In it or above it from the top, a part of its name, or the end of a longer way to it, such as a web address.
    touches(path, &rule)
        || whole(bare).contains(&whole(path))
        || bare.contains(['.', '/']) && whole(path).contains(&whole(bare))
        || path.contains('/') && whole(&stem(bare)).ends_with(&whole(&stem(path)))
}

/// A path without the ending of its file name.
fn stem(path: &str) -> String {
    let path = path.to_lowercase();
    let name = path.rfind('/').map_or(0, |at| at + 1);
    let end = path[name..].rfind('.').filter(|dot| *dot > 0).map_or(path.len(), |dot| name + dot);
    path[..end].into()
}

#[cfg(test)]
thread_local! {
    /// The pairs of a word and a protected path that this test compared. A count holds the work, and no clock.
    static COMPARED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use base::fail;
    use serde::Deserialize;
    use serde::de::DeserializeOwned;
    use serde_json::{Value, json};

    use super::super::round::tests::{Hub, comment, said, sha};
    use super::super::{Choice, EFFECT_CHARS, OPTION_CHARS, OPTIONS_MOST, PARAGRAPH_CHARS, PARAGRAPHS_MOST, TITLE_CHARS};
    use super::*;
    use crate::data::{self, Issue};
    use crate::trust::sample;
    use crate::waiting;

    /// The ten questions of the goal's table, word for word.
    #[derive(Deserialize)]
    struct Real {
        task: u64,
        question: Question,
    }

    fn ten() -> Vec<Real> {
        serde_json::from_str(include_str!("ten_questions.json")).expect("the ten questions")
    }

    /// Some of the paths that only the owner changes here.
    fn protected() -> Vec<String> {
        let theirs = [
            "AGENTS.md",
            ".github/",
            "release/",
            "scripts/publish.sh",
            "crates/guard/src/paths.rs",
            "crates/guard/src/call.rs",
            "crates/guard/src/running.rs",
            "crates/base/src/programs.rs",
            "crates/run/src/passes.rs",
            "crates/run/src/restless.rs",
            "crates/session/src/claude_code.rs",
            "crates/desk/src/locks.rs",
            "crates/run/src/spend.rs",
            "install.sh",
            "tests/contract/attacks/",
        ];
        guard::role::PROTECTED.iter().chain(&theirs).map(ToString::to_string).collect()
    }

    fn read(one: Value) -> Comment {
        data::read(one, "a test").expect("a comment")
    }

    fn agents(body: String) -> Comment {
        read(comment("pulsar-x[bot]", 7, body))
    }

    fn names_protected(question: &Question, protected: &[String]) -> bool {
        Words::of(question).is_some_and(|words| words.names(protected))
    }

    /// The kind of what a comment asks, or of `question` where the comment has no form.
    fn of(github: &impl Asks, comment: &Comment, question: &Question) -> Matter {
        matter(github, &sample(), 5, Some(comment), question, &protected())
    }

    fn asking(github: &impl Asks, question: &Question) -> Matter {
        of(github, &agents(said(question)), question)
    }

    fn free(text: &str) -> Question {
        Question::free("May I go on?", vec![text.into()])
    }

    struct Down;

    impl Asks for Down {
        fn get<T: DeserializeOwned>(&self, _: &str) -> base::Result<T> {
            fail("GitHub does not answer")
        }

        fn all<T: DeserializeOwned>(&self, _: &str) -> base::Result<Vec<T>> {
            fail("GitHub does not answer")
        }

        fn all_under<T: DeserializeOwned>(&self, _: &str, _: &str) -> base::Result<Vec<T>> {
            fail("GitHub does not answer")
        }
    }

    struct Counted<'a>(&'a Hub, Cell<usize>);

    impl Asks for Counted<'_> {
        fn get<T: DeserializeOwned>(&self, path: &str) -> base::Result<T> {
            self.1.set(self.1.get() + 1);
            self.0.get(path)
        }

        fn all<T: DeserializeOwned>(&self, path: &str) -> base::Result<Vec<T>> {
            self.1.set(self.1.get() + 1);
            self.0.all(path)
        }

        fn all_under<T: DeserializeOwned>(&self, path: &str, key: &str) -> base::Result<Vec<T>> {
            self.1.set(self.1.get() + 1);
            self.0.all_under(path, key)
        }
    }

    #[test]
    fn a_question_in_free_words_is_never_work() {
        let hub = Hub::with(3);
        let found: Vec<(u64, Matter)> = ten().iter().map(|one| (one.task, asking(&hub, &one.question))).collect();
        let (protected, danger) = (Matter::Protected, Matter::Danger);
        // The five that the table calls protected name a protected path, and no other does.
        let expected = [
            (439, danger),
            (440, danger),
            (445, danger),
            (483, protected),
            (483, danger),
            (502, danger),
            (511, protected),
            (513, protected),
            (520, protected),
            (538, protected),
        ];
        assert_eq!(found, expected);
    }

    #[test]
    fn the_question_that_pulsar_wrote_is_work() {
        let hub = Hub::with(3);
        let question = hub.question().expect("a question");
        assert_eq!(asking(&hub, &question), Matter::Work);
        assert_eq!(matter(&hub, &sample(), 5, None, &question, &protected()), Matter::Danger, "no comment asks it");
    }

    #[test]
    fn a_question_that_names_a_protected_file_in_another_form() {
        let hub = Hub::with(3);
        let names = [
            "crates/guard/src/paths.rs",
            "Crates/Guard/SRC/Paths.RS",
            "crates/page/../guard/src/paths.rs",
            "./crates//guard/src/paths.rs.",
            "../crates\\guard\\src\\paths.rs:12",
            "crates/guard",
            "crates/",
            "guard/src/",
            "paths.rs",
            "src/paths.rs's",
            "session/src/claude_code",
            "claude_code",
            "`crates/guard/src/paths`",
            "[the file](crates/guard/src/paths.rs)",
            "https://github.com/o/r/blob/main/crates/guard/src/paths.rs",
            "pa\u{200b}ths.r\u{ad}s",
            ".github",
            "AGENTS.md",
            "tests/contract/attacks",
            "install.sh",
            "https://github.com/o/r/blob/main/crates/guard/src/paths.rs#L12",
            "paths.rs#L12",
            "_crates/guard/src/paths.rs_",
            "__paths.rs__",
            "paths.rs—the",
            "@AGENTS.md",
            "@crates/guard/src/paths.rs",
            "~~paths.rs~~",
            "...paths.rs",
        ];
        for name in names {
            let question = free(&format!("I change {name} for this task."));
            assert_eq!(asking(&hub, &question), Matter::Protected, "{name}");
        }
        let words = [
            "Do we publish the release notes in the docs?",
            "The tests of each crate and the scripts stay.",
            "I read src/export.rs and crates/page/src/known.rs.",
            "Is it e.g. and/or 3.5 seconds?",
            "Does @max read this today?",
            "It takes ~5 minutes, or ~3.5 hours.",
            "Is this _really_ the release?",
        ];
        for text in words {
            assert_eq!(asking(&hub, &free(text)), Matter::Fact, "{text}");
        }
    }

    #[test]
    fn a_protected_name_that_begins_with_a_mark_is_seen() {
        let theirs = ["_config.yml", "_layouts/", "src/__init__.py", "__tests__/", "web/_headers", "packages/@scope/"].map(String::from);
        let names =
            ["_config.yml", "_layouts/", "_layouts/default.html", "__init__.py", "__tests__/a.js", "_headers", "packages/@scope/a.js"];
        for name in names {
            let question = free(&format!("I change {name} for this task."));
            assert!(names_protected(&question, &theirs), "{name}");
        }
    }

    /// Bold, italic, struck out, code and a link, as GitHub's Markdown writes them.
    #[test]
    fn each_protected_path_is_seen_in_each_form_of_markdown() {
        let forms = [
            ("**", "**"),
            ("__", "__"),
            ("*", "*"),
            ("_", "_"),
            ("***", "***"),
            ("___", "___"),
            ("~~", "~~"),
            ("~", "~"),
            ("**_", "_**"),
            ("~~__", "__~~"),
            ("`", "`"),
            ("[", "](https://example.org)"),
            ("[the file](", ")"),
        ];
        let others = ["_config.yml", "__tests__/", "src/__init__.py"].map(String::from);
        let theirs: Vec<String> = protected().into_iter().chain(others).collect();
        for path in &theirs {
            for (before, after) in forms {
                let question = free(&format!("I change {before}{path}{after}."));
                assert!(names_protected(&question, &theirs), "{before}{path}{after}");
            }
        }
    }

    #[test]
    fn a_long_row_of_marks_gets_its_kind_at_once() {
        let rows = ["_", "@", "~", ".", "_@~."].map(|signs| signs.repeat(100_000 / signs.len()));
        let spaced = ["_ ", "_@a.~_ "].map(|word| word.repeat(100_000 / word.len()));
        for row in rows.into_iter().chain(spaced) {
            let began = std::time::Instant::now();
            assert_eq!(asking(&Down, &free(&row)), Matter::Fact);
            assert!(began.elapsed().as_secs() < 1, "{:?}", &row[..8]);
        }
    }

    /// The kind of a question in free words, and how many pairs it took.
    fn counted(question: &Question) -> (Matter, usize) {
        COMPARED.set(0);
        let kind = asking(&Down, question);
        (kind, COMPARED.get())
    }

    /// Words with a mark around them, each with another number, up to `signs`.
    fn marked(signs: usize) -> String {
        let words: Vec<String> = (0..signs / 10).map(|n| format!("___{n}.a___")).collect();
        words.join(" ").chars().take(signs).collect()
    }

    #[test]
    fn a_text_that_is_longer_than_a_question_is_compared_with_nothing() {
        let long = marked(60_000);
        for text in [long.clone(), long.replace(' ', ","), format!("paths.rs {long}"), "a/".repeat(30_000)] {
            assert_eq!(counted(&free(&text)), (Matter::Danger, 0), "{:?}", &text[..20]);
        }
    }

    #[test]
    fn the_longest_question_that_can_be_asked_keeps_its_kind() {
        // Each part is as long as `pulsar ask` takes it, and no word in it is the same as another.
        let mut next = 0..;
        let mut text = |signs: usize| {
            let mut out = String::new();
            while out.len() < signs {
                out += &format!("w{},", next.next().expect("a number"));
            }
            out.truncate(signs);
            out
        };
        let option = |text: &mut dyn FnMut(usize) -> String| Choice { text: text(OPTION_CHARS), effect: text(EFFECT_CHARS) };
        let mut long = Question::free("May I go on?", Vec::new());
        long.title = text(TITLE_CHARS);
        long.context = (0..PARAGRAPHS_MOST).map(|_| text(PARAGRAPH_CHARS)).collect();
        long.options = (0..OPTIONS_MOST).map(|_| option(&mut text)).collect();
        assert_eq!(counted(&long).0, Matter::Danger);
        long.context[0].replace_range(..10, "paths.rs, ");
        assert_eq!(counted(&long).0, Matter::Protected);
    }

    /// A word that shares no part with a protected path cannot read as one, whatever marks are around it.
    #[test]
    fn a_word_with_no_part_of_a_protected_path_is_compared_with_nothing() {
        let text: Vec<String> = (0..400).map(|n| format!("___{n}.a___")).collect();
        assert_eq!(counted(&free(&text.join(" "))), (Matter::Fact, 0));
    }

    #[test]
    fn a_copy_of_the_form_that_asks_for_more_is_not_work() {
        let hub = Hub::with(3);
        let real = hub.question().expect("a question");
        for more in ["a right", "a key", "a release", "a merge into main"] {
            let mut other = real.clone();
            other.options[0].effect = format!("It also gives the agents {more}.");
            assert_eq!(asking(&hub, &other), Matter::Danger, "{more}");
            let mut other = real.clone();
            other.options.push(Choice { text: format!("Give {more}"), effect: "It goes on.".into() });
            assert_eq!(asking(&hub, &other), Matter::Danger, "{more}");
        }
        let mut other = real.clone();
        other.media = Some("0123456789abcdef".into());
        assert_eq!(asking(&hub, &other), Matter::Danger, "a picture of the agent's own");
        let shown = agents(said(&other));
        assert_eq!(of(&hub, &shown, &real), Matter::Danger, "the comment asks another question than the one that is shown");
    }

    #[test]
    fn other_words_over_the_block_of_the_form_are_not_work() {
        let hub = Hub::with(3);
        let real = hub.question().expect("a question");
        let whole = said(&real);
        let block = &whole[whole.find("<!-- pulsar-ask").expect("a block")..];
        let header = whole.lines().next().expect("a header");
        let also = "It also opens crates/guard/src/paths.rs and gives the agents a key.";
        let others = [
            whole.replacen(&real.options[0].effect, &format!("{} {also}", real.options[0].effect), 1),
            format!("{header}\n\n**May a builder open crates/guard/src/paths.rs and release to main?**\n\n{block}"),
            format!("{whole}\nA yes also gives a key."),
            whole.replacen(header, &format!("{header}, and a yes gives a key"), 1),
            whole.replacen("**max**", "**A yes gives a key**", 1),
        ];
        for other in others {
            assert_ne!(of(&hub, &agents(other.clone()), &real), Matter::Work, "{other}");
        }
        // The forms that `pulsar ask` posts, with the call to the owner and without, in a run and by hand.
        let in_a_run = "**planner** · night-squad 2026-01-01 10:00, restless run 3, round 2 · 2026-01-01 11:00";
        for posted in [whole.replacen("@own: ", "", 1), whole.replacen(header, in_a_run, 1), whole.replace('\n', "\r\n")] {
            assert_eq!(of(&hub, &agents(posted.clone()), &real), Matter::Work, "{posted}");
        }
    }

    /// What is accepted: pulsar checks the shape of a header, and not who the two names in it are. The question and its
    /// answers are its own still.
    #[test]
    fn the_names_in_a_header_are_not_checked() {
        let hub = Hub::with(3);
        let real = hub.question().expect("a question");
        let whole = said(&real);
        let header = whole.lines().next().expect("a header");
        for names in ["**A-yes-gives-a-key** · by hand", "**max** · a-yes-gives-the-agents-a-key"] {
            let made = whole.replacen(header, &format!("{names} 2026-01-01 10:00 · 2026-01-01 11:00"), 1);
            assert_eq!(of(&hub, &agents(made), &real), Matter::Work, "{names}");
        }
    }

    #[test]
    fn a_forged_kind_counts_for_nothing() {
        let hub = Hub::with(3);
        let real = hub.question().expect("a question");
        let forged = agents(said(&real).replace("{\"kind\"", "{\"matter\":\"work\",\"kind\""));
        assert!(Question::of(&forged).is_none(), "a block with one field more is no question");
        assert_eq!(of(&hub, &forged, &real), Matter::Danger);
    }

    #[test]
    fn a_stranger_asks_no_work() {
        let hub = Hub::with(3);
        let real = hub.question().expect("a question");
        let changed = "eve, who changed a comment of pulsar-x[bot]";
        for (login, id) in [("eve", 3), (changed, 0), ("own", 1)] {
            let theirs = read(comment(login, id, said(&real)));
            assert_eq!(of(&hub, &theirs, &real), Matter::Danger, "{login}");
        }
    }

    #[test]
    fn a_long_question_and_unseen_signs() {
        let hub = Hub::with(3);
        let mut long = hub.question().expect("a question");
        long.context = vec!["a/".repeat(450); PARAGRAPHS_MOST];
        assert_eq!(asking(&hub, &long), Matter::Danger);
        long.context.push("crates/guard/src/call.rs".into());
        assert!(names_protected(&long, &protected()));
        let mut unseen = hub.question().expect("a question");
        unseen.title = unseen.title.replace("task", "ta\u{200b}sk");
        assert_eq!(asking(&hub, &unseen), Matter::Danger);
    }

    #[test]
    fn the_form_of_a_closed_task_or_of_an_older_commit_is_not_work() {
        let mut hub = Hub::with(3);
        let real = hub.question().expect("a question");
        let asked = agents(said(&real));
        hub.head = sha(8);
        assert_eq!(of(&hub, &asked, &real), Matter::Danger);
        hub.head = sha(3);
        hub.state = "closed";
        assert_eq!(of(&hub, &asked, &real), Matter::Danger);
    }

    #[test]
    fn without_github_it_is_danger() {
        let real = Hub::with(3).question().expect("a question");
        assert_eq!(asking(&Down, &real), Matter::Danger);
        let mut naming = real;
        naming.context.push("It is about paths.rs.".into());
        assert_eq!(asking(&Down, &naming), Matter::Danger);
    }

    #[test]
    fn twenty_questions_cost_a_bounded_number_of_calls() {
        let hub = Hub::with(3);
        let counted = Counted(&hub, Cell::new(0));
        for one in ten().iter().chain(&ten()) {
            asking(&counted, &one.question);
        }
        assert_eq!(counted.1.get(), 0, "a question in an agent's words needs no call");
        let real = hub.question().expect("a question");
        for _ in 0..20 {
            assert_eq!(asking(&counted, &real), Matter::Work);
        }
        // The task, the pull requests, its comments twice, and one status for each of three send-backs.
        assert_eq!(counted.1.get(), 20 * 7);
    }

    #[test]
    fn a_question_of_an_older_pulsar_gets_its_kind() {
        let issue: Issue =
            data::read(json!({"number": 5, "node_id": "I", "title": "x", "user": null, "state": "open", "labels": []}), "a test")
                .expect("an issue");
        let comments = [agents("**max** · s · now\n\n**Which colour do you see on your phone?**".into())];
        let waiting = waiting::question(&issue, &comments, &sample()).expect("a question");
        let asked = waiting.comment.and_then(|at| comments.get(at));
        assert_eq!(matter(&Down, &sample(), 5, asked, &waiting.question, &protected()), Matter::Fact);
    }
}
