//! The sign-in of a phone to the control page. The person makes a token for the state repository alone on GitHub, pastes it here
//! once, and scans it as a QR code. This computer keeps its last day only.
use base::text::slug;
use base::{Computer, Result};
use github::gh::quoted;
use jiff::Zoned;
use page::devices::{Devices, NAME_MOST};
use page::qr::{self, Fit};
use page::seal::{Link, Mark};
use page::secret::Secret;
use page::token::{DAYS, GitHub, TOKENS, Token, Unfit};

use crate::terminal::{Screen, ask, line, line_unless, open_here, says_yes};

const TRIES: usize = 5;

pub struct SignIn<'a> {
    /// The state repository, `<login>/<name>`.
    pub full: &'a str,
    /// Where the page is.
    pub address: &'a str,
    /// The last day of the last sign-in, or "".
    pub known: &'a str,
    /// Whether the page showed a project before. One sign-in opens all projects and computers of a person.
    pub was_used: bool,
    /// What opens the sealed page. The device gets it with the token.
    pub secret: &'a Secret,
    /// The devices that signed in from here: a nickname of one that is signed in is not taken twice.
    pub devices: &'a Devices,
    /// Keeps a device whose token is good.
    pub note: &'a dyn Fn(&SignedIn) -> Result<()>,
}

/// A device that signed in: its nickname, the last day of its token, and the mark that its requests name.
pub struct SignedIn {
    pub device: String,
    pub ends: String,
    pub mark: Mark,
}

impl SignIn<'_> {
    /// Take the person from no token to a phone that is signed in.
    pub fn run(&self, computer: &Computer) -> Result<()> {
        let today = Zoned::now().date().to_string();
        let is_good = self.known > today.as_str();
        if is_good && !says_yes(&format!("\nA sign-in is good until {}. Make one more, for another device?", self.known)) {
            return Ok(());
        }
        let again = "\nIs your phone, or another device, signed in to the page already? Then it shows this project too, and you are done.";
        if !is_good && self.was_used && says_yes(again) {
            return Ok(());
        }
        let device = nickname(self.devices);
        if self.devices.named.iter().any(|one| one.name == device) {
            computer.tell(format!("GitHub takes each name once: delete the old token pulsar-page-{device} first:\n{TOKENS}"));
        }
        let (login, name) = self.full.split_once('/').unwrap_or((self.full, ""));
        let form = form(login, name, &device);
        computer.tell(format!(
            "\nSign the device in.\n1. On GitHub's form, at \"Repository access\", choose \"Only select repositories\", then {name}. The \
             rest is filled in.\n2. Tap \"Generate token\", copy the token, and paste it here.\n{form}"
        ));
        open_here(&form);
        let tell = |words: &str| computer.tell(words);
        let github = GitHub::at(&github::api::address(), &tell);
        for _ in 0..TRIES {
            let pasted = line("Paste the token (it does not show; Enter alone: later): ", false)?;
            if pasted.is_empty() {
                break;
            }
            let phone = match Token::read(&pasted).and_then(|token| github.check(token, self.full)) {
                Ok(phone) => phone,
                Err(Unfit::Wrong(why)) => {
                    computer.tell(format!("FAIL  {why}\n      Delete a token that is wrong: {TOKENS}"));
                    continue;
                }
                Err(Unfit::Unchecked(fault)) => return Err(fault),
            };
            let ends = phone.ends().to_string();
            computer.tell(format!("pass  the token opens {} and nothing else that pulsar can see. It ends on {ends}", self.full));
            // Before the code: the person can close the terminal as soon as the phone is in.
            (self.note)(&SignedIn { device: device.clone(), ends, mark: Mark::of(&phone) })?;
            show(&Link::new(self.address, &phone, self.secret)?)?;
            computer.tell(format!(
                "This computer did not keep the token. To end this sign-in, delete pulsar-page-{device} on GitHub:\n{TOKENS}"
            ));
            return Ok(());
        }
        computer.tell("No phone is signed in. Go on at any time with: pulsar page");
        Ok(())
    }
}

/// The code of the page for another computer, on the second screen, until the person has typed it there.
pub fn show_secret(secret: &Secret) -> Result<()> {
    let code = secret.code();
    let groups: Vec<&str> = code.as_bytes().chunks(5).filter_map(|part| std::str::from_utf8(part).ok()).collect();
    let screen = Screen::open();
    screen.show(&format!(
        "The code of your control page. Type it on your other computer, where `pulsar page` asks for it:\n\n{}\n\nWhoever has it, and \
         your page's token, reads your page. Nobody else may see it.\n",
        groups.join("-")
    ));
    line("Enter: done. ", true)?;
    Ok(())
}

/// The person's word for the device. The token gets it as its name on GitHub, which takes each name once.
fn nickname(devices: &Devices) -> String {
    let mut usual = devices.free_name(&format!("phone-{}", Zoned::now().strftime("%m-%d")));
    let mut question = format!("\nA nickname for the device, such as phone or laptop. The token gets it as its name. [{usual}] ");
    loop {
        let said: String = slug(&ask(&question).unwrap_or_default()).chars().take(NAME_MOST).collect();
        let said = said.trim_end_matches('-');
        if said.is_empty() {
            return usual;
        }
        if !devices.is_taken(said) {
            return said.into();
        }
        usual = devices.free_name(said);
        question = format!("`{said}` is a device that is signed in already. Another nickname? [{usual}] ");
    }
}

/// GitHub's form, with all filled in that a link can fill. The choice of the repository is not in it.
pub(crate) fn form(login: &str, name: &str, device: &str) -> String {
    let about = format!("For pulsar's control page. Choose only the repository {name}.");
    let fields = [
        ("name", format!("pulsar-page-{device}")),
        ("description", about),
        ("target_name", login.into()),
        ("expires_in", DAYS.to_string()),
        ("contents", "write".into()),
    ];
    let fields: Vec<String> = fields.iter().map(|(key, value)| format!("{key}={}", quoted(value))).collect();
    format!("{TOKENS}/new?{}", fields.join("&"))
}

/// The code on the second screen, until the person is in. It is as large as the window lets it be, also when that changes.
fn show(link: &Link) -> Result<()> {
    /// The lines of the words and the question below the code, and the columns of the words beside it.
    const BELOW: usize = 5;
    const BESIDE: usize = 41;
    let code = qr::encode(link.address.as_bytes())?;
    let typed: Vec<&str> = link.code.as_bytes().chunks(4).filter_map(|part| std::str::from_utf8(part).ok()).collect();
    let (count, typed) = (link.code.len(), typed.join("-"));
    let said = format!(
        "Then type these {count} characters there: {typed}\nKeep them on this screen until you are in. Nobody else may see them.\n"
    );
    let aside = [
        "Scan it with your phone's camera.",
        &format!("Then type these {count} characters there:"),
        "",
        &format!("  {typed}"),
        "",
        "Keep them on this screen until you are",
        "in. Nobody else may see them.",
    ];
    let screen = Screen::open();
    let mut as_address = false;
    loop {
        let size = screen.size();
        let fit = Fit::largest(&code, size, BELOW, BESIDE);
        let question = if as_address {
            screen.show(&format!(
                "The page opens in your browser. If it does not, open this address there. Send it to nobody.\n\n{}\n\n{said}",
                link.address
            ));
            "Enter: done. "
        } else if let Some(fit) = fit {
            let mut drawn = qr::lines(&code, fit);
            if fit.is_beside {
                drawn.iter_mut().skip(2).zip(aside).for_each(|(line, words)| *line += &format!("  {words}"));
                screen.show(&format!("{}\n", drawn.join("\n")));
            } else {
                screen.show(&format!("{}\nScan it with your phone's camera. {said}", drawn.join("\n")));
            }
            "Enter: done. No phone? Type here: the page opens on this computer. "
        } else {
            let (columns, lines) = size;
            screen.show(&format!(
                "The code needs a larger window than {columns} columns and {lines} lines. Make the window larger, or its letters smaller \
                 (Ctrl and -). The code comes by itself.\n"
            ));
            "No phone? Type here: the page opens on this computer. "
        };
        let Some(answer) = line_unless(question, || screen.size() != size)? else { continue };
        match answer.to_lowercase().as_str() {
            "here" => {
                as_address = true;
                open_here(&link.address);
            }
            "link" => as_address = true, // it is only shown, for another computer
            _ if as_address || fit.is_some() => return Ok(()),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::process::{Command, Stdio};

    use super::*;

    #[test]
    fn a_nickname_fits_in_the_name_of_the_token() {
        // `nickname` reads this program's input, so the test starts itself again with another one.
        if let Ok(wanted) = std::env::var("PULSAR_TEST_NICKNAME") {
            let name = nickname(&Devices::default());
            assert!(if wanted.is_empty() { name.starts_with("phone-") } else { name == wanted }, "{name}");
            return;
        }
        let long = "x".repeat(27);
        for (typed, wanted) in
            [("My Laptop!".to_string(), "my-laptop"), (format!("{long} yz"), &long), ("../é&a=b".into(), "a-b"), (" ".into(), "")]
        {
            let mut child = Command::new(std::env::current_exe().expect("this program"))
                .args(["--exact", "sign_in::tests::a_nickname_fits_in_the_name_of_the_token"])
                .env("PULSAR_TEST_NICKNAME", wanted)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .expect("it starts");
            child.stdin.take().expect("a pipe").write_all(format!("{typed}\n").as_bytes()).expect("the person types");
            let done = child.wait_with_output().expect("it ends");
            let out = String::from_utf8_lossy(&done.stdout);
            assert!(done.status.success() && out.contains("1 passed"), "{typed:?}: {out}");
        }
    }

    #[test]
    fn the_form_on_github_is_filled_in() {
        let form = form("acme", "pulsar-state", "my-phone");
        assert!(
            form.starts_with(
                "https://github.com/settings/personal-access-tokens/new?name=pulsar-page-my-phone&description=For%20pulsar%27s"
            )
        );
        assert!(form.ends_with("&target_name=acme&expires_in=90&contents=write"), "{form}");
    }
}
