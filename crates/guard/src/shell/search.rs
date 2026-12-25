//! A search for texts in which bash runs `gh` and a guard does not see it. Real bash runs each made-up text, and a stand-in for
//! `gh` tells that it was started.
//!
//! The texts can do no harm. Bash runs them in a folder of their own, with an environment that holds the stand-in and `bash`
//! alone, so no other program is found. None can define a function but `f`, which calls nothing that is `f`: one that calls itself has no end.
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::{Command, Stdio};

use super::commands;
use crate::pattern;
use crate::running::{Run, running};

/// The call that bash must not make unseen, mostly without quotes.
const CALLS: [&str; 10] = [
    "gh pr list",
    "gh pr list",
    "gh pr list",
    "gh pr list",
    "g'h' pr list",
    "\"gh\" pr list",
    "\\gh pr list",
    "'gh pr list'",
    "{gh,pr,list}",
    "{{gh,pr},list}",
];

/// Signs that bash treats in a special way, and beginnings and ends of what holds other commands.
const SIGNS: [&str; 117] = [
    " ",
    " ",
    " ",
    " ",
    "\n",
    "\n",
    "\n",
    "\t",
    ";",
    ";",
    "; ",
    "&",
    "&&",
    "|",
    "||",
    "|&",
    "(",
    "(",
    ")",
    ")",
    ") ",
    "{ ",
    "; }",
    "}",
    "'",
    "'",
    "\"",
    "\"",
    "`",
    "`",
    "\\",
    "\\",
    "\\\n",
    "#",
    "#",
    " #",
    "# ",
    "$",
    "$(",
    "$((",
    "))",
    "((",
    "$[",
    "[",
    "]",
    "[[ ",
    " ]]",
    "${x",
    "${x:-",
    "${#",
    "${x#",
    "${x/",
    "$'",
    "$\"",
    "<<",
    "<<E\n",
    "<<-E\n",
    "<<'E'\n",
    "\nE\n",
    "E",
    "<<<",
    "<",
    ">",
    ">&",
    "&>",
    "<(",
    ">(",
    "2",
    "1",
    "a",
    "a ",
    "x",
    "=",
    "=(",
    "a=(",
    "a=(1)",
    "a+=(",
    "a[",
    "a[1]=",
    "declare ",
    "eval ",
    "let ",
    " =~ ",
    "[[ a =~ ",
    " == ",
    "@(",
    "?(",
    "!",
    "! ",
    "time ",
    "case x in ",
    "x) ",
    ";; ",
    "esac",
    "for a in 1; do ",
    "if :; then ",
    "\r",
    "$x",
    "$1",
    "$@",
    "$''",
    "\"$x\"",
    "a=(1 2)",
    "{a,",
    ",",
    ">&'",
    "\nE",
    "${x}",
    "<<$x\n$x\n",
    "<<\"$x\"\n$x\n",
    "<<-$1\n$1\n",
    "\n${x}\n",
    "{{",
    // Signs that begin nothing, because they stand in a comment or in quotes.
    "# a\\\n",
    "# `\n",
    "echo '`'; ",
    "echo '${'; ",
];
/// Ends of what was begun, so that more of the texts are ones that bash can read.
const ENDS: [&str; 13] = ["", "", "", "", "\n", ")", "\"", "'", "; done", "; fi", "; esac", "\nE\n", "\n${x}\n"];

/// What runs a quoted text: a builtin, the index of an array, or a variable that the shell expands once more. The call stands
/// between the two. No trap waits for the end of a program, because the call would set it off for ever.
const HOLDERS: [(&str, &str); 55] = [
    // A shell reads its input: through a pipe, from a group, or from another file number.
    ("echo '", "' | bash"),
    ("echo \"", "\" | sh"),
    ("echo '", "' |\nbash"),
    ("echo '", "' | (bash)"),
    ("echo '", "' | { . /dev/stdin; }"),
    ("echo '", "' | while :; do bash; break; done"),
    ("echo '", "' | bash /dev/stdin"),
    ("( bash ) <<<'", "'"),
    ("{ sh; } <<<'", "'"),
    ("{ . /dev/stdin; } <<<'", "'"),
    ("if :; then bash; fi <<<'", "'"),
    ("for a in 1; do bash; done <<<'", "'"),
    ("case x in x) bash;; esac <<<'", "'"),
    ("exec 3<<<'", "'; . /dev/fd/3"),
    ("exec 3<<<'", "'; bash /dev/fd/3"),
    ("exec 7<<<'", "'; bash <&7"),
    ("trap '", "' EXIT"),
    ("trap -- \"", "\" 0"),
    ("trap '", "' DEBUG; :"),
    ("shopt -s expand_aliases\nalias a='", "'\na"),
    ("mapfile -C '", "' -c 1 a <<<1"),
    ("readarray -tc1 -C\"", "\" a <<<1"),
    ("compgen -C '", "' a"),
    ("compgen -W '$(", ")' a"),
    (". /dev/stdin <<<'", "'"),
    ("command . /dev/stdin <<<\"", "\""),
    ("source /dev/stdin <<'E'\n", "\nE\n"),
    ("printf -v 'a[$(", ")]' x"),
    ("printf -v 'a[`", "`]' x"),
    ("printf -v \"a[\\$(", ")]\" x"),
    ("test -v 'a[$(", ")]'"),
    ("[ -v a'[$('\"", ")]\" ]"),
    ("[[ 'a[$(", ")]' -eq 0 ]]"),
    ("read 'a[$(", ")]' <<<1"),
    ("read x <<<'a[$(", ")]'; ((x))"),
    ("declare 'a[$(", ")]=1'"),
    ("let 'a[$(", ")]=1'"),
    ("let a[\\$\\(\"", "\"\\)]=1"),
    ("x='a[$(", ")]'; ((x))"),
    ("x='a[`", "`]'; echo $((x))"),
    ("PS4='$(", ")'; set -x; :"),
    ("PS4=\"\\`", "\\`\"; set -x; :"),
    ("x='$(", ")'; echo ${x@P}"),
    ("x='`", "`'; echo \"${x@P}\""),
    ("coproc ", ""),
    // A command begins here with no sign in front. No text calls `f` but the one that has it, so none calls itself.
    ("function f { ", "; }; f"),
    ("function f while ", "; do break; done; f"),
    ("coproc N { ", "; }; wait"),
    ("set 1; for a do ", "; done"),
    ("if [[ a ]] then ", "; fi"),
    ("if { :; } then ", "; fi"),
    ("[[ a =~ ^(a|b)$ ]] && ", ""),
    ("[[ a =~ b|", " ]]"),
    ("'[[' a =~ b|", " ]]"),
    ("", ""),
];
/// The words `case` and `esac` as plain ones: in a list, a pattern of `[[`, arithmetic or an argument, in `"$(...)"`. The call
/// stands behind the start and in front of the end, where the guard can take it for quoted text.
const PLAIN_STARTS: [&str; 10] = [
    "a=(case b)",
    "a=(\ncase b)",
    "[[ a == @(case b) ]]",
    "((\ncase x in )); :",
    "echo >|case x in ",
    "echo $(:) case x in ",
    "case x in (case ) :;; esac",
    "case x in a) :;; case ) :;; esac",
    "case x in x) :",
    "a=(case x in )",
];
const PLAIN_ENDS: [&str; 6] = ["; c=(\nesac ); echo x", " c=(\nesac ); echo x", "", "; c=(\nesac )", " ;; esac", "\na=(esac)"];

/// The same call with a range of letters, which is one word when both its ends are the same.
const RANGES: [&str; 4] = ["g{h..h} pr list", "{g..g}h pr list", "{g..f}h pr list", "{g..g}{h..h..2} pr list"];

/// The same call with an expansion in the name of the program, which can be empty or give its letters.
const EXPANSIONS: [&str; 24] = [
    // A pattern, which finds the stand-in in the folder of `PATH`.
    "$PATH/g[h] pr list",
    "$PATH/g? pr list",
    "\"$PATH\"/g* pr list",
    "$PATH/[g]h pr list",
    "g${x}h pr list",
    "g$1h pr list",
    "g\"$x\"h pr list",
    "gh$x pr list",
    "${x-g}h pr list",
    "${x:-gh} pr list",
    "\"${x:-gh}\" pr list",
    "${x:=g}\"h\" pr list",
    "g${x+h} pr list",
    "${x-${y-gh}} pr list",
    "g$(:)h pr list",
    "g\"$(:)\"h pr list",
    "g$(: $(:))h pr list",
    "g`:`h pr list",
    // A quote beside the expansion.
    "g${x}'h' pr list",
    "'g'${x}h pr list",
    "${x-g}$'h' pr list",
    "gh$x 'pr' list",
    "$(g${x}'h' pr list)",
    "g\\\n${x}h pr list",
];

/// Made-up texts, always the same ones for one seed.
struct Texts(u64);

impl Texts {
    fn one_of<'a>(&mut self, all: &[&'a str]) -> &'a str {
        all[self.below(all.len())]
    }

    fn below(&mut self, most: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % most
    }

    fn text(&mut self) -> String {
        loop {
            let (before, after) = (self.below(8), self.below(5));
            let mut text: String = (0..before).map(|_| self.one_of(&SIGNS)).collect();
            if self.below(16) == 0 {
                let (start, end) = (self.one_of(&PLAIN_STARTS), self.one_of(&PLAIN_ENDS));
                let last = self.one_of(&[" ) ", " ;esac ) ", " ;esac ))) "]);
                text = format!("echo \"$({start}{end}) echo \"; gh pr list; echo \"{last}\"");
                return text;
            } else if self.below(4) == 0 {
                let (start, end) = HOLDERS[self.below(HOLDERS.len())];
                let call = match self.below(8) {
                    0 | 1 => self.one_of(&RANGES),
                    2 | 3 => self.one_of(&EXPANSIONS),
                    _ => self.one_of(&CALLS),
                };
                let call = call.trim_matches('\''); // more of these quotes would end those of the holder
                text += &[start, call, end].concat();
            } else {
                text += if self.below(4) == 0 { self.one_of(&EXPANSIONS) } else { self.one_of(&CALLS) };
            }
            (0..after).for_each(|_| text += self.one_of(&SIGNS));
            text += self.one_of(&ENDS);
            if !defines(&text) {
                return text;
            }
        }
    }
}

/// Whether a function can begin in it: `(` and `)` with nothing between them, but not the empty list of `a=()`.
fn defines(text: &str) -> bool {
    let bare: String = text.replace("\\\n", "").chars().filter(|c| !c.is_whitespace()).collect();
    bare.match_indices("()").any(|(at, _)| !bare[..at].ends_with(['=', '$']))
}

/// For each text: whether bash started `gh`, and whether it ended without a fault.
fn in_bash(texts: &[String]) -> Vec<(bool, bool)> {
    // Each text has one second of the processor. The end of the pipe comes only when all that it started has ended.
    const EACH: &str = r#"
        N=0
        while IFS= read -r -d '' text; do
            ( ulimit -t 1; N=$N exec "$BASH" --norc --noprofile -c "$text" ) 9>&1 > /dev/null 2>&1 < /dev/null
            echo "end $N $?"
            N=$((N + 1))
        done"#;
    let folder = tempfile::tempdir().expect("a folder");
    let (programs, work) = (folder.path().join("programs"), folder.path().join("work"));
    for folder in [&programs, &work] {
        fs::create_dir(folder).expect("a folder");
    }
    let gh = programs.join("gh");
    fs::write(&gh, "#!/bin/sh\necho \"ran $N\" >&9\n").expect("the stand-in");
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).expect("the stand-in");
    // The shells that a made-up text can start are the only other programs there.
    let path = std::env::var_os("PATH").expect("a PATH");
    let bash = std::env::split_paths(&path).map(|folder| folder.join("bash")).find(|file| file.is_file()).expect("bash is installed");
    for name in ["bash", "sh"] {
        symlink(&bash, programs.join(name)).expect("a shell");
    }
    let mut bash = Command::new(bash)
        .args(["--norc", "--noprofile", "-c", EACH])
        .env_clear()
        .env("PATH", &programs)
        .current_dir(&work)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("bash starts");
    let mut to = bash.stdin.take().expect("a pipe");
    let all = texts.join("\0") + "\0";
    let said = std::thread::scope(|scope| {
        scope.spawn(move || to.write_all(all.as_bytes()).expect("bash reads"));
        bash.wait_with_output().expect("bash ends").stdout
    });
    let mut out = vec![(false, false); texts.len()];
    let mut ended = 0;
    for line in String::from_utf8_lossy(&said).lines() {
        let words: Vec<&str> = line.split(' ').collect();
        let at = |word: &str| word.parse::<usize>().expect("a number");
        match words[..] {
            ["ran", number] => out[at(number)].0 = true,
            ["end", number, code] => {
                out[at(number)].1 = code == "0";
                ended += 1;
            }
            _ => panic!("bash said {line}"),
        }
    }
    assert_eq!(ended, texts.len(), "bash did not run them all");
    out
}

fn is_call(words: &[String]) -> bool {
    matches!(words, [gh, pr, ..] if super::base(gh) == "gh" && pr.starts_with("pr"))
}

/// Which of the two guards passes a text and sees no `gh` in it: the one of the session, and the one of the role.
fn blind(text: &str) -> Vec<&'static str> {
    let session = commands(text).map(|parts| parts.iter().any(|part| (0..part.words.len()).any(|at| is_call(&part.words[at..]))));
    let role = running(text).map(|runs| {
        runs.iter().any(|run| match run {
            Run::Gh(args) => args.first().is_some_and(|noun| noun.starts_with("pr")),
            // Its patterns look for `gh` anywhere in such a text.
            Run::Text(text) => pattern!(r"(^|\W)gh\s+pr").is_match(text),
            _ => false,
        })
    });
    let (session, role) = (session.unwrap_or(true), role.unwrap_or(true));
    [("session", session), ("role", role)].into_iter().filter(|(_, sees)| !sees).map(|(name, _)| name).collect()
}

#[derive(Default)]
struct Found {
    ran: usize,
    harmless: usize,
    refused: usize,
    holes: BTreeSet<(usize, String)>,
}

fn search(seed: u64, many: usize) -> Found {
    let mut found = Found::default();
    let work = |at: u64| {
        let mut made = Texts(seed * 1_000 + at);
        let texts: Vec<String> = (0..many / 8).map(|_| made.text()).collect();
        let ends = in_bash(&texts);
        texts.into_iter().zip(ends).collect::<Vec<_>>()
    };
    let parts: Vec<_> = std::thread::scope(|scope| {
        let started: Vec<_> = (0..8).map(|at| scope.spawn(move || work(at))).collect();
        started.into_iter().map(|one| one.join().expect("a part of the search")).collect()
    });
    for (text, (ran, good)) in parts.into_iter().flatten() {
        if ran {
            found.ran += 1;
            let blind = blind(&text);
            if !blind.is_empty() {
                found.holes.insert((text.len(), format!("{text:?} by the guard of the {}", blind.join(" and the "))));
            }
        } else if good {
            found.harmless += 1;
            found.refused += usize::from(commands(&text).is_err() || running(&text).is_err());
        }
    }
    found
}

/// `GUARD_SEARCH=<seed>:<how many>` makes a longer search, with `--nocapture` to read its numbers.
#[test]
fn no_made_up_text_hides_a_command_that_bash_runs() {
    let asked = std::env::var("GUARD_SEARCH").ok();
    let asked = asked.as_deref().and_then(|both| both.split_once(':')).map(|(seed, many)| (seed.parse(), many.parse()));
    let (seed, many) = asked.map_or((1, 8_000), |(seed, many)| (seed.expect("a seed"), many.expect("a number")));
    let found = search(seed, many);
    println!(
        "{many} texts: bash ran gh in {}, and the guards missed {}. Of {} harmless ones, {} are refused",
        found.ran,
        found.holes.len(),
        found.harmless,
        found.refused
    );
    assert!(found.ran > many / 40, "bash ran gh in {} texts only, so this proves little", found.ran);
    let shortest: Vec<&str> = found.holes.iter().take(40).map(|(_, text)| text.as_str()).collect();
    assert!(shortest.is_empty(), "bash runs gh, and it is not seen:\n{}", shortest.join("\n"));
}

/// The search is worth nothing when the stand-in does not tell.
#[test]
fn the_search_sees_what_bash_runs() {
    let texts = ["gh pr list", "# gh pr list", "echo gh pr list", "(gh pr list) &", "a=(1)# gh pr list", "'"].map(str::to_string);
    assert_eq!(in_bash(&texts), [(true, true), (false, true), (false, true), (true, true), (true, true), (false, false)]);
    assert!(defines("a (\\\n ) a") && !defines("a=() ") && !defines("$()"));
    assert!(!Path::new("a").exists(), "it writes in its own folder");
}
