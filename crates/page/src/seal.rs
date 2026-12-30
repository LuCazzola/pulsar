//! The address that signs a phone in. A browser writes each address that it opens into its history. So the address holds the
//! token and the secret of the page encrypted, and the person types the 12 characters that open it. `unwrap` in
//! `web/js/vault.js` is the other side.
use std::num::NonZeroU32;

use base::{Fault, Result};
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use ring::{digest, pbkdf2};

use crate::secret::{LETTERS, Secret};
use crate::token::Phone;

const CODE_LENGTH: usize = 12;
/// As in `web/js/vault.js`.
const ROUNDS: NonZeroU32 = NonZeroU32::new(1_000_000).expect("it is not 0");
const SALT: usize = 16;
/// What the seal is of, as in `web/js/vault.js`.
const OF: &[u8] = b"pulsar sign-in 2";
/// What a mark is a hash of, before the token, as in `web/js/github.js`.
const MARK_OF: &str = "pulsar device ";
const MARK: usize = 16;

/// What a device names itself by in a request: 16 signs of a hash of its token. From a mark nobody finds the token, which is
/// long and random. It is no proof: each device has the same secret, so no guard rests on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark(String);

impl Mark {
    /// The mark in this text. None for a text that has not its form.
    pub fn read(text: &str) -> Option<Mark> {
        let fits = text.len() == MARK && text.bytes().all(|sign| matches!(sign, b'0'..=b'9' | b'a'..=b'f'));
        fits.then(|| Mark(text.into()))
    }

    /// That of the device which signs in with this token.
    pub fn of(phone: &Phone) -> Mark {
        let words = phone.words();
        let token = words.split(' ').next().unwrap_or_default();
        let hash = digest::digest(&digest::SHA256, format!("{MARK_OF}{token}").as_bytes());
        Mark(hash.as_ref()[..MARK / 2].iter().map(|byte| format!("{byte:02x}")).collect())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The characters that open a sign-in. They are made where the person reads them: the program makes them for a terminal,
/// and the local app makes them in its browser. It has no `Debug`, so no message or log can hold it by mistake.
pub struct Code(String);

impl Code {
    /// The code in this text. None for a text that has not its form.
    pub fn read(text: &str) -> Option<Code> {
        let fits = text.len() == CODE_LENGTH && text.bytes().all(|letter| LETTERS.contains(&letter));
        fits.then(|| Code(text.into()))
    }
}

/// The two halves of a sign-in. Whoever has both has the token and the secret, so this has no `Debug` either.
pub struct Link {
    /// The page's address, with the sealed token and secret behind the `#`. A browser sends that part to nobody.
    /// A new form of the seal needs a new name in place of `s`: `s2`, then `s3`. A page that does not know it says so.
    /// With the old name it would refuse the right characters.
    pub address: String,
    /// The characters that open it.
    pub code: String,
}

impl Link {
    /// A new one each time: no two have the same code or the same salt.
    pub fn new(page: &str, phone: &Phone, secret: &Secret) -> Result<Link> {
        let mut code = [0; CODE_LENGTH];
        SystemRandom::new().fill(&mut code).map_err(no_random)?;
        let code: String = code.iter().map(|byte| char::from(LETTERS[usize::from(byte % 32)])).collect(); // 256 is 8 times 32
        Link::with_code(page, phone, secret, &Code(code))
    }

    /// The same with characters that were made elsewhere.
    pub fn with_code(page: &str, phone: &Phone, secret: &Secret, code: &Code) -> Result<Link> {
        let random = SystemRandom::new();
        let (mut salt, mut nonce) = ([0; SALT], [0; NONCE_LEN]);
        random.fill(&mut salt).map_err(no_random)?;
        random.fill(&mut nonce).map_err(no_random)?;
        let words = format!("{} {}", phone.words(), secret.code());
        let address = format!("{}/#s={}", page.trim_end_matches('/'), seal(&words, &code.0, &salt, nonce)?);
        Ok(Link { address, code: code.0.clone() })
    }
}

fn no_random(_: ring::error::Unspecified) -> Fault {
    Fault::new("this computer gives no random numbers")
}

/// `text` sealed with AES-256-GCM, with a key that PBKDF2 makes of `code`: salt, nonce, then the sealed text.
fn seal(text: &str, code: &str, salt: &[u8; SALT], nonce: [u8; NONCE_LEN]) -> Result<String> {
    let mut key = [0; 32];
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, ROUNDS, salt, code.as_bytes(), &mut key);
    let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &key).expect("a key of AES-256 has 32 bytes"));
    let mut sealed = text.as_bytes().to_vec();
    key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(OF), &mut sealed)
        .map_err(|_| Fault::new("the sign-in is too long to be sealed"))?;
    Ok(base64(&[&salt[..], &nonce, &sealed].concat()))
}

/// In the form that an address can hold, without `=` at the end.
fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let signs = bytes.chunks(3).flat_map(|three| {
        let bits = three.iter().fold(0, |bits, byte| bits << 8 | usize::from(*byte)) << (8 * (3 - three.len()));
        (0..=three.len()).map(move |at| char::from(SIGNS[bits >> (18 - 6 * at) & 63]))
    });
    signs.collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use base::programs::{answer_to, command};
    use serde_json::{Value, json};

    use super::*;
    use crate::token::Token;

    /// What `unwrap` of the page makes of each pair of a seal and a code, run by Node.
    fn opened(pairs: &[(&str, &str)]) -> Value {
        const SCRIPT: &str = "import {webcrypto} from 'node:crypto'; import {readFileSync} from 'node:fs';
            globalThis.crypto ??= webcrypto;
            const vault = readFileSync(process.argv[1]).toString('base64'), pairs = JSON.parse(readFileSync(0));
            const {unwrap} = await import(`data:text/javascript;base64,${vault}`);
            console.log(JSON.stringify(await Promise.all(pairs.map(([sealed, code]) => unwrap(sealed, code)))));";
        let vault = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/js/vault.js").display().to_string();
        let node = command("node", &["--input-type=module", "-e", SCRIPT, &vault], None);
        let said = answer_to(node, json!(pairs).to_string(), Some(120));
        assert!(said.ok, "Node opens no seal: {}", said.err);
        serde_json::from_slice(&said.out).expect("JSON")
    }

    #[test]
    fn the_page_opens_the_seal_with_the_right_characters_only() {
        let token = format!("github_pat_{}", "x1".repeat(41));
        let Ok(read) = Token::read(&token) else { panic!("it has the form of a token") };
        let phone = Phone { token: read, ends: "2027-03-22".into() };
        let secret = Secret::new().expect("there are random numbers");
        let Ok(link) = Link::new("https://example.org/page/", &phone, &secret) else { panic!("there are random numbers") };
        let sealed = link.address.strip_prefix("https://example.org/page/#s=").expect("the address of the page");
        assert!(!link.address.contains(&token) && !link.address.contains(&link.code) && !link.address.contains(&secret.code()));
        assert!(link.code.len() == CODE_LENGTH && link.code.bytes().all(|letter| LETTERS.contains(&letter)));

        let other = |at: usize| {
            let mut code = link.code.clone().into_bytes();
            code[at] = if code[at] == b'A' { b'B' } else { b'A' };
            String::from_utf8(code).expect("letters")
        };
        let broken = format!("{}{}", if sealed.starts_with('A') { 'B' } else { 'A' }, &sealed[1..]);
        let (first, last) = (other(0), other(CODE_LENGTH - 1));
        let said = opened(&[(sealed, &link.code), (sealed, &first), (sealed, &last), (&broken, &link.code)]);
        assert_eq!(said, json!([{"token": token, "ends": "2027-03-22", "secret": secret.code()}, null, null, null]));

        // Characters that the app's browser made open the seal too, and nothing else is taken for them.
        let mine = Code::read("ABCDEFGH2345").expect("12 letters");
        let Ok(theirs) = Link::with_code("https://example.org/page", &phone, &secret, &mine) else { panic!("random numbers") };
        let sealed = theirs.address.split_once("#s=").expect("the seal").1;
        assert_eq!(opened(&[(sealed, "ABCDEFGH2345")])[0]["token"], token.as_str());
        for text in ["ABCDEFGH234", "ABCDEFGH23456", "abcdefgh2345", "ABCDEFGH234O", ""] {
            assert!(Code::read(text).is_none(), "{text}");
        }

        let Ok(again) = Link::new("https://example.org/page", &phone, &secret) else { panic!("there are random numbers") };
        assert!(again.address != link.address && again.code != link.code, "each one is new");
    }

    #[test]
    fn the_page_makes_the_same_mark_of_a_token() {
        const SCRIPT: &str = "import {webcrypto} from 'node:crypto'; import {readFileSync} from 'node:fs';
            globalThis.crypto ??= webcrypto;
            const web = process.argv[1], load = async name => readFileSync(`${web}/${name}`, 'utf8');
            const source = (await load('github.js')).match(/^export const markOf[^]*?;$/m)[0];
            const {markOf} = await import(`data:text/javascript,${encodeURIComponent(source)}`);
            console.log(await markOf(String(readFileSync(0))));";
        let web = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/js").display().to_string();
        let token = format!("github_pat_{}", "x1".repeat(41));
        let said = answer_to(command("node", &["--input-type=module", "-e", SCRIPT, &web], None), token.clone(), Some(120));
        assert!(said.ok, "Node makes no mark: {}", said.err);
        let Ok(read) = Token::read(&token) else { panic!("it has the form of a token") };
        let mark = Mark::of(&Phone { token: read, ends: "2027-03-22".into() });
        assert_eq!(String::from_utf8_lossy(&said.out).trim(), mark.as_str());
        assert_eq!(Mark::read(mark.as_str()), Some(mark));
    }

    #[test]
    fn base64_has_the_form_for_an_address() {
        for (bytes, text) in [(&b""[..], ""), (b"f", "Zg"), (b"fo", "Zm8"), (b"foo", "Zm9v"), (b"\xfb\xff\xfe\xff", "-__-_w")] {
            assert_eq!(base64(bytes), text);
        }
    }
}
