//! `[environment] setup`: the command that builds the project before a session. It starts what the project's dependencies
//! bring, and it runs outside the sandbox of the coding agent. So it gets a box of its own, and afterwards nothing that binds
//! the session may be another than before.
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use base::places::{self, caches_in, keys};
use base::programs::find;
use base::{Computer, Fault, Result, Table, fail, files, tables};
use serde_json::Value;

use crate::held::{self, Held};
use crate::{Environment, WorkingCopy, bwrap};

/// What leads to the person's desktop and to their other programs.
const DESKTOP: [&str; 5] = ["DBUS_SESSION_BUS_ADDRESS", "XDG_RUNTIME_DIR", "DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY"];
/// Tools that change git's own folder.
const HOOKING: [&str; 5] = ["submodule", "submodules", "lfs", "pre-commit", "husky"];

pub struct Setup<'a> {
    pub repo: &'a str,
    /// `config.toml`, as this computer accepted it.
    pub settings: &'a Table,
    /// The patterns of the files that only a person changes: pulsar's own, and those of `[protect] paths`.
    pub protected: &'a [String],
    /// The file for what the command says.
    pub log: &'a Path,
}

/// The texts of a list in the settings. None when it is not there, and a fault when it is something else.
fn list(of: &Table, name: &str) -> Result<Option<Vec<String>>> {
    let texts = |value: &Value| serde_json::from_value(value.clone()).map_err(|_| Fault::new(format!("`{name}` must be a list of texts")));
    of.get(name).map(texts).transpose()
}

impl Setup<'_> {
    /// Run the command when this role needs it. A fault when it failed, or when it changed what binds the session: then no
    /// session starts.
    pub fn run(&self, computer: &Computer, work: &WorkingCopy, env: &Environment) -> Result<()> {
        let environment = tables::table(self.settings, "environment");
        let setup = match environment.get("setup") {
            None => return Ok(()),
            Some(Value::String(setup)) if setup.is_empty() => return Ok(()),
            Some(Value::String(setup)) => setup,
            Some(_) => return fail("`environment.setup` must be a text"),
        };
        // Who works on an open question needs the project built as the others do.
        let role = match env.role() {
            "research" => "code",
            "challenge" => "review",
            role => role,
        };
        let roles = list(environment, "setup_roles")?.unwrap_or_else(|| ["code", "review"].map(str::to_string).into());
        if !roles.iter().any(|one| one == role) {
            return Ok(());
        }
        let names = held::names(work, self.protected)?;
        let before = Held::now(work, &names)?;
        let log = File::create(self.log).map_err(|error| Fault::at(self.log, error))?;
        let boxed = environment.get("setup_sandbox") != Some(&Value::Bool(false));
        let mut command = self.command(computer, work, env, setup, boxed.then_some(&names))?;
        let same = log.try_clone().map_err(|error| Fault::at(self.log, error))?;
        let status = command.stdin(Stdio::null()).stdout(log).stderr(same).status();
        let status = status.map_err(|error| Fault::new(format!("the setup command did not start: {error}")))?;
        let after = Held::now(work, &names)?;
        let changed = before.changed(&after);
        let hint = if setup.split(|c: char| !c.is_alphanumeric() && c != '-').any(|word| HOOKING.contains(&word)) {
            ". Submodules, git LFS and the hooks of `pre-commit` or `husky` change git's own folder, which a setup may not do: leave that step out"
        } else {
            ""
        };
        if !changed.is_empty() {
            let named = changed[..changed.len().min(8)].join(", ");
            return fail(format!(
                "the setup command changed {named}. That binds the session, or names programs that run outside its sandbox, so no session \
                 starts. A setup changes no hook, no setting of git, no protected file and no instruction file that git has{hint}"
            ));
        }
        if !status.success() {
            let said = files::text(self.log).ok().flatten().unwrap_or_default();
            let last = base::text::plain_line(&base::text::last_line(&said));
            return fail(format!("the setup command failed ({status}): {last}. All that it said is in {}{hint}", self.log.display()));
        }
        Ok(())
    }

    /// `held`: what it may not change, for a command in a box. None when the settings that the person accepted give it the
    /// whole computer.
    fn command(
        &self,
        computer: &Computer,
        work: &WorkingCopy,
        env: &Environment,
        setup: &str,
        held: Option<&Vec<String>>,
    ) -> Result<Command> {
        // No session writes in this cache. A link to a file in it would let one: the package managers copy.
        let cache = computer.state.join("caches").join(self.repo);
        let mut env = env.clone();
        caches_in(&cache).into_iter().for_each(|(name, value)| env.set(name, value));
        env.set("UV_LINK_MODE", "copy");
        env.set("npm_config_package_import_method", "copy");
        let Some(held) = held else {
            let mut command = Command::new("/bin/sh");
            command.args(["-c", setup]).current_dir(work.folder()).env_clear().envs(env.iter());
            return Ok(command);
        };
        let program = find(bwrap::PROGRAM, env.path()).ok_or_else(|| {
            Fault::new("`bwrap` is not installed, and the setup command runs in a box of its own: install the package bubblewrap")
        })?;
        let (environment, sandbox) = (tables::table(self.settings, "environment"), tables::table(self.settings, "sandbox"));
        let open = |key: &str, write: bool| -> Result<Vec<PathBuf>> {
            let paths = list(environment, key)?.unwrap_or_default();
            match paths.iter().find_map(|path| Some((path, places::problem(computer, path, write)?))) {
                Some((path, why)) => fail(format!("environment.{key}: {path} {why}")),
                None => Ok(paths.iter().map(|path| computer.full(path)).collect()),
            }
        };
        let (mut writes, mut reads) = (vec![cache.clone()], open("setup_reads", false)?);
        writes.extend(open("setup_writes", true)?);
        let of_session = list(sandbox, "allow_read")?.unwrap_or_default();
        reads.extend(of_session.iter().filter(|path| places::problem(computer, path, false).is_none()).map(|path| computer.full(path)));
        let mut hidden = keys(computer);
        hidden.extend(list(sandbox, "deny_read")?.unwrap_or_default().iter().map(|path| computer.full(path)));
        let held = held.iter().map(|name| work.folder().join(name)).collect();
        let arguments = bwrap::arguments(computer, setup, &bwrap::Reach { work: work.folder(), writes, reads, hidden, held })?;
        env.set("XDG_CACHE_HOME", cache.join("xdg"));
        env.set("TMPDIR", "/tmp");
        let env = env.without(|name| DESKTOP.contains(&name));
        let mut command = Command::new(program);
        command.args(arguments).current_dir(work.folder()).env_clear().envs(env.iter());
        Ok(command)
    }
}
