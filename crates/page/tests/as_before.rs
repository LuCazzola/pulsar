//! What the program before kept of a session, and the code that it drew, are in `fixed/`. This crate does the same. No value
//! here is of the files of `web/`, so a change of the page changes nothing in this folder.
#[path = "../../base/tests/shared/mod.rs"]
mod shared;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use base::Table;
use page::chart::Chart;
use page::item::{Item, What};
use page::qr::Fit;
use page::store::Store;
use page::{qr, site};
use serde_json::{Value, json};

/// The index as it is in the file, with 0 for each time.
fn index(home: &Path) -> String {
    let text = fs::read_to_string(home.join("state/page/demo/media/index.json")).expect("the index");
    let mut parts = text.split("\"at\": ");
    let first = parts.next().unwrap_or("").to_string();
    parts.fold(first, |all, part| {
        let rest = part.trim_start_matches(|sign: char| sign.is_ascii_digit() || sign == '.');
        assert!(rest.len() < part.len(), "a time is a number: {part}");
        all + "\"at\": 0" + rest
    })
}

/// Version 0.3.22 must read the index: the same things in the same order, written with the same signs. Only the order of the
/// keys inside one thing may differ, which no reader of JSON sees.
fn is_kept_as(home: &Path, fixed: &str) {
    let ours = index(home);
    let read = |text: &str| {
        let index: base::ordered::Ordered<Table> = serde_json::from_str(text).expect("JSON");
        index.0.into_iter().map(|(id, one)| json!([id, one])).collect::<Vec<_>>()
    };
    assert_eq!(read(&ours), read(fixed));
    assert_eq!(ours.len(), fixed.len(), "another form: {ours}");
}

/// How many things were taken and how many were refused.
fn collects(home: &Path, work: &Path) -> (usize, usize) {
    let computer = shared::computer(home, home);
    let taken = Store::of(&computer, "demo").collect(work, "nightly").expect("no fault of the runner");
    (taken.count, taken.refused.len())
}

fn sum(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes).as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A session's folder, and what it writes there.
struct Session(PathBuf);

impl Session {
    fn note(&self, number: u32, note: &Value) {
        fs::write(self.0.join(".pulsar-run/show").join(format!("{number:010}-{number:016x}.json")), note.to_string()).expect("a note");
    }

    fn file(&self, data: &[u8], ending: &str) -> String {
        let name = format!("{}.{ending}", sum(data));
        fs::write(self.0.join(".pulsar-run/show").join(&name), data).expect("a file");
        name
    }
}

#[test]
fn a_session_s_things_are_kept_in_the_form_of_the_version_before() {
    let made = tempfile::tempdir().expect("a folder");
    let at = |name: &str| made.path().join(name);
    for folder in ["work/.pulsar-run/show", "home/state"] {
        fs::create_dir_all(at(folder)).expect("a folder");
    }
    let session = Session(at("work"));
    let about = |task: u32, kind: &str| json!({"task": task, "title": "Größe “neu”", "text": "The list is short now, as you see — é.", "kind": kind});
    let with = |mut note: Value, more: Value| {
        note.as_object_mut().expect("an object").extend(more.as_object().expect("an object").clone());
        note
    };
    let (gif, jpg) = (session.file(b"GIF89a data;", "gif"), session.file(b"\xff\xd8\xff\xe0data\xff\xd9", "jpg"));
    let webm = session.file(b"\x1aE\xdf\xa3\x87\x42\x82\x84webm\x18S\x80g\x83abc", "webm");
    let key = session.file(b"the key of the person", "png");
    let numbers = json!([
        1,
        2.5,
        -3,
        0.1,
        1e-7,
        123456789.123,
        2.2250738585072014e-308,
        0.30000000000000004,
        999999999999999_u64,
        1.7976931348623157e-300
    ]);
    let x: Vec<String> = (0..10).map(|n| format!("día {n}")).collect();
    let chart = json!({"type": "line", "unit": "µs", "x": x, "series": [{"name": "a", "values": numbers, "main": false}, {"name": "b", "values": vec![1.0; 10]}]});
    session.note(1, &with(about(5, "image"), json!({"file": gif})));
    session.note(2, &with(about(6, "compare"), json!({"before": gif, "after": jpg, "asked": true})));
    session.note(3, &with(about(6, "video"), json!({"file": webm})));
    session.note(4, &with(about(7, "chart"), json!({"chart": chart})));
    session.note(5, &with(about(8, "image"), json!({"file": key})));
    session.note(6, &with(about(5, "image"), json!({"file": jpg, "asked": 0})));
    session.note(7, &with(about(9, "image"), json!({"file": "../../session.json"})));

    assert_eq!(collects(&at("home"), &session.0), (5, 2));
    is_kept_as(&at("home"), include_str!("fixed/media-first.json"));
    let mut files: Vec<_> =
        fs::read_dir(at("home/state/page/demo/media")).expect("the store").flatten().map(|entry| entry.file_name()).collect();
    files.sort();
    assert_eq!(files.len(), 5, "three files, the index and the lock: {files:?}");

    // It goes on where it stopped, also after the version before wrote the index.
    session.note(8, &with(about(7, "image"), json!({"file": gif})));
    session.note(9, &with(about(6, "image"), json!({"file": jpg})));
    assert_eq!(collects(&at("home"), &session.0), (7, 2));
    is_kept_as(&at("home"), include_str!("fixed/media-second.json"));
}

#[test]
fn the_numbers_of_an_agent_become_the_same_chart() {
    // Ties, the ends of each form of a number, and what lies between two of them.
    let numbers = "0, 0.0, 5, 1.5, 100000.5, 100001.5, 1000005, 1000015, 999999.5, 999999.4, 1234567, 0.0001, 0.00001234565, 0.000099999951, 1e-7, -1e-300, \
                   3.123456789, 2.675, -123456.5, 5e-324, 999999499999999, 0.1, 1e14, 12345650000, 0.30000000000000004";
    let text = format!(r#"{{"x": [{numbers}], "type": "bar", "series": [{{"values": [{numbers}], "main": true, "name": ""}}]}}"#);
    let theirs: Value = serde_json::from_str(include_str!("fixed/chart.json")).expect("JSON");
    let chart = Chart::of_agent(text.as_bytes(), "c.json").expect("a chart");
    let ours = Item::new(5, "A".into(), "It is new.".into(), What::Chart(chart)).expect("an item");
    assert_eq!(serde_json::to_value(&ours).expect("JSON"), theirs[2]);
    assert_eq!(json!(["", ours.id()]), json!([theirs[0], theirs[1]]));
}

#[test]
fn a_terminal_shows_the_same_code() {
    let code = qr::encode(b"Acme").expect("it fits");
    let fixed: Value = serde_json::from_str(include_str!("fixed/code.json")).expect("JSON");
    let small = Fit::largest(&code, (code.len() + 8, usize::MAX), 0, 0).expect("it fits");
    assert_eq!(json!(qr::lines(&code, small)), fixed);
}

/// A page of a person's own counts as old when its stamp differs, so the same files keep the same one. The files are invented:
/// a change of the page changes nothing here.
#[test]
fn a_stamp_of_the_same_files_is_as_before() {
    let files =
        BTreeMap::from([("index.html", b"<p>a</p>\n".to_vec()), ("js/a.js", b"export const a = 1;\n".to_vec()), (".nojekyll", vec![])]);
    assert_eq!(site::stamp_of(&files), "56306780dca0d08ad854a0e1d088bda6470e4815235d8cdfe149789dc720a569");
}

/// Each file below `folder`, by its name from there.
fn below(folder: &Path, under: &str, all: &mut BTreeMap<String, Vec<u8>>) {
    for entry in fs::read_dir(folder).expect("the folder") {
        let entry = entry.expect("an entry");
        let name = format!("{under}{}", entry.file_name().to_string_lossy());
        if entry.path().is_dir() {
            below(&entry.path(), &format!("{name}/"), all);
        } else {
            all.insert(name, fs::read(entry.path()).expect("a file"));
        }
    }
}

/// The page of a person's own is `web/`, with their address in `index.html` and the file that keeps GitHub from building it.
#[test]
fn a_page_of_ones_own_has_the_files_of_web() {
    let mut web = BTreeMap::new();
    below(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web"), "", &mut web);
    let index = String::from_utf8(web.remove("index.html").expect("the page")).expect("text");
    let own = index.replacen("<html lang=\"en\">", "<html lang=\"en\" data-own=\"acme.github.io\">", 1);
    assert_ne!(own, index, "index.html has no tag that takes the address");
    web.insert("index.html".into(), own.into_bytes());
    web.insert(".nojekyll".into(), Vec::new());
    let ours = site::files_of("Acme");
    assert_eq!(ours.keys().map(ToString::to_string).collect::<Vec<_>>(), web.keys().cloned().collect::<Vec<_>>());
    for (name, content) in ours {
        assert!(web[name] == content, "`{name}` is not the file of `web/`");
    }
}

/// `fixed/codes.txt` has the digest of the rows of each code, one line for each, as `0` and `1` with a line break between rows.
#[test]
fn a_code_is_drawn_as_before() {
    // The smallest version, both sides of its end, each step in the form up to the largest one, and all bytes.
    let link = |length: usize| (0..length).map(|at| b"https://example.org/#s=Ab9_-"[at * 7 % 28]).collect::<Vec<u8>>();
    let mut all: Vec<Vec<u8>> = [0, 1, 17, 18, 154, 155, 230, 231, 330, 500, 857, 858].map(link).to_vec();
    all.push((0..=255).collect());
    let theirs: Vec<&str> = include_str!("fixed/codes.txt").lines().collect();
    assert_eq!(theirs.len(), all.len());
    for (data, theirs) in all.iter().zip(theirs) {
        let code = qr::encode(data).expect("it fits");
        let rows: Vec<String> = code.iter().map(|row| row.iter().map(|dark| if *dark { '1' } else { '0' }).collect()).collect();
        assert_eq!(sum(rows.join("\n").as_bytes()), theirs, "{} bytes", data.len());
    }
    let size = |length: usize| qr::encode(&link(length)).map(|code| code.len()).ok();
    assert_eq!((size(17), size(858), size(859)), (Some(21), Some(97), None));
}
