//! Which places of this computer the settings of a repository may open to a session.
//!
//! Everybody who can merge writes those settings, so this is the one check of them.
use std::collections::VecDeque;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::text::pattern;
use crate::{Computer, Table, claude_code, files, systemd, tables};

/// Closed also when the open folder lies above one: other programs run what is in it outside any sandbox, or it leads to them.
const TOOLS: &[&str] = &[
    "~/.local/share/pulsar",
    "~/.config/pulsar",
    "~/.local/share/uv/tools",
    "~/.local/share/uv/credentials",
    "~/.local/bin",
    "~/bin",
    "/run",
    "/var/run",
];
/// Logins and keys, closed the same way.
pub const KEYS: &[&str] = &[
    "~/.config/gh",
    "~/.git-credentials",
    "~/.ssh",
    "~/.aws",
    "~/.azure",
    "~/.gnupg",
    "~/.kube",
    "~/.docker",
    "~/.netrc",
    "~/.npmrc",
    "~/.yarnrc.yml",
    "~/.pypirc",
    "~/.pgpass",
    "~/.my.cnf",
    "~/.vault-token",
    "~/.terraform.d",
    "~/.config/gcloud",
    "~/.config/rclone",
    "~/.config/containers",
    "~/.config/op",
    "~/.config/Bitwarden CLI",
    "~/.config/hub",
    "~/.config/glab-cli",
    "~/.config/doctl",
    "~/.config/heroku",
    "~/.fly",
    "~/.config/sops",
    "~/.config/age",
    "~/.config/pypoetry",
    "~/.config/pip",
    "~/.pip",
    "~/.password-store",
    "~/.local/share/keyrings",
    "~/.local/share/kwalletd",
    "~/.pki",
    "~/.mozilla",
    "~/.thunderbird",
    "~/.config/google-chrome",
    "~/.config/chromium",
    "~/.config/BraveSoftware",
    "~/.config/microsoft-edge",
    "~/.config/vivaldi",
    "~/.var/app",
    "~/snap",
    "~/.codex",
    "~/.gemini",
    "~/.config/github-copilot",
    "~/.bash_history",
    "~/.zsh_history",
    "~/.python_history",
    "~/Library/Keychains",
    "~/Library/Application Support",
];
/// What a login, a shell, the desktop, an editor or a terminal starts by itself.
const STARTS: &[&str] = &[
    "~/.bashrc",
    "~/.bash_profile",
    "~/.bash_login",
    "~/.bash_logout",
    "~/.bash_aliases",
    "~/.profile",
    "~/.zshrc",
    "~/.zshenv",
    "~/.zprofile",
    "~/.zlogin",
    "~/.zlogout",
    "~/.pam_environment",
    "~/.xprofile",
    "~/.xsession",
    "~/.xsessionrc",
    "~/.xinitrc",
    "~/.inputrc",
    "~/.config/fish",
    "~/.config/autostart",
    "~/.config/environment.d",
    "~/.config/nvim",
    "~/.config/Code",
    "~/.config/Cursor",
    "~/.config/VSCodium",
    "~/.config/zsh",
    "~/.config/tmux",
    "~/.config/direnv",
    "~/.local/share/applications",
    "~/.local/share/nvim",
    "~/.local/share/dbus-1",
    "~/.vim",
    "~/.vimrc",
    "~/.tmux",
    "~/.tmux.conf",
    "~/.ipython",
    "~/.jupyter",
    "~/.emacs",
    "~/.emacs.d",
    "~/.vscode",
    "~/.vscode-server",
    "~/.cursor",
    "~/.oh-my-zsh",
    "~/.oh-my-bash",
    "~/.gdbinit",
    "~/Library/LaunchAgents",
];
/// These lie in a folder that is good to read, so such a folder is closed only while the file is there.
pub const KEY_FILES: &[&str] = &[
    "~/.config/git/credentials",
    "~/.cargo/credentials",
    "~/.cargo/credentials.toml",
    "~/.cache/huggingface/token",
    "~/.cache/huggingface/stored_tokens",
    "~/.huggingface/token",
];
/// Good to read. Who can write there chooses what the person's own commands run.
const READ_ONLY: &[&str] = &[
    "~/.gitconfig",
    "~/.config/git",
    "~/.local/lib",
    "~/.local/share/uv",
    "~/.cargo/bin",
    "~/.nvm",
    "~/.pyenv",
    "~/.rustup",
    "~/.volta",
    "~/.bun",
    "~/.deno",
    "~/.asdf",
    "~/.fnm",
    "~/.local/share/fnm",
    "~/.local/share/mise",
    "~/.config/mise",
    "~/.sdkman",
    "~/.rbenv",
    "~/.rvm",
    "~/.juliaup",
    "~/.ghcup",
    "~/.elan",
    "~/.opam",
    "~/miniconda3",
    "~/anaconda3",
    "~/miniforge3",
    "~/mambaforge",
    "~/micromamba",
    "~/go/bin",
];
/// The package caches, which hold repositories, by the variable that moves each. No session gets the person's own.
const CACHES: &[(&str, &str)] = &[
    ("UV_CACHE_DIR", "~/.cache/uv"),
    ("PIP_CACHE_DIR", "~/.cache/pip"),
    ("POETRY_CACHE_DIR", "~/.cache/pypoetry"),
    ("npm_config_cache", "~/.npm"),
    ("npm_config_cache_dir", "~/.cache/pnpm"),
    ("npm_config_store_dir", "~/.local/share/pnpm/store"),
    ("YARN_CACHE_FOLDER", "~/.cache/yarn"),
    ("GOMODCACHE", "~/go/pkg/mod"),
    ("GOCACHE", "~/.cache/go-build"),
    ("CARGO_HOME", "~/.cargo"),
];
/// How far a folder is searched for a git repository: a data folder can be large.
const DEPTH: usize = 4;
const FOLDERS_MOST: usize = 20_000;

/// Whether something has this name, also a link that leads nowhere.
fn is_there(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// A path without `.` and `..`, read as text.
fn tidy(path: &Path) -> PathBuf {
    let mut out = PathBuf::from("/");
    for part in path.components() {
        match part {
            Component::Normal(name) => out.push(name),
            Component::ParentDir => drop(out.pop()),
            _ => {}
        }
    }
    out
}

/// A path after all links on it, also where its end is not there yet.
pub fn real(path: &Path) -> PathBuf {
    let (mut out, mut links) = (PathBuf::from("/"), 0);
    let mut left: VecDeque<PathBuf> = path.components().map(|part| PathBuf::from(part.as_os_str())).collect();
    while let Some(part) = left.pop_front() {
        match part.components().next() {
            Some(Component::ParentDir) => drop(out.pop()),
            Some(Component::RootDir) => out = "/".into(),
            Some(Component::Normal(name)) => match fs::read_link(out.join(name)) {
                Ok(to) if links < 40 => {
                    links += 1;
                    to.components().rev().for_each(|part| left.push_front(part.as_os_str().into()));
                }
                _ => out.push(name),
            },
            _ => {}
        }
    }
    out
}

/// A git repository in a folder.
fn repository_below(folder: &Path) -> Option<PathBuf> {
    let (mut wait, mut seen) = (VecDeque::from([(folder.to_path_buf(), 0)]), 0);
    while let Some((at, depth)) = wait.pop_front() {
        let entries: Vec<fs::DirEntry> = fs::read_dir(&at).into_iter().flatten().flatten().collect();
        let has = |name: &str| entries.iter().any(|entry| entry.file_name() == name);
        if has(".git") || has("HEAD") && has("objects") {
            return Some(at); // the second form is one with no checkout
        }
        seen += 1;
        if seen > FOLDERS_MOST {
            return None;
        }
        if depth < DEPTH {
            let folders = entries.iter().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
            wait.extend(folders.map(|entry| (entry.path(), depth + 1)));
        }
    }
    None
}

/// The folders where the jobs of this computer lie. Their logs still hold private names.
fn folders_of_jobs(computer: &Computer) -> Vec<String> {
    let place = |path: PathBuf| {
        let table = tables::parse(&files::text(&path).ok()??).ok()?;
        let folder = tables::text(tables::table(&table, "private"), "folder").to_string();
        (tables::text(&table, "kind") == "here" && folder.starts_with(['/', '~'])).then_some(folder)
    };
    files::with_ending(&computer.config.join("places"), "toml").into_iter().filter_map(place).collect()
}

struct Check<'a>(&'a Computer);

impl Check<'_> {
    /// A place as it is written, and as the disk has it after links. Without the case, because some disks do not tell it apart.
    /// The way over the large letters is for signs that are an `s` only there, such as U+017F and U+1E9E.
    fn forms(&self, path: &Path) -> [PathBuf; 2] {
        let full = tidy(&self.0.full(&path.to_string_lossy()));
        [&full, &real(&full)].map(|form| form.to_string_lossy().to_lowercase().to_uppercase().to_lowercase().into())
    }

    fn within(&self, inner: &Path, outer: &Path) -> bool {
        let outer = self.forms(outer);
        self.forms(inner).iter().any(|inner| outer.iter().any(|outer| inner.starts_with(outer)))
    }

    /// Whether one of the two lies in the other.
    fn touches(&self, path: &Path, places: impl IntoIterator<Item = impl AsRef<Path>>) -> bool {
        places.into_iter().any(|place| self.within(path, place.as_ref()) || self.within(place.as_ref(), path))
    }

    /// Why a session may not read `path`, or with `write` not write it.
    fn problem(&self, path: &Value, write: bool) -> Option<String> {
        static START: LazyLock<Regex> = LazyLock::new(|| pattern("^(~|~?/.*)$"));
        static SIGNS: LazyLock<Regex> = LazyLock::new(|| pattern(r"[*?\[\]{}$\x00-\x1f\x7f]"));
        let text = path.as_str().filter(|text| !text.split('/').any(|part| part == "..") && !text.contains('\n') && START.is_match(text));
        let Some(text) = text else { return Some("must start with ~/ or / and have no `..`".into()) };
        if SIGNS.is_match(text) {
            return Some("must name one folder, with no pattern and no variable".into());
        }
        let (computer, path) = (self.0, Path::new(text));
        if self.touches(path, TOOLS) || self.touches(path, [&computer.state]) {
            return Some("opens a folder of tools or keys that other programs use. Leave it out, or open a cache".into());
        }
        let key_file = |file: &&&str| {
            let file = Path::new(file);
            self.within(path, file) || self.within(file, path) && is_there(&computer.full(&file.to_string_lossy()))
        };
        if self.touches(path, KEYS)
            || self.touches(path, [&computer.config])
            || self.touches(path, folders_of_jobs(computer))
            || self.touches(path, claude_code::private_folders(computer))
            || KEY_FILES.iter().find(key_file).is_some()
        {
            return Some("opens a login or a key. Leave it out".into());
        }
        if self.touches(path, STARTS) || self.touches(path, systemd::START_FOLDERS) {
            return Some("opens a file that starts programs when you log in. Leave it out".into());
        }
        if !write {
            return None;
        }
        if self.touches(path, READ_ONLY) {
            return Some("opens programs or settings that your own commands use. A session may read it and not write it".into());
        }
        let full = real(&tidy(&computer.full(text)));
        if full.ancestors().any(|at| at.file_name().is_some_and(|name| name == ".git")) || full.join(".git").exists() {
            return Some(
                "opens a git repository: what is written there runs with your next git command. Open the one folder in it that holds the data".into(),
            );
        }
        if CACHES.iter().any(|(_, cache)| self.within(path, Path::new(cache))) {
            return None;
        }
        let found = repository_below(&full)?;
        Some(format!(
            "holds the git repository {}: what is written there runs with your next git command. Open a folder that holds data alone",
            found.display()
        ))
    }
}

/// Why a session may not read this path, or with `write` not write it. None when it may.
pub fn problem(computer: &Computer, path: &str, write: bool) -> Option<String> {
    Check(computer).problem(&path.into(), write)
}

/// Every place of a login or a key. The setup command does not see them, also inside a folder that the settings open.
pub fn keys(computer: &Computer) -> Vec<PathBuf> {
    let named = KEYS.iter().chain(KEY_FILES).chain(&["~/.local/share/uv/credentials"]).map(|path| computer.full(path));
    let jobs = folders_of_jobs(computer).into_iter().map(|path| computer.full(&path));
    let own = [computer.config.clone(), computer.state.clone()];
    named.chain(jobs).chain(own).chain(claude_code::private_folders(computer)).collect()
}

/// What no tool of a session reads, whatever the settings say: the person's own logins, the keys and the state of pulsar, and
/// the folders of jobs. A session gets its own part of the state back.
pub fn hidden(computer: &Computer) -> Vec<String> {
    let own = [&computer.config, &computer.state].map(|path| path.display().to_string());
    let named = ["~/.config/gh", "~/.git-credentials", "~/.config/git/credentials", "~/.ssh"].map(str::to_string);
    own.into_iter().chain(named).chain(folders_of_jobs(computer)).collect()
}

/// The package caches of the person that are on this computer.
pub fn caches_here(computer: &Computer) -> Vec<PathBuf> {
    CACHES.iter().map(|(_, cache)| computer.full(cache)).filter(|cache| cache.exists()).collect()
}

/// Whether this place lies in a package cache of the person.
pub fn in_a_cache(computer: &Computer, path: &str) -> bool {
    CACHES.iter().any(|(_, cache)| Check(computer).within(Path::new(path), Path::new(cache)))
}

/// The variables that keep every package cache in `folder`.
pub fn caches_in(folder: &Path) -> Vec<(&'static str, String)> {
    let mut out: Vec<_> = CACHES.iter().map(|(name, _)| (*name, folder.join(name).display().to_string())).collect();
    out.extend([("POETRY_VIRTUALENVS_IN_PROJECT", "true".into()), ("GOFLAGS", "-modcacherw".into())]);
    out
}

/// One line for each place in `[sandbox]` that no session may get.
pub fn problems(computer: &Computer, sandbox: &Table) -> Vec<String> {
    let mut out = Vec::new();
    for key in ["allow_read", "allow_write"] {
        match sandbox.get(key) {
            None => {}
            Some(Value::Array(places)) => out.extend(places.iter().filter_map(|path| {
                let why = Check(computer).problem(path, key == "allow_write")?;
                Some(format!("sandbox.{key}: {} {why}", path.as_str().map_or_else(|| path.to_string(), str::to_string)))
            })),
            Some(_) => out.push(format!("sandbox.{key}: must be a list")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::systemd::Systemd;

    #[test]
    fn a_setting_opens_no_key_no_tool_and_no_repository() {
        let folder = tempfile::tempdir().expect("a folder");
        let home = folder.path().join("home");
        for name in ["data", "code/thing/.git", ".cargo/bin", ".cache/uv", ".config/git", ".claude-work"] {
            fs::create_dir_all(home.join(name)).expect("a folder");
        }
        std::os::unix::fs::symlink(home.join(".ssh"), home.join("innocent")).expect("a link that leads nowhere yet");
        let timer = Systemd { units: home.join("units"), live: false };
        let computer = Computer::at(&home, home.join("state"), home.join("keys"), timer, Vec::new());
        let ask = |key: &str, path: Value| problems(&computer, tables::table(json!({"s": {key: [path]}}).as_object().expect("it"), "s"));
        for path in ["~/data", "~/.cargo/bin", "~/.config/git", "/opt/tools"] {
            assert_eq!(ask("allow_read", path.into()), [""; 0], "{path}");
        }
        for path in ["~/data", "~/.cache/uv", "~/code/thing/data"] {
            assert_eq!(ask("allow_write", path.into()), [""; 0], "{path}");
        }
        for path in [
            "~",
            "/",
            "~/.ssh",
            "~/.SSH/id",
            "~/.\u{17f}sh", // these two signs are an s and two of them, once the case is gone
            "~/.\u{1e9e}h",
            "~/innocent",
            "~/state/x",
            "~/keys",
            "~/.claude-work/x",
            "~/.local/bin",
            "~/.bashrc",
            "~/.config",
            "~/.config/systemd/user",
            "~/data/../.ssh",
            "data",
            "~other/x",
            "~/d*",
            "$HOME/data",
            "",
        ] {
            assert_eq!(ask("allow_read", path.into()).len(), 1, "{path}");
        }
        for path in ["~/code", "~/code/thing", "~/code/thing/.git/hooks", "~/.cargo/bin"] {
            assert_eq!(ask("allow_write", path.into()).len(), 1, "{path}");
        }
        for way in ["/proc/self/root", "/proc/thread-self/root"] {
            let path = format!("{way}{}/.ssh", home.display());
            assert_eq!(ask("allow_read", path.clone().into()).len(), 1, "{path}");
        }
        assert_eq!(ask("allow_read", json!(7)).len(), 1);
        fs::write(home.join(".config/git/credentials"), "x").expect("a key");
        assert_eq!(ask("allow_read", "~/.config/git".into()).len(), 1, "it holds a login now");
        assert_eq!(problems(&computer, json!({"allow_read": "~/data"}).as_object().expect("it")).len(), 1);
    }

    #[test]
    fn the_folder_of_the_jobs_here_is_shut_to_sessions() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = |name: &str| folder.path().join(name);
        fs::create_dir_all(at("keys/places")).expect("a folder");
        let timer = Systemd { units: at("units"), live: false };
        let computer = Computer::at(&at("home"), at("state"), at("keys"), timer, Vec::new());
        assert_eq!(problem(&computer, "/srv/jobs", false), None);
        fs::write(at("keys/places/near.toml"), "kind = \"here\"\n[private]\nfolder = \"/srv/jobs\"\n").expect("a place");
        for path in ["/srv/jobs", "/srv/jobs/j1/log", "/srv"] {
            assert!(problem(&computer, path, false).is_some(), "{path}");
        }
        assert!(hidden(&computer).contains(&"/srv/jobs".to_string()));
        assert!(keys(&computer).contains(&PathBuf::from("/srv/jobs")));
    }

    #[test]
    fn a_setting_opens_no_start_file_no_socket_and_writes_no_program_of_the_person() {
        let folder = tempfile::tempdir().expect("a folder");
        let home = folder.path().join("home");
        for name in ["data", ".config/git", ".local/share/uv/python", ".nvm"] {
            fs::create_dir_all(home.join(name)).expect("a folder");
        }
        let timer = Systemd { units: home.join("units"), live: false };
        let computer = Computer::at(&home, home.join("state"), home.join("keys"), timer, Vec::new());
        let ask = |key: &str, path: &str| problems(&computer, json!({key: [path]}).as_object().expect("it"));
        let closed = ["~/.netrc", "~/.gnupg", "~/.zshenv", "~/.config/autostart", "/run", "//run", "~/.claude", "~/.local/share"];
        for key in ["allow_read", "allow_write"] {
            assert_eq!(ask(key, "~/data"), [""; 0], "{key}");
            for path in closed {
                assert_eq!(ask(key, path).len(), 1, "{key} {path}");
            }
        }
        for path in ["~/.gitconfig", "~/.config/git", "~/.local/share/uv/python", "~/.nvm"] {
            assert_eq!(ask("allow_read", path), [""; 0], "{path}");
            assert_eq!(ask("allow_write", path).len(), 1, "{path}");
        }
    }
}
