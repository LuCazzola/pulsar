//! `scripts/publish.sh`, the owner's command for a release, with a stand-in for GitHub: two bare repositories on the disk,
//! whose hooks refuse a push to `main` of pulsar as GitHub does and can cut any other, and a `gh` that is a script.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use super::{Here, download, program, says, text};

const SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/publish.sh");
const OLD: &str = "0.4.0";
const NEW: &str = "9.0.0";
const INSTALLER: &str = "echo 'checks the seal'\n";

/// What `gh` answers. A file in `$HOME/github` cuts or changes an answer.
const GH: &str = r#"#!/bin/sh
at="$HOME/github"
bare="$HOME/../github-git/LuCazzola/pulsar"
# The value of the option $1 among the arguments after it.
after() { option="$1"; shift; while [ "$1" != "$option" ]; do shift; done; printf '%s' "$2"; }
# The file that stands for the open pull request of the branch $1.
pull() { printf '%s/pull-%s' "$at" "$(printf '%s' "$1" | tr / -)"; }
cut() { grep -qxF "$2" "$at/cut-$1" 2>/dev/null; }
# What GitHub knows of the files: the line of $at/$1, or else $2.
truth() { cat "$at/$1" 2>/dev/null || printf '%s' "$2"; }
# As GitHub: a call that asks with the option $1 for another value than $2 is refused, and one that does not ask is not.
asks() { flag="$1" true="$2"; shift 2; case " $* " in *" $flag $true "*) ;; *" $flag "*) exit 1 ;; esac; }
case "$1 $2" in
"run list")
    case "$*" in *release.yml*) echo '[]'; exit 0 ;; esac
    [ ! -e "$at/cut-checks" ] || exit 1
    red="$(truth red-at none)"
    [ ! -e "$at/red-branch" ] || red="$(git -C "$bare" rev-parse "refs/heads/$(cat "$at/red-branch")" 2>/dev/null)"
    # The runs of `main` itself can have no end yet, while those of a pull request do.
    if [ -e "$at/red" ] || [ "$(after --commit "$@")" = "$red" ]; then echo '[{"status":"completed","conclusion":"failure"}]'
    elif [ -e "$at/main-runs" ] && git -C "$bare" rev-list --first-parent main | grep -qxF "$(after --commit "$@")"; then
        echo '[{"status":"in_progress","conclusion":""}]'
    else echo '[{"status":"completed","conclusion":"success"}]'; fi ;;
"api user") echo Owner ;;
"api repos"*) truth author Owner ;;
"release download")
    [ ! -e "$at/cut-build" ] || exit 1
    while [ "$1" != --dir ]; do shift; done
    cp "$at"/built/* "$2" ;;
"pr list")
    # A pull request of a fork, whose branch has the same name, is listed too.
    own="" fork=""
    [ ! -e "$(pull "$(after --head "$@")")" ] || own='{"number":1,"isCrossRepository":false}'
    [ ! -e "$at/fork" ] || fork='{"number":2,"isCrossRepository":true}'
    printf '[%s]' "$fork${fork:+${own:+,}}$own" | jq -r "$(after --jq "$@")" ;;
"pr create")
    branch="$(after --head "$@")"
    ! cut pr "$branch" || exit 1
    : >"$(pull "$branch")" ;;
"pr merge")
    head="$(after --match-head-commit "$@")"
    ! cut merge "$3" && [ -e "$(pull "$3")" ] && [ "$(git -C "$bare" rev-parse "refs/heads/$3")" = "$head" ] || exit 1
    tree="$(git -C "$bare" merge-tree --write-tree main "$head")" || exit 1
    git -C "$bare" update-ref refs/heads/main "$(git -C "$bare" commit-tree "$tree" -p main -p "$head" -m "Merge $3")"
    git -C "$bare" update-ref -d "refs/heads/$3"
    rm "$(pull "$3")" ;;
"attestation verify")
    [ ! -e "$at/no-command" ] || exit 1
    if [ "$3" = --help ]; then
        # The words of gh 2.108.
        printf '      %s\n' '--repo string' '--signer-workflow string' '--source-digest string' '--source-ref string' '--deny-self-hosted-runners[=true|false] Fail' |
            grep -vF -e " $(truth no-flag none)"
        exit 0
    fi
    [ ! -e "$at/no-attestation" ] || exit 1
    # As GitHub: a machine that the owner of the repository added gets a good attestation too, and only this option refuses it.
    case " $* " in *" --deny-self-hosted-runners "*) [ ! -e "$at/own-machine" ] || exit 1 ;; esac
    asks --source-digest "$(truth built-from "$(git -C "$bare" rev-parse 'refs/tags/v9.0.0^{commit}')")" "$@"
    asks --source-ref "$(truth built-ref refs/tags/v9.0.0)" "$@"
    asks --signer-workflow "$(truth built-by LuCazzola/pulsar/.github/workflows/release.yml)" "$@" ;;
*) exit 1 ;;
esac
"#;

/// The built program. It brings the page out, unless that is cut, and says its version to all else.
fn built() -> Vec<u8> {
    format!(
        "#!/bin/sh\nif [ \"$1\" = page ]; then\n    [ \"$*\" = 'page --bring-out lucazzola-pulsar' ] && [ ! -e \"$HOME/github/cut-page\" ] || exit 1\n    \
         : >\"$HOME/github/page\"\n    exit 0\nfi\necho 'pulsar {NEW}'\n"
    )
    .into_bytes()
}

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
            fs::write(at("home/github/built").join(format!("pulsar-{cpu}-linux")), built()).expect("a built file");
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
                ("release/installer.sh", INSTALLER.into()),
                ("install.sh", "echo 'checks no seal'\n".into()),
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
        // No push goes to `main` of pulsar. Another one is refused while the file of the cut is there: what the script pushes
        // says which step it is.
        let protected = if name == "pulsar" { "[ \"$ref\" != refs/heads/main ] || exit 1\n" } else { "" };
        program(
            &bare.join("hooks/pre-receive"),
            format!(
                "#!/bin/sh\nread -r old new ref\n{protected}case \"$ref\" in refs/tags/*) step=tag ;; *) step=\"{name}: $(git log -1 --format=%s \"$new\")\" ;; esac\n\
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

    /// A commit with the new version beside `main`, with the tag of the release on it.
    fn tag_beside_main(&self) -> String {
        let (seed, bare) = (self.here.path("seed-pulsar"), self.bare("pulsar").display().to_string());
        self.git(&seed, &["checkout", "-qb", "beside"]);
        fs::write(seed.join("Cargo.toml"), format!("[workspace.package]\nversion = \"{NEW}\"\n")).expect("a file");
        self.git(&seed, &["commit", "-qam", "beside main"]);
        self.git(&seed, &["tag", &format!("v{NEW}")]);
        self.git(&seed, &["push", "-q", &bare, &format!("v{NEW}")]);
        self.git(&seed, &["rev-parse", "HEAD"])
    }

    /// `main` of pulsar becomes what the seed has here, as a merge on GitHub would make it.
    fn move_main(&self) {
        let seed = self.here.path("seed-pulsar").display().to_string();
        self.git(&self.bare("pulsar"), &["fetch", "-q", &seed, "HEAD"]);
        self.git(&self.bare("pulsar"), &["update-ref", "refs/heads/main", "FETCH_HEAD"]);
    }

    /// The `main` of both repositories and the tags of pulsar.
    fn published(&self) -> [String; 3] {
        [
            self.git(&self.bare("pulsar"), &["rev-parse", "main"]),
            self.git(&self.bare("skills"), &["rev-parse", "main"]),
            self.git(&self.bare("pulsar"), &["tag", "--list"]),
        ]
    }

    fn publish(&self) -> Output {
        self.command("second").output().expect("sh starts")
    }

    fn cut(&self, name: &str, content: &str) {
        fs::write(self.here.path("home/github").join(name), content).expect("a cut");
    }

    /// Whether a computer would get the new release from the marketplace.
    fn offered(&self) -> bool {
        !self.file("skills", ".claude-plugin/marketplace.json").expect("the marketplace").contains("\"0\"")
    }
}

#[test]
fn one_command_makes_a_release_that_an_update_finds_and_a_cut_leaves_no_half_of_it() {
    let owner = Owner::new();
    let here = &owner.here;
    assert!(here.start(Path::new(super::MINE), &["install"]).status.success());
    owner.cut("fork", "");
    // The tests of each pull request count for its merge: nothing waits for the same files again.
    owner.cut("main-runs", "");
    for (file, content, said) in [
        ("cut-checks", "", "did not list the runs"),
        ("red", "", "is not green"),
        ("cut-push", "pulsar: release: v9.0.0", "did not take the branch release/v9.0.0"),
        ("cut-pr", "release/v9.0.0", "did not open the pull request"),
        ("red-branch", "release/v9.0.0", "is not green"),
        ("cut-merge", "release/v9.0.0", "is not merged yet"),
        ("cut-push", "tag", "did not take the tag"),
        ("cut-build", "", "are not there yet"),
        ("no-attestation", "", "does not attest"),
        ("own-machine", "", "does not attest"),
        ("built-from", "0123456789012345678901234567890123456789", "does not attest"),
        ("built-ref", "refs/heads/other", "does not attest"),
        ("built-by", "LuCazzola/pulsar/.github/workflows/other.yml", "does not attest"),
        ("cut-push", "pulsar: release: v9.0.0, sealed", "did not take the branch release/v9.0.0-sealed"),
        ("cut-pr", "release/v9.0.0-sealed", "did not open the pull request"),
        ("cut-merge", "release/v9.0.0-sealed", "is not merged yet"),
        ("cut-page", "after the seal", "the control page did not come out"),
        ("cut-push", "skills: pulsar v9.0.0", "did not take the release"),
    ] {
        owner.cut(file, content);
        let done = owner.publish();
        assert!(!done.status.success() && text(&done).contains(said), "{file} {content}: {}", text(&done));
        assert!(!owner.offered(), "{file} {content}: a computer gets half a release");
        // `main` has a whole sealed release, or none. Nothing is sealed before GitHub attests the files.
        let (release, sig) = (owner.file("pulsar", ".claude-plugin/release"), owner.file("pulsar", ".claude-plugin/release.sig"));
        assert_eq!(release.is_some(), sig.is_some(), "{file} {content}");
        assert_eq!(release.is_some(), content.starts_with("skills") || file == "cut-page", "{file} {content}");
        // The page is out before a computer can get the version, and not before the seal.
        assert_eq!(here.path("home/github/page").exists(), content.starts_with("skills"), "{file} {content}");
        // The installer that asks for a seal is never public before there is one.
        assert_eq!(owner.file("pulsar", "install.sh").as_deref() == Some(INSTALLER), release.is_some(), "{file} {content}");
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
    // The tag names a commit that `main` had, with the version.
    let tagged = owner.git(&owner.bare("pulsar"), &["rev-parse", "v9.0.0"]);
    assert!(owner.git(&owner.bare("pulsar"), &["rev-list", "--first-parent", "main"]).lines().any(|commit| commit == tagged));
    let market = owner.file("skills", ".claude-plugin/marketplace.json").expect("the marketplace");
    assert!(market.contains("\"ref\": \"main\"") && market.contains(&sealed), "{market}");

    // A third start changes nothing.
    assert!(owner.publish().status.success());
    assert_eq!(owner.git(&owner.bare("pulsar"), &["rev-parse", "main"]), sealed);

    // What a plugin brings from that `main`, an update takes.
    let plugin = here.path("home").join(super::COPIES).join(NEW).join(".claude-plugin");
    fs::create_dir_all(&plugin).expect("a folder");
    fs::write(plugin.join("release"), release).expect("the release");
    fs::write(plugin.join("release.sig"), sig).expect("its seal");
    here.site.put(&download(NEW), &built(), false);
    let done = here.update();
    assert!(done.status.success(), "{}", text(&done));
    assert_eq!(fs::read(here.installed()).expect("it"), built());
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

#[test]
fn a_tag_that_main_never_had_or_that_is_not_green_gets_no_seal() {
    // Only the tag was pushed: the commit is on no branch.
    let owner = Owner::new();
    let beside = owner.tag_beside_main();
    let refused = |said: &str| {
        let before = owner.published();
        let done = owner.publish();
        assert!(!done.status.success() && text(&done).contains(said), "{said}: {}", text(&done));
        assert_eq!(owner.published(), before, "{said}");
        assert!(owner.file("pulsar", ".claude-plugin/release").is_none() && !owner.offered(), "{said}");
    };
    refused("main never had");

    // A merge that keeps nothing of it makes it an ancestor of `main`, but `main` never had it.
    let seed = owner.here.path("seed-pulsar");
    owner.git(&seed, &["checkout", "-q", "main"]);
    owner.git(&seed, &["merge", "-q", "-s", "ours", "-m", "merge", "beside"]);
    owner.move_main();
    refused("main never had");

    // The tagged commit is on `main`, and its tests failed.
    fs::write(seed.join("Cargo.toml"), format!("[workspace.package]\nversion = \"{NEW}\"\n")).expect("a file");
    owner.git(&seed, &["commit", "-qam", "the version"]);
    let tagged = owner.git(&seed, &["rev-parse", "HEAD"]);
    owner.git(&seed, &["commit", "-qm", "later", "--allow-empty"]);
    owner.move_main();
    owner.git(&owner.bare("pulsar"), &["tag", "-f", "v9.0.0", &tagged]);
    assert_ne!(tagged, beside);
    owner.cut("red-at", &tagged);
    refused(&format!("tests.yml is not green for {tagged}"));
}

/// The tag of the release on a merge that `main` had, whose own tests have no end yet. `more` changes the merge itself.
fn a_tagged_merge(owner: &Owner, files: &[&str], behind: bool, more: bool) {
    let seed = owner.here.path("seed-pulsar");
    let write = |file: &str, content: &str| {
        fs::create_dir_all(seed.join(file).parent().expect("a folder")).expect("a folder");
        fs::write(seed.join(file), content).expect("a file");
        owner.git(&seed, &["add", "."]);
    };
    owner.git(&seed, &["checkout", "-qb", "change"]);
    for file in files {
        write(file, &format!("[workspace.package]\nversion = \"{NEW}\"\n"));
    }
    owner.git(&seed, &["commit", "-qm", "the change"]);
    owner.git(&seed, &["checkout", "-q", "main"]);
    if behind {
        write("other", "main went on");
        owner.git(&seed, &["commit", "-qm", "other"]);
    }
    owner.git(&seed, &["merge", "-q", "--no-ff", "--no-commit", "change"]);
    if more {
        write("more", "nobody tested this");
    }
    owner.git(&seed, &["commit", "-qm", "the merge"]);
    owner.move_main();
    owner.git(&owner.bare("pulsar"), &["tag", &format!("v{NEW}"), "main"]);
    owner.cut("main-runs", "");
}

#[test]
fn the_tests_of_a_pull_request_count_for_its_merge_only_with_the_same_files() {
    let owner = Owner::new();
    a_tagged_merge(&owner, &["Cargo.toml"], false, false);
    let done = owner.publish();
    assert!(done.status.success(), "{}", text(&done));

    for (what, behind, more) in [("main went on beside it", true, false), ("the merge has another file", false, true)] {
        let owner = Owner::new();
        a_tagged_merge(&owner, &["Cargo.toml"], behind, more);
        let done = owner.publish();
        assert!(!done.status.success() && text(&done).contains("has no result"), "{what}: {}", text(&done));
        assert!(owner.file("pulsar", ".claude-plugin/release").is_none() && !owner.offered(), "{what}");
    }

    // The pull request of a seal had only the short check. The version is there before it.
    let owner = Owner::new();
    let seed = owner.here.path("seed-pulsar");
    fs::write(seed.join("Cargo.toml"), format!("[workspace.package]\nversion = \"{NEW}\"\n")).expect("a file");
    owner.git(&seed, &["commit", "-qam", "the version"]);
    a_tagged_merge(&owner, &["install.sh", ".claude-plugin/release"], false, false);
    let done = owner.publish();
    assert!(!done.status.success() && text(&done).contains("has no result"), "{}", text(&done));
    assert!(!owner.offered());
}

#[test]
fn an_address_that_github_does_not_know_as_the_owners_stops_the_release_before_it_changes_anything() {
    let owner = Owner::new();
    let before = owner.published();
    for (author, address) in [("", None), ("Stranger", None), ("Owner", Some("new@example.invalid"))] {
        owner.cut("author", author);
        if let Some(address) = address {
            owner.git(&owner.here.path("home"), &["config", "--global", "user.email", address]);
        }
        let done = owner.publish();
        assert!(!done.status.success() && text(&done).contains("does not know the address"), "{author}: {}", text(&done));
        assert_eq!(owner.published(), before, "{author}");
    }
}

#[test]
fn the_short_check_of_a_seal_passes_only_for_the_files_of_its_release() {
    let owner = Owner::new();
    assert!(owner.publish().status.success());
    let checkout = owner.here.path("checkout");
    owner.git(&owner.here.path("home"), &["clone", "-q", &owner.bare("pulsar").display().to_string(), &checkout.display().to_string()]);
    let check = || {
        let path = format!("{}:/usr/bin:/bin", owner.here.path("bin").display());
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/check-seal.sh");
        owner.here.command(Path::new("/bin/sh"), &path).arg(script).current_dir(&checkout).output().expect("sh starts")
    };
    let done = check();
    assert!(done.status.success(), "{}", text(&done));
    let release = fs::read_to_string(checkout.join(".claude-plugin/release")).expect("the release");
    for (file, content, said) in [
        (".claude-plugin/release", release.replace(NEW, "9.0.1"), "has no seal"),
        (".claude-plugin/release.sig", "no seal".into(), "has no seal"),
        ("release/keys", "# none\n".into(), "has no seal"),
        ("Cargo.toml", "[workspace.package]\nversion = \"9.0.1\"\n".into(), "does not name the version 9.0.1"),
        ("install.sh", "echo 'checks no seal'\n".into(), "install.sh is not"),
    ] {
        fs::write(checkout.join(file), content).expect("a change");
        let done = check();
        assert!(!done.status.success() && text(&done).contains(said), "{file}: {}", text(&done));
        owner.git(&checkout, &["checkout", "-q", "--", file]);
    }
    // GitHub has other bytes than the seal names.
    fs::write(owner.here.path("home/github/built/pulsar-x86_64-linux"), says("9.0.1")).expect("other bytes");
    let done = check();
    assert!(!done.status.success() && text(&done).contains("with the digests"), "{}", text(&done));
}

#[test]
fn the_button_starts_nothing_for_an_agent_and_never_holds_the_passphrase() {
    let button = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/release-button.sh");
    let owner = Owner::new();
    let started = owner.here.path("home/started");
    for name in ["zenity", "notify-send", "systemd-run", "systemctl", "journalctl"] {
        program(&owner.here.path("bin").join(name), b"#!/bin/sh\n: >\"$HOME/started\"\n");
    }
    let path = format!("{}:/usr/bin:/bin", owner.here.path("bin").display());
    for args in [&[][..], &["--run", NEW, "key"]] {
        for name in ["PULSAR_CAN", "PULSAR_SESSION", "CLAUDECODE"] {
            for seals in [None, Some(NEW)] {
                let mut command = owner.here.command(Path::new("/bin/sh"), &path);
                command.arg(button).args(args).env(name, "1").envs(seals.map(|version| ("PULSAR_SEALS", version)));
                let done = command.output().expect("sh starts");
                assert!(!done.status.success() && text(&done).contains("agent's session"), "{name}: {}", text(&done));
                assert!(!started.exists(), "{name}: a window opened");
            }
        }
    }
    // The window for the passphrase takes the place of the script, so its answer goes to `ssh-keygen` alone.
    let script = fs::read_to_string(button).expect("the script");
    assert_eq!(script.matches("--password").count(), 1);
    assert!(script.contains("exec zenity --password") && !script.contains("read -s"));
}

#[test]
fn a_gh_without_attestations_stops_the_release_before_it_changes_anything() {
    let owner = Owner::new();
    let before = owner.published();
    for (file, content, said) in [
        ("no-command", "", "has no `gh attestation`"),
        ("no-flag", "--signer-workflow", "has no `--signer-workflow`"),
        ("no-flag", "--source-digest", "has no `--source-digest`"),
        ("no-flag", "--source-ref", "has no `--source-ref`"),
        ("no-flag", "--deny-self-hosted-runners", "has no `--deny-self-hosted-runners`"),
    ] {
        owner.cut(file, content);
        let done = owner.publish();
        assert!(!done.status.success() && text(&done).contains(said), "{file} {content}: {}", text(&done));
        assert_eq!(owner.published(), before, "{file} {content}");
        fs::remove_file(owner.here.path("home/github").join(file)).expect("the cut");
    }
}

#[test]
fn an_installer_without_a_key_stops_the_release_before_it_changes_anything() {
    let owner = Owner::new();
    let seed = owner.here.path("seed-pulsar");
    fs::write(seed.join("release/installer.sh"), "    keys=\"\"\n").expect("a file");
    owner.git(&seed, &["commit", "-qam", "no key"]);
    owner.move_main();
    let before = owner.published();
    let done = owner.publish();
    assert!(!done.status.success() && text(&done).contains("release/installer.sh has no key"), "{}", text(&done));
    assert_eq!(owner.published(), before);
}
