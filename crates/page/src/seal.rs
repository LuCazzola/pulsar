//! The address that signs a phone in. A browser writes each address that it opens into its history. So the address holds the
//! token encrypted, and the person types the 12 characters that open it. `unwrap` in `web/js/vault.js` is the other side.
use std::num::NonZeroU32;

use base::{Fault, Result};
use ring::hmac::{HMAC_SHA256, Key, sign};
use ring::pbkdf2;
use ring::rand::{SecureRandom, SystemRandom};

use crate::token::Phone;

/// 32 letters, without 0, O, 1 and I: 12 of them are 60 bits.
const LETTERS: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
const CODE_LENGTH: usize = 12;
/// As in `web/js/vault.js`.
const ROUNDS: NonZeroU32 = NonZeroU32::new(1_000_000).expect("it is not 0");
const SALT: usize = 16;
const MARK: usize = 16;

/// The two halves of a sign-in. Whoever has both has the token, so this has no `Debug` either.
pub struct Link {
    /// The page's address, with the encrypted token behind the `#`. A browser sends that part to nobody.
    pub address: String,
    /// The characters that open it.
    pub code: String,
}

impl Link {
    /// A new one each time: no two have the same code or the same salt.
    pub fn new(page: &str, phone: &Phone) -> Result<Link> {
        let random = SystemRandom::new();
        let (mut code, mut salt) = ([0; CODE_LENGTH], [0; SALT]);
        let none = |_| Fault::new("this computer gives no random numbers");
        random.fill(&mut code).map_err(none)?;
        random.fill(&mut salt).map_err(none)?;
        let code: String = code.iter().map(|byte| char::from(LETTERS[usize::from(byte % 32)])).collect(); // 256 is 8 times 32
        let address = format!("{}/#s={}", page.trim_end_matches('/'), seal(&phone.words(), &code, &salt));
        Ok(Link { address, code })
    }
}

/// `text` encrypted and signed with `code`. PBKDF2 gives two keys. The first makes a stream, HMAC of 0, 1, 2 and so on, that is
/// xored with the text. The second signs salt and result: encrypt, then MAC. A new salt each time makes each stream new.
fn seal(text: &str, code: &str, salt: &[u8; SALT]) -> String {
    let mut keys = [0; 64];
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, ROUNDS, salt, code.as_bytes(), &mut keys);
    let [stream, mark] = [&keys[..32], &keys[32..]].map(|key| Key::new(HMAC_SHA256, key));
    let mut body = salt.to_vec();
    for (count, part) in (0_u32..).zip(text.as_bytes().chunks(32)) {
        body.extend(part.iter().zip(sign(&stream, &count.to_be_bytes()).as_ref()).map(|(byte, key)| byte ^ key));
    }
    let signed = sign(&mark, &body);
    body.extend(&signed.as_ref()[..MARK]);
    base64(&body)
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
        let said = answer_to(node, &json!(pairs).to_string(), Some(120));
        assert!(said.ok, "Node opens no seal: {}", said.err);
        serde_json::from_slice(&said.out).expect("JSON")
    }

    #[test]
    fn the_page_opens_the_seal_with_the_right_characters_only() {
        let token = format!("github_pat_{}", "x1".repeat(41));
        let Ok(read) = Token::read(&token) else { panic!("it has the form of a token") };
        let phone = Phone { token: read, ends: "2027-03-22".into() };
        let Ok(link) = Link::new("https://example.org/page/", &phone) else { panic!("there are random numbers") };
        let sealed = link.address.strip_prefix("https://example.org/page/#s=").expect("the address of the page");
        assert!(!link.address.contains(&token) && !link.address.contains(&link.code));
        assert!(link.code.len() == CODE_LENGTH && link.code.bytes().all(|letter| LETTERS.contains(&letter)));

        let other = |at: usize| {
            let mut code = link.code.clone().into_bytes();
            code[at] = if code[at] == b'A' { b'B' } else { b'A' };
            String::from_utf8(code).expect("letters")
        };
        let broken = format!("{}{}", if sealed.starts_with('A') { 'B' } else { 'A' }, &sealed[1..]);
        let (first, last) = (other(0), other(CODE_LENGTH - 1));
        let said = opened(&[(sealed, &link.code), (sealed, &first), (sealed, &last), (&broken, &link.code)]);
        assert_eq!(said, json!([{"token": token, "ends": "2027-03-22"}, null, null, null]));

        let Ok(again) = Link::new("https://example.org/page", &phone) else { panic!("there are random numbers") };
        assert!(again.address != link.address && again.code != link.code, "each one is new");
    }

    #[test]
    fn base64_has_the_form_for_an_address() {
        for (bytes, text) in [(&b""[..], ""), (b"f", "Zg"), (b"fo", "Zm8"), (b"foo", "Zm9v"), (b"\xfb\xff\xfe\xff", "-__-_w")] {
            assert_eq!(base64(bytes), text);
        }
    }
}
