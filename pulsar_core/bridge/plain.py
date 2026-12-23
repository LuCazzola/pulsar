"""A milestone in few words: a short name, one plain sentence, what proves that it is done."""
import re

SHORT_WORDS, SHORT_CHARS, PLAIN_WORDS, LINE_CHARS = 6, 45, 20, 200
SHORT_LINE = re.compile(r"^\*\*Short name:\*\*[ \t]*(.+?)[ \t]*$", re.M)
PLAIN_LINE = re.compile(r"^\*\*In plain words:\*\*[ \t]*(.+?)[ \t]*$", re.M)


def plain_text(text):
    """One line without Markdown's marks."""
    text = re.sub(r"!?\[([^\]\n]*)\]\([^)\n]*\)", r"\1", text)
    return " ".join(re.sub(r"(?<!\w)[*_`]{1,3}(?=\S)|(?<=\S)[*_`]{1,3}(?!\w)", "", text).split())


def first_sentence(text):
    return re.split(r"(?<=[.!?])\s", text.strip(), maxsplit=1)[0]


def line_of(text, most=LINE_CHARS):
    first = next((part.strip() for part in (text or "").splitlines() if part.strip()), "")
    return cut(plain_text(re.sub(r"^([-*#]+|\d+[.)]) +", "", first)), most)


def one_line(value, most, least=1):
    return isinstance(value, str) and least <= len(value.strip()) and len(value) <= most and not re.search(r"[\x00-\x1f\x7f]", value)


def why_of(error):
    """The first line of what went wrong, for a person."""
    return (str(error).removeprefix("pulsar: ").strip().splitlines() or [type(error).__name__])[0]


UNSEEN = "\u200b"  # a space of no width: a person sees no difference, and GitHub and its bots find no name and no command


def quiet(text):
    """Words from the page, for a comment under the owner's name: no `@name` in them calls a person or a
    bot, and no line starts a `/command`, also not after the signs of a list, a heading or a quote. An `&#64;` that
    Markdown makes an `@` of stays as it is typed."""
    text = re.sub(r"&(?=#|commat|sol)", f"&{UNSEEN}", text).replace("@", f"@{UNSEEN}")
    return re.sub(r"^((?:[^\w\n/]|\d+[.)](?=\s)|\[[xX]\])*)/", rf"\1{UNSEEN}/", text, flags=re.M)


def loud(text):
    """The words as the person wrote them, for an agent: a name that it copies holds no unseen sign."""
    return text.replace(f"@{UNSEEN}", "@").replace(f"{UNSEEN}/", "/").replace(f"&{UNSEEN}", "&")


def cut(text, most):
    return text if len(text) <= most else text[:most].rsplit(" ", 1)[0].rstrip(" ,;:-") + "..."


# A pull request says in one line what it means for the person. The report and the merge question use it.
PERSON_LINE = re.compile(r"^[ \t]*(?:[-*+][ \t]+)?[*_]{0,2}For the person:[*_]{0,2}[ \t]*(.*?)[ \t]*$", re.M | re.I)
# What only somebody who followed the work can read.
INSIDE = re.compile(r"`|https?://|#\d|\w\(\)|[^\W_]_[^\W_]|\w/[\w./-]*\.\w")


def sentence_faults(text):
    """What is wrong with one plain sentence for a person who did not follow the work."""
    if not isinstance(text, str) or not text.strip():
        return ["is missing"]
    faults = []
    if not one_line(text, 200):
        faults.append("is one line of 200 characters at most")
    if len(text.split()) > PLAIN_WORDS:
        faults.append(f"has {len(text.split())} words, {PLAIN_WORDS} at most")
    if re.search(r"[.!?]\s+\S", text.strip()):
        faults.append("is one sentence, not more")
    if INSIDE.search(text):
        faults.append("holds no code, path, link or number of an issue: say what changes for the person")
    return faults


def person_line(body):
    """The sentence for the person in the text of a pull request, or "". As it was written, for the check."""
    return next((line for line in PERSON_LINE.findall((body or "").replace("\r\n", "\n")) if line), "")


def words_faults(short, plain):
    """What is wrong with the two lines of a milestone file, one line each."""
    faults = []
    if not short:
        faults.append(f"the short name is missing: a line `Short: <{SHORT_WORDS} words at most>` after the title")
    elif len(short.split()) > SHORT_WORDS or len(short) > SHORT_CHARS:
        faults.append(f"the short name is {SHORT_WORDS} words and {SHORT_CHARS} characters at most, not `{short}`")
    if not plain:
        faults.append("the plain sentence is missing: a line `Plain: <one sentence that a person outside the project understands>` after the title")
    elif len(plain.split()) > PLAIN_WORDS or re.search(r"[.!?]\s+\S", plain):
        faults.append(f"the plain sentence is one sentence of {PLAIN_WORDS} words at most")
    return faults


def without_words(description):
    return PLAIN_LINE.sub("", SHORT_LINE.sub("", description)).strip()


def with_words(short, plain, description):
    """The description as GitHub keeps it: the two lines first, readable there too."""
    return f"**Short name:** {short}\n\n**In plain words:** {plain}\n\n{without_words(description)}"


def words_of(title, description):
    """(short name, plain sentence, done when) of any milestone; from the title and the first
    sentence when it was written before the two lines."""
    description = (description or "").replace("\r\n", "\n")
    short, plain, body = SHORT_LINE.search(description), PLAIN_LINE.search(description), without_words(description)
    if short:
        short = plain_text(short.group(1))
    else:
        short = plain_text(re.split(r"\s*(?::|;|\(| - | – | — )\s*", (title or "").strip())[0] or title or "")
        if len(short.split()) > SHORT_WORDS:
            short = " ".join(short.split()[:SHORT_WORDS]) + "..."
    if plain:
        plain = plain_text(plain.group(1))
    else:
        opening = re.split(r"^#+ ", body, maxsplit=1, flags=re.M)[0]
        paragraph = next((p for p in opening.split("\n\n") if p.strip()), "")
        plain = first_sentence(plain_text(paragraph)) or plain_text(title or "")
    done = re.search(r"^#+ *done when\s*\n(.*?)(?=^#+ |\Z)", body, re.S | re.M | re.I)
    proofs = [cut(plain_text(i), 200) for i in re.findall(r"^[-*] +(.*)", done.group(1), re.M) if i.strip()] if done else []
    return cut(short, SHORT_CHARS + 3), cut(plain, 240), proofs[:12]
