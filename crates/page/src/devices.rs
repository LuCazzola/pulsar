//! The phones and browsers that signed in to the page from this computer, and the computers that write it. `page.json` keeps
//! for each device its nickname, the day of its sign-in, the last day of its token, its mark and the time of its last request.
//! It never holds a token or a secret.
use base::text::{pattern, plain_line, slug};
use base::trouble::time;
use base::{Computer, Fault, Result, fail, tables};
use jiff::{Timestamp, Zoned};
use regex::Regex;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::LazyLock;

use crate::connect::{self, Person};
use crate::publish;
use crate::seal::Mark;
use crate::secret::Secret;
use crate::setup::Setup;
use crate::statebox::StateBox;
use crate::times::moment;

/// The most signs of a nickname. GitHub takes 40 for the name of a token, and `pulsar-page-` is 12 of them.
pub const NAME_MOST: usize = 28;
const DEVICES: &str = "devices";
/// A sign-in from before this list: a device exists, and its name is not known.
const UNNAMED: &str = "unnamed";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    SignedIn,
    /// The last day of its token is over.
    Ended,
    /// The page has a new secret since its sign-in.
    SignInAgain,
}

/// The last sign of life that a request of a device left. One that only reads leaves none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LastRequest {
    /// It signed in before a request named its device.
    NotKnown,
    NoneYet,
    /// GitHub's time of the push.
    At(Timestamp),
}

#[derive(Debug, Clone)]
pub struct Device {
    pub name: String,
    pub signed_in: String,
    pub ends: String,
    pub standing: Standing,
    pub last_request: LastRequest,
}

#[derive(Debug, Clone, Default)]
pub struct Devices {
    pub named: Vec<Device>,
    /// The last day and the standing of a device that signed in before this list.
    pub unnamed: Option<(String, Standing)>,
}

impl Devices {
    /// What `setup` notes, seen on the day `today`. `sealed`: this computer still has the secret of the page.
    fn of(setup: &Setup, sealed: bool, today: &str) -> Devices {
        let standing = |ends: &str, again: bool| match () {
            () if ends < today => Standing::Ended,
            () if again || !sealed => Standing::SignInAgain,
            () => Standing::SignedIn,
        };
        let device = |one: &Value| {
            let text = |key: &str| one[key].as_str().filter(|text| is_day(text)).map(str::to_string);
            let name = one["name"].as_str().filter(|name| is_name(name))?.to_string();
            let (signed_in, ends) = (text("signed_in")?, text("ends")?);
            let standing = standing(&ends, tables::says(one.get("again")));
            let last_request = match (one["mark"].as_str().and_then(Mark::read), one["seen"].as_str().and_then(moment)) {
                (None, _) => LastRequest::NotKnown,
                (Some(_), None) => LastRequest::NoneYet,
                (Some(_), Some(seen)) => LastRequest::At(seen),
            };
            Some(Device { name, signed_in, ends, standing, last_request })
        };
        let named = entries(setup).iter().filter_map(device).collect();
        let before = setup.0.get(UNNAMED).and_then(|one| Some((one["ends"].as_str()?, tables::says(one.get("again")))));
        let before = before.or_else(|| {
            let needed = tables::says(setup.0.get("sign_in_needed"));
            (!setup.0.contains_key(DEVICES)).then(|| (tables::text(&setup.0, "sign_in_ends"), needed))
        });
        let unnamed = before.filter(|(ends, _)| is_day(ends)).map(|(ends, again)| (ends.to_string(), standing(ends, again)));
        Devices { named, unnamed }
    }

    /// Whether a sign-in may not take this nickname: a device that is signed in has it. One that must sign in again, or
    /// has ended, takes its own name once more.
    pub fn is_taken(&self, name: &str) -> bool {
        self.named.iter().any(|one| one.name == name && one.standing == Standing::SignedIn)
    }

    /// `wanted`, or the first of `wanted-2`, `wanted-3` that no device that is signed in has.
    pub fn free_name(&self, wanted: &str) -> String {
        let numbered = |n: usize| {
            let end = format!("-{n}");
            let start: String = wanted.chars().take(NAME_MOST - end.len()).collect();
            format!("{}{end}", start.trim_end_matches('-'))
        };
        std::iter::once(wanted.to_string())
            .chain((2..).map(numbered))
            .find(|name| !self.is_taken(name))
            .unwrap_or_else(|| wanted.to_string())
    }
}

fn is_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= NAME_MOST && slug(name) == name
}

fn is_day(text: &str) -> bool {
    static DAY: LazyLock<Regex> = LazyLock::new(|| pattern(r"\A[0-9]{4}-[0-9]{2}-[0-9]{2}\z"));
    DAY.is_match(text)
}

fn entries(setup: &Setup) -> Vec<Value> {
    setup.0.get(DEVICES).and_then(Value::as_array).cloned().unwrap_or_default()
}

fn today() -> String {
    Zoned::now().date().to_string()
}

fn shown(computer: &Computer) -> Result<Setup> {
    Setup::read(computer)?.ok_or_else(|| Fault::new("the control page is not set up here: run `pulsar page`"))
}

/// The devices that signed in from this computer.
pub fn list(computer: &Computer) -> Result<Devices> {
    let setup = shown(computer)?;
    let sealed = Secret::read(computer)?.is_some();
    Ok(Devices::of(&setup, sealed, &today()))
}

/// Keep what `page.json` says of a sign-in from before this list, before the list exists.
fn keep_unnamed(setup: &mut Setup) {
    if setup.0.contains_key(DEVICES) {
        return;
    }
    let ends = tables::text(&setup.0, "sign_in_ends").to_string();
    if !ends.is_empty() {
        let again = tables::says(setup.0.get("sign_in_needed"));
        setup.0.insert(UNNAMED.into(), json!({"ends": ends, "again": again}));
    }
    setup.0.insert(DEVICES.into(), json!([]));
}

/// Note that a device signed in, with a token whose last day is `ends`, and the mark that its requests name.
pub fn note_sign_in(computer: &Computer, name: &str, ends: &str, mark: &Mark) -> Result<()> {
    Setup::update(computer, |setup| noted(setup, name, ends, mark, &today()))?;
    Ok(())
}

/// Note that a request which passed named the device of `mark`, pushed at `at`. A mark that no device here has changes
/// nothing, so no device joins the list by a request.
pub fn note_request(computer: &Computer, mark: &Mark, at: Timestamp) -> Result<()> {
    let ours = |one: &Value| one["mark"] == mark.as_str();
    if !Setup::read(computer)?.is_some_and(|setup| entries(&setup).iter().any(ours)) {
        return Ok(());
    }
    Setup::update(computer, |setup| seen(setup, mark, at))?;
    Ok(())
}

fn seen(setup: &mut Setup, mark: &Mark, at: Timestamp) {
    let mut all = entries(setup);
    for one in all.iter_mut().filter(|one| one["mark"] == mark.as_str()) {
        let newest = one["seen"].as_str().and_then(moment).map_or(at, |before| before.max(at));
        one["seen"] = time(newest).into();
    }
    setup.0.insert(DEVICES.into(), all.into());
}

fn noted(setup: &mut Setup, name: &str, ends: &str, mark: &Mark, today: &str) {
    keep_unnamed(setup);
    let mut all = entries(setup);
    all.retain(|one| one["name"] != name);
    all.push(json!({"name": name, "signed_in": today, "ends": ends, "mark": mark.as_str()}));
    setup.0.insert(DEVICES.into(), all.into());
    setup.0.remove("sign_in_needed");
    setup.0.insert("sign_in_ends".into(), ends.into());
}

/// The page has a new secret: each device signs in again.
pub(crate) fn all_again(setup: &mut Setup) {
    keep_unnamed(setup);
    let mut all = entries(setup);
    for one in all.iter_mut().filter_map(Value::as_object_mut) {
        one.insert("again".into(), true.into());
    }
    setup.0.insert(DEVICES.into(), all.into());
    if let Some(before) = setup.0.get_mut(UNNAMED).and_then(Value::as_object_mut) {
        before.insert("again".into(), true.into());
    }
}

/// Shut a lost device out: a new secret for the page, and the device leaves the list. The person has said yes. Its token
/// stays at GitHub until the person deletes it there.
pub fn lock_out(computer: &Computer, name: &str, person: &Person) -> Result<Setup> {
    if !list(computer)?.named.iter().any(|one| one.name == name) {
        return fail(format!("no device `{}` is in the list: `pulsar page --devices` shows them", plain_line(name)));
    }
    connect::new_secret(computer, person)?;
    Setup::update(computer, |setup| {
        let mut all = entries(setup);
        all.retain(|one| one["name"] != name);
        setup.0.insert(DEVICES.into(), all.into());
    })
}

/// A computer that writes the page.
pub struct Seen {
    pub name: String,
    /// When it last wrote a state.
    pub seen: Option<Timestamp>,
}

/// The computers on the page, by their states at GitHub. A fault means that they are not known.
pub fn computers(computer: &Computer) -> Result<Vec<Seen>> {
    let setup = shown(computer)?;
    let state = StateBox::of(computer, setup.state_repo());
    let keys = Secret::read(computer)?.map(|secret| secret.keys());
    let tree = state.fetch(&publish::written_blobs(&state))?;
    let mut named = Vec::new();
    for path in tree.files.keys().filter(|path| path.ends_with("/state.json")) {
        named.extend(state.computers_in(&tree, path, keys.as_ref()));
    }
    let found = each_once(&named);
    if found.is_empty() {
        return fail("no state there names one that this computer can read");
    }
    Ok(found)
}

/// Each computer of these entries of the states once, with its newest sign of life. A name is text of another computer.
fn each_once(named: &[Value]) -> Vec<Seen> {
    let mut found: BTreeMap<&str, Seen> = BTreeMap::new();
    for one in named {
        let (id, name) = (one["id"].as_str().unwrap_or(""), one["name"].as_str().unwrap_or(""));
        let seen = one["seen"].as_str().and_then(moment);
        let name = plain_line(name).replace('\t', "?").chars().take(40).collect();
        let entry = found.entry(id).or_insert(Seen { name, seen });
        entry.seen = entry.seen.max(seen);
    }
    found.into_values().collect()
}

#[cfg(test)]
mod tests {
    use base::systemd::Systemd;

    use super::*;

    fn setup(table: Value) -> Setup {
        Setup(table.as_object().cloned().unwrap_or_default())
    }

    fn mark(sign: &str) -> Mark {
        Mark::read(&sign.repeat(16)).expect("a mark")
    }

    #[test]
    fn a_request_gives_its_known_device_a_time_that_never_goes_back() {
        let mut one = setup(json!({"devices": [{"name": "old", "signed_in": "2026-11-01", "ends": "2027-01-01"}]}));
        noted(&mut one, "laptop", "2027-03-01", &mark("a"), "2026-12-01");
        let last = |one: &Setup| Devices::of(one, true, "2026-12-01").named.iter().map(|one| one.last_request).collect::<Vec<_>>();
        assert_eq!(last(&one), [LastRequest::NotKnown, LastRequest::NoneYet]);
        let (early, late) = (moment("2026-12-01T10:00:00Z").expect("a time"), moment("2026-12-02T10:00:00Z").expect("a time"));
        seen(&mut one, &mark("a"), late);
        seen(&mut one, &mark("a"), early);
        assert_eq!(last(&one), [LastRequest::NotKnown, LastRequest::At(late)]);
        let before = one.0.clone();
        seen(&mut one, &mark("b"), late);
        assert_eq!(one.0, before, "an unknown device changes nothing");
    }

    #[test]
    fn a_request_and_a_sign_in_at_one_moment_lose_neither() {
        let folder = tempfile::tempdir().expect("a folder");
        let timer = Systemd { units: folder.path().join("units"), live: false };
        let at = |name: &str| folder.path().join(name);
        let computer = Computer::at(folder.path(), at("state"), at("config"), timer, vec![]);
        std::fs::create_dir_all(&computer.config).expect("the folder");
        setup(json!({"state_repo": "a/b"})).write(&computer).expect("page.json");
        note_sign_in(&computer, "first", "2099-01-01", &mark("a")).expect("noted");
        let at = moment("2026-12-02T10:00:00Z").expect("a time");
        std::thread::scope(|all| {
            all.spawn(|| (0..50).for_each(|_| note_request(&computer, &mark("a"), at).expect("noted")));
            all.spawn(|| (0..50).for_each(|n| note_sign_in(&computer, &format!("d{n}"), "2099-01-01", &mark("b")).expect("noted")));
        });
        let devices = Devices::of(&shown(&computer).expect("page.json"), true, "2026-12-01");
        assert_eq!(devices.named.len(), 51);
        assert_eq!(devices.named[0].last_request, LastRequest::At(at));
    }

    #[test]
    fn a_sign_in_notes_the_name_and_the_two_days_alone() {
        let mut one = setup(json!({"state_repo": "a/b", "sign_in_needed": true}));
        noted(&mut one, "laptop", "2027-03-01", &mark("a"), "2026-12-01");
        noted(&mut one, "laptop", "2027-03-02", &mark("a"), "2026-12-02");
        assert_eq!(
            one.0[DEVICES],
            json!([{"name": "laptop", "signed_in": "2026-12-02", "ends": "2027-03-02", "mark": "aaaaaaaaaaaaaaaa"}])
        );
        assert!(!one.0.contains_key("sign_in_needed") && one.0["sign_in_ends"] == "2027-03-02" && !one.0.contains_key(UNNAMED));
    }

    #[test]
    fn a_device_from_before_the_list_stays_as_one_without_a_name() {
        let mut one = setup(json!({"sign_in_ends": "2027-02-01"}));
        let devices = Devices::of(&one, true, "2026-12-01");
        assert_eq!(devices.unnamed, Some(("2027-02-01".into(), Standing::SignedIn)));
        noted(&mut one, "laptop", "2027-03-01", &mark("a"), "2026-12-01");
        let devices = Devices::of(&one, true, "2026-12-01");
        assert_eq!(devices.unnamed, Some(("2027-02-01".into(), Standing::SignedIn)));
        all_again(&mut one);
        let devices = Devices::of(&one, true, "2026-12-01");
        assert_eq!(devices.unnamed, Some(("2027-02-01".into(), Standing::SignInAgain)));
        assert_eq!(devices.named[0].standing, Standing::SignInAgain);
    }

    #[test]
    fn a_token_past_its_last_day_has_ended_and_its_name_is_free() {
        let mut one = setup(json!({}));
        noted(&mut one, "laptop", "2026-12-01", &mark("a"), "2026-09-01");
        assert_eq!(Devices::of(&one, true, "2026-12-01").named[0].standing, Standing::SignedIn);
        assert_eq!(Devices::of(&one, true, "2026-12-02").named[0].standing, Standing::Ended);
        assert!(!Devices::of(&one, true, "2026-12-02").is_taken("laptop"));
        assert_eq!(Devices::of(&one, false, "2026-12-01").named[0].standing, Standing::SignInAgain);
    }

    #[test]
    fn a_taken_name_gets_a_free_one_that_fits() {
        let mut one = setup(json!({}));
        let long = "x".repeat(NAME_MOST);
        for name in ["laptop", "laptop-2", &long] {
            noted(&mut one, name, "2027-03-01", &mark("a"), "2026-12-01");
        }
        let devices = Devices::of(&one, true, "2026-12-01");
        assert_eq!(devices.free_name("laptop"), "laptop-3");
        assert_eq!(devices.free_name("phone"), "phone");
        assert_eq!(devices.free_name(&long), format!("{}-2", "x".repeat(NAME_MOST - 2)));
    }

    #[test]
    fn an_entry_that_no_sign_in_wrote_makes_no_line() {
        let entry = |name: &str, ends: &str| json!({"name": name, "signed_in": "2026-12-01", "ends": ends});
        let strange = json!({"devices": [
            entry("../../etc", "2027-01-01"), entry("a\nb", "2027-01-01"), entry(&"x".repeat(200), "2027-01-01"),
            entry("\u{1b}[2J", "2027-01-01"), entry("fine", "soon\n  other"), entry("fine", "2027-01-01"), "text", 7,
        ], "unnamed": {"ends": "a\nb"}});
        let devices = Devices::of(&setup(strange), true, "2026-12-01");
        assert_eq!(devices.named.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["fine"]);
        assert_eq!(devices.unnamed, None);
    }

    #[test]
    fn a_computer_comes_once_and_its_name_makes_no_line_of_its_own() {
        let one = |id: &str, name: &str, seen: &str| json!({"id": id, "name": name, "seen": seen});
        let all = each_once(&[
            one("a", "Vega", "2026-12-01T10:00:00Z"),
            one("a", "Vega", "2026-12-02T10:00:00Z"),
            one("b", "x\n\u{1b}[2J\ty", "soon"),
        ]);
        let names: Vec<&str> = all.iter().map(|one| one.name.as_str()).collect();
        assert_eq!(names, ["Vega", "x??[2J?y"]);
        assert_eq!(all[0].seen, moment("2026-12-02T10:00:00Z"));
        assert_eq!(all[1].seen, None);
    }
}
