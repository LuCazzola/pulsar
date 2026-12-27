//! `pulsar open`: the local app in the browser of this computer.
use std::time::Duration;

use base::computer::variable;
use base::{Computer, Result, fail};

use crate::repositories::Repositories;
use crate::{phones, terminal};

/// The words with which this program serves the app in the background.
const SERVE: [&str; 2] = ["open", "--serve"];

pub fn open(computer: &Computer) -> Result<()> {
    let Some(browser) = terminal::browser() else {
        computer.tell("no screen here: run `pulsar open` at the computer where you sit, and the app opens in its browser");
        return Ok(());
    };
    let port = app::start(computer, &computer.running()?, &SERVE)?;
    let page = app::ticket(computer, port)?;
    // The browser gets the name of the file, never the code: each user can read a command line.
    if !terminal::open(&browser, &page.display().to_string()) {
        app::forget(computer, &page)?;
        return fail(format!("{} did not open. Set BROWSER to the program of your browser, then run `pulsar open` again", browser[0]));
    }
    computer.tell("the app is open in your browser");
    Ok(())
}

/// The process behind `open`. A test can make its time shorter, never longer.
pub fn serve(computer: &Computer) -> Result<()> {
    let shorter = variable("PULSAR_APP_IDLE_SECONDS").and_then(|seconds| seconds.parse().ok()).map(Duration::from_secs);
    let idle = shorter.map_or(app::IDLE, |time| time.min(app::IDLE));
    let repositories = Repositories::new();
    let phones = |asked: app::Phones<'_>| phones::answer(computer, asked);
    let screens = |asked| repositories.answer(computer, asked);
    app::serve(computer, env!("CARGO_PKG_VERSION"), idle, &phones, &screens, &|| repositories.busy())
}
