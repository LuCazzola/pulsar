"""The coding agent of a step, the account that its sessions use, and the environment that they get."""
import os
import re
from pathlib import Path

from . import common, connectors


def agent_of(step=None):
    """The connector of the coding agent that runs this step: `harness` in the agent's file, or as
    `pulsar set` changed it on this machine."""
    return connectors.agent((step or {}).get("harness", ""))


def account_file(repo, agent=None):
    """The note of the account that a repository's sessions use, one for each coding agent."""
    agent = agent or connectors.agent()
    return common.STATE / "accounts" / (repo if agent.id == connectors.DEFAULT_AGENT else f"{repo}.{agent.id}")


def account_dir(repo, agent=None):
    """The configuration folder, and so the account, that a repository's sessions use: set with
    `pulsar account`, else the coding agent's own default."""
    agent = agent or connectors.agent()
    chosen = account_file(repo, agent)
    if chosen.is_file():
        text = chosen.read_text().strip()
        return agent.default_account() if text == "default" else Path(text)
    return agent.default_account()


def set_account(repo, folder, agent=None):
    agent = agent or connectors.agent()
    note = account_file(repo, agent)
    note.parent.mkdir(parents=True, exist_ok=True)
    default = Path(folder).expanduser().resolve() == agent.default_account().resolve()
    note.write_text(("default" if default else str(folder)) + "\n")


SECRET_NAME = re.compile(r"(PASSWORD|PASSWD|SSHPASS|_PWD)$|^(BW|OP)_SESSION|(^|_)(TOKEN|SECRETS?|PASSWORD|PASSWD|PASSPHRASE|PASS|KEY|APIKEY|CREDENTIALS?|PAT|DSN)(_|$)|^(AWS|AZURE)_|^(DATABASE_URL|DOCKER_HOST|GPG_AGENT_INFO)$|_AUTH_SOCK$", re.I)


def session_env(routine):
    """The environment of an agent session: its role, its account, no key for API billing. Its
    GitHub login comes from `app_session`."""
    # What a person's terminal knows of other services is not for an agent. A timer has none of it either.
    env = {k: v for k, v in os.environ.items() if not SECRET_NAME.search(k) or k.startswith(("PULSAR_", "GIT_CONFIG_"))}
    env.pop("PULSAR_HUMAN", None)
    env["PULSAR_AGENT"] = routine.get("agent", "")
    env["PULSAR_CAN"] = routine.get("can", "code")
    env["PULSAR_TARGET"] = routine.get("target", "")
    # The coding agent and its hooks run git outside the sandbox, also in a folder that the session made.
    # A repository there names no program that git starts, and git fetches nothing by itself. `git status` looks
    # into a repository on the list of files too, and starts the filters that its configuration names.
    count = int(env.get("GIT_CONFIG_COUNT") or 0)
    for key, value in (("core.fsmonitor", "false"), ("diff.ignoreSubmodules", "all"), ("status.submoduleSummary", "false")):
        env.update({f"GIT_CONFIG_KEY_{count}": key, f"GIT_CONFIG_VALUE_{count}": value})
        count += 1
    env.update(GIT_CONFIG_COUNT=str(count), GIT_NO_LAZY_FETCH="1")
    agent = agent_of(routine)
    return agent.environment(env, account_dir(routine["repo"], agent))


def account_mismatch(repo, agent=None):
    """A line when this session or terminal uses another account than the repository's runs."""
    agent = agent or connectors.agent()
    here, runs = agent.session_account(), account_dir(repo, agent)
    if here.resolve() == runs.resolve():
        return ""
    return (f"this session uses the {agent.account_word} in {here}, and pulsar's runs for {repo} use the one in {runs}. "
            f"Nothing changed. To move the runs: pulsar account {here}")
