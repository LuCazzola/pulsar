//! The secret that GitHub never gets. The computers of a person and their devices have it, and nobody else: what a computer
//! writes into the state repository is sealed with it. So the token of the page, or the GitHub account, reads nothing.
//! `web/js/sealed.js` is the other side.
//!
//! The secret is 128 random bits, in `page.key` of the person's own settings, which no session reads. HKDF makes one key for
//! each use from it. It has no `Debug` and no `Display`, so no message, fault or log can hold it by mistake.
//!
//! A request of a device is sealed with it too, so the token of the page orders nothing. `pulsar page --new-secret` makes a
//! new one and leaves a note sealed with the old one: a computer that reads it gives its secret up, and asks for the new one.
use std::path::PathBuf;

use base::{Computer, Fault, Result, fail, files};
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};
use ring::{hkdf, hmac};

/// 32 letters, without 0, O, 1 and I.
pub(crate) const LETTERS: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
/// The letters of the secret, then those of its check.
const SECRET_LETTERS: usize = 26;
const CHECK_LETTERS: usize = 4;
/// How a sealed file begins. No JSON and no picture begins so.
const MARK: &[u8] = b"PSL1";
/// What `page.key` holds once another computer changed the secret.
const CHANGED: &str = "changed";
/// Where the notes of changed secrets are in the state repository. No computer has a folder of this name: its has a dot.
pub(crate) const NOTES: &str = "changed/";

pub struct Secret([u8; 16]);

impl Secret {
    pub fn file(computer: &Computer) -> PathBuf {
        computer.config.join("page.key")
    }

    /// A new one.
    pub fn new() -> Result<Secret> {
        let mut bytes = [0; 16];
        random(&mut bytes)?;
        Ok(Secret(bytes))
    }

    /// The one of this computer, None when it has none. A damaged file is not the same as none.
    pub fn read(computer: &Computer) -> Result<Option<Secret>> {
        let file = Secret::file(computer);
        let damaged = || {
            let why = "is damaged, so no state is written: delete it, then run `pulsar page` in a terminal";
            Fault::at(&file, why)
        };
        let Some(text) = files::text(&file).map_err(|_| damaged())? else { return Ok(None) };
        if text.trim() == CHANGED {
            return Ok(None);
        }
        Secret::from_code(&text).map(Some).ok_or_else(damaged)
    }

    /// The same, where there must be one.
    pub fn need(computer: &Computer) -> Result<Secret> {
        Secret::read(computer)?.ok_or_else(|| {
            let was_changed = files::text(&Secret::file(computer)).ok().flatten().is_some_and(|text| text.trim() == CHANGED);
            Fault::new(if was_changed {
                "the secret of the control page was changed on another computer, so this one does no request and writes no state: run \
                 `pulsar page` in a terminal, and type the code that `pulsar page --code` shows there"
            } else {
                "this computer has no secret of the control page, so it does no request and writes no state: run `pulsar page` in a \
                 terminal"
            })
        })
    }

    /// Give it up: another computer made a new one.
    pub(crate) fn give_up(computer: &Computer) -> Result<()> {
        files::write_private(&Secret::file(computer), &format!("{CHANGED}\n"))
    }

    pub fn keep(&self, computer: &Computer) -> Result<()> {
        files::write_private(&Secret::file(computer), &format!("{}\n", self.code()))
    }

    /// Keep one that this computer made to take the place of another. The mark goes first: a cut between the two leaves no
    /// secret that counts as a stranger.
    pub(crate) fn keep_as_made(&self, computer: &Computer) -> Result<()> {
        files::write_private(&Secret::made_file(computer), &format!("{}\n", self.mark()))?;
        self.keep(computer)
    }

    /// Whether [`Secret::keep_as_made`] kept this one. The other computers then write with the old one until they have it.
    fn was_made_here(&self, computer: &Computer) -> bool {
        files::text(&Secret::made_file(computer)).ok().flatten().is_some_and(|mark| mark.trim() == self.mark())
    }

    fn made_file(computer: &Computer) -> PathBuf {
        computer.config.join("page.made")
    }

    /// It tells this secret from another one, and does not give it away.
    fn mark(&self) -> String {
        self.keys().name_of("pulsar secret made here")
    }

    /// The secret as the person copies it to another computer: its letters, and a check that finds a typing fault.
    pub fn code(&self) -> String {
        let bits = u128::from_be_bytes(self.0);
        // 26 letters are 130 bits: the last two are 0.
        let letter = |at: usize| match at {
            25 => (bits << 2) as usize & 31,
            _ => (bits >> (123 - 5 * at)) as usize & 31,
        };
        (0..SECRET_LETTERS).map(letter).chain(self.check()).map(|index| char::from(LETTERS[index])).collect()
    }

    /// What the person typed, in groups or not, in any case. None when it is no secret.
    pub fn from_code(typed: &str) -> Option<Secret> {
        let typed = typed.chars().filter(|letter| !letter.is_whitespace() && *letter != '-');
        let index = |letter: char| LETTERS.iter().position(|one| char::from(*one) == letter.to_ascii_uppercase());
        let all: Vec<usize> = typed.map(index).collect::<Option<_>>()?;
        if all.len() != SECRET_LETTERS + CHECK_LETTERS || all[SECRET_LETTERS - 1] & 3 != 0 {
            return None;
        }
        let high = all[..SECRET_LETTERS - 1].iter().fold(0_u128, |bits, index| bits << 5 | *index as u128);
        let secret = Secret((high << 3 | all[SECRET_LETTERS - 1] as u128 >> 2).to_be_bytes());
        secret.check().eq(all[SECRET_LETTERS..].iter().copied()).then_some(secret)
    }

    fn check(&self) -> impl Iterator<Item = usize> + use<> {
        let sum = digest(&SHA256, &self.0);
        let bits = sum.as_ref().iter().take(4).fold(0_u32, |bits, byte| bits << 8 | u32::from(*byte));
        (0..CHECK_LETTERS).map(move |at| (bits >> (27 - 5 * at)) as usize & 31)
    }

    pub fn keys(&self) -> Keys {
        let root = hkdf::Salt::new(hkdf::HKDF_SHA256, &[]).extract(&self.0);
        let mut state = [0; 32];
        let mut names = [0; 32];
        let mut requests = [0; 32];
        for (key, use_of_it) in
            [(&mut state, "pulsar page state 1"), (&mut names, "pulsar page names 1"), (&mut requests, "pulsar page requests 1")]
        {
            let info = [use_of_it.as_bytes()];
            let filled = root.expand(&info, hkdf::HKDF_SHA256.hmac_algorithm()).and_then(|okm| okm.fill(key));
            filled.expect("32 bytes are far under what HKDF gives");
        }
        let key = |bytes: &[u8]| LessSafeKey::new(UnboundKey::new(&AES_256_GCM, bytes).expect("a key of AES-256 has 32 bytes"));
        Keys { files: key(&state), requests: key(&requests), names: hmac::Key::new(hmac::HMAC_SHA256, &names) }
    }
}

fn random(bytes: &mut [u8]) -> Result<()> {
    SystemRandom::new().fill(bytes).map_err(|_| Fault::new("this computer gives no random numbers"))
}

/// The keys that come from the secret.
pub struct Keys {
    files: LessSafeKey,
    requests: LessSafeKey,
    names: hmac::Key,
}

/// What a sealed file is bound to: its kind, its folder, and the name of a picture. Moved anywhere else, it does not open.
fn bound(kind: &str, place: &str, name: &str) -> Vec<u8> {
    format!("pulsar {kind}\n{place}\n{name}").into_bytes()
}

/// Whether a file of the state repository is sealed, whoever sealed it.
pub fn is_sealed(file: &[u8]) -> bool {
    file.starts_with(MARK)
}

impl Keys {
    fn seal(key: &LessSafeKey, to: &[u8], nonce: [u8; NONCE_LEN], data: &[u8]) -> Result<Vec<u8>> {
        let mut body = data.to_vec();
        let sealed = key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(to), &mut body);
        sealed.map_err(|_| Fault::new("a file is too large to be sealed"))?;
        Ok([MARK, &nonce, &body].concat())
    }

    fn open(key: &LessSafeKey, to: &[u8], file: &[u8]) -> Option<Vec<u8>> {
        let (nonce, body) = file.strip_prefix(MARK)?.split_at_checked(NONCE_LEN)?;
        let mut body = body.to_vec();
        let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
        let length = key.open_in_place(nonce, Aad::from(to), &mut body).ok()?.len();
        body.truncate(length);
        Some(body)
    }

    /// The `state.json` of the folder `place`, sealed with a new nonce.
    pub fn seal_state(&self, place: &str, state: &[u8]) -> Result<Vec<u8>> {
        let mut nonce = [0; NONCE_LEN];
        random(&mut nonce)?;
        Keys::seal(&self.files, &bound("state", place, ""), nonce, state)
    }

    /// None for a file that is plain, changed, of another folder or of another secret.
    pub fn open_state(&self, place: &str, file: &[u8]) -> Option<Vec<u8>> {
        Keys::open(&self.files, &bound("state", place, ""), file)
    }

    /// The request `id` for the computer of the folder `place`, as a device seals it.
    pub fn seal_request(&self, place: &str, id: &str, request: &[u8]) -> Result<Vec<u8>> {
        let mut nonce = [0; NONCE_LEN];
        random(&mut nonce)?;
        Keys::seal(&self.requests, &bound("request", place, id), nonce, request)
    }

    /// None for a file that is plain, changed, of another folder, id or secret, or no request at all.
    pub fn open_request(&self, place: &str, id: &str, file: &[u8]) -> Option<Vec<u8>> {
        Keys::open(&self.requests, &bound("request", place, id), file)
    }

    /// The path and the content of the note that this secret was changed. Only who has the secret can write it.
    pub(crate) fn change_note(&self) -> Result<(String, Vec<u8>)> {
        let mut nonce = [0; NONCE_LEN];
        random(&mut nonce)?;
        let file = Keys::seal(&self.files, &bound("changed", "", ""), nonce, CHANGED.as_bytes())?;
        Ok((self.note_path(), file))
    }

    pub(crate) fn note_path(&self) -> String {
        format!("{NOTES}{}", self.name_of("pulsar secret changed"))
    }

    pub(crate) fn says_changed(&self, note: &[u8]) -> bool {
        Keys::open(&self.files, &bound("changed", "", ""), note).is_some()
    }

    /// The name in the state repository of the picture that this computer calls `name`. It says nothing to who has no secret.
    pub fn name_of(&self, name: &str) -> String {
        hmac::sign(&self.names, name.as_bytes()).as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// A picture. The same picture at the same place gives the same file, so it goes to GitHub once. Its nonce comes from
    /// a keyed hash of the place, the name and the content, so two contents never share one.
    pub fn seal_picture(&self, place: &str, name: &str, data: &[u8]) -> Result<Vec<u8>> {
        let to = bound("media", place, name);
        let mut context = hmac::Context::with_key(&self.names);
        for part in [&b"nonce\n"[..], &to, b"\n", data] {
            context.update(part);
        }
        let mut nonce = [0; NONCE_LEN];
        nonce.copy_from_slice(&context.sign().as_ref()[..NONCE_LEN]);
        Keys::seal(&self.files, &to, nonce, data)
    }

    pub fn open_picture(&self, place: &str, name: &str, file: &[u8]) -> Option<Vec<u8>> {
        Keys::open(&self.files, &bound("media", place, name), file)
    }
}

/// Why this computer cannot seal what the page shows, "" when it can.
pub fn lack(computer: &Computer) -> String {
    Secret::need(computer).err().map_or_else(String::new, |fault| fault.first_line().to_string())
}

/// The secret for a computer that sets its page up. `sealed` are the sealed states of other computers in the state
/// repository, each with its folder. `typed` asks the person for the code of another computer, None when nobody is there. True: it is new.
pub(crate) fn of_the_page(computer: &Computer, sealed: &[(String, Vec<u8>)], typed: &dyn Fn() -> Option<String>) -> Result<(Secret, bool)> {
    let opens = |secret: &Secret| {
        let keys = secret.keys();
        sealed.is_empty() || sealed.iter().any(|(place, file)| keys.open_state(place, file).is_some())
    };
    if let Some(secret) = Secret::read(computer)? {
        if !opens(&secret) && !secret.was_made_here(computer) {
            return fail(format!(
                "your other computers seal with another secret than this one, and nothing was written: delete {}, then run `pulsar page` \
                 and type their code",
                Secret::file(computer).display()
            ));
        }
        return Ok((secret, false));
    }
    if sealed.is_empty() {
        return Ok((Secret::new()?, true));
    }
    let Some(code) = typed().filter(|code| !code.trim().is_empty()) else {
        return fail(
            "another computer of yours seals the page, and this one needs its code, so nothing was written: run `pulsar page --code` \
             there, and `pulsar page` in a terminal here. When no computer has it any more, delete pulsar-state on GitHub",
        );
    };
    let Some(secret) = Secret::from_code(&code).filter(|secret| opens(secret)) else {
        return fail("that is not the code of your page, so nothing was written: `pulsar page --code` on another computer shows it");
    };
    Ok((secret, false))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use base::programs::{answer_to, command};
    use serde_json::json;

    use super::*;

    #[test]
    fn the_code_is_the_secret_and_a_typing_fault_is_found() {
        for bytes in [[0; 16], [255; 16], *b"0123456789abcdef"] {
            let code = Secret(bytes).code();
            assert_eq!(code.len(), 30);
            assert_eq!(Secret::from_code(&code).map(|secret| secret.0), Some(bytes));
            let grouped = format!(" {}-{} ", code[..5].to_lowercase(), &code[5..]);
            assert_eq!(Secret::from_code(&grouped).map(|secret| secret.0), Some(bytes));
            for at in 0..30 {
                let mut other = code.clone().into_bytes();
                other[at] = if other[at] == b'A' { b'B' } else { b'A' };
                let other = String::from_utf8(other).expect("letters");
                assert!(Secret::from_code(&other).is_none(), "{code} with another letter at {at}");
            }
        }
        assert!(Secret::from_code("").is_none() && Secret::from_code(&"2".repeat(31)).is_none());
    }

    /// The page opens what this computer seals: `web/js/sealed.js`, run by Node.
    #[test]
    fn the_page_opens_what_is_sealed_here() {
        const SCRIPT: &str = "import {webcrypto} from 'node:crypto'; import {readFileSync} from 'node:fs';
            globalThis.crypto ??= webcrypto;
            const code = readFileSync(process.argv[1]).toString('base64'), [secret, files] = JSON.parse(readFileSync(0));
            const page = await import(`data:text/javascript;base64,${code}`), keys = await page.keys(secret);
            const opened = await Promise.all(files.map(([kind, name, file]) => page.open(keys, kind, 'a.1/demo', name, new Uint8Array(file))));
            console.log(JSON.stringify([await page.nameOf(keys, 'p.png'), ...opened.map(data => data && Buffer.from(data).toString())]));";
        let secret = Secret(*b"0123456789abcdef");
        let keys = secret.keys();
        let state = keys.seal_state("a.1/demo", b"the state").expect("sealed");
        let picture = keys.seal_picture("a.1/demo", "p.png", b"the picture").expect("sealed");
        let files = json!([["state", "", state], ["media", "p.png", picture], ["state", "", picture]]);
        let module = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/js/sealed.js").display().to_string();
        let node = command("node", &["--input-type=module", "-e", SCRIPT, &module], None);
        let said = answer_to(node, json!([secret.code(), files]).to_string(), Some(120));
        assert!(said.ok, "Node opens nothing: {}", said.err);
        let said: serde_json::Value = serde_json::from_slice(&said.out).expect("JSON");
        assert_eq!(said, json!([keys.name_of("p.png"), "the state", "the picture", null]));
    }

    #[test]
    fn a_file_opens_at_its_own_place_only() {
        let (keys, other) = (Secret([1; 16]).keys(), Secret([2; 16]).keys());
        let state = keys.seal_state("a.1/demo", b"{}").expect("sealed");
        assert_eq!(keys.open_state("a.1/demo", &state), Some(b"{}".to_vec()));
        assert!(is_sealed(&state) && !is_sealed(b"{}"));
        let mut changed = state.clone();
        *changed.last_mut().expect("bytes") ^= 1;
        for (keys, place, file) in
            [(&keys, "a.2/demo", &state), (&keys, "a.1/other", &state), (&keys, "a.1/demo", &changed), (&other, "a.1/demo", &state)]
        {
            assert_eq!(keys.open_state(place, file), None);
        }
        assert_eq!(keys.open_picture("a.1/demo", "", &state), None, "a state is no picture");

        let picture = keys.seal_picture("a.1/demo", "p.png", b"png").expect("sealed");
        assert_eq!(picture, keys.seal_picture("a.1/demo", "p.png", b"png").expect("sealed"), "it goes to GitHub once");
        assert_eq!(keys.open_picture("a.1/demo", "p.png", &picture), Some(b"png".to_vec()));
        assert_eq!(keys.open_picture("a.1/demo", "q.png", &picture), None, "not under another name");
        assert_ne!(keys.name_of("p.png"), other.name_of("p.png"), "the name says nothing without the secret");
        assert!(keys.name_of("p.png").len() == 64 && !keys.name_of("p.png").contains("p.png"));
    }
}
