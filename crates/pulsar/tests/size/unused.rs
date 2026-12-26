//! What a crate offers and nothing names, and what it depends on and never uses. It works on names, not on types, and needs
//! no second compiler for that. So it misses some: an item that shares its name with a used one (a second `now`), one that
//! only tests use, a function that only calls itself, a type that only its own methods name, and a dependency that shares
//! its name with a module of the crate.
use super::source::{self, Crate, Kind, Source, Token};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// `item <crate> <name>` for a `pub` item, `dependency <crate> <name>` for a dependency.
pub fn find(root: &Path) -> BTreeSet<String> {
    let crates = source::crates(root);
    let mut used = BTreeSet::new();
    crates.iter().flat_map(|package| &package.sources).for_each(|source| uses(&source.tokens, &mut used));
    let mut found = BTreeSet::new();
    for package in &crates {
        let folder = root.join(&package.name);
        for source in package.sources.iter().filter(|source| source.path.starts_with(folder.join("src"))) {
            let unused = items(&source.tokens).into_iter().filter(|name| !used.contains(*name));
            found.extend(unused.map(|name| format!("item {} {name}", package.name)));
        }
        let manifest = fs::read_to_string(folder.join("Cargo.toml")).expect("the manifest of a crate");
        for (name, dev) in dependencies(&manifest) {
            if !takes(package, &folder, &name.replace('-', "_"), dev) {
                found.insert(format!("dependency {} {name}", package.name));
            }
        }
    }
    found
}

const DEFINES: [&str; 8] = ["fn", "struct", "enum", "trait", "type", "const", "static", "union"];

fn text(tokens: &[Token], at: usize) -> &str {
    tokens.get(at).map_or("", |token| token.text.as_str())
}

/// The names of the `pub` items outside test code. `pub(crate)` is left to the compiler, which finds those.
fn items(tokens: &[Token]) -> Vec<&str> {
    let mut names = Vec::new();
    for (at, token) in tokens.iter().enumerate() {
        if token.test || token.text != "pub" || text(tokens, at + 1) == "(" {
            continue;
        }
        let mut next = at + 1;
        // Words that may stand before the kind: `pub const unsafe extern "C" fn`.
        while matches!(text(tokens, next), "async" | "unsafe" | "extern" | "C")
            || (text(tokens, next) == "const" && DEFINES.contains(&text(tokens, next + 1)))
            || (text(tokens, next) == "const" && matches!(text(tokens, next + 1), "async" | "unsafe" | "extern"))
        {
            next += 1;
        }
        if DEFINES.contains(&text(tokens, next)) {
            let name = if text(tokens, next + 1) == "mut" { next + 2 } else { next + 1 };
            names.push(text(tokens, name));
        }
    }
    names
}

/// Every name that the tokens use. A definition, a field and a line that only imports a name do not use it.
fn uses<'a>(tokens: &'a [Token], used: &mut BTreeSet<&'a str>) {
    let (mut import, mut own_type, mut attribute) = (false, None, 0);
    for (at, token) in tokens.iter().enumerate() {
        let before = |step: usize| if at >= step { text(tokens, at - step) } else { "" };
        match (&token.kind, token.text.as_str()) {
            (Kind::Mark, "#") if matches!(text(tokens, at + 1), "[" | "!") => attribute = 1,
            (Kind::Mark, "[") if attribute > 0 => attribute += 1,
            (Kind::Mark, "]") if attribute > 0 => {
                attribute -= 1;
                if attribute == 1 {
                    attribute = 0;
                }
            }
            // `use<'a>` in a return type imports nothing.
            (Kind::Word, "use") => import = text(tokens, at + 1) != "<",
            (Kind::Mark, ";") => import = false,
            // `impl Name` and `impl Trait for Name` give a type its methods: that is no use of it.
            // Only where an item starts: in `x: impl Trait`, the trait is used.
            (Kind::Word, "impl") if matches!(before(1), "" | "}" | ";" | "]" | "{" | "unsafe") => own_type = self_type(tokens, at),
            // A name in a string counts in an attribute, such as a serde default, and in braces, such as `"{LIMIT}"`.
            (Kind::Text, inside) => {
                let parts: Vec<&str> = if attribute > 0 {
                    vec![inside]
                } else {
                    inside.split('{').skip(1).filter_map(|part| part.split('}').next()).collect()
                };
                used.extend(parts.iter().flat_map(|part| part.split(|c: char| !c.is_alphanumeric() && c != '_')));
            }
            (Kind::Word, name) => {
                let renamed = import && text(tokens, at + 1) == "as";
                let defined = DEFINES.contains(&before(1)) || before(1) == "mod" || (before(1) == "mut" && before(2) == "static");
                let field = text(tokens, at + 1) == ":" && text(tokens, at + 2) != ":" && before(1) != ":";
                // `..NAME` is the end of a range or the rest of a struct, not a field.
                let read = before(1) == "." && before(2) != "." && !matches!(text(tokens, at + 1), "(" | ":");
                if renamed || !(import || defined || field || read || own_type == Some(at)) {
                    used.insert(name);
                }
            }
            _ => {}
        }
    }
}

/// The place of the name of the type that the `impl` at `at` is for.
fn self_type(tokens: &[Token], at: usize) -> Option<usize> {
    let (mut angles, mut name) = (0, None);
    for next in at + 1..tokens.len() {
        match text(tokens, next) {
            "<" => angles += 1,
            ">" if text(tokens, next - 1) != "-" => angles -= 1,
            "{" | "where" | ";" if angles == 0 => break,
            "for" if angles == 0 => name = None,
            _ if angles == 0 && tokens[next].kind == Kind::Word => name = Some(next),
            _ => {}
        }
    }
    name
}

/// The name of each dependency in a manifest, and whether it is for tests only.
fn dependencies(manifest: &str) -> Vec<(String, bool)> {
    let mut section = "";
    let mut found = Vec::new();
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line;
            // A table of its own, such as `[dependencies.regex]`.
            let table = |start, dev| line.strip_prefix(start).map(|rest| (rest.trim_end_matches(']').to_owned(), dev));
            found.extend(table("[dependencies.", false).or_else(|| table("[dev-dependencies.", true)));
        } else if let Some((name, _)) = line.split_once('=')
            && !line.starts_with('#')
            && matches!(section, "[dependencies]" | "[dev-dependencies]")
        {
            found.push((name.trim().to_owned(), section == "[dev-dependencies]"));
        }
    }
    found
}

/// Whether the crate names the dependency as a path: in `src` for a plain one, anywhere for one of the tests.
fn takes(package: &Crate, folder: &Path, name: &str, dev: bool) -> bool {
    let near = |source: &&Source| dev || source.path.starts_with(folder.join("src"));
    package.sources.iter().filter(near).any(|source| {
        let tokens = &source.tokens;
        (0..tokens.len()).any(|at| {
            tokens[at].kind == Kind::Word
                && tokens[at].text == name
                && (at > 0 && text(tokens, at - 1) == "use" || text(tokens, at + 1) == ":" && text(tokens, at + 2) == ":")
        })
    })
}
