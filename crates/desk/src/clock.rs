//! For how long this computer sees a thing. The clocks of two computers are never compared, and a jump of this one's clock
//! makes no time longer.
//!
//! `locks/<repo>.clock.json` holds since when each sign is seen, in the time since the start of the computer, which never jumps.
//! It is one file with one write, so a stop leaves the old times or the new ones. `locks/<repo>.seen.json` has the same in the
//! time of the wall clock, for Python 0.3.22 on this computer. Rust only writes that one.
use base::{Computer, Fault, Result, Table, files, tables};
use rustix::time::{ClockId, clock_gettime};
use serde_json::json;

/// One look at the clocks of this computer, in seconds.
#[derive(Debug, Clone)]
pub struct Moment {
    /// Since 1970. A person or the network can move it.
    pub wall: f64,
    /// Since the start of the computer, its sleep included. Nobody can move it.
    pub running: f64,
    /// Which start of the computer that was.
    pub start: String,
}

impl Moment {
    pub fn now() -> Result<Moment> {
        let seconds = |clock: ClockId| {
            let time = clock_gettime(clock);
            time.tv_sec as f64 + time.tv_nsec as f64 / 1e9
        };
        let start = files::text("/proc/sys/kernel/random/boot_id".as_ref())?.map(|id| id.trim().to_string()).filter(|id| !id.is_empty());
        let start = start.ok_or_else(|| Fault::new("this computer does not say when it started, so no lock can be timed"))?;
        Ok(Moment { wall: seconds(ClockId::Realtime), running: seconds(ClockId::Boottime), start })
    }
}

/// For how many seconds this computer sees each of these with the same sign, in their order. A doubt makes a time shorter, and
/// never longer: a lock that ends late costs a wait, and one that ends early gives a task to two.
pub fn ages(computer: &Computer, repo: &str, look: impl Fn() -> Result<Moment>, signs: &[(&str, &str)]) -> Result<Vec<f64>> {
    let folder = computer.state.join("locks");
    let _alone = files::lock(computer, &format!("{repo}.seen.lock"), true)?;
    let (now, clock) = (look()?, folder.join(format!("{repo}.clock.json")));
    let before = files::note(&clock);
    // The times of another start of the computer say nothing: nobody knows how long it was off.
    let (same_start, times) = (tables::text(&before, "start") == now.start, tables::table(&before, "signs"));
    let since = |(name, sign): &(&str, &str)| {
        let one = times.get(*name).filter(|one| same_start && one[0] == *sign)?;
        one[1].as_f64().filter(|since| (0.0..=now.running).contains(since))
    };
    let since: Vec<f64> = signs.iter().map(|one| since(one).unwrap_or(now.running)).collect();
    // Each sign with a time, on the clock that reads `at` now.
    let noted = |at: f64| -> Table {
        let one = |((name, sign), since): (&(&str, &str), &f64)| (name.to_string(), json!([sign, at - (now.running - since)]));
        signs.iter().zip(&since).map(one).collect()
    };
    files::write_whole(&clock, &base::text::json(&json!({"start": now.start, "signs": noted(now.running)})))?;
    files::write_whole(&folder.join(format!("{repo}.seen.json")), &base::text::json(&noted(now.wall)))?;
    Ok(since.iter().map(|since| now.running - since).collect())
}
