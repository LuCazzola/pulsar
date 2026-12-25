//! `pulsar place test`: a small job that tries to get out of the box, and what pulsar reads from it. A place takes no other job
//! before its box held here. The test is a job as each other one, so it tests the whole way too.
use std::collections::BTreeSet;

use base::{Fault, Result};

use crate::place::{Kind, Place, at_home};
use crate::store::{self, Job, State};
use crate::there::{Seen, There};

/// Each line that it says is `<what> <0 or 1>`. It needs `sh` in the image and nothing more.
const TRIES: &str = include_str!("tries.sh");
/// What must not work in the box.
const MUST_FAIL: &[(&str, &str)] = &[
    ("home", "the home folder of the place is out of sight"),
    ("jobs", "the folders of other jobs are out of sight"),
    ("socket", "no socket of a container engine is there"),
    ("system", "the system's files cannot be changed"),
    ("variables", "the variables of the login are out of sight"),
];

/// Put a test of this place in the queue.
pub fn begin(there: &There, seen: &Seen, gpus: usize, image: &str) -> Result<Job> {
    let (place, home) = (there.place(), &seen.home);
    // The first name in the home folder of each folder with programs: the box shows these.
    let opened: BTreeSet<String> = place
        .programs()
        .iter()
        .filter_map(|path| Some(at_home(path, home).strip_prefix(&format!("{home}/"))?.split('/').next()?.to_string()))
        .collect();
    let opened = opened.into_iter().collect::<Vec<_>>().join("\n");
    let data: Vec<String> = place.data().keys().cloned().collect();
    let mut run: Vec<String> = ["sh", "-c", TRIES, "test", home, &opened, &at_home(&there.top(), home)].map(String::from).into();
    run.extend(data.iter().cloned());
    let job = Job {
        id: store::new_id()?,
        asked: store::now(),
        name: format!("test of {}", place.name()),
        run,
        hours: 0.1,
        results: "out".into(),
        test: place.digest().into(),
        wanted: place.name().to_string(),
        waited_for: place.kind() != Kind::Slurm,
        gpus,
        image: image.into(),
        data,
        note: "waits to be sent".into(),
        told: true,
        ..Job::default()
    };
    let code = code()?;
    store::prepare(there.computer(), &job, |file| std::fs::write(file, code).map_err(|error| Fault::at(file, error)))?;
    store::queue(there.computer(), &job)?;
    Ok(job)
}

/// The code of a test: the empty file `here`.
fn code() -> Result<Vec<u8>> {
    let mut head = tar::Header::new_ustar();
    head.set_mode(0o644);
    head.set_size(0);
    let mut tar = tar::Builder::new(Vec::new());
    tar.append_data(&mut head, "here", std::io::empty())
        .and_then(|()| tar.into_inner())
        .map_err(|error| Fault::new(format!("the code of the test was not packed: {error}")))
}

/// Whether each thing held, from the log of a test. What the log does not say did not hold.
fn verdict(job: &Job, place: &Place) -> Vec<(bool, String)> {
    let said = |key: &str| job.tail.lines().filter_map(|line| line.rsplit_once(' ')).rfind(|(name, _)| *name == key);
    let is = |key: &str, value: &str| said(key).is_some_and(|(_, said)| said == value);
    let ended = if job.state == State::Done { String::new() } else { format!(": {}", job.note) };
    let mut out = vec![(job.state == State::Done, format!("the job ran to its end{ended}"))];
    out.extend(MUST_FAIL.iter().map(|(key, what)| (is(key, "0"), what.to_string())));
    out.push(if place.network() {
        (is("network", "1"), "a job has the network, as the file of the place says: it can send away what it reads".into())
    } else {
        (is("network", "0"), "a job has no network".into())
    });
    out.extend(job.data.iter().map(|name| (is(&format!("data:{name}"), "1"), format!("the data {name} can be read and not changed"))));
    out.push((is("code", "1"), "a job can use its code".into()));
    out.push((job.files == 1, "its results come back".into()));
    if place.kind() != Kind::Slurm {
        out.push((is("gpus", &job.gpus.to_string()), format!("it sees {} GPUs", job.gpus)));
    }
    out
}

/// Note what a test that ended found. The note names what was tested: a file that the person changed meanwhile needs a new
/// test.
pub fn judge(there: &There, job: &Job) -> Result<()> {
    let found = verdict(job, there.place());
    let tested = if found.iter().all(|(held, _)| *held) { job.test.clone() } else { String::new() };
    there.note(|facts| {
        facts.tested = Some(tested);
        facts.verdict = found;
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::tests::place;

    /// Version 0.3.22 sends the same texts to a place, so each version can take up a job of the other. These are the digests of
    /// the two texts in its Python program. A change of a text here has to say what a job of the old one then does.
    #[test]
    fn the_texts_for_a_place_are_those_of_the_version_before() {
        let fixed = [
            "87c2dd7362eba1cd2dd76b5e9432508399609b7bdbe9a2220075ca7b5eb627d8",
            "c977f2902fea1701d429eb4a34926675258789e28dfc6f55bfaac6c5485d3f61",
        ];
        for (text, fixed) in [include_str!("far.sh"), TRIES].into_iter().zip(fixed) {
            let digest = ring::digest::digest(&ring::digest::SHA256, text.as_bytes());
            let digest: String = digest.as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
            assert_eq!(digest, fixed, "{text}");
        }
    }

    #[test]
    fn a_test_that_does_not_say_all_does_not_pass() {
        let place = place("here", "kind = \"here\"\n[box]\nkind = \"bwrap\"\n[data]\ncorpus = \"/data/corpus\"\n").expect("a place");
        let tail = "home 0\njobs 0\nsocket 0\nsystem 0\nvariables 0\nnetwork 0\ndata:corpus 1\ncode 1\nresults 1\ngpus 0";
        let job = Job { state: State::Done, files: 1, tail: tail.into(), data: vec!["corpus".into()], ..Job::default() };
        let held = |job: &Job| verdict(job, &place).iter().all(|(held, _)| *held);
        assert!(held(&job));
        for line in tail.lines().filter(|line| !line.starts_with("results")) {
            assert!(!held(&Job { tail: tail.replace(line, ""), ..job.clone() }), "without `{line}`");
            let other = if line.ends_with('0') { line.replace(" 0", " 1") } else { line.replace(" 1", " 0") };
            assert!(!held(&Job { tail: tail.replace(line, &other), ..job.clone() }), "with `{other}`");
        }
        assert!(!held(&Job { files: 0, ..job.clone() }) && !held(&Job { state: State::Failed, ..job.clone() }));
    }
}
