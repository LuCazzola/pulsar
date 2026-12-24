//! The names that pulsar's own constellations had before 0.3.19. An old name is another word for the new one, and a team that
//! runs under an old name keeps it.

const NEW: [(&str, &str); 6] = [
    ("dev-cycle", "dev-squad"),
    ("nightly-dev", "dev-squad"),
    ("hotfix", "bug-squad"),
    ("midday-triage", "task-radar"),
    ("weekly-upkeep", "code-gardeners"),
    ("morning-report", "morning-brief"),
];

/// The new name for an old one.
pub fn new_of(name: &str) -> Option<&'static str> {
    NEW.iter().find(|(old, _)| *old == name).map(|(_, new)| *new)
}

/// The other names of a constellation.
pub fn others(name: &str) -> Vec<&'static str> {
    new_of(name).map_or_else(|| NEW.iter().filter(|(_, new)| *new == name).map(|(old, _)| *old).collect(), |new| vec![new])
}

/// `name` when it is there, else the other name of it that is, and `name` again when that is not one alone.
pub fn among(name: &str, there: impl Fn(&str) -> bool) -> String {
    let found: Vec<&str> = if there(name) { vec![name] } else { others(name).into_iter().filter(|other| there(other)).collect() };
    if let [one] = found[..] { one.to_string() } else { name.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_finds_its_other_one_when_that_is_the_only_one() {
        let ask = |name: &str, there: &[&str]| among(name, |one| there.contains(&one));
        assert_eq!(ask("dev-cycle", &["dev-squad"]), "dev-squad");
        assert_eq!(ask("dev-squad", &["nightly-dev"]), "nightly-dev");
        assert_eq!(ask("dev-squad", &["nightly-dev", "dev-cycle"]), "dev-squad", "two could be meant");
        assert_eq!(ask("dev-cycle", &["dev-cycle", "dev-squad"]), "dev-cycle");
        assert_eq!(ask("mine", &["dev-squad"]), "mine");
    }
}
