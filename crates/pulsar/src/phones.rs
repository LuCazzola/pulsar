//! What the screen of the phones in the local app does: the same as `pulsar page`, `--devices` and `--lock-out`. Each
//! answer goes to a browser, so none holds a token, the secret of the page, or the characters that open a code.
use std::sync::{Mutex, PoisonError};

use app::Phones;
use base::text::slug;
use base::{Computer, Fault, Result, fail};
use page::connect::{self, Person};
use page::devices::{self, Device, LastRequest, NAME_MOST, Standing};
use page::qr;
use page::seal::{Code, Link, Mark};
use page::secret::Secret;
use page::setup::Setup;
use page::token::{GitHub, TOKENS, Token, Unfit};
use serde_json::{Value, json};

use crate::page::others_than;
use crate::sign_in::form;
use crate::terminal::open_here;

pub fn answer(computer: &Computer, asked: Phones<'_>) -> Result<Value> {
    match asked {
        Phones::List => list(computer),
        Phones::Computers => computers(computer),
        Phones::Form { name } => the_form(computer, name),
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
    Setup::read(computer)?.ok_or_else(|| Fault::new("the control page is not set up here: run `pulsar page` in a terminal"))
}

fn the_form(computer: &Computer, name: &str) -> Result<Value> {
    let name = nickname(computer, name)?;
    let setup = setup(computer)?;
    let (login, repo) = setup.state_repo().split_once('/').unwrap_or(("", setup.state_repo()));
    Ok(json!({"form": form(login, repo, name), "repository": repo}))
}

/// Check the token as `pulsar page` does, and draw the code that the phone scans.
fn add(computer: &Computer, name: &str, pasted: &str, letters: &str) -> Result<Value> {
    let name = nickname(computer, name)?;
    let letters = Code::read(letters).ok_or_else(|| Fault::new("the browser sent no 12 characters: load the app again"))?;
    let setup = setup(computer)?;
    let tell = |_: &str| {};
    let github = GitHub::at(&github::api::address(), &tell);
    let phone = Token::read(pasted).and_then(|token| github.check(token, setup.state_repo())).map_err(|unfit| match unfit {
        Unfit::Wrong(why) => Fault::new(format!("{why} Delete a token that is wrong: {TOKENS}")),
        Unfit::Unchecked(fault) => fault,
    })?;
    // Read after GitHub's answer: a lock-out that ran meanwhile made a new one.
    let secret = Secret::need(computer)?;
    let link = Link::with_code(connect::address(&setup), &phone, &secret, &letters)?;
    let drawn = qr::encode(link.address.as_bytes())?;
    let rows: Vec<String> = drawn.iter().map(|row| row.iter().map(|dark| if *dark { '1' } else { '0' }).collect()).collect();
    devices::note_sign_in(computer, name, phone.ends(), &Mark::of(&phone))?;
    Ok(json!({"code": rows, "ends": phone.ends()}))
}

fn lock_out(computer: &Computer, name: &str) -> Result<Value> {
    // The screen goes on meanwhile, and two lock-outs at once would start from the same old secret.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    others_than(&devices::list(computer)?, name)?;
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
