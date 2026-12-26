//! A small server of a test stands in for the release page. `release.rs` uses it, and the case of the outside suite that starts
//! from the Python program.
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

/// What the page gives at a path. `cut`: it says the whole length, sends the half and hangs up.
#[derive(Clone)]
struct File {
    bytes: Vec<u8>,
    cut: bool,
}

/// What happens while somebody waits for a file.
type Meanwhile = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct Page {
    meanwhile: BTreeMap<String, Meanwhile>,
    files: BTreeMap<String, File>,
    asked: Vec<String>,
}

pub struct Site {
    pub address: String,
    page: Arc<Mutex<Page>>,
}

impl Site {
    pub fn start() -> Site {
        let server = TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = format!("http://{}", server.local_addr().expect("its address"));
        let page = Arc::new(Mutex::new(Page::default()));
        let shown = page.clone();
        std::thread::spawn(move || {
            for line in server.incoming().flatten() {
                let shown = shown.clone();
                std::thread::spawn(move || answer(line, &shown));
            }
        });
        Site { address, page }
    }

    pub fn put(&self, path: &str, bytes: &[u8], cut: bool) {
        self.page.lock().expect("the page").files.insert(path.to_string(), File { bytes: bytes.to_vec(), cut });
    }

    #[allow(dead_code)] // one test program uses it
    pub fn remove(&self, path: &str) {
        self.page.lock().expect("the page").files.remove(path);
    }

    /// The next one who asks for `path` waits until this is done.
    #[allow(dead_code)] // one test program uses it
    pub fn meanwhile(&self, path: &str, does: impl FnOnce() + Send + 'static) {
        self.page.lock().expect("the page").meanwhile.insert(path.to_string(), Box::new(does));
    }

    #[allow(dead_code)] // one test program uses it
    pub fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.page.lock().expect("the page").asked)
    }
}

/// One request. Each has a thread of its own, so what happens meanwhile can ask the page too.
fn answer(mut line: TcpStream, shown: &Mutex<Page>) {
    let mut heard = BufReader::new(line.try_clone().expect("the line"));
    let mut first = String::new();
    let _ = heard.read_line(&mut first);
    let mut header = String::new();
    while heard.read_line(&mut header).is_ok_and(|length| length > 2) {
        header.clear();
    }
    let path = first.split(' ').nth(1).unwrap_or_default().to_string();
    let (found, meanwhile) = {
        let mut page = shown.lock().expect("the page");
        page.asked.push(path.clone());
        (page.files.get(&path).cloned(), page.meanwhile.remove(&path))
    };
    if let Some(meanwhile) = meanwhile {
        meanwhile();
    }
    let (status, File { bytes, cut }) = found.map_or(("404 Not Found", File { bytes: vec![], cut: false }), |file| ("200 OK", file));
    let _ = write!(line, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len());
    let _ = line.write_all(if cut { &bytes[..bytes.len() / 2] } else { &bytes });
}

pub fn cpu() -> &'static str {
    std::env::consts::ARCH
}

pub fn download(version: &str) -> String {
    format!("/releases/download/v{version}/pulsar-{}-linux", cpu())
}

/// The file of a release with the digest of `program`.
pub fn release(version: &str, program: &[u8]) -> String {
    let sum: String = ring::digest::digest(&ring::digest::SHA256, program).as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
    format!("# of a test\nversion {version}\n{sum} pulsar-{}-linux\n", cpu())
}
