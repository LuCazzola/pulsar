"""A milestone in few words: a short name, one plain sentence, what proves that it is done."""
import re

SHORT_WORDS, SHORT_CHARS, PLAIN_WORDS = 6, 45, 20
SHORT_LINE = re.compile(r"^\*\*Short name:\*\*[ \t]*(.+?)[ \t]*$", re.M)
PLAIN_LINE = re.compile(r"^\*\*In plain words:\*\*[ \t]*(.+?)[ \t]*$", re.M)


def plain_text(text):
    """One line without Markdown's marks."""
    text = re.sub(r"!?\[([^\]\n]*)\]\([^)\n]*\)", r"\1", text)
    return " ".join(re.sub(r"(?<!\w)[*_`]{1,3}(?=\S)|(?<=\S)[*_`]{1,3}(?!\w)", "", text).split())


def first_sentence(text):
    return re.split(r"(?<=[.!?])\s", text.strip(), maxsplit=1)[0]


def cut(text, most):
    return text if len(text) <= most else text[:most].rsplit(" ", 1)[0].rstrip(" ,;:-") + "..."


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
