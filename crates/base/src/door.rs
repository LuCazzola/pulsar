//! A small server on this computer only: the one way in which a browser reaches this program.
//!
//! Each program and each user here can connect to it, and so can a box that shares the network. So it bounds what one
//! request takes of it, in time, in size and in number. It reads a body only for one who asked for that with [`Door::with_bodies`].
use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

use ring::rand::{SecureRandom, SystemRandom};
use rustix::event::{PollFd, PollFlags, Timespec, poll};

use crate::text::sha256;
use crate::{Fault, Result};

/// How long one has to send the whole head of a request, and how long it can be.
const REQUEST_TIME: Duration = Duration::from_secs(5);
const REQUEST_BYTES: usize = 16_384;
/// The requests that are not whole yet. When one more comes, the oldest goes: so connections that somebody keeps open never
/// keep a new one out.
const WAITING: usize = 256;
/// New connections of one look. Each request that waits is read between two looks, so its own bytes come before `WAITING`
/// newer connections can push it out.
const NEW: usize = 32;
const PAUSE: Duration = Duration::from_millis(50);
/// An answer goes to this computer, so one that nobody reads ends soon.
const WRITE_TIME: Duration = Duration::from_secs(1);

pub struct Door {
    listener: TcpListener,
    address: SocketAddr,
    /// The most bytes of a body. 0 reads none.
    bodies: usize,
}

/// One whole request: its head, and its body when the door reads bodies.
pub struct Request(String, Vec<u8>);

impl Request {
    /// The bytes that follow the head, as many as `Content-Length` says.
    pub fn body(&self) -> &[u8] {
        &self.1
    }

    /// The method and the address, as the first line has them.
    pub fn asks(&self) -> (&str, &str) {
        let mut first = self.0.split("\r\n").next().unwrap_or_default().split(' ');
        (first.next().unwrap_or_default(), first.next().unwrap_or_default())
    }

    /// The value of a header that the request has once. None when it has none, or two.
    pub fn header(&self, name: &str) -> Option<&str> {
        let mut found = self.all(name);
        found.next().filter(|_| found.next().is_none())
    }

    /// Whether it has this header at all.
    pub fn has(&self, name: &str) -> bool {
        self.all(name).next().is_some()
    }

    fn all<'a>(&'a self, name: &str) -> impl Iterator<Item = &'a str> {
        let lines = self.0.split("\r\n").skip(1).filter_map(|line| line.split_once(':'));
        lines.filter(move |(its, _)| its.eq_ignore_ascii_case(name)).map(|(_, value)| value.trim())
    }
}

/// A connection whose request is not whole yet.
struct Open {
    stream: TcpStream,
    held: Vec<u8>,
    since: Instant,
}

impl Door {
    /// A free port of this computer.
    pub fn open() -> std::io::Result<Door> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        Ok(Door { listener, address, bodies: 0 })
    }

    /// Read a body of at most `most` bytes. A request that names a longer one is dropped.
    pub fn with_bodies(mut self, most: usize) -> Door {
        self.bodies = most;
        self
    }

    /// The one name that a request may have in `Host`. A page of the web can point its own name at this computer, and the
    /// browser then names that one.
    pub fn host(&self) -> String {
        self.address.to_string()
    }

    pub fn port(&self) -> u16 {
        self.address.port()
    }

    /// Give each whole request to `take`, until `over` says so.
    pub fn serve(&self, mut over: impl FnMut() -> bool, mut take: impl FnMut(Request, TcpStream)) {
        let mut waiting: VecDeque<Open> = VecDeque::new();
        while !over() {
            self.sleep(&waiting);
            for _ in 0..waiting.len() {
                let Some(open) = waiting.pop_front() else { break };
                waiting.extend(read(open, self.bodies, &mut take));
            }
            for _ in 0..NEW {
                match self.listener.accept() {
                    Ok((stream, _)) => {
                        if stream.set_nonblocking(true).is_err() {
                            continue;
                        }
                        let open = Open { stream, held: Vec::new(), since: Instant::now() };
                        waiting.extend(read(open, self.bodies, &mut take));
                        if waiting.len() > WAITING {
                            waiting.pop_front();
                        }
                    }
                    Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                    // Such as no free file: the next look tries again.
                    Err(_) => {
                        waiting.pop_front();
                        thread::sleep(PAUSE);
                        break;
                    }
                }
            }
        }
    }

    /// Wait until something comes, and not longer than a pause.
    fn sleep(&self, waiting: &VecDeque<Open>) {
        let mut all: Vec<PollFd> = waiting.iter().map(|open| PollFd::new(&open.stream, PollFlags::IN)).collect();
        all.push(PollFd::new(&self.listener, PollFlags::IN));
        let pause = Timespec { tv_sec: 0, tv_nsec: PAUSE.subsec_nanos().into() };
        if poll(&mut all, Some(&pause)).is_err() {
            thread::sleep(PAUSE);
        }
    }
}

/// Take what came. Gives the connection back while its request is not whole and its time is not over.
fn read(mut open: Open, bodies: usize, take: &mut impl FnMut(Request, TcpStream)) -> Option<Open> {
    let mut part = [0; 2048];
    loop {
        if let Some(end) = open.held.windows(4).position(|four| four == b"\r\n\r\n") {
            let head = Request(String::from_utf8_lossy(&open.held[..end]).into_owned(), Vec::new());
            let length = match head.header("content-length").filter(|_| bodies > 0) {
                Some(said) => said.parse::<usize>().ok().filter(|length| *length <= bodies)?,
                None => 0,
            };
            let body = &open.held[end + 4..];
            if body.len() >= length {
                let request = Request(head.0, body[..length].to_vec());
                if open.stream.set_nonblocking(false).is_ok() && open.stream.set_write_timeout(Some(WRITE_TIME)).is_ok() {
                    take(request, open.stream);
                }
                return None;
            }
        }
        if open.held.len() > REQUEST_BYTES + bodies || open.since.elapsed() >= REQUEST_TIME {
            return None;
        }
        match open.stream.read(&mut part) {
            Ok(0) => return None,
            Ok(read) => open.held.extend_from_slice(&part[..read]),
            Err(error) if error.kind() == ErrorKind::WouldBlock => return Some(open),
            Err(_) => return None,
        }
    }
}

/// One answer, and the connection ends. `headers` are whole lines, each with its end.
pub fn answer(mut stream: TcpStream, status: &str, headers: &str, body: &[u8]) -> std::io::Result<()> {
    let mut all = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
         Connection: close\r\n{headers}\r\n",
        body.len()
    )
    .into_bytes();
    all.extend_from_slice(body);
    // In one piece, so one who reads once has the whole of a short answer.
    stream.write_all(&all)
}

/// A text that nobody can guess: letters and digits.
pub fn secret() -> Result<String> {
    let mut bytes = [0; 24];
    SystemRandom::new().fill(&mut bytes).map_err(|_| Fault::new("this computer gives no random number"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Whether two texts are the same. How long it takes says nothing about where they differ.
pub fn same(given: &str, secret: &str) -> bool {
    sha256(given.as_bytes()) == sha256(secret.as_bytes())
}
