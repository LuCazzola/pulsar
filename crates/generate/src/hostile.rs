//! Broken and hostile bytes for a reader of data from outside, and what must always hold for it: no panic, an end in time, a
//! bound on the memory, and the same answer for the same bytes.
//!
//! `GENERATE_MINUTES=10` makes a longer run, from the seed in `GENERATE_SEED`, as for the shell commands.
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::Seeded;

/// What a reader makes of some bytes: the value that it takes, in words, or None when it says no.
pub type Read = Option<String>;

/// The longest that one read may take. It is far above what each needs, so that a busy computer fails no case.
const TIME: Duration = Duration::from_secs(10);
/// The most memory that the process of the cases may ever hold, in KiB.
const MEMORY: u64 = 1_500_000;
/// How long the longest input is, about.
const LONG: usize = 100_000;
/// How deep the deepest input is nested.
const DEEP: usize = 100_000;

/// Words that readers give a meaning to.
const WORDS: [&str; 40] = [
    "{",
    "}",
    "[",
    "]",
    "\"",
    "'",
    ":",
    ",",
    "=",
    "\n",
    "\r\n",
    "\\",
    "/",
    "..",
    "-",
    "#",
    "---",
    "<!--",
    "-->",
    "null",
    "true",
    "-1",
    "0",
    "1e999",
    "99999999999999999999",
    "18446744073709551615",
    "\\u0000",
    "\\ud800",
    "\0",
    "\u{202e}",
    "é",
    "𝄞",
    "[a]",
    "[[a]]",
    "a.b.c = 1\n",
    "\"a\":1,",
    "Branch: ",
    "key: value\n",
    "<!-- pulsar-ask {",
    "%",
];
/// What opens one level, and what closes it.
const LEVELS: [(&str, &str); 5] = [("[", "]"), ("{\"a\":", "}"), ("{a=", "}"), ("a.", ""), ("- ", "")];

/// One input: bytes at random, or a good one with one part changed, cut, doubled, nested deep or very long.
pub fn broken(seeded: &mut Seeded, good: &[u8]) -> Vec<u8> {
    let mut out = good.to_vec();
    let at = seeded.below(out.len() + 1);
    let end = at + seeded.below(out.len() - at + 1);
    match seeded.below(40) {
        0 | 1 => (0..seeded.below(200)).map(|_| seeded.below(256) as u8).collect(),
        2..=4 => (0..seeded.below(40)).flat_map(|_| seeded.one_of(&WORDS).bytes()).collect(),
        5..=10 => {
            if let Some(byte) = out.get_mut(at) {
                *byte = seeded.below(256) as u8;
            }
            out
        }
        11..=15 => {
            out.truncate(at);
            out
        }
        16..=19 => {
            out.drain(at..end);
            out
        }
        20..=23 => {
            let part = out[at..end].to_vec();
            out.splice(end..end, part);
            out
        }
        24..=30 => {
            let word = seeded.one_of(&WORDS).bytes();
            out.splice(at..end, word);
            out
        }
        31..=34 => {
            let word = seeded.one_of(&WORDS).bytes();
            out.splice(at..at, word);
            out
        }
        // Another value of the same form: a digit or a letter for another one.
        35..=37 => {
            let places: Vec<usize> = (0..out.len()).filter(|place| out[*place].is_ascii_alphanumeric()).collect();
            if !places.is_empty() {
                let place = places[seeded.below(places.len())];
                out[place] = if out[place].is_ascii_digit() { b'0' + seeded.below(10) as u8 } else { b'a' + seeded.below(26) as u8 };
            }
            out
        }
        38 => {
            let (open, close) = LEVELS[seeded.below(LEVELS.len())];
            let deep = [40, 200, 2_000, DEEP][seeded.below(4)];
            let inside = if seeded.below(2) == 0 { out[at..end].to_vec() } else { b"1".to_vec() };
            let nested = [open.repeat(deep).into_bytes(), inside, close.repeat(deep).into_bytes()].concat();
            out.splice(at..end, nested);
            out
        }
        _ => {
            let part = if at == end { seeded.one_of(&WORDS).as_bytes().to_vec() } else { out[at..end].to_vec() };
            // Most are only long, and a few very long: each of those costs as much as many short ones.
            let most = if seeded.below(3) == 0 { LONG } else { LONG / 50 };
            let long = part.repeat(most / part.len().max(1));
            out.splice(at..at, long);
            out
        }
    }
}

/// A reader on a thread of its own, so that a read that does not end is seen.
struct Watched(mpsc::Sender<Vec<u8>>, mpsc::Receiver<Result<(Read, Read), ()>>);

impl Watched {
    fn new(mut read: impl FnMut(&[u8]) -> Read + Send + 'static) -> Watched {
        let (ask, asked) = mpsc::channel::<Vec<u8>>();
        let (answer, answered) = mpsc::channel();
        std::thread::spawn(move || {
            asked.iter().try_for_each(|input| {
                let twice = catch_unwind(AssertUnwindSafe(|| (read(&input), read(&input))));
                answer.send(twice.map_err(drop))
            })
        });
        Watched(ask, answered)
    }

    /// The value that the reader takes, or why this input fails the case.
    fn try_one(&self, input: &[u8]) -> Result<Read, String> {
        self.0.send(input.to_vec()).map_err(|_| "the reader is gone")?;
        match self.1.recv_timeout(TIME) {
            Ok(Ok((first, second))) if first == second => Ok(first),
            Ok(Ok(_)) => Err("the same bytes give another value when they are read again".into()),
            Ok(Err(())) => Err("a panic".into()),
            Err(why) => Err(format!("no end ({why})")),
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn bytes(hex: &str) -> Option<Vec<u8>> {
    let pairs = hex.as_bytes().chunks(2);
    pairs.map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()).collect()
}

/// The most memory that this process has held, in KiB. None where the system does not tell.
fn peak() -> Option<u64> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|line| line.strip_prefix("VmHWM:"))?.trim().trim_end_matches(" kB").parse().ok()
}

/// How one reader is tried.
pub struct Case<'a> {
    /// Its name in the list of readers.
    pub name: &'a str,
    /// Inputs that it takes.
    pub goods: Vec<Vec<u8>>,
    /// Inputs that failed once, one `<name> <bytes in hex>` a line. Each run tries them first, and adds what fails.
    pub tried: &'a Path,
    /// A folder for the input that is read now: when the process itself dies, the file `<name>.last` there holds it.
    pub last: &'a Path,
    /// How many inputs the short run makes.
    pub inputs: u64,
}

impl Case<'_> {
    /// Fails for a good input that the reader does not take, and for the first input that breaks a rule.
    pub fn run(self, read: impl FnMut(&[u8]) -> Read + Send + 'static) {
        let Case { name, goods, tried, last, inputs } = self;
        let watched = Watched::new(read);
        for good in &goods {
            let taken = watched.try_one(good);
            let said = String::from_utf8_lossy(good);
            assert!(matches!(taken, Ok(Some(_))), "{name} does not take a good input, so the case proves little: {taken:?} for {said}");
        }
        for line in fs::read_to_string(tried).expect("the list of failed inputs").lines() {
            if let Some((of, input)) = line.split_once(' ').filter(|(of, _)| *of == name) {
                let input = bytes(input).expect("bytes in hex");
                watched.try_one(&input).unwrap_or_else(|why| panic!("{of}: an input that failed once fails again: {why}"));
            }
        }

        let number = |name: &str| std::env::var(name).ok().map(|value| value.parse::<u64>().expect("a number"));
        let start = number("GENERATE_SEED").unwrap_or(1);
        let until = number("GENERATE_MINUTES").map(|minutes| Instant::now() + Duration::from_secs(60 * minutes));
        let now = last.join(format!("{name}.last"));
        let (mut seed, mut taken) = (start, 0_u64);
        let mut slowest = (Duration::ZERO, start, 0);
        while seed < start + inputs || until.is_some_and(|until| Instant::now() < until) {
            let mut seeded = Seeded::new(seed);
            let good = goods[seeded.below(goods.len())].clone();
            let input = broken(&mut seeded, &good);
            fs::write(&now, &input).expect("the input of now");
            let begun = Instant::now();
            let tried_now = watched.try_one(&input);
            slowest = slowest.max((begun.elapsed(), seed, input.len()));
            match tried_now {
                Ok(value) => taken += u64::from(value.is_some()),
                Err(why) => {
                    let list = OpenOptions::new().append(true).open(tried);
                    list.and_then(|mut list| writeln!(list, "{name} {}", hex(&input))).expect("the list takes it");
                    let start = String::from_utf8_lossy(&input[..input.len().min(200)]).into_owned();
                    panic!("{name}: {why} for seed {seed}, {} bytes that start with {start:?}", input.len());
                }
            }
            seed += 1;
        }
        let peak = peak().unwrap_or(0);
        let (time, of, long) = slowest;
        println!("{name}: seeds {start} to {}: {} inputs, {taken} taken, peak of the process {peak} KiB", seed - 1, seed - start);
        println!("{name}: the slowest took {time:?}: seed {of}, {long} bytes");
        assert!(peak < MEMORY, "{name}: the process of the cases held {peak} KiB, over {MEMORY}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(folder: &Path, read: impl FnMut(&[u8]) -> Read + Send + 'static) -> Result<(), String> {
        let tried = folder.join("tried");
        fs::write(&tried, "").expect("the list");
        let case = Case { name: "made-up", goods: vec![b"{\"a\":1}".to_vec()], tried: &tried, last: folder, inputs: 300 };
        catch_unwind(AssertUnwindSafe(|| case.run(read))).map_err(|why| why.downcast_ref::<String>().cloned().unwrap_or_default())
    }

    /// The cases are worth nothing when a reader that breaks a rule passes them.
    #[test]
    fn a_reader_that_panics_or_changes_its_mind_fails_with_its_seed() {
        let folder = tempfile::tempdir().expect("a folder");
        let panics = case(folder.path(), |input| {
            assert!(input == b"{\"a\":1}", "a made-up fault");
            Some(String::new())
        });
        assert!(panics.is_err_and(|why| why.contains("a panic for seed 1,")));
        assert!(fs::read_to_string(folder.path().join("tried")).expect("the list").starts_with("made-up "));

        let mut count = 0;
        let changes = case(folder.path(), move |_| {
            count += 1;
            Some(count.to_string())
        });
        assert!(changes.is_err_and(|why| why.contains("another value")));
    }

    #[test]
    fn one_seed_gives_one_input_and_the_bytes_come_back_from_hex() {
        let good = b"{\"a\": [1, 2]}";
        for seed in 0..200 {
            let input = broken(&mut Seeded::new(seed), good);
            assert_eq!(input, broken(&mut Seeded::new(seed), good), "seed {seed}");
            assert_eq!(bytes(&hex(&input)), Some(input));
        }
    }
}
