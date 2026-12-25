//! What the runner keeps of what the sessions showed. A session writes what it likes into its folder, and programs of it can
//! still run while the runner reads there. So each folder is opened by its handle, each file is read once, and only what
//! passes every check again is kept, in a folder that no session reads.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

use base::ordered::Ordered;
use base::text::{self, pattern};
use base::{Computer, Fault, Result, Table, fail, files, tables};
use regex::Regex;
use rustix::fd::OwnedFd;
use rustix::fs::{CWD, Dir, Mode, OFlags, openat};
use rustix::io::Errno;
use serde::Serialize;
use serde_json::{Value, json};

use crate::item::{Item, What};
use crate::medium::{FILE_BYTES, FileName, Medium, read_plain};
use crate::{FILES_MOST, FOLDER, NOTE_BYTES, SCRATCH};

const SECONDS_KEPT: f64 = 7.0 * 86400.0;
/// The room for one repository on this computer. The oldest go first.
const BYTES_KEPT: u64 = 300_000_000;
/// A session that forges more notes than this holds the runner up no longer.
const REFUSED_MOST: usize = 100;

/// One thing that is kept.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Kept {
    #[serde(flatten)]
    pub item: Item,
    /// When the runner first took it, in seconds since 1970.
    pub at: f64,
    /// The constellation whose session showed it, or "".
    pub by: String,
    /// Whether a question to the person carries it. It then stays, also when its task shows something newer.
    pub asked: bool,
}

impl Kept {
    /// One entry of `media` in the state.
    pub(crate) fn for_the_page(&self) -> Value {
        let (item, what) = (&self.item, self.item.what());
        let mut one = json!({"kind": what.kind(), "alt": format!("{}. {}", item.title().trim_end_matches('.'), item.text())});
        match what {
            What::File(file) => one["file"] = json!(file),
            What::Compare { before, after } => (one["before"], one["after"]) = (json!(before), json!(after)),
            What::Chart(chart) => one["chart"] = json!(chart),
        }
        one
    }

    fn read(mut table: Table) -> Option<Kept> {
        let (at, by, asked) = (table.remove("at")?.as_f64()?, table.remove("by")?, table.remove("asked")?.as_bool()?);
        Some(Kept { item: Item::read(&table).ok()?, at, by: by.as_str()?.into(), asked })
    }
}

/// How many things of a session were taken, and why each other one was not.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Taken {
    pub count: usize,
    pub refused: Vec<String>,
}

/// The folder with the files of one repository, and its index.
pub struct Store {
    folder: PathBuf,
    room: u64,
}

impl Store {
    pub fn of(computer: &Computer, repo: &str) -> Store {
        Store { folder: computer.state.join("page").join(repo).join("media"), room: BYTES_KEPT }
    }

    fn index(&self) -> PathBuf {
        self.folder.join("index.json")
    }

    /// Each thing with its id, the oldest first, without what is over its days.
    pub fn items(&self) -> Result<Vec<(String, Kept)>> {
        let file = self.index();
        let Some(text) = files::text(&file)? else { return Ok(Vec::new()) };
        let damaged = || Fault::at(&file, "is damaged");
        let all: Ordered<Table> = serde_json::from_str(&text).map_err(|_| damaged())?;
        let mut items =
            all.0.into_iter().map(|(id, table)| Some((id, Kept::read(table)?))).collect::<Option<Vec<_>>>().ok_or_else(damaged)?;
        let now = now();
        items.retain(|(_, kept)| now - kept.at < SECONDS_KEPT);
        Ok(items)
    }

    /// Take away what is over its days or over the room.
    pub fn prune(&self) -> Result<()> {
        if !self.index().exists() {
            return Ok(());
        }
        let _alone = files::lock_at(&self.folder.join("lock"), true)?;
        self.keep(self.items()?)
    }

    /// Where a file of it is, whether it is there or not.
    pub fn place_of(&self, file: &FileName) -> PathBuf {
        self.folder.join(file.to_string())
    }

    /// Take what a session showed that has ended. `by` is its constellation.
    pub fn collect(&self, work: &Path, by: &str) -> Result<Taken> {
        let _alone = files::lock_at(&self.folder.join("lock"), true)?; // two sessions can end at the same moment
        let shown = match Shown::open(work) {
            Ok(Some(shown)) => shown,
            Ok(None) => return Ok(Taken::default()),
            Err(error) => return Ok(Taken { count: 0, refused: vec![format!("its folder cannot be read: {error}")] }),
        };
        let mut taken = Taken::default();
        let mut items = self.items().unwrap_or_else(|fault| {
            taken.refused.push(format!("what was shown before is lost: {fault}"));
            Vec::new()
        });
        let mut count = 0;
        for note in shown.notes().map_err(|error| Fault::at(work, error))? {
            if taken.refused.len() >= REFUSED_MOST {
                taken.refused.push("too many wrong notes: the rest was not read".into());
                break;
            }
            let (item, asked) = match shown.note(&note) {
                Ok(read) => read,
                Err(why) => {
                    taken.refused.push(format!("{note}: {why}"));
                    continue;
                }
            };
            count += item.what().counts();
            if count > FILES_MOST {
                taken.refused.push(format!("more than {FILES_MOST} files"));
                break;
            }
            let media = match item.what().files().into_iter().map(|name| shown.medium(name)).collect::<Result<Vec<_>>>() {
                Ok(media) => media,
                Err(why) => {
                    taken.refused.push(format!("{note}: {why}"));
                    continue;
                }
            };
            for medium in media {
                let file = self.folder.join(medium.name().to_string());
                if !file.exists() {
                    files::write_bytes(&file, medium.bytes())?;
                }
            }
            let id = item.id();
            let before = items.iter().position(|(other, _)| *other == id).map(|at| items.remove(at).1);
            let (at, was_asked) = before.map_or_else(|| (now(), false), |before| (before.at, before.asked));
            items.push((id, Kept { item, at, by: by.into(), asked: asked || was_asked }));
            taken.count += 1;
        }
        self.keep(items)?;
        Ok(taken)
    }

    /// Write the index, and delete each file that it does not name. What goes is over the room, or it is an earlier picture of
    /// a task that no question carries.
    fn keep(&self, items: Vec<(String, Kept)>) -> Result<()> {
        let size = |name: &FileName| fs::metadata(self.folder.join(name.to_string())).map_or(0, |about| about.len());
        let (mut left, mut tasks, mut kept) = (self.room, Vec::new(), Vec::new());
        for (id, one) in items.into_iter().rev() {
            let is_last = !tasks.contains(&one.item.task());
            tasks.push(one.item.task());
            if !is_last && !one.asked {
                continue;
            }
            let Some(rest) = left.checked_sub(one.item.what().files().into_iter().map(size).sum()) else { break };
            left = rest;
            kept.push((id, one));
        }
        kept.reverse();
        let named: Vec<String> = kept.iter().flat_map(|(_, one)| one.item.what().files()).map(ToString::to_string).collect();
        files::write_whole(&self.index(), &text::json(&Ordered(kept)))?;
        for entry in fs::read_dir(&self.folder).map_err(|error| Fault::at(&self.folder, error))?.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if FileName::read(&name).is_some() && !named.contains(&name) {
                files::remove(&entry.path())?;
            }
        }
        Ok(())
    }
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64())
}

/// The folder in which a session left what it shows, held open. The session can put a link or another folder under its name
/// now, and that changes nothing here.
struct Shown(OwnedFd);

impl Shown {
    /// None when nothing was shown. A link on the way is an error.
    fn open(work: &Path) -> std::io::Result<Option<Shown>> {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let mut at = openat(CWD, work, flags, Mode::empty())?;
        for part in [SCRATCH, FOLDER] {
            at = match openat(&at, part, flags, Mode::empty()) {
                Err(Errno::NOENT) => return Ok(None),
                other => other?,
            };
        }
        Ok(Some(Shown(at)))
    }

    /// The names of the notes, the oldest first.
    fn notes(&self) -> std::io::Result<Vec<String>> {
        static NOTE: LazyLock<Regex> = LazyLock::new(|| pattern(r"\A[0-9]{10,20}-[0-9a-f]{16}\.json\z"));
        let mut names = Vec::new();
        for entry in Dir::read_from(&self.0)? {
            names.extend(entry?.file_name().to_str().ok().filter(|name| NOTE.is_match(name)).map(str::to_string));
        }
        names.sort();
        Ok(names)
    }

    /// The item in a note, and whether the session asked the person something about it.
    fn note(&self, name: &str) -> Result<(Item, bool)> {
        let text = read_plain(&self.0, Path::new(name), NOTE_BYTES)?;
        if text.len() as u64 > NOTE_BYTES {
            return fail("it is too large for a note");
        }
        let mut table: Table = serde_json::from_slice(&text).map_err(|_| Fault::new("it is no JSON object"))?;
        let asked = tables::says(table.remove("asked").as_ref());
        Ok((Item::read(&table)?, asked))
    }

    /// The file of this name, when its content earns the name.
    fn medium(&self, name: &FileName) -> Result<Medium> {
        let called = name.to_string();
        let medium = Medium::of(read_plain(&self.0, Path::new(&called), FILE_BYTES)?, &called)?;
        if medium.name() != name {
            return fail(format!("{} is another file than its name says", &called[..12]));
        }
        Ok(medium)
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use serde_json::{Value, json};

    use super::*;
    use crate::medium::tests::png;

    /// A working copy with the folder of what it shows, and the store of the runner beside it.
    struct Case {
        made: tempfile::TempDir,
        store: Store,
    }

    impl Case {
        fn new() -> Case {
            let made = tempfile::tempdir().expect("a folder");
            let store = Store { folder: made.path().join("media"), room: BYTES_KEPT };
            fs::create_dir_all(made.path().join("work/.pulsar-run/show")).expect("the folder of the session");
            fs::write(made.path().join("person"), png(9)).expect("a file of the person");
            Case { made, store }
        }

        fn work(&self) -> PathBuf {
            self.made.path().join("work")
        }

        fn show(&self) -> PathBuf {
            self.work().join(".pulsar-run/show")
        }

        fn note(&self, number: u32, note: &Value) {
            fs::write(self.show().join(format!("{:010}-{number:016x}.json", number)), note.to_string()).expect("a note");
        }

        /// A picture and its note, as the session's side leaves them.
        fn picture(&self, number: u32, task: u32) -> PathBuf {
            let data = png(number as u8);
            let file = self.show().join(name(&data));
            fs::write(&file, &data).expect("a picture");
            self.note(number, &picture(task, &name(&data)));
            file
        }

        fn collect(&self) -> Taken {
            self.store.collect(&self.work(), "nightly").expect("no fault of the runner")
        }

        /// One note is refused with these words, and nothing is kept.
        fn refuses(&self, why: &str) {
            let taken = self.collect();
            assert!(taken.count == 0 && taken.refused.len() == 1 && taken.refused[0].contains(why), "{why}: {taken:?}");
            assert_eq!(self.kept(), [""; 0], "{why}");
        }

        /// The files in the store, but for its lock and its index.
        fn kept(&self) -> Vec<String> {
            let names = fs::read_dir(&self.store.folder).expect("the store").flatten().map(|entry| entry.file_name());
            let mut names: Vec<_> = names.map(|name| name.to_string_lossy().into_owned()).collect();
            names.retain(|name| name != "lock" && name != "index.json");
            names.sort();
            names
        }

        fn tasks(&self) -> Vec<u64> {
            self.store.items().expect("a whole index").iter().map(|(_, kept)| kept.item.task()).collect()
        }
    }

    fn name(data: &[u8]) -> String {
        format!("{}.png", crate::sha256(data))
    }

    fn picture(task: u32, file: &str) -> Value {
        json!({"task": task, "title": "A list", "text": "It is new.", "kind": "image", "file": file})
    }

    #[test]
    fn what_a_session_showed_is_kept_with_its_time_and_its_constellation() {
        let case = Case::new();
        let file = case.picture(1, 5);
        let begin = now();
        assert_eq!(case.collect(), Taken { count: 1, refused: vec![] });
        let items = case.store.items().expect("a whole index");
        let (id, kept) = &items[0];
        assert!(*id == kept.item.id() && kept.at >= begin && kept.by == "nightly" && !kept.asked, "{items:?}");
        assert_eq!(case.kept(), [file.file_name().expect("a name").to_string_lossy()]);
        assert_eq!(case.collect().count, 1);
        assert_eq!(case.store.items().expect("a whole index"), items, "the second time changes nothing");
        fs::remove_dir_all(case.show()).expect("it goes");
        assert_eq!(case.collect(), Taken::default(), "nothing was shown");
    }

    #[test]
    fn a_forged_file_is_refused() {
        let secret = b"the key of the person";
        let svg = b"<svg onload='x'/>";
        let whole = png(1);
        for (file, data, why) in [
            (name(secret), &secret[..], "not a whole png"),
            (name(svg), svg, "not a whole png"),
            (name(svg).replace("png", "svg"), svg, "wrong name"),
            (name(&whole[..whole.len() - 6]), &whole[..whole.len() - 6], "not a whole png"),
            (format!("{}.png", "0".repeat(64)), &whole, "another file than its name"),
            (name(&whole).replace("png", "gif"), &whole, "another file than its name"),
            (name(&png(2)), &[&whole[..], &vec![0; 8_000_000]].concat(), "8 MB"),
            ("../../../person".into(), &[], "wrong name"),
            ("/etc/passwd".into(), &[], "wrong name"),
        ] {
            let case = Case::new();
            if !file.contains('/') {
                fs::write(case.show().join(&file), data).expect("a file");
            }
            case.note(1, &picture(5, &file));
            case.refuses(why);
        }
        for (note, why) in
            [("", "no JSON object"), ("[]", "no JSON object"), ("{", "no JSON object"), ("{}", "wrong keys"), ("\"\\ud800\"", "no JSON")]
        {
            let case = Case::new();
            fs::write(case.show().join("0000000001-0000000000000001.json"), note).expect("a note");
            case.refuses(why);
        }
        let case = Case::new();
        fs::write(case.show().join("0000000001-0000000000000001.json"), "[".repeat(150_000)).expect("a note");
        case.refuses("no JSON object");
        fs::write(case.show().join("0000000001-0000000000000001.json"), " ".repeat(200_001)).expect("a note");
        case.refuses("too large");
    }

    #[test]
    fn a_link_a_pipe_and_a_second_name_are_refused() {
        let person = |case: &Case| case.made.path().join("person");
        type Make<'a> = &'a dyn Fn(&Case, &Path);
        let instead: [(&str, Make); 4] = [
            ("a link is not taken", &|case, file| symlink(person(case), file).expect("a link")),
            ("not a plain file", &|case, file| fs::hard_link(person(case), file).expect("a second name")),
            ("not a plain file", &|_, file| {
                rustix::fs::mknodat(CWD, file, rustix::fs::FileType::Fifo, Mode::RUSR | Mode::WUSR, 0).expect("a pipe");
            }),
            ("not a plain file", &|_, file| fs::create_dir(file).expect("a folder")),
        ];
        for (why, make) in instead {
            // In place of the picture, then in place of the note.
            let case = Case::new();
            let file = case.show().join(name(&png(9)));
            make(&case, &file);
            case.note(1, &picture(5, &name(&png(9))));
            case.refuses(why);
            let case = Case::new();
            make(&case, &case.show().join("0000000001-0000000000000001.json"));
            case.refuses(why);
        }
    }

    #[test]
    fn a_link_in_place_of_a_folder_is_refused() {
        for folder in ["work", "work/.pulsar-run", "work/.pulsar-run/show"] {
            let case = Case::new();
            case.picture(1, 5);
            let (here, moved) = (case.made.path().join(folder), case.made.path().join("moved"));
            fs::rename(&here, &moved).expect("it moves");
            symlink(&moved, &here).expect("a link");
            case.refuses("cannot be read");
        }
    }

    #[test]
    fn a_folder_that_changes_while_the_runner_reads_leads_nowhere() {
        let case = Case::new();
        let file = case.picture(1, 5);
        let theirs = case.made.path().join("theirs");
        fs::create_dir(&theirs).expect("a folder of the person");
        fs::write(theirs.join("0000000002-0000000000000002.json"), picture(6, &name(&png(1))).to_string()).expect("a file");
        fs::write(theirs.join(file.file_name().expect("a name")), "a file of the person").expect("a file");
        let shown = Shown::open(&case.work()).expect("no link yet").expect("it is there");
        fs::rename(case.show(), case.made.path().join("before")).expect("it moves");
        symlink(&theirs, case.show()).expect("a link");
        assert_eq!(shown.notes().expect("the open folder"), ["0000000001-0000000000000001.json"]);
        let (item, _) = shown.note("0000000001-0000000000000001.json").expect("the note in the open folder");
        assert_eq!(shown.medium(item.what().files()[0]).expect("the picture in the open folder").bytes(), png(1));
        case.refuses("cannot be read");
    }

    #[test]
    fn a_folder_that_never_stands_still_gives_nothing_of_the_person() {
        let case = Case::new();
        let (theirs, spare) = (case.made.path().join("theirs"), case.made.path().join("spare"));
        fs::create_dir(&theirs).expect("a folder of the person");
        fs::write(theirs.join("0000000002-0000000000000002.json"), picture(6, &name(&png(9))).to_string()).expect("a file");
        fs::write(theirs.join(name(&png(9))), png(9)).expect("a picture of the person");
        case.picture(1, 5);
        let stop = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|both| {
            both.spawn(|| {
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = fs::rename(case.show(), &spare).and_then(|()| symlink(&theirs, case.show()));
                    let _ = fs::remove_file(case.show()).and_then(|()| fs::rename(&spare, case.show()));
                }
            });
            for _ in 0..500 {
                let taken = case.collect();
                assert!(taken.count <= 1, "{taken:?}");
            }
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
        });
        assert!(case.tasks().iter().all(|task| *task == 5) && !case.kept().contains(&name(&png(9))), "{:?}", case.kept());
    }

    #[test]
    fn a_session_shows_twenty_files_and_forges_a_hundred_notes_at_most() {
        let case = Case::new();
        for number in 1..=21 {
            case.picture(number, number);
        }
        assert_eq!(case.collect(), Taken { count: 20, refused: vec!["more than 20 files".into()] });
        let case = Case::new();
        for number in 1..=150 {
            case.note(number, &json!({}));
        }
        assert_eq!(case.collect().refused.len(), REFUSED_MOST + 1);
    }

    #[test]
    fn old_things_go_and_a_question_holds_its_own() {
        let mut case = Case::new();
        for (number, task) in [(1, 5), (2, 5), (3, 6), (4, 7)] {
            case.picture(number, task);
        }
        let mut asked = picture(5, &name(&png(1)));
        asked["asked"] = json!(true);
        case.note(1, &asked);
        case.collect();
        assert_eq!(case.tasks(), [5, 5, 6, 7], "the earlier one of task 5 is in a question");
        case.note(1, &picture(5, &name(&png(1))));
        case.collect();
        assert_eq!(case.store.items().expect("a whole index").iter().filter(|(_, kept)| kept.asked).count(), 1, "it stays asked");

        case.store.room = 2 * png(1).len() as u64 + 10;
        case.collect();
        assert_eq!((case.tasks(), case.kept().len()), (vec![6, 7], 2), "the oldest goes first");

        let mut index: Value = serde_json::from_slice(&fs::read(case.store.index()).expect("it")).expect("JSON");
        for (_, one) in index.as_object_mut().expect("an object") {
            one["at"] = json!(now() - SECONDS_KEPT - 1.0);
        }
        fs::write(case.store.index(), index.to_string()).expect("it is written");
        assert_eq!(case.tasks(), [0; 0]);
        fs::remove_dir_all(case.show()).expect("it goes");
        fs::create_dir(case.show()).expect("an empty one");
        case.collect();
        assert_eq!(case.kept(), [""; 0]);
    }

    #[test]
    fn a_damaged_index_is_told_and_starts_anew() {
        let case = Case::new();
        case.picture(1, 5);
        case.collect();
        for text in ["{", "[]", "{\"a\": 1}", "{\"a\": {}}", "{\"a\": {\"at\": 1}}"] {
            fs::write(case.store.index(), text).expect("it is written");
            assert!(case.store.items().is_err_and(|fault| fault.to_string().contains("index.json")), "{text}");
            let taken = case.collect();
            assert!(taken.count == 1 && taken.refused.len() == 1 && taken.refused[0].contains("is lost"), "{taken:?}");
        }
    }
}
