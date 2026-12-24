"""How the program's lines look in a terminal: a colored mark for each result, with the rest indented.

The program prints plain text: `pass  <what>: <detail>`. Sessions, tests and logs read it as it is.
`start` changes only what goes to a person's terminal, so no print elsewhere knows about color."""
import os
import re
import shutil
import sys

GREEN, RED, YELLOW, CYAN, DIM, BOLD = "1;32", "1;31", "1;33", "1;36", "2", "1"
MARKS = {"pass": ("PASS", GREEN), "FAIL": ("FAIL", RED), "note": ("NOTE", YELLOW), "you": ("YOU ", CYAN),
         "todo": ("TODO", YELLOW), "wait": ("WAIT", DIM), "ready": ("PASS", GREEN), "NOT READY": ("FAIL", RED)}
MARK = re.compile(rf"({'|'.join(MARKS)})  +(\S.*)")
WORDS = re.compile(r"`[^`]+`\S*|\S+")
SPECIAL = re.compile(r"`([^`]+)`|(https?://[^\s`\"]*[^\s`\".,:;)])|(\[Y/n\])")
on = False


def color(code, words):
    return f"\x1b[{code}m{words}\x1b[0m" if words else ""


def strong(words):
    """Words that the person needs most, such as a code to type."""
    return color(YELLOW, words) if on else words


def words_of(line):
    """Commands and addresses stand out. The characters stay, so a copy is still exact."""
    return SPECIAL.sub(lambda m: color(DIM, m[0]) if m[3] else color(CYAN if m[1] else "4;36", m[0]), line)


def folded(line, indent, width):
    """The line's words in rows that fit beside the indent. A command between backticks stays whole."""
    rows = [""]
    for word in WORDS.findall(line):
        if rows[-1] and len(rows[-1]) + 1 + len(word) > width - indent:
            rows.append("")
        rows[-1] += (" " if rows[-1] else "") + word
    return ("\n" + " " * indent).join(words_of(row) for row in rows)


def line_of(line, width):
    if "\x1b" in line:
        return line
    if found := MARK.fullmatch(line):
        word, code = MARKS[found[1]]
        return f"  {color(code, f'[{word}]')}  {folded(found[2], 10, width)}"
    if found := re.fullmatch(r"(\d+\.|-) (\S.*)", line):
        return f"  {color(CYAN, found[1])} {folded(found[2], 3 + len(found[1]), width)}"
    if line.startswith("      ") and line[6:7].strip():  # goes on below a mark
        return " " * 10 + words_of(line[6:])
    if line.startswith("   ") and line[3:4].strip():  # goes on below a number
        return " " * 5 + words_of(line[3:])
    if found := re.fullmatch(r"(on |off|pau) (\S+ {2,}.*)", line):  # a row of `pulsar list`
        return f"  {color({'on ': GREEN, 'off': DIM}.get(found[1], YELLOW), found[1])} {found[2]}"
    if line.startswith("pulsar: "):
        return color(RED, "pulsar:") + words_of(line[7:])
    if re.fullmatch(r"\S.*:", line) and "`" not in line:
        return color(BOLD, line)
    return words_of(line)


def text(words):
    """The words as the terminal shows them; the same words when nobody is at one."""
    if not on:
        return words
    width = min(shutil.get_terminal_size().columns, 110)
    return "\n".join(line_of(line, width) for line in words.split("\n"))


def start(person):
    """Color what this process prints, when `person` reads it in a terminal."""
    global on
    on = (person and sys.stdout.isatty() and "--json" not in sys.argv
          and not os.environ.get("NO_COLOR") and os.environ.get("TERM", "dumb") != "dumb")
    for stream in (sys.stdout, sys.stderr) if on else ():
        if stream.isatty():
            stream.write = lambda words, plain=stream.write: plain(text(words))
