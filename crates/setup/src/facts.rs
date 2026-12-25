//! What the repository and this computer say by themselves: the checks, the setup command, the hosts, the folders to read.
use std::path::Path;
use std::sync::LazyLock;

use base::ordered::{Json, Ordered};
use base::text::pattern;
use base::{Computer, places, programs};
use regex::Regex;

use crate::material::Material;

/// Where the setup command of a Python project puts its tools.
const VENV: &str = ".venv/bin/";
/// Words of the shell that name no program.
const BUILTINS: [&str; 17] =
    ["cd", "test", "[", "export", "set", "true", "false", "echo", "source", ".", "(", "{", "!", "if", "for", "command", ""];
/// Installed versions of a language under the home folder, which a check only reads.
const TOOL_HOMES: [&str; 8] = [".nvm", ".pyenv", ".rustup", ".volta", ".bun", ".deno", "miniconda3", "anaconda3"];
/// Files that say how the checks work: an agent that changes one can make a check pass.
const PROTECT: [&str; 18] = [
    "CODEOWNERS",
    ".github/CODEOWNERS",
    "pytest.ini",
    "tox.ini",
    "ruff.toml",
    ".ruff.toml",
    "mypy.ini",
    ".flake8",
    ".eslintrc.json",
    ".eslintrc.js",
    "eslint.config.js",
    "eslint.config.mjs",
    "jest.config.js",
    "vitest.config.ts",
    ".pre-commit-config.yaml",
    "clippy.toml",
    "rustfmt.toml",
    ".golangci.yml",
];
const WORKFLOWS: &str = ".github/workflows";

/// A command that checks something, and what: `test`, `lint`, `types` or `build`.
struct Check {
    kind: &'static str,
    command: String,
}

impl Check {
    fn new(kind: &'static str, command: impl Into<String>) -> Check {
        Check { kind, command: command.into() }
    }
}

/// The checks that a repository names, and where they come from.
pub struct Checks {
    pub commands: Ordered<String>,
    /// None when nothing was found, and only a check of the spaces is left.
    pub source: Option<String>,
}

/// What the repository says of itself.
pub struct Facts {
    pub checks: Checks,
    /// The command that makes a fresh copy ready, "" when nothing says one.
    pub setup: String,
    /// The manifests that the setup command comes from, "" without one.
    pub manifests: String,
    pub hosts: Vec<String>,
    /// Folders outside the repository that the tools need.
    pub reads: Vec<String>,
    pub protect: Vec<String>,
}

impl Facts {
    /// `azimuth`: the repository has checks of its own there.
    pub(crate) fn of(computer: &Computer, material: &Material, azimuth: bool) -> Facts {
        let found = Manifests::read(computer, material);
        let (ci, files) = in_workflows(material);
        let checks = if azimuth {
            Checks { commands: Ordered::default(), source: Some("azimuth's own check command".into()) }
        } else if !ci.is_empty() {
            static TOOL: LazyLock<Regex> = LazyLock::new(|| pattern("^(python3? |pytest|ruff|mypy|flake8|pyright)"));
            let mut commands = named(ci);
            if found.venv {
                // The CI has its tools on the PATH. Here they are in the environment that the setup makes.
                commands.0.iter_mut().for_each(|(_, command)| *command = TOOL.replace(command, format!("{VENV}$1")).into_owned());
            }
            Checks { commands, source: Some(format!("the CI: {}", files.join(", "))) }
        } else if !found.checks.is_empty() {
            Checks { commands: named(found.checks), source: Some(found.sources.join(" and ")) }
        } else {
            Checks { commands: Ordered(vec![("whitespace".into(), "git show --check --format= HEAD".into())]), source: None }
        };
        let mut protect: Vec<String> = if material.is_folder(WORKFLOWS) { vec![format!("{WORKFLOWS}/")] } else { Vec::new() };
        protect.extend(PROTECT.iter().filter(|name| material.is_file(name)).map(ToString::to_string));
        Facts {
            checks,
            setup: found.setups.join(" && "),
            manifests: found.sources.join(" and "),
            hosts: found.hosts,
            reads: found.reads,
            protect,
        }
    }

    /// The folders outside the repository that a session needs to read.
    pub fn folders_to_read(&self, computer: &Computer) -> Vec<String> {
        let mut out = vec!["~/.gitconfig".to_string()];
        out.extend(computer.home.join(".config/git").exists().then(|| "~/.config/git".to_string()));
        out.extend(self.reads.iter().cloned());
        for command in self.checks.commands.0.iter().map(|(_, command)| command).chain([&self.setup]) {
            let Some(folder) = tool_in_home(computer, command).map(|tool| folder_of(&tool)) else { continue };
            let top = folder.split('/').nth(1).unwrap_or("").to_string();
            out.push(if TOOL_HOMES.contains(&top.as_str()) { format!("~/{top}") } else { folder });
        }
        let mut once = Vec::new();
        out.into_iter().filter(|path| !closed(computer, path)).for_each(|path| {
            if !once.contains(&path) {
                once.push(path);
            }
        });
        once
    }
}

/// The check commands of the CI's workflows, with the names of their files. It reads the lines with `run:`, and not all of YAML:
/// the person adds what it misses.
fn in_workflows(material: &Material) -> (Vec<Check>, Vec<String>) {
    static RUN: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(\s*)(?:- +)?run:\s*(.*)$"));
    const PACKAGES: &str = "(?:npm|pnpm|yarn)(?: run)?";
    static KINDS: LazyLock<Regex> = LazyLock::new(|| {
        pattern(&format!(
            r"\b(?:(?P<test>pytest|tox|nox|vitest|jest|cargo test|go test|make (?:test|check)|{PACKAGES} test)|(?P<lint>ruff|flake8|eslint|cargo clippy|cargo fmt|go vet|make lint|{PACKAGES} lint)|(?P<types>mypy|pyright|tsc|{PACKAGES} (?:typecheck|type-check))|(?P<build>cargo build|go build|make build|{PACKAGES} build))\b"
        ))
    });
    static INSTALLS: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"\b(pip3?|uv pip|uv tool|npm|pnpm|yarn|apt(-get)?|brew) (install|add|ci)\b"));
    let indent = |line: &str| line.len() - line.trim_start().len();
    let (mut found, mut files) = (Vec::new(), Vec::new());
    for name in material.names(WORKFLOWS) {
        if name == "pulsar-owner.yml" || !name.strip_suffix("ml").is_some_and(|start| start.contains(".y")) {
            continue;
        }
        let text = material.text(&format!("{WORKFLOWS}/{name}"));
        let mut lines = text.lines().peekable();
        while let Some(line) = lines.next() {
            let Some(run) = RUN.captures(line) else { continue };
            let mut block = vec![run[2].trim()];
            if block[0].starts_with(['|', '>']) {
                block.clear();
                while let Some(line) = lines.next_if(|line| line.trim().is_empty() || indent(line) > run[1].len()) {
                    block.push(line.trim());
                }
            }
            for command in block {
                let kind = KINDS
                    .captures(command)
                    .and_then(|its| ["test", "lint", "types", "build"].into_iter().find(|kind| its.name(kind).is_some()));
                let Some(kind) = kind else { continue };
                if command.contains("${{") || command.ends_with('\\') || INSTALLS.is_match(command) {
                    continue;
                }
                let quotes = ['"', '\''];
                found.push(Check::new(kind, if command.starts_with(quotes) { command.trim_matches(quotes) } else { command }));
                if !files.contains(&name) {
                    files.push(name.clone());
                }
            }
        }
    }
    (found, files)
}

/// The commands under the names `test`, `test-2`, `lint` and so on, the same command once.
fn named(checks: Vec<Check>) -> Ordered<String> {
    let mut out = Ordered::<String>::default();
    for Check { kind, command } in checks {
        if out.0.iter().any(|(_, there)| *there == command) {
            continue;
        }
        let mut names = std::iter::once(kind.to_string()).chain((2..).map(|number| format!("{kind}-{number}")));
        let free = names.find(|name| out.get(name).is_none()).unwrap_or_default(); // there is no end of names
        out.0.push((free, command));
    }
    out
}

/// What the manifests say.
#[derive(Default)]
struct Manifests {
    checks: Vec<Check>,
    setups: Vec<String>,
    hosts: Vec<String>,
    reads: Vec<String>,
    sources: Vec<String>,
    /// The tools of Python are in an environment that the setup makes.
    venv: bool,
}

impl Manifests {
    fn read(computer: &Computer, material: &Material) -> Manifests {
        let mut out = Manifests::default();
        out.python(computer, material);
        out.node(material);
        if !material.text("Cargo.toml").is_empty() {
            out.add("Cargo.toml", "cargo fetch", &["index.crates.io", "static.crates.io"]);
            out.checks.push(Check::new("test", "cargo test"));
        }
        if !material.text("go.mod").is_empty() {
            out.add("go.mod", "go mod download", &["proxy.golang.org", "sum.golang.org"]);
            out.checks.extend([Check::new("test", "go test ./..."), Check::new("lint", "go vet ./...")]);
        }
        let makefile = material.text("Makefile");
        let target = ["test", "check"]
            .into_iter()
            .find(|name| makefile.lines().any(|line| line.strip_prefix(name).is_some_and(|rest| rest.starts_with(':'))));
        if let Some(target) = target.filter(|_| out.checks.is_empty()) {
            out.checks.push(Check::new("test", format!("make {target}")));
            out.sources.push("the Makefile".into());
        }
        out
    }

    fn add(&mut self, source: &str, setup: &str, hosts: &[&str]) {
        self.sources.push(source.into());
        self.setups.push(setup.into());
        self.hosts.extend(hosts.iter().map(ToString::to_string));
    }

    fn python(&mut self, computer: &Computer, material: &Material) {
        const LISTS: [&str; 2] = ["requirements.txt", "requirements-dev.txt"];
        let (project, needs) = (material.text("pyproject.toml"), LISTS.map(|name| material.text(name)).concat());
        if project.is_empty() && needs.is_empty() && material.text("setup.py").is_empty() {
            return;
        }
        let wants = |tool: &str| project.contains(tool) || needs.contains(tool);
        let (before, setup) = if !material.text("uv.lock").is_empty() {
            const VERSIONS: &str = "~/.local/share/uv/python";
            self.reads.extend(computer.full(VERSIONS).is_dir().then(|| VERSIONS.to_string()));
            ("uv run ", "uv sync --locked".to_string())
        } else if !material.text("poetry.lock").is_empty() {
            ("poetry run ", "poetry install".to_string())
        } else {
            let lists = LISTS.iter().filter(|name| !material.text(name).is_empty());
            let mut words: Vec<String> = lists.map(|name| format!("-r {name}")).collect();
            if words.is_empty() || project.contains("[build-system]") {
                let has = |extra: &&str| {
                    project.lines().any(|line| line.strip_prefix(*extra).is_some_and(|rest| rest.trim_start().starts_with('=')))
                };
                words.push(
                    ["dev", "test", "tests"].iter().find(|extra| has(extra)).map_or("-e .".into(), |extra| format!("-e '.[{extra}]'")),
                );
            }
            words.extend((wants("pytest") || material.is_folder("tests")).then(|| "pytest".to_string()));
            words.extend(wants("ruff").then(|| "ruff".to_string()));
            self.venv = true;
            let make = "python3 -m venv .venv && echo .venv >> .git/info/exclude && .venv/bin/pip install -q";
            (VENV, format!("{make} {}", words.join(" ")))
        };
        self.add("the Python manifest", &setup, &["pypi.org", "files.pythonhosted.org"]);
        let is_test = |name: &String| name.starts_with("test_") && name.ends_with(".py");
        if wants("pytest") || material.is_file("pytest.ini") || material.names("tests").iter().any(is_test) {
            self.checks.push(Check::new("test", format!("{before}pytest -q")));
        }
        if wants("ruff") || material.is_file("ruff.toml") {
            self.checks.push(Check::new("lint", format!("{before}ruff check")));
        }
    }

    fn node(&mut self, material: &Material) {
        let text = material.text("package.json");
        if text.is_empty() {
            return;
        }
        let has = |name: &str| !material.text(name).is_empty();
        let (tool, setup) = if has("pnpm-lock.yaml") {
            ("pnpm", "pnpm install --frozen-lockfile")
        } else if has("yarn.lock") {
            ("yarn", "yarn install --frozen-lockfile")
        } else if has("package-lock.json") {
            ("npm", "npm ci")
        } else {
            ("npm", "npm install")
        };
        self.add("package.json", setup, &[if tool == "yarn" { "registry.yarnpkg.com" } else { "registry.npmjs.org" }]);
        let about: Json = serde_json::from_str(&text).unwrap_or(Json::Null(()));
        for (name, kind) in [("test", "test"), ("lint", "lint"), ("typecheck", "types"), ("build", "build")] {
            if let Some(Json::Text(script)) = about.get("scripts").and_then(|scripts| scripts.get(name))
                && !script.contains("no test specified")
            {
                self.checks.push(Check::new(kind, format!("{tool} run {name}")));
            }
        }
    }
}

/// The words of a command as a shell splits them, None when a quote has no end.
fn words(command: &str) -> Option<Vec<String>> {
    let (mut out, mut word) = (Vec::new(), None::<String>);
    let mut signs = command.chars();
    while let Some(sign) = signs.next() {
        match sign {
            ' ' | '\t' | '\r' | '\n' => out.extend(word.take()),
            '\'' => {
                let word = word.get_or_insert_default();
                loop {
                    match signs.next()? {
                        '\'' => break,
                        sign => word.push(sign),
                    }
                }
            }
            '"' => {
                let word = word.get_or_insert_default();
                loop {
                    match signs.next()? {
                        '"' => break,
                        '\\' => {
                            let next = signs.next()?;
                            if !['"', '\\'].contains(&next) {
                                word.push('\\');
                            }
                            word.push(next);
                        }
                        sign => word.push(sign),
                    }
                }
            }
            '\\' => word.get_or_insert_default().push(signs.next()?),
            sign => word.get_or_insert_default().push(sign),
        }
    }
    out.extend(word);
    Some(out)
}

/// The program that a command starts, None when that cannot be read.
pub fn first_word(command: &str) -> Option<String> {
    static SETS: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?s)^[A-Za-z_]\w*=.*$"));
    let word = words(command)?.into_iter().find(|word| !SETS.is_match(word))?;
    (!BUILTINS.contains(&word.as_str()) && !word.contains('$')).then_some(word)
}

/// Where a program of this name is on the PATH.
pub fn found(program: &str) -> Option<std::path::PathBuf> {
    programs::find(program, &std::env::var_os("PATH").unwrap_or_default())
}

/// The program that a command starts, as `~/...`, when it is a tool under the home folder.
fn tool_in_home(computer: &Computer, command: &str) -> Option<String> {
    let path = first_word(command).filter(|word| !word.contains('/')).and_then(|word| found(&word))?;
    Some(format!("~/{}", path.strip_prefix(&computer.home).ok()?.to_str()?))
}

fn folder_of(path: &str) -> String {
    Path::new(path).parent().map_or_else(String::new, |folder| folder.display().to_string())
}

/// Whether no session may read this place.
fn closed(computer: &Computer, path: &str) -> bool {
    places::problem(computer, path, false).is_some()
}

/// The programs of these checks that the sandbox hides, because their folder may not be opened.
pub fn hidden_tools(computer: &Computer, checks: &Ordered<String>, deny_read: &[String]) -> Vec<String> {
    if !deny_read.iter().any(|path| path == "~") {
        return Vec::new();
    }
    let tools = checks.0.iter().filter_map(|(_, command)| tool_in_home(computer, command));
    let mut out: Vec<String> = tools.filter(|tool| closed(computer, &folder_of(tool))).collect();
    out.sort();
    out.dedup();
    out
}

/// The time zone of this computer.
pub fn time_zone() -> String {
    let link = Path::new("/etc/localtime").canonicalize().unwrap_or_default();
    link.to_string_lossy().rsplit_once("/zoneinfo/").map_or_else(|| "UTC".into(), |(_, zone)| zone.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_split_as_a_shell_does() {
        assert_eq!(words(r#"a 'b c' "d\"e\n" f\ g ''"#), Some(["a", "b c", "d\"e\\n", "f g", ""].map(String::from).into()));
        assert_eq!((words("a 'b"), words("a \"b\\"), words("a\\")), (None, None, None));
        for (command, word) in [("A=1 B='2 3' make test", Some("make")), ("cd x && make", None), ("$X y", None), ("", None), ("''", None)] {
            assert_eq!(first_word(command).as_deref(), word, "{command}");
        }
    }

    #[test]
    fn a_link_or_a_pipe_of_the_repository_is_not_read() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path().join("repo");
        std::fs::create_dir_all(root.join(".git")).expect("a folder");
        for name in ["repo/mine", "repo/.git/config", "secret"] {
            std::fs::write(folder.path().join(name), "text").expect("a file");
        }
        for (name, to) in [("a", "mine"), ("b", "../secret"), ("c", ".git/config"), ("d", "/dev/zero"), ("e", "nowhere")] {
            std::os::unix::fs::symlink(to, root.join(name)).expect("a link");
        }
        let material = Material::at(&root).expect("a checkout");
        assert_eq!(["a", "b", "c", "d", "e"].map(|name| material.text(name)), ["text", "", "", "", ""]);
    }
}
