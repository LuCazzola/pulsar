//! This computer, as the other people of a project see it.
use base::{Computer, Fault, Result, files, tables};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::json;

/// The names that a computer can have before a person gives it one.
pub const NAMES: [&str; 12] =
    ["Vega", "Rigel", "Altair", "Deneb", "Mira", "Capella", "Sirius", "Spica", "Antares", "Polaris", "Bellatrix", "Castor"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub id: String,
    /// The one that the person gave it for the control page, else the name of a star. Never the host name: everybody who can
    /// read the project can read it.
    pub name: String,
    /// Whether the person gave it its name.
    pub is_named: bool,
}

impl Identity {
    /// That of this computer. The first call makes its id.
    pub fn here(computer: &Computer) -> Result<Identity> {
        let _alone = files::lock(computer, "computer.lock", true)?; // two first calls would make two ids
        let file = computer.state.join("page/computer.json");
        let known = files::object(&file)?.unwrap_or_default();
        let (mut id, name) = (tables::text(&known, "id").to_string(), tables::text(&known, "name").to_string());
        if id.is_empty() {
            id = random()?;
            files::write_whole(&file, &base::text::json(&json!({"id": id, "name": name})))?;
        }
        let star = u128::from_str_radix(&id, 16).unwrap_or(0) % NAMES.len() as u128;
        let is_named = !name.is_empty();
        Ok(Identity { name: if is_named { name } else { NAMES[star as usize].into() }, is_named, id })
    }

    /// Give this computer the name that the person chose.
    pub fn rename(computer: &Computer, name: &str) -> Result<()> {
        let id = Identity::here(computer)?.id;
        let _alone = files::lock(computer, "computer.lock", true)?;
        files::write_whole(&computer.state.join("page/computer.json"), &base::text::json(&json!({"id": id, "name": name})))
    }
}

/// 32 digits that nobody has a second time.
pub(crate) fn random() -> Result<String> {
    let mut bytes = [0; 16];
    SystemRandom::new().fill(&mut bytes).map_err(|_| Fault::new("this computer gives no random numbers"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}
