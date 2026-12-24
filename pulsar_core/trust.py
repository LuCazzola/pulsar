"""Who is trusted, and whose a pull request is.

On a public repository anyone can open an issue, write a comment or send a pull request from a fork. Who wrote a
text comes from GitHub's own author data, never from the text. The owner and the agents' app are trusted; other
people only when `[trust]` names them, in `people` or, for more, in `control`. Whoever cannot be determined is not
trusted."""
import functools
import json
import os
import re
from pathlib import Path

from . import common, connectors, consent, repositories

SESSION_FILE = "session.json"  # beside the working copy: what the runner knows of a session, out of its reach
# What each standing may do. Roles for other people, if they come, are decided here alone.
MAY = {"answer": ("owner", "control", "person"), "queue": ("owner", "control", "person", "agents"),
       "control": ("owner", "control")}  # what the control page asks for: starts, pauses, settings, milestones
TAKE_STATES = ("in-progress", "in-review")  # the states a `code` session moves its own task to
QUEUE_STATES = ("ready-for-agent", "in-progress")  # the states that make an issue the agents' work
# How a comment of an agent, or of azimuth's scripts for it, starts. It never makes a text
# trusted: it only says that such a text under the owner's login is no answer of the owner.
RECORD_LINE = re.compile(r"\s*(\*\*[\w .-]+\*\* · |\*\*Verified:\*\*|Blocked by #\d)")

TRUSTED = re.compile(r"([A-Za-z0-9-]+)(?::([1-9][0-9]{0,18}))?")  # an entry of `[trust]`: `login`, or `login:id`
BOT_NAME = re.compile(r"[A-Za-z0-9-]+\[bot\](:[1-9][0-9]*)?")  # a program, as GitHub names it


def trust_settings(config):
    """{"people", "control", "bots", "app"} from config.toml. An entry of another form trusts nobody."""
    trust, app = config.get("trust", {}), config.get("identity", {}).get("github_app", "")
    named = {key: found if isinstance(found := trust.get(key, []), list) else [] for key in ("people", "control")}
    bots = [b.lower() for b in found if isinstance(b, str) and BOT_NAME.fullmatch(b)] if isinstance(found := trust.get("bots", []), list) else []
    return {**{key: [e.lower() for e in found if isinstance(e, str) and TRUSTED.fullmatch(e)] for key, found in named.items()}, "bots": bots,
            "app": f"{app}[bot]" if isinstance(app, str) and app else ""}


def is_named(user, entries):
    """Whether one of the entries is this account. A login can be given up, and somebody else can take
    it; the number of an account stays. So an entry with a number holds for that account alone."""
    return any(user["login"].lower() == login and number in ("", str(user.get("id"))) for login, _, number in (e.partition(":") for e in entries))


def standing(user, policy):
    """"owner", "agents", "control" or "person" (named in that list of `[trust]`), or "" for everybody
    else. `user` is the `user` object of GitHub's answer. An organization that owns the repository
    writes nothing itself, so there only the people named are trusted."""
    login, kind = (user or {}).get("login"), (user or {}).get("type")
    if not isinstance(login, str) or not login:
        return ""
    if kind == "Bot":
        return "agents" if policy.get("app") and login.lower() == policy["app"].lower() else ""
    owner = policy.get("owner") or {}
    if kind != "User":
        return ""
    if owner.get("type") == "User" and owner.get("id") and user.get("id") == owner["id"]:
        return "owner"
    return next((name for name, key in (("control", "control"), ("person", "people")) if is_named(user, policy.get(key, []))), "")


def trust_lines(config, organization, account):
    """(ok, item, detail) of `[trust]` for `pulsar doctor`. `account` gives GitHub's answer about a login."""
    given = {key: config.get("trust", {}).get(key, []) for key in ("people", "control")}
    wrong = [(key, e) for key, found in given.items() for e in (found if isinstance(found, list) else [found])
             if not isinstance(e, str) or not TRUSTED.fullmatch(e)]
    bots = config.get("trust", {}).get("bots", [])
    wrong += [("bots", b) for b in (bots if isinstance(bots, list) else [bots]) if not isinstance(b, str) or not BOT_NAME.fullmatch(b)]
    named, nobody = trust_settings(config), "an organization owns the repository, so nobody {} yet: name the logins in `[trust] {}`"
    owner = [] if organization else ["the owner"]
    out = [(False, "the names in `[trust]`", f"`{key}` takes GitHub logins, `login` or `login:id`, not {entry!r}, which trusts nobody") for key, entry in wrong]
    trusted = list(dict.fromkeys(named["people"] + named["control"]))
    out.append((True if owner or trusted else None, "whose issues and answers the agents take",
                ", ".join([*owner, "the agents", *trusted]) if owner or trusted else nobody.format("is trusted", "people")))
    out.append((True if owner or named["control"] else None, "who controls pulsar from the page",
                ", ".join([*owner, *named["control"]]) or nobody.format("may do that", "control")))
    ids = {}
    for login in (e for e in trusted if ":" not in e):
        try:
            ids[login] = account(login)["id"]
        except common.GH_FAULTS:
            out.append((None, f"the account {login} in `[trust]`", "GitHub does not know it, or gave no answer. Whoever takes this login is trusted: take it out if it is gone"))
    if ids:
        out.append((None, "names in `[trust]` without an id", "a login can go to somebody else, and an id cannot. Write "
                    + ", ".join(f'"{login}:{number}"' for login, number in ids.items())))
    return out


def may(user, policy, act):
    return standing(user, policy) in MAY[act]


def policy_of(checkout, config=None):
    """The trust policy: from the session's file in an agent session, else from the settings that this computer
    accepted, so a merge that names a new person trusts nobody before the yes. The owner always comes from GitHub."""
    note = os.environ.get("PULSAR_SESSION")
    if note:
        policy = json.loads(Path(note).read_text())
    else:
        if config is None:
            config = consent.config_or_nobody(checkout)
        policy = {**trust_settings(config), "scope": config.get("review", {}).get("scope", "agents")}
    policy.setdefault("owner", repositories.gh(checkout, "repos/{owner}/{repo}")["owner"])
    policy.setdefault("me", my_id())
    return policy


@functools.lru_cache
def asked_id():
    return int(repositories.gh(Path.home(), "user")["id"])


def my_id():
    """The id of the account of this computer's own `gh` login, which opens the collection pull request. In an
    organization it is not the owner. 0 when GitHub does not say: then it is asked again the next time."""
    try:
        return asked_id()
    except (*common.GH_FAULTS, TypeError, KeyError, ValueError):
        return 0


def each_page(ask, path, key=""):
    """Every page of a list, which can lie under `key` of the answer. `ask` makes the call."""
    out, page = [], 1
    while True:
        got = ask(f"{path}{'&' if '?' in path else '?'}per_page=100&page={page}")
        if key and (not isinstance(got, dict) or key not in got):  # not the end of the list: nothing is known
            raise ValueError(f"GitHub's answer has no `{key}`")
        got = (got[key] if key else got) or []
        out += got
        if len(got) < 100:
            return out
        page += 1


def gh_all(checkout, path):
    return each_page(lambda one: repositories.gh(checkout, one), path)


# `Comment` is a comment on an issue, one on a line of a pull request, and a review.
EDITORS = "query($ids: [ID!]!) {nodes(ids: $ids) {... on Comment {... on Node {id} lastEditedAt editor {login __typename}}}}"
# `filteredCount`: for a pull request, `totalCount` counts the timeline items of every type.
WRITERS = ("query($ids: [ID!]!) {nodes(ids: $ids) {... on Issue {id lastEditedAt editor {login __typename ... on User {databaseId}} "
           "userContentEdits(first: 100) {totalCount nodes {editor {login __typename ... on User {databaseId}}}} "
           "timelineItems(last: 100, itemTypes: [RENAMED_TITLE_EVENT]) {filteredCount nodes {... on RenamedTitleEvent {actor {login __typename ... on User {databaseId}}}}}} "
           "... on PullRequest {id lastEditedAt editor {login __typename ... on User {databaseId}} "
           "userContentEdits(first: 100) {totalCount nodes {editor {login __typename ... on User {databaseId}}}} "
           "timelineItems(last: 100, itemTypes: [RENAMED_TITLE_EVENT]) {filteredCount nodes {... on RenamedTitleEvent {actor {login __typename ... on User {databaseId}}}}}}}}")


def account_of(user):
    """(login, whether it is a program's). GraphQL writes a bot's login without `[bot]`, and a person can have that very name."""
    login = str((user or {}).get("login") or "").lower()
    return login.removesuffix("[bot]"), login.endswith("[bot]") or (user or {}).get("type", (user or {}).get("__typename")) == "Bot"


def writers_of(ask, issues):
    """{number: [who changed the title or the text besides its author, each with `last`: wrote what is there now]}.
    GitHub goes on to name the author of an issue after somebody else changed it."""
    found, asked = {}, list(issues)
    for part in (asked[i:i + 50] for i in range(0, len(asked), 50)):
        said = ask("graphql", "POST", {"query": WRITERS, "variables": {"ids": [i["node_id"] for i in part]}})
        about = {n["id"]: n for n in ((said or {}).get("data") or {}).get("nodes") or [] if n}
        for issue in part:
            one = about.get(issue["node_id"])
            if one is None:
                raise RuntimeError(f"GitHub did not say who wrote #{issue['number']}")
            edits, titles = one.get("userContentEdits") or {}, one.get("timelineItems") or {}
            hands = [(one.get("editor"), True)] if one.get("lastEditedAt") else []
            hands += [(e.get("editor"), False) for e in edits.get("nodes") or [] if e]
            renames = [t.get("actor") for t in titles.get("nodes") or [] if t]
            hands += [(who, who is renames[-1]) for who in renames]
            if any(part.get(count) != len(part.get("nodes") or []) for part, count in ((edits, "totalCount"), (titles, "filteredCount"))):
                hands.append((None, False))  # more changes than GitHub lists at once, or no count: one can be anybody's
            author = account_of(issue.get("user"))
            found[issue["number"]] = [{"login": h["login"] + ("[bot]" if h.get("__typename") == "Bot" else ""), "type": h.get("__typename", ""), "id": h.get("databaseId"), "last": last}
                                      for h, last in ((h or {"login": "somebody"}, last) for h, last in hands) if account_of(h) != author]
    return found


def changed_by(ask, issue, policy, hands=None):
    """(a stranger who ever wrote in this issue, whether the agents wrote what is there now): the login or "", and
    True or False. A later change of a trusted person can be one box: it does not make the rest theirs.
    `hands`: what `writers_of` said of it already."""
    hands = writers_of(ask, [issue]).get(issue["number"], []) if hands is None else hands
    stranger = next((h["login"] for h in hands if not standing(h, policy)), "")
    return stranger, any(h["last"] and standing(h, policy) == "agents" for h in hands)


def comments_of(checkout, number):
    """The comments of an issue or a pull request, whose `user` is the one who wrote the present text. A
    session's login can change the comment of a person, and GitHub goes on to name that person. A
    comment that somebody else changed is nobody's: its text is left out and answers nothing."""
    return with_writers(checkout, gh_all(checkout, f"repos/{{owner}}/{{repo}}/issues/{number}/comments"))


def with_writers(checkout, found):
    """These comments, each with the one who wrote its present text as its `user`."""
    # A review has no time of its last change, so GitHub is asked about each.
    changed = [c for c in found if ("submitted_at" in c or (c.get("updated_at") or c.get("created_at")) != c.get("created_at"))
               and (c.get("user") or {}).get("type") in ("User", "Bot")]
    for part in (changed[i:i + 100] for i in range(0, len(changed), 100)):
        said = repositories.gh(checkout, "graphql", "POST", {"query": EDITORS, "variables": {"ids": [c["node_id"] for c in part]}})
        about = {n["id"]: n for n in ((said or {}).get("data") or {}).get("nodes") or [] if n}
        for comment in part:
            one, author = about.get(comment["node_id"]), comment["user"]["login"]
            hand = (one or {}).get("editor") or {}
            editor = hand.get("login") or "somebody"
            if not one or one.get("lastEditedAt") and account_of(hand) != account_of(comment["user"]):
                comment["user"] = {"login": f"{editor}, who changed a comment of {author}"}
    return found


def assigned(issue):
    """The person an issue is assigned to, or "". Such an issue is that person's work."""
    return next((u.get("login") or "somebody" for u in issue.get("assignees") or [] if u.get("type") != "Bot"), "")


def is_record(comment, policy):
    """A comment the agents wrote. The app's login says so. One from before the app has the owner's login,
    and so has one of azimuth's scripts that the owner ran: there the header line of RECORD.md tells."""
    who = standing(comment.get("user"), policy)
    return who == "agents" or (who == "owner" and bool(RECORD_LINE.match(comment.get("body") or "")))


def work_ref(name):
    """An agent's own branch, as in the guard."""
    return name.startswith(tuple(p for a in connectors.AGENTS.values() for p in a.branch_prefixes)) or (name.startswith(repositories.PREFIX) and "/" in name[len(repositories.PREFIX):])


def pull_kind(pull, policy):
    """Whose a pull request is, from GitHub's data and never from the branch name alone:
    "agent"; "collection" (the agents' work on its way to the default branch, which the owner or this
    computer's own login opened: everybody who can push can make such a branch); "person", on a
    branch of this repository; "stray" (the app's, on a branch where no agent works); "fork",
    for another repository's branch, whatever its name, and for a head that cannot be read;
    "stranger", for one by somebody who is not trusted: in a public repository everybody can open
    one between two branches that are there already."""
    head, base = pull.get("head") or {}, pull.get("base") or {}
    here, there = (base.get("repo") or {}).get("id"), (head.get("repo") or {}).get("id")
    if not here or here != there:
        return "fork"
    ref, user = head.get("ref", ""), pull.get("user") or {}
    if not standing(user, policy) and not (user.get("id") and user["id"] == policy.get("me")):
        return "stranger"
    if repositories.collection(ref) and (standing(user, policy) == "owner" or user.get("id") and user["id"] == policy.get("me")):
        return "collection"
    if standing(user, policy) == "agents":
        return "agent" if work_ref(ref) else "stray"
    return "person"


STRANGERS = {"fork": "comes from a fork or another repository, whatever its branch is called", "stranger": "was opened by somebody who is not trusted here"}


def title_for_reading(pull, policy):
    """A pull request's title, for a text that a model reads. A stranger's is left out."""
    return "(title left out: opened by somebody who is not trusted)" if pull_kind(pull, policy) in STRANGERS else common.plain_line(pull["title"])


def reviewable(pull, policy):
    """Whether the reviewer decides this pull request."""
    kind = pull_kind(pull, policy)
    return kind == "agent" or (kind == "person" and policy.get("scope") == "all")


A_PERSON = {"control": "person"}  # an agent reads both as a person: neither one's text says more to it

HEADER = re.compile(r"\*\*[\w .-]+\*\* · ")
