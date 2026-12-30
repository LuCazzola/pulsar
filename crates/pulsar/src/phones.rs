//! What the screen of the phones in the local app does: the same as `pulsar page`, `--off`, `--devices` and `--lock-out`.
//! Each answer goes to a browser, so none holds a token, the secret of the page, or the characters that open a code.
use std::cell::{Cell, RefCell};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use app::Phones;
use base::computer::in_session_of_an_agent;
use base::text::{plain_line, slug};
use base::{Computer, Fault, Result, fail, routines};
use desk::identity::Identity;
use page::connect::{self, Person, Wish};
use page::devices::{self, Device, LastRequest, NAME_MOST, Standing};
use page::qr;
use page::seal::{Code, Link, Mark};
use page::secret::Secret;
use page::setup::Setup;
use page::token::{GitHub, TOKENS, Token, Unfit};
use serde_json::{Value, json};

use crate::page::{others_than, put_on};
use crate::sign_in::form;
use crate::terminal::open_here;

pub fn answer(computer: &Computer, asked: Phones<'_>) -> Result<Value> {
    if in_session_of_an_agent() {
        return fail("the app is the owner's; an agent session does not use it");
    }
    match asked {
        Phones::Page => on_the_page(computer),
        Phones::PutOn { repo, name, create, code } => put(computer, &repo, &name, &create, &code),
        Phones::TakeOff { repo } => take_off(&repo),
        Phones::List => list(computer),
        Phones::Computers => computers(computer),
        Phones::Form { name, open } => the_form(computer, name, open),
        Phones::Add { name, token, letters } => add(computer, name, token, letters),
        Phones::WhatFollows { name } => {
            let others = others_than(&devices::list(computer)?, name)?;
            Ok(json!({"others": others, "token": token_name(name)}))
        }
        Phones::LockOut { name } => lock_out(computer, name),
    }
}

fn token_name(device: &str) -> String {
    format!("pulsar-page-{device}")
}

fn standing(standing: Standing) -> &'static str {
    match standing {
        Standing::SignedIn => "signed-in",
        Standing::Ended => "ended",
        Standing::SignInAgain => "again",
    }
}

fn minute(at: jiff::Timestamp) -> String {
    at.strftime("%Y-%m-%d %H:%M UTC").to_string()
}

fn list(computer: &Computer) -> Result<Value> {
    let found = devices::list(computer)?;
    let shown = |one: &Device| {
        // Not known and none yet are two different things, so neither gets a time.
        let last = match one.last_request {
            LastRequest::NotKnown => "not known".into(),
            LastRequest::NoneYet => "no request yet".into(),
            LastRequest::At(at) => minute(at),
        };
        json!({"name": one.name, "ends": one.ends, "standing": standing(one.standing), "last": last})
    };
    let unnamed = found.unnamed.as_ref().map(|(ends, how)| json!({"ends": ends, "standing": standing(*how)}));
    Ok(json!({"devices": found.named.iter().map(shown).collect::<Vec<_>>(), "unnamed": unnamed}))
}

fn computers(computer: &Computer) -> Result<Value> {
    let all = devices::computers(computer)?;
    let shown = |one: &devices::Seen| json!({"name": one.name, "seen": one.seen.map(minute)});
    Ok(json!({"computers": all.iter().map(shown).collect::<Vec<_>>()}))
}

/// The nickname as it is, or a refusal. The command line makes a nickname of any words, and this screen asks again.
fn nickname<'a>(computer: &Computer, name: &'a str) -> Result<&'a str> {
    if name.is_empty() || name.len() > NAME_MOST || slug(name) != name {
        return fail(format!("a nickname has {NAME_MOST} signs at most: small letters, digits and `-`, such as my-phone"));
    }
    let found = devices::list(computer)?;
    if found.is_taken(name) {
        return fail(format!("`{name}` is a device that is signed in already: take another nickname, such as {}", found.free_name(name)));
    }
    Ok(name)
}

fn setup(computer: &Computer) -> Result<Setup> {
    Setup::read(computer)?.ok_or_else(|| Fault::new("the control page is not set up here: set it up on this screen first"))
}

fn the_form(computer: &Computer, name: &str, open: bool) -> Result<Value> {
    let name = nickname(computer, name)?;
    let setup = setup(computer)?;
    need_secret(computer)?;
    let (login, repo) = setup.state_repo().split_once('/').unwrap_or(("", setup.state_repo()));
    let form = form(login, repo, name);
    if open {
        open_here(&form);
    }
    Ok(json!({"form": form, "repository": repo}))
}

/// [`Secret::need`] names a terminal, and this screen takes the code itself.
fn need_secret(computer: &Computer) -> Result<Secret> {
    Secret::read(computer)?
        .ok_or_else(|| Fault::new("this computer does not have the secret of the page: get it first, under Repositories on the page"))
}

/// Check the token as `pulsar page` does, and draw the code that the phone scans.
fn add(computer: &Computer, name: &str, pasted: &str, letters: &str) -> Result<Value> {
    let name = nickname(computer, name)?;
    let letters = Code::read(letters).ok_or_else(|| Fault::new("the browser sent no 12 characters: load the app again"))?;
    let setup = setup(computer)?;
    need_secret(computer)?;
    let tell = |_: &str| {};
    let github = GitHub::at(&github::api::address(), &tell);
    let phone = Token::read(pasted).and_then(|token| github.check(token, setup.state_repo())).map_err(|unfit| match unfit {
        Unfit::Wrong(why) => Fault::new(format!("{why} Delete a token that is wrong: {TOKENS}")),
        Unfit::Unchecked(fault) => fault,
    })?;
    // Read after GitHub's answer: a lock-out that ran meanwhile made a new one.
    let secret = need_secret(computer)?;
    let link = Link::with_code(connect::address(&setup), &phone, &secret, &letters)?;
    let drawn = qr::encode(link.address.as_bytes())?;
    let rows: Vec<String> = drawn.iter().map(|row| row.iter().map(|dark| if *dark { '1' } else { '0' }).collect()).collect();
    devices::note_sign_in(computer, name, phone.ends(), &Mark::of(&phone))?;
    Ok(json!({"code": rows, "ends": phone.ends()}))
}

/// The screen goes on meanwhile. Two acts at once that change the page would each start from the same old setup or secret.
fn one_at_a_time() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn linked(computer: &Computer) -> Vec<String> {
    let mut repos: Vec<String> = routines::all(computer).iter().map(|one| one.repo().to_string()).collect();
    repos.sort();
    repos.dedup();
    repos
}

/// Only a name of the list goes on, so a name from a request reaches no file.
fn refuse_unlinked(computer: &Computer, repo: &str) -> Result<()> {
    if linked(computer).iter().any(|one| one == repo) {
        return Ok(());
    }
    fail(format!("`{}` is not linked on this computer: link it on the screen Repositories", plain_line(repo)))
}

fn on_the_page(computer: &Computer) -> Result<Value> {
    // One that cannot be read is set up again, as `pulsar page` does.
    let setup = Setup::read(computer).ok().flatten().unwrap_or_default();
    let repos: Vec<Value> = linked(computer).iter().map(|repo| json!({"repo": repo, "on": setup.shows(repo)})).collect();
    let mine = Identity::here(computer)?;
    let name = if mine.is_named { mine.name } else { String::new() };
    // Only whether it is here. A damaged one counts as none, and the next try names it.
    let secret = matches!(Secret::read(computer), Ok(Some(_)));
    // A page with no repository on it still has its devices, so it counts as set up.
    Ok(json!({"set_up": !setup.state_repo().is_empty(), "secret": secret, "repos": repos, "name": name}))
}

/// One try of `pulsar page` for this repository. What it would ask at a terminal comes with the request: without it the
/// answer says what to ask, and the next try goes on.
fn put(computer: &Computer, repo: &str, name: &str, create: &str, code: &str) -> Result<Value> {
    refuse_unlinked(computer, repo)?;
    let _one = one_at_a_time();
    let new_repository = RefCell::new(None);
    let wants_code = Cell::new(false);
    let person = Person {
        hears: &|_| {},
        lets_make: &|full| {
            let yes = create == full;
            if !yes {
                *new_repository.borrow_mut() = Some(full.to_string());
            }
            yes
        },
        names: &|_| String::new(),
        code: &|| {
            wants_code.set(true);
            Some(code.to_string())
        },
    };
    let wish = Wish { repo, address: None, name: name.trim(), state_repo: create };
    match put_on(computer, &wish, &person, None, Duration::ZERO) {
        Ok((_, report)) => Ok(json!({"done": format!("{repo} is on the page."), "note": report.map(|told| told.trim().to_string())})),
        Err(fault) => {
            if let Some(full) = new_repository.take() {
                Ok(json!({"needs": "repository", "repository": full}))
            } else if wants_code.get() {
                // Without a code the fault names a terminal here, and the screen has a field instead.
                let why = if code.trim().is_empty() { String::new() } else { fault.to_string() };
                Ok(json!({"needs": "code", "why": why}))
            } else {
                Err(fault)
            }
        }
    }
}

fn take_off(repo: &str) -> Result<Value> {
    // A `Computer` of its own, so that no line of another act lands in the answer.
    let own = Computer::here()?;
    refuse_unlinked(&own, repo)?;
    let _one = one_at_a_time();
    let (done, notes) = own.listening(|| (connect::take_off(&own, repo), own.heard()));
    let notes: Vec<String> = notes.into_iter().map(|said| said.line).collect();
    Ok(json!({"done": done?, "note": notes.join(" ")}))
}

fn lock_out(computer: &Computer, name: &str) -> Result<Value> {
    let _one = one_at_a_time();
    others_than(&devices::list(computer)?, name)?;
    need_secret(computer)?;
    let heard = std::cell::RefCell::new(Vec::new());
    let person = Person {
        hears: &|line| heard.borrow_mut().push(line.trim().to_string()),
        lets_make: &|_| false,
        names: &|_| String::new(),
        code: &|| None,
    };
    devices::lock_out(computer, name, &person)?;
    // The app runs behind no terminal, so it opens the page where the person deletes the token.
    open_here(TOKENS);
    Ok(json!({"token": token_name(name), "tokens": TOKENS, "notes": heard.into_inner()}))
}
