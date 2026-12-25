//! Python and Rust side by side, until the Python program goes. Both keep the same things of a session, and draw the same code.
use std::fs;
use std::path::{Path, PathBuf};

use base::programs::{answer_to, command};
use base::systemd::Systemd;
use base::{Computer, Table};
use page::chart::Chart;
use page::item::{Item, What};
use page::store::Store;
use page::{qr, site};
use serde_json::{Value, json};

/// What a script says in JSON, with this input. It finds the Python program, and nothing of the person.
fn python(home: &Path, script: &str, input: &Value) -> Value {
    let top = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let start = "import json, sys\nfrom pathlib import Path\nasked = json.load(sys.stdin)\n";
    let mut python = command("python3", &["-c", &format!("{start}{script}")], Some(&top));
    python
        .env("HOME", home)
        .env("PULSAR_HOME", home.join("state"))
        .env("PULSAR_CONFIG", home.join("config"))
        .env("PYTHONDONTWRITEBYTECODE", "1");
    let said = answer_to(python, input.to_string(), Some(120));
    assert!(said.ok, "{}", said.err);
    serde_json::from_slice(&said.out).expect("JSON")
}

/// How many things were taken, how many were refused, and the index in its order, without the times.
fn kept(home: &Path, taken: u64, refused: u64) -> Value {
    let folder = home.join("state/page/demo/media");
    let text = fs::read_to_string(folder.join("index.json")).expect("the index");
    let index: base::ordered::Ordered<Table> = serde_json::from_str(&text).expect("JSON");
    let without_time = |(id, mut one): (String, Table)| {
        assert!(one.remove("at").is_some_and(|at| at.is_f64()));
        json!([id, one])
    };
    let mut files: Vec<_> = fs::read_dir(folder).expect("the store").flatten().map(|entry| entry.file_name().into_string().ok()).collect();
    files.sort();
    json!({"taken": taken, "refused": refused, "index": index.0.into_iter().map(without_time).collect::<Vec<_>>(), "files": files})
}

fn python_collects(home: &Path, work: &Path) -> Value {
    let script = "from pulsar_core.bridge import show\ntaken, refused = show.collect('demo', Path(asked), 'nightly')\nprint(json.dumps([taken, len(refused)]))";
    let said = python(home, script, &json!(work));
    kept(home, said[0].as_u64().expect("a number"), said[1].as_u64().expect("a number"))
}

fn rust_collects(home: &Path, work: &Path) -> Value {
    let timer = Systemd { units: home.join("units"), live: false };
    let computer = Computer::at(home, home.join("state"), home.join("config"), timer, Vec::new());
    let taken = Store::of(&computer, "demo").collect(work, "nightly").expect("no fault of the runner");
    kept(home, taken.count as u64, taken.refused.len() as u64)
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
fn both_programs_keep_the_same_things() {
    let made = tempfile::tempdir().expect("a folder");
    let at = |name: &str| made.path().join(name);
    for folder in ["work/.pulsar-run/show", "one/state", "two/state"] {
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

    let (one, two) = (python_collects(&at("one"), &session.0), rust_collects(&at("two"), &session.0));
    assert_eq!(one, two);
    assert_eq!((&one["taken"], &one["refused"], one["index"].as_array().map(Vec::len)), (&json!(5), &json!(2), Some(4)), "{one}");

    // Each one goes on where the other one stopped.
    session.note(8, &with(about(7, "image"), json!({"file": gif})));
    session.note(9, &with(about(6, "image"), json!({"file": jpg})));
    let (one, two) = (rust_collects(&at("one"), &session.0), python_collects(&at("two"), &session.0));
    assert_eq!(one, two);
}

#[test]
fn the_numbers_of_an_agent_become_the_same_chart() {
    let made = tempfile::tempdir().expect("a folder");
    // Ties, the ends of each form of a number, and what lies between two of them.
    let numbers = "0, 0.0, 5, 1.5, 100000.5, 100001.5, 1000005, 1000015, 999999.5, 999999.4, 1234567, 0.0001, 0.00001234565, 0.000099999951, 1e-7, -1e-300, \
                   3.123456789, 2.675, -123456.5, 5e-324, 999999499999999, 0.1, 1e14, 12345650000, 0.30000000000000004";
    let text = format!(r#"{{"x": [{numbers}], "type": "bar", "series": [{{"values": [{numbers}], "main": true, "name": ""}}]}}"#);
    let file = made.path().join("c.json");
    fs::write(&file, &text).expect("a file");
    let script = "from pulsar_core.bridge import show\n\
                  item = {'task': 5, 'title': 'A', 'text': 'It is new.', 'kind': 'chart', 'chart': show.read_chart(Path(asked))}\n\
                  print(json.dumps([show.item_fault(item), show.id_of(item), item]))";
    let theirs = python(made.path(), script, &json!(file));
    let chart = Chart::of_agent(text.as_bytes(), "c.json").expect("a chart");
    let ours = Item::new(5, "A".into(), "It is new.".into(), What::Chart(chart)).expect("an item");
    assert_eq!(serde_json::to_value(&ours).expect("JSON"), theirs[2]);
    assert_eq!(json!(["", ours.id()]), json!([theirs[0], theirs[1]]));
}

#[test]
fn a_page_of_ones_own_has_the_same_files_and_a_terminal_shows_the_same_code() {
    let made = tempfile::tempdir().expect("a folder");
    let script = "from pulsar_core.bridge import qr, site\nprint(json.dumps([site.stamp_of(site.files_of(asked)), qr.lines(qr.encode(asked.encode()))]))";
    let code = qr::encode(b"Acme").expect("it fits");
    assert_eq!(json!([site::stamp_of(&site::files_of("Acme")), qr::lines(&code)]), python(made.path(), script, &json!("Acme")));
}

#[test]
fn both_programs_draw_the_same_code() {
    let made = tempfile::tempdir().expect("a folder");
    // The smallest version, both sides of its end, each step in the form up to the largest one, and all bytes.
    let link = |length: usize| (0..length).map(|at| b"https://example.org/#s=Ab9_-"[at * 7 % 28]).collect::<Vec<u8>>();
    let mut all: Vec<Vec<u8>> = [0, 1, 17, 18, 154, 155, 230, 231, 330, 500, 857, 858].map(link).to_vec();
    all.push((0..=255).collect());
    let script = "from pulsar_core.bridge import qr\nprint(json.dumps([[''.join(map(str, row)) for row in qr.encode(bytes(one))] for one in asked]))";
    let theirs = python(made.path(), script, &json!(all));
    for (data, theirs) in all.iter().zip(theirs.as_array().expect("a list")) {
        let code = qr::encode(data).expect("it fits");
        let rows: Vec<String> = code.iter().map(|row| row.iter().map(|dark| if *dark { '1' } else { '0' }).collect()).collect();
        assert_eq!(json!(rows), *theirs, "{} bytes", data.len());
    }
    let size = |length: usize| qr::encode(&link(length)).map(|code| code.len()).ok();
    assert_eq!((size(17), size(858), size(859)), (Some(21), Some(97), None));
}
