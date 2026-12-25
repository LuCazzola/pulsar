//! For how long this computer sees a thing. The clocks of two computers are never compared, and a jump of this one's clock
//! makes no time longer.
//!
//! `locks/<repo>.seen.json` holds since when each sign is seen, in the time of the wall clock. Python 0.3.22 reads and writes it
//! too. Rust notes beside it how the wall clock stood to the time since the start of the computer, which never jumps. So the
//! next look knows by how much the wall clock was moved.
use base::{Computer, Fault, Result, files, tables};
use rustix::time::{ClockId, clock_gettime};
use serde_json::{Value, json};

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

    /// How the wall clock stands to the time since the start.
    fn offset(&self) -> f64 {
        self.wall - self.running
    }
}

/// For how many seconds this computer sees each of these with the same sign, in their order. A doubt makes a time shorter, and
/// never longer: a lock that ends late costs a wait, and one that ends early gives a task to two.
pub fn ages(computer: &Computer, repo: &str, look: impl Fn() -> Result<Moment>, signs: &[(&str, &str)]) -> Result<Vec<f64>> {
    let folder = computer.state.join("locks");
    let (seen, clock) = (folder.join(format!("{repo}.seen.json")), folder.join(format!("{repo}.clock.json")));
    let _alone = files::lock(computer, &format!("{repo}.seen.lock"), true)?;
    let (now, before, times) = (look()?, files::note(&clock), files::note(&seen));
    // By how much the wall clock went forward by itself. After another start of the computer nobody knows it.
    let moved = before
        .get("offset")
        .and_then(Value::as_f64)
        .filter(|_| tables::text(&before, "start") == now.start)
        .map(|offset| (now.offset() - offset).max(0.0));
    let since = |(name, sign): &(&str, &str)| {
        let one = times.get(*name).filter(|one| one[0] == *sign)?;
        Some(one[1].as_f64()? + moved?).filter(|since| *since <= now.wall)
    };
    let since: Vec<f64> = signs.iter().map(|one| since(one).unwrap_or(now.wall)).collect();
    let kept: tables::Table = signs.iter().zip(&since).map(|((name, sign), since)| (name.to_string(), json!([sign, since]))).collect();
    files::write_whole(&seen, &base::text::json(&Value::Object(kept)))?;
    // After the times: a stop between the two moves them once more, and that makes them shorter.
    files::write_whole(&clock, &base::text::json(&json!({"start": now.start, "offset": now.offset()})))?;
    Ok(since.iter().map(|since| now.wall - since).collect())
}
