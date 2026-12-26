//! `scripts/publish.sh`, the owner's command for a release, with a stand-in for GitHub: two bare repositories on the disk,
//! whose hooks can cut a push, and a `gh` that is a script.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use super::{Here, download, program, says, text};

const SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/publish.sh");
const OLD: &str = "0.4.0";
const NEW: &str = "9.0.0";

/// What `gh` answers. A file in `$HOME/github` cuts or changes an answer.
const GH: &str = r#"#!/bin/sh
at="$HOME/github"
case "$1 $2" in
"run list")
    case "$*" in *release.yml*) echo '[]'; exit 0 ;; esac
    [ ! -e "$at/cut-checks" ] || exit 1
    if [ -e "$at/red" ]; then echo '[{"status":"completed","conclusion":"failure"}]'
    else echo '[{"status":"completed","conclusion":"success"}]'; fi ;;
"release download")
    [ ! -e "$at/cut-build" ] || exit 1
    while [ "$1" != --dir ]; do shift; done
    cp "$at"/built/* "$2" ;;
"attestation verify")
    [ "$3" != --help ] || exit 0
    [ ! -e "$at/no-attestation" ] || exit 1
    [ ! -e "$at/built-from" ] || case "$*" in *"--source-digest $(cat "$at/built-from") "*) ;; *) exit 1 ;; esac ;;
*) exit 1 ;;
esac
"#;

struct Owner {
    here: Here,
}

impl Owner {
    fn new() -> Owner {
        let here = Here::new();
        let owner = Owner { here };
        let at = |name: &str| owner.here.path(name);
        program(&at("bin/gh"), GH.as_bytes());
        fs::create_dir_all(at("home/github/built")).expect("a folder");
        for cpu in ["aarch64", "x86_64"] {
            fs::write(at("home/github/built").join(format!("pulsar-{cpu}-linux")), says(NEW)).expect("a built file");
        }
        fs::write(at("home/.gitconfig"), "[user]\n\tname = Owner\n\temail = owner@example.invalid\n[init]\n\tdefaultBranch = main\n")
            .expect("the settings of git");
        let version = format!("version = \"{OLD}\"");
        owner.repository(
            "pulsar",
            &[
                ("Cargo.toml", format!("[workspace.package]\n{version}\n\n[workspace.dependencies]\nbase = {{ path = \"crates/base\", {version} }}\nother = \"0.4.0\"\n")),
                ("crates/desk/Cargo.toml", format!("[package]\n{version}\n")),
                ("Cargo.lock", format!("[[package]]\nname = \"base\"\n{version}\n\n[[package]]\nname = \"other\"\n{version}\nsource = \"registry\"\n")),
                (".claude-plugin/plugin.json", format!("{{\"version\": \"{OLD}\"}}\n")),
                ("templates/pulsar/config.toml", format!("{version}  # of the plugin\n")),
                ("release/keys", owner.here.keys.clone()),
            ],
        );
        owner.repository(
            "skills",
            &[(
                ".claude-plugin/marketplace.json",
                r#"{"plugins": [{"name": "pulsar", "source": {"ref": "v0.4.0", "sha": "0"}}]}"#.to_string(),
            )],
        );
        owner
    }

    /// The bare repository `LuCazzola/<name>` of the stand-in, with these files on `main`.
    fn repository(&self, name: &str, files: &[(&str, String)]) {
        let (bare, seed) = (self.bare(name), self.here.path(&format!("seed-{name}")));
        self.git(self.here.path("home").as_path(), &["init", "-q", "--bare", &bare.display().to_string()]);
        self.git(self.here.path("home").as_path(), &["init", "-q", &seed.display().to_string()]);
        for (file, content) in files {
            fs::create_dir_all(seed.join(file).parent().expect("a folder")).expect("a folder");
            fs::write(seed.join(file), content).expect("a file");
        }
        self.git(&seed, &["add", "."]);
        self.git(&seed, &["commit", "-qm", "seed"]);
        self.git(&seed, &["push", "-q", &bare.display().to_string(), "main"]);
        // A push is refused while the file of the cut is there: what the script pushes says which step it is.
        program(
            &bare.join("hooks/pre-receive"),
            format!(
                "#!/bin/sh\nread -r old new ref\ncase \"$ref\" in refs/tags/*) step=tag ;; *) step=\"{name}: $(git log -1 --format=%s \"$new\")\" ;; esac\n\
                 ! grep -qxF \"$step\" \"$HOME/github/cut-push\" 2>/dev/null\n"
            )
            .as_bytes(),
        );
    }

    fn bare(&self, name: &str) -> PathBuf {
        self.here.path(&format!("github-git/LuCazzola/{name}"))
    }

    fn git(&self, folder: &Path, args: &[&str]) -> String {
        let done =
            self.here.command(Path::new("/usr/bin/git"), "/usr/bin:/bin").current_dir(folder).args(args).output().expect("git starts");
        assert!(done.status.success(), "git {args:?}: {}", text(&done));
        String::from_utf8_lossy(&done.stdout).trim().to_string()
    }

    /// A file on the `main` of a repository, when it is there.
    fn file(&self, name: &str, file: &str) -> Option<String> {
        let mut command = self.here.command(Path::new("/usr/bin/git"), "/usr/bin:/bin");
        let done = command.current_dir(self.bare(name)).args(["show", &format!("main:{file}")]).output().expect("git starts");
        done.status.success().then(|| String::from_utf8_lossy(&done.stdout).into_owned())
    }

    fn command(&self, key: &str) -> Command {
        let path = format!("{}:/usr/bin:/bin", self.here.path("bin").display());
        let mut command = self.here.command(Path::new("/bin/sh"), &path);
        command.arg(SCRIPT).arg(NEW).arg(self.here.path(key));
        command.env("PUBLISH_GIT", self.here.path("github-git")).env("PUBLISH_PAUSE", "0").env("PUBLISH_TRIES", "1");
        command
    }

    fn publish(&self) -> Output {
        self.command("second").output().expect("sh starts")
    }

    fn cut(&self, name: &str, content: &str) {
        fs::write(self.here.path("home/github").join(name), content).expect("a cut");
    }

    /// Whether a computer would get the new release from the marketplace.
    fn offered(&self) -> bool {
        !self.file("skills", ".claude-plugin/marketplace.json").expect("the marketplace").contains("v0.4.0")
    }
}

#[test]
fn one_command_makes_a_release_that_an_update_finds_and_a_cut_leaves_no_half_of_it() {
    let owner = Owner::new();
    let here = &owner.here;
    assert!(here.start(Path::new(super::MINE), &["install"]).status.success());
    for (file, content, said) in [
        ("cut-checks", "", "did not list the runs"),
        ("red", "", "is not green"),
        ("cut-push", "pulsar: release: v9.0.0", "did not take the commit of the version"),
        ("cut-push", "tag", "did not take the tag"),
        ("cut-build", "", "are not there yet"),
        ("no-attestation", "", "does not attest"),
        ("built-from", "0123456789012345678901234567890123456789", "does not attest"),
        ("cut-push", "pulsar: release: v9.0.0, sealed", "did not take the sealed release"),
        ("cut-push", "skills: pulsar v9.0.0", "did not take the release"),
    ] {
        owner.cut(file, content);
        let done = owner.publish();
        assert!(!done.status.success() && text(&done).contains(said), "{file} {content}: {}", text(&done));
        assert!(!owner.offered(), "{file} {content}: a computer gets half a release");
        // `main` has a whole sealed release, or none. Nothing is sealed before GitHub attests the files.
        let (release, sig) = (owner.file("pulsar", ".claude-plugin/release"), owner.file("pulsar", ".claude-plugin/release.sig"));
        assert_eq!(release.is_some(), sig.is_some(), "{file} {content}");
        assert_eq!(release.is_some(), content.starts_with("skills"), "{file} {content}");
        fs::remove_file(here.path("home/github").join(file)).expect("the cut");
    }

    // The same command goes on, and ends.
    let done = owner.publish();
    assert!(done.status.success() && text(&done).contains("released 9.0.0"), "{}", text(&done));
    let read = |file: &str| owner.file("pulsar", file).expect("a file on main");
    assert!(read("Cargo.toml").contains("version = \"9.0.0\"\n\n") && read("Cargo.toml").contains("\"crates/base\", version = \"9.0.0\""));
    assert!(read("Cargo.toml").contains("other = \"0.4.0\""));
    assert_eq!(read("Cargo.lock").matches("9.0.0").count(), 1, "a crate from outside keeps its version");
    for file in ["crates/desk/Cargo.toml", ".claude-plugin/plugin.json", "templates/pulsar/config.toml"] {
        assert!(read(file).contains("9.0.0"), "{file}");
    }
    let (release, sig) = (read(".claude-plugin/release"), read(".claude-plugin/release.sig"));
    let sealed = owner.git(&owner.bare("pulsar"), &["rev-parse", "main"]);
    let market = owner.file("skills", ".claude-plugin/marketplace.json").expect("the marketplace");
    assert!(market.contains("\"v9.0.0\"") && market.contains(&sealed), "{market}");

    // A third start changes nothing.
    assert!(owner.publish().status.success());
    assert_eq!(owner.git(&owner.bare("pulsar"), &["rev-parse", "main"]), sealed);

    // What a plugin brings from that `main`, an update takes.
    let plugin = here.path("home").join(super::COPIES).join(NEW).join(".claude-plugin");
    fs::create_dir_all(&plugin).expect("a folder");
    fs::write(plugin.join("release"), release).expect("the release");
    fs::write(plugin.join("release.sig"), sig).expect("its seal");
    here.site.put(&download(NEW), &says(NEW), false);
    let done = here.update();
    assert!(done.status.success(), "{}", text(&done));
    assert_eq!(fs::read(here.installed()).expect("it"), says(NEW));
}

#[test]
fn a_release_is_not_made_by_an_agent_or_with_a_key_that_no_computer_takes() {
    let owner = Owner::new();
    let main = owner.git(&owner.bare("pulsar"), &["rev-parse", "main"]);
    for name in ["PULSAR_CAN", "PULSAR_SESSION", "CLAUDECODE"] {
        let done = owner.command("second").env(name, "1").output().expect("sh starts");
        assert!(!done.status.success() && text(&done).contains("agent's session"), "{name}: {}", text(&done));
        assert_eq!(owner.git(&owner.bare("pulsar"), &["rev-parse", "main"]), main, "{name}");
    }
    let done = owner.command("stranger").output().expect("sh starts");
    assert!(!done.status.success() && text(&done).contains("not one of release/keys"), "{}", text(&done));
    assert!(owner.file("pulsar", ".claude-plugin/release").is_none() && !owner.offered());
    // Nothing of the passphrase goes through the script: only `ssh-keygen` gets the key's file.
    let script = fs::read_to_string(SCRIPT).expect("the script");
    assert!(!script.contains("read -s") && !script.contains("-P ") && !script.contains("SSH_ASKPASS"));
}
