//! The closed box of a job, as the text of its launcher. What an agent chose is only the command inside the box and names from
//! the person's lists; every flag is fixed here. The box sees the job's code and results, the data (read-only), the GPUs that
//! it got, and nothing else of the computer. Without its program the launcher starts nothing.
use std::sync::LazyLock;

use base::text::pattern;
use base::{Fault, Result};
use regex::Regex;

use crate::place::{Engine, Kind, Place, at_home};
use crate::store::Job;
use crate::there::Seen;

const WORK: &str = "/work";
/// The job's own home lies in its folder, so that programs can write there. `far.sh` makes it.
pub const HOME: &str = ".pulsar-home";
/// Of 512 bytes, or of 1024 in some shells: 50 to 100 MB of a log are kept, and its end.
const LOG_BLOCKS: u32 = 100_000;
/// Seconds between "stop" and the end by force, to write a last checkpoint.
const GRACE: u32 = 30;
const SYSTEM: &[&str] = &["/usr", "/bin", "/sbin", "/lib", "/lib32", "/lib64"];
/// What programs need of /etc. None of these names the computer or a person, nor where it stands, as `localtime` does.
const ETC: &[&str] = &["ld.so.cache", "ld.so.conf", "ld.so.conf.d", "alternatives", "ssl", "ca-certificates", "pki", "OpenCL", "vulkan"];
const ETC_NETWORK: &[&str] = &["resolv.conf", "hosts", "nsswitch.conf"];
const NVIDIA: &[&str] = &["/dev/nvidiactl", "/dev/nvidia-uvm", "/dev/nvidia-uvm-tools"];

/// A word as a shell reads it back, whatever is in it.
fn quote(word: &str) -> String {
    static SAFE: LazyLock<Regex> = LazyLock::new(|| pattern("^[A-Za-z0-9_@%+=:,./-]+$"));
    if SAFE.is_match(word) { word.into() } else { format!("'{}'", word.replace('\'', r#"'"'"'"#)) }
}

/// The words as one line for a shell.
pub fn join(words: &[impl AsRef<str>]) -> String {
    words.iter().map(|word| quote(word.as_ref())).collect::<Vec<_>>().join(" ")
}

/// A command line that grows.
#[derive(Default)]
struct Line(Vec<String>);

impl Line {
    fn add<'a>(&mut self, words: impl IntoIterator<Item = &'a str>) {
        self.0.extend(words.into_iter().map(str::to_string));
    }
}

/// What the text of a launcher is made from.
pub struct Boxed<'a> {
    pub job: &'a Job,
    pub place: &'a Place,
    pub seen: &'a Seen,
}

impl Boxed<'_> {
    fn out(&self) -> String {
        format!("{WORK}/{}", self.job.results)
    }

    fn at(&self, path: &str) -> String {
        at_home(path, &self.seen.home)
    }

    /// The variables inside.
    fn variables(&self) -> Vec<(&'static str, String)> {
        vec![
            ("PATH", "/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin".into()),
            ("HOME", format!("{WORK}/{HOME}")),
            ("USER", "job".into()),
            ("LANG", "C.UTF-8".into()),
            ("PULSAR_JOB", self.job.id.clone()),
            ("PULSAR_OUT", self.out()),
        ]
    }

    /// The folders of the data that the job named: where each lies, and its name in the box.
    fn data(&self) -> Result<Vec<(String, String)>> {
        let folder = |name: &String| {
            let path = self.place.data().get(name).ok_or_else(|| Fault::new(format!("the place does not have the data {name}")))?;
            Ok((self.at(path), format!("/data/{name}")))
        };
        self.job.data.iter().map(folder).collect()
    }

    fn image(&self) -> Result<&str> {
        let pin = self.place.images().get(&self.job.image);
        pin.map(String::as_str).ok_or_else(|| Fault::new(format!("the place does not have the image {}", self.job.image)))
    }

    /// `env -i` around it: the first process in the box is bwrap's own, and its environment can be read there.
    fn bwrap(&self) -> Result<String> {
        let mut line = Line::default();
        line.add(["--unshare-all", "--die-with-parent", "--new-session", "--hostname", "pulsar-job"]);
        line.add(["--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp"]);
        let network = self.place.network();
        line.add(network.then_some("--share-net"));
        let etc = ETC.iter().chain(if network { ETC_NETWORK } else { &[] }).map(|name| format!("/etc/{name}"));
        for path in SYSTEM.iter().map(ToString::to_string).chain(etc) {
            line.add(["--ro-bind-try", &path, &path]);
        }
        for path in self.place.programs().iter().map(|path| self.at(path)) {
            line.add(["--ro-bind", &path, &path]);
        }
        for (from, to) in self.data()? {
            line.add(["--ro-bind", &from, &to]);
        }
        let folder = &self.job.folder;
        line.add(["--bind", &format!("{folder}/work"), WORK, "--bind", &format!("{folder}/out"), &self.out(), "--chdir", WORK]);
        let inside: Vec<String> = self.variables().iter().map(|(name, value)| format!("{name}={value}")).collect();
        Ok(format!(
            "env -i {} ${{1:+\"CUDA_VISIBLE_DEVICES=$visible\"}} bwrap {} \"$@\" -- {}",
            join(&inside),
            join(&line.0),
            join(&self.job.run)
        ))
    }

    /// Docker or Podman.
    fn container(&self) -> Result<String> {
        let (job, engine) = (self.job, self.place.engine());
        let mut line = Line::default();
        line.add([engine.name(), "run", "--rm", "--name", &format!("pulsar-{}", job.id), "--hostname", "pulsar-job"]);
        line.add(["--network", if self.place.network() { "bridge" } else { "none" }]);
        line.add(["--pull", "never", "--log-driver", "none", "--read-only", "--tmpfs", "/tmp:rw,exec,mode=1777", "--ipc", "private"]);
        line.add(["--shm-size", "8g", "--cap-drop", "ALL", "--security-opt", "no-new-privileges", "--pids-limit", "4096"]);
        line.add(["--user", &format!("{}:{}", self.seen.uid, self.seen.gid), "--workdir", WORK, "--entrypoint", "", "--init"]);
        if engine == Engine::Podman {
            line.add(["--userns", "keep-id"]);
        }
        if job.cpus > 0.0 {
            line.add([format!("--cpus={}", job.cpus).as_str()]);
        }
        if job.memory_gb > 0.0 {
            line.add([format!("--memory={}g", job.memory_gb).as_str()]);
        }
        let mut mounts = vec![(format!("{}/work", job.folder), WORK.to_string(), ""), (format!("{}/out", job.folder), self.out(), "")];
        mounts.extend(self.data()?.into_iter().map(|(from, to)| (from, to, ",readonly")));
        for (from, to, how) in mounts {
            line.add(["--mount", &format!("type=bind,source={from},target={to}{how}")]);
        }
        for (name, value) in self.variables() {
            line.add(["--env", &format!("{name}={value}")]);
        }
        if engine == Engine::Podman {
            job.gpu.iter().for_each(|gpu| line.add(["--device", &format!("nvidia.com/gpu={}", gpu.index)]));
        } else if !job.gpu.is_empty() {
            let gpus: Vec<&str> = job.gpu.iter().map(|gpu| gpu.uuid.as_str()).collect();
            line.add(["--gpus", &format!("\"device={}\"", gpus.join(","))]);
        }
        line.add([self.image()?]);
        line.add(job.run.iter().map(String::as_str));
        Ok(join(&line.0))
    }

    fn apptainer(&self) -> Result<String> {
        let mut line = Line::default();
        line.add(["exec", "--containall", "--no-home", "--no-mount", "hostfs,cwd,bind-paths", "--uts", "--hostname", "pulsar-job"]);
        line.add(["--pwd", WORK]);
        if !self.place.network() {
            line.add(["--net", "--network", "none"]);
        }
        line.add((self.job.gpus > 0).then_some("--nv"));
        let folder = &self.job.folder;
        line.add(["--bind", &format!("{folder}/work:{WORK}"), "--bind", &format!("{folder}/out:{}", self.out())]);
        for (from, to) in self.data()? {
            line.add(["--bind", &format!("{from}:{to}:ro")]);
        }
        for (name, value) in self.variables().into_iter().filter(|(name, _)| *name != "HOME") {
            line.add(["--env", &format!("{name}={value}")]);
        }
        let mut run = vec!["env".to_string(), format!("HOME={WORK}/{HOME}")]; // it takes no HOME as an option
        run.extend(self.job.run.iter().cloned());
        // The person's variables, such as APPTAINER_BIND, would add folders to the box.
        Ok(format!(
            "env -i PATH=\"$PATH\" HOME=\"$HOME\" $(command -v apptainer || command -v singularity || echo apptainer) {} \
             ${{1:+--env \"CUDA_VISIBLE_DEVICES=$visible\"}} {} {}",
            join(&line.0),
            quote(&self.at(self.image()?.split('@').next().unwrap_or(""))),
            join(&run)
        ))
    }

    /// The text of `run`. After `seconds` the place itself ends the job, also when this computer is off.
    pub fn launcher(&self, seconds: u64) -> Result<String> {
        let (job, engine, cluster) = (self.job, self.place.engine(), self.place.kind() == Kind::Slurm);
        let mut steps = vec!["set --".to_string()];
        if job.gpus > 0 && engine == Engine::Bwrap {
            let mut devices: Vec<String> = NVIDIA.iter().map(ToString::to_string).collect();
            if cluster {
                devices.push("/dev/nvidia[0-9]*".into());
            } else {
                devices.extend(job.gpu.iter().map(|gpu| format!("/dev/nvidia{}", gpu.minor)));
            }
            steps.push(format!("for d in {}; do [ -e \"$d\" ] && set -- \"$@\" --dev-bind \"$d\" \"$d\"; done", devices.join(" ")));
        } else if job.gpus > 0 && engine == Engine::Apptainer {
            steps.push("set -- gpu".into());
        }
        // A cluster says which GPUs are the job's. Elsewhere the box has only those, so all that it sees are its own.
        steps.push(if cluster {
            "visible=${CUDA_VISIBLE_DEVICES:-$SLURM_JOB_GPUS}".into()
        } else {
            format!("visible={}", (0..job.gpus).map(|number| number.to_string()).collect::<Vec<_>>().join(","))
        });
        let command = match engine {
            Engine::Bwrap => self.bwrap()?,
            Engine::Apptainer => self.apptainer()?,
            Engine::Docker | Engine::Podman => self.container()?,
        };
        let mut start = vec![
            format!("timeout -k {GRACE} {seconds} {command} 9>&- &"),
            "echo $! >pid".into(),
            "wait $!".into(),
            "echo $? >code.part".into(),
        ];
        if matches!(engine, Engine::Docker | Engine::Podman) {
            start.push(format!("{} kill pulsar-{} >/dev/null 2>&1", engine.name(), job.id)); // the client can end before the container does
        }
        if engine == Engine::Apptainer {
            let (path, pin) = self.image()?.split_once("@sha256:").ok_or_else(|| Fault::new("the image is not pinned"))?;
            let same = format!("printf '%s  %s\\n' {pin} {} | sha256sum -c >/dev/null 2>&1", quote(&self.at(path)));
            start.insert(0, format!("if {same}; then"));
            start.push(
                "else echo 'pulsar: the image at this place is not the pinned one, so nothing started'; echo 125 >code.part; fi".into(),
            );
        }
        let mut lines = vec!["#!/bin/sh".to_string(), "umask 077".into(), format!("cd {} || exit 1", quote(&job.folder))];
        if !cluster {
            lines.extend(["exec 9>alive".into(), "flock -n 9 || exit 1".into()]);
        }
        lines.push("hostname >where".into());
        lines.extend(steps);
        lines.push("{".into());
        lines.extend(start);
        lines.extend([
            "} 2>&1 | {".into(),
            format!("  (ulimit -c 0; ulimit -f {LOG_BLOCKS}; exec cat >log) 2>/dev/null"),
            "  tail -c 200000 >log.end".into(),
            "}".into(),
            "mv code.part code".into(),
            String::new(),
        ]);
        Ok(lines.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shell_reads_back_each_word_of_a_command_as_it_was() {
        let words = ["a b", "'", "\"$(echo x)\"", "`echo x`", "a\nb", "a\n", "", "-n", "--bind", "a=b", "~", "*", "\\", "x';echo y;'", "é"];
        let script = format!("printf '%s\\0' {}", join(&words));
        let said = std::process::Command::new("sh").args(["-c", &script]).output().expect("sh starts");
        let read: Vec<&[u8]> = said.stdout.split(|byte| *byte == 0).collect();
        assert_eq!(read[..words.len()], words.map(str::as_bytes));
    }
}
