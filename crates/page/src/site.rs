//! A page of the person's own, at an organization of theirs. Browser storage is shared by all pages of one address, and all
//! GitHub Pages sites of one account have one address. So another site there could read the page's token: it goes to an
//! organization that holds nothing else, and never to a person's account.
use std::collections::BTreeMap;
use std::io::Read;
use std::time::{Duration, Instant};

use base::text::{pattern, sha256};
use base::version::Version;
use base::{Computer, Fault, Result, fail};
use serde_json::{Value, json};

use crate::github_api::{ask, make};
use crate::remote::{NotWritten, Remote};
use crate::token::agent;

/// In the site: it is pulsar's, and which files it has.
const MARK: &str = "pulsar-page.json";
const MARK_BYTES: u64 = 100_000;
/// Between two looks whether GitHub shows the page.
const LOOK: Duration = Duration::from_secs(5);

macro_rules! web {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_bytes!(concat!("../../../web/", $name)))),*]
    };
}

/// The page itself: the files of `web/`, so that one program brings all.
const WEB: &[(&str, &[u8])] = web![
    "fonts/OFL.txt",
    "fonts/red-hat-display-latin-ext.woff2",
    "fonts/red-hat-display-latin.woff2",
    "fonts/red-hat-text-latin-ext.woff2",
    "fonts/red-hat-text-latin.woff2",
    "icons/icon-180.png",
    "icons/icon-192.png",
    "icons/icon-512.png",
    "icons/icon.svg",
    "index.html",
    "js/chart.js",
    "js/demo-media.js",
    "js/demo.js",
    "js/dom.js",
    "js/fragment.js",
    "js/github.js",
    "js/jobs.js",
    "js/lines.js",
    "js/logic.js",
    "js/main.js",
    "js/media.js",
    "js/parts.js",
    "js/sealed.js",
    "js/sky.js",
    "js/vault.js",
    "js/views.js",
    "manifest.webmanifest",
    "page.css",
];

pub fn address_of(org: &str) -> String {
    format!("https://{}.github.io/", org.to_lowercase())
}

/// The files of the site. `index.html` names the address that is the page's own, so the page keeps the sign-in there. At
/// another address it asks first.
pub fn files_of(org: &str) -> BTreeMap<&'static str, Vec<u8>> {
    let own = format!("<html lang=\"en\" data-own=\"{}.github.io\">", org.to_lowercase());
    let file = |(name, content): &(&'static str, &[u8])| match *name {
        "index.html" => (*name, String::from_utf8_lossy(content).replacen("<html lang=\"en\">", &own, 1).into_bytes()),
        _ => (*name, content.to_vec()),
    };
    WEB.iter().map(file).chain([(".nojekyll", Vec::new())]).collect()
}

/// The same for the same files, in each version: a page of the person's own counts as old when it differs.
pub fn stamp_of(files: &BTreeMap<&str, Vec<u8>>) -> String {
    let all = files.iter().flat_map(|(name, content)| [format!("{name}\0{}\0", content.len()).as_bytes(), content].concat());
    sha256(&all.collect::<Vec<u8>>())
}

/// A fault when the page may not go to `org`.
pub fn is_fit(org: &str) -> Result<()> {
    if !pattern(r"\A[A-Za-z0-9](?:[A-Za-z0-9-]{0,37}[A-Za-z0-9])?\z").is_match(org) {
        return fail(format!("`{}` is no name of an organization", base::text::plain_line(org)));
    }
    let about = ask(&format!("users/{org}"))?;
    if about.status != 200 {
        return fail(format!("there is no organization {org} yet"));
    }
    let instead = "Give an organization that holds only the page";
    if about.body["type"] != "Organization" {
        return fail(format!("{org} is a person's account, and its address is shared by all its sites. {instead}"));
    }
    let mine = ask(&format!("user/memberships/orgs/{org}"))?;
    if mine.status != 200 || mine.body["role"] != "admin" || mine.body["state"] != "active" {
        return fail(format!("your login does not own the organization {org}"));
    }
    match other_site(org)? {
        Some(other) => fail(format!("{org} has another site already ({other}), and that one could read your token. {instead}")),
        None => Ok(()),
    }
}

/// A repository of the organization with a site that is not the page.
fn other_site(org: &str) -> Result<Option<String>> {
    let mut path = Some(format!("orgs/{org}/repos?per_page=100"));
    while let Some(asked) = path {
        let answer = ask(&asked)?;
        let Some(all) = answer.body.as_array().filter(|_| answer.status == 200) else {
            return fail(format!("GitHub did not list the repositories of {org} (it answered {})", answer.status));
        };
        let is_other = |one: &&Value| {
            // A repository that does not say it has none counts as one with a site.
            one["has_pages"] != false && !one["name"].as_str().is_some_and(|name| name.eq_ignore_ascii_case(&format!("{org}.github.io")))
        };
        if let Some(other) = all.iter().find(is_other) {
            return Ok(Some(other["full_name"].as_str().unwrap_or("its name is not known").into()));
        }
        path = answer.next;
    }
    Ok(None)
}

/// Bring the page to the organization's address. Returns whether it answers there after at most this time.
pub fn publish(computer: &Computer, org: &str, wait: Duration) -> Result<bool> {
    is_fit(org)?;
    let name = format!("{}.github.io", org.to_lowercase());
    let remote = Remote { full: format!("{org}/{name}"), folder: computer.state.join("page/site.git") };
    let stamp = stamp_of(&files_of(org));
    put(&remote, org, &name, &stamp)?;
    // GitHub turns the site on by itself for a repository of this name, most often.
    let pages = format!("repos/{}/pages", remote.full);
    if ask(&pages)?.status == 404
        && let Err(fault) = make(&pages, &json!({"build_type": "legacy", "source": {"branch": "main", "path": "/"}}))
        && ask(&pages)?.status != 200
    // else it was made in between
    {
        return Err(fault);
    }
    let began = Instant::now();
    while !shows(org, &stamp) {
        if began.elapsed() >= wait {
            return Ok(false);
        }
        std::thread::sleep(LOOK);
    }
    Ok(true)
}

/// Write the files into the repository of the site, which is made when it is missing.
fn put(remote: &Remote, org: &str, name: &str, stamp: &str) -> Result<()> {
    let full = &remote.full;
    match ask(&format!("repos/{full}"))?.status {
        200 => {}
        404 => {
            let about = "The control page of pulsar. It holds no project data. Pulsar writes it.";
            let asked = json!({"name": name, "private": false, "has_issues": false, "has_wiki": false, "has_projects": false, "description": about});
            make(&format!("orgs/{org}/repos"), &asked)?;
        }
        status => return fail(format!("{full} cannot be read (GitHub answered {status})")),
    }
    let head = remote.fetch()?;
    if let Some(head) = &head {
        let shown = remote.run(&["show", &format!("{head}:{MARK}")], &[], &[]);
        if !shown.ok {
            return fail(format!("{full} holds something else than pulsar's page, so nothing is written"));
        }
        if serde_json::from_slice::<Value>(&shown.out).is_ok_and(|mark| mark["files"] == stamp) {
            return Ok(());
        }
    }
    let mark = json!({"by": "pulsar", "version": Version::mine().to_string(), "files": stamp}).to_string().into_bytes();
    let mut blobs = BTreeMap::new();
    for (path, content) in files_of(org).into_iter().chain([(MARK, mark)]) {
        blobs.insert(path.to_string(), remote.store(&content)?);
    }
    let commit = remote.commit(&blobs, "The control page", None)?;
    remote.push(&head.unwrap_or_default(), &commit).map_err(|why| match why {
        NotWritten::Moved => Fault::new(format!("somebody else wrote into {full} at the same time: try again")),
        NotWritten::Failed(fault) => fault,
    })
}

/// The bytes at the address now, at most so many. None when the file is not there.
fn served(address: &str, name: &str, most: u64) -> Result<Option<Vec<u8>>> {
    let url = format!("{address}{name}");
    let gone = |why: &dyn std::fmt::Display| Fault::new(format!("{url} could not be read: {why}"));
    let asked = agent(url.starts_with("https:")).get(&url).header("Cache-Control", "no-cache").call();
    let mut answer = asked.map_err(|why| gone(&why))?;
    match answer.status().as_u16() {
        404 | 410 => Ok(None),
        200..300 => {
            let mut bytes = Vec::new();
            answer.body_mut().as_reader().take(most).read_to_end(&mut bytes).map_err(|why| gone(&why))?;
            Ok(Some(bytes))
        }
        status => Err(gone(&format!("it answered {status}"))),
    }
}

/// What differs between a page and the one of this version.
pub enum Changed {
    /// The files at the address that are not those of this version.
    Files(Vec<&'static str>),
    /// The page is of this other version, so it cannot be compared.
    Version(String),
}

/// The version that the page at `address` says it is of. None when it says none.
pub fn version_at(address: &str) -> Result<Option<String>> {
    let mark = served(address, MARK, MARK_BYTES)?.unwrap_or_default();
    let version = serde_json::from_slice::<Value>(&mark).ok().and_then(|mark| mark["version"].as_str().map(base::text::plain_line));
    Ok(version.map(|version| version.chars().take(20).collect()))
}

/// Compare the page at `address` with this version's. `org`: the organization whose site it is, "" for none.
pub fn changed(address: &str, org: &str) -> Result<Changed> {
    if let Some(version) = version_at(address)?.filter(|version| *version != Version::mine().to_string()) {
        return Ok(Changed::Version(version));
    }
    let mut files = files_of(if org.is_empty() { "x" } else { org });
    if org.is_empty()
        && let Some((name, content)) = WEB.iter().find(|(name, _)| *name == "index.html")
    {
        files.insert(name, content.to_vec());
    }
    let mut other = Vec::new();
    for (name, content) in files.into_iter().filter(|(name, _)| !name.starts_with('.')) {
        if served(address, name, content.len() as u64 + 1)?.as_deref() != Some(content.as_slice()) {
            other.push(name);
        }
    }
    Ok(Changed::Files(other))
}

/// Whether the address shows these files now.
fn shows(org: &str, stamp: &str) -> bool {
    let asked = agent(true).get(format!("{}{MARK}", address_of(org))).header("Cache-Control", "no-cache").call();
    let text = asked.ok().and_then(|mut answer| answer.body_mut().with_config().limit(MARK_BYTES).read_to_string().ok());
    text.and_then(|text| serde_json::from_str::<Value>(&text).ok()).is_some_and(|mark| mark["files"] == stamp)
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::path::{Path, PathBuf};

    use super::*;

    fn below(folder: &Path) -> Vec<PathBuf> {
        let there = std::fs::read_dir(folder).expect("the folder").map(|entry| entry.expect("an entry").path());
        there.flat_map(|path| if path.is_dir() { below(&path) } else { vec![path] }).collect()
    }

    /// A web server on this computer that has these files, and answers 404 for each other one. It gives its address.
    fn hosts(files: BTreeMap<&'static str, Vec<u8>>) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = format!("http://{}/", listener.local_addr().expect("its address"));
        std::thread::spawn(move || {
            for mut call in listener.incoming().flatten() {
                let mut first = String::new();
                let _ = BufReader::new(&call).read_line(&mut first);
                let asked = first.split(' ').nth(1).unwrap_or("").trim_start_matches('/');
                let (status, body) = files.get(asked).map_or(("404 Not Found", &[][..]), |body| ("200 OK", body));
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = call.write_all(head.as_bytes()).and_then(|()| call.write_all(body));
            }
        });
        address
    }

    #[test]
    fn a_page_that_cannot_open_a_new_sign_in_is_told_before_the_code() {
        let why = |mark: Option<&str>| {
            let files = mark.map(|version| (MARK, json!({"by": "pulsar", "version": version}).to_string().into_bytes()));
            crate::keep::why_no_sign_in(&hosts(files.into_iter().collect()))
        };
        for old in ["0.3.21", "0.4.0", "0.4.1-rc.1"] {
            assert!(why(Some(old)).contains(&format!("the one of pulsar {old}, and it cannot open a new sign-in")), "{old}");
        }
        // One of a newer version opens the older forms, and a page of another host says nothing of itself.
        for fine in [Some("0.4.1"), Some("0.9.0"), Some("no version"), None] {
            assert_eq!(why(fine), "", "{fine:?}");
        }
        assert_eq!(crate::keep::why_no_sign_in("http://127.0.0.1:1/"), "", "a page that does not answer");
    }

    #[test]
    fn a_page_is_compared_file_by_file_and_one_of_another_version_is_not() {
        let differs = |files| match changed(&hosts(files), "acme").expect("an answer") {
            Changed::Files(names) => names.join(" "),
            Changed::Version(version) => format!("version {version}"),
        };
        let ours = files_of("acme");
        assert_eq!(differs(ours.clone()), "");
        let mut other = ours.clone();
        other.entry("js/vault.js").or_default().push(b' '); // longer than ours by one byte
        other.remove("page.css");
        assert_eq!(differs(other.clone()), "js/vault.js page.css");
        other.insert(MARK, br#"{"version": "99.0.0"}"#.to_vec());
        assert_eq!(differs(other), "version 99.0.0");
    }

    #[test]
    fn the_program_holds_the_whole_page() {
        let web = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web");
        let name = |path: PathBuf| path.strip_prefix(&web).expect("below it").display().to_string();
        let mut there: Vec<String> = below(&web).into_iter().map(name).collect();
        there.sort();
        assert_eq!(WEB.iter().map(|(name, _)| name.to_string()).collect::<Vec<_>>(), there);
        assert!(String::from_utf8_lossy(&files_of("Acme")["index.html"]).contains("data-own=\"acme.github.io\""));
    }
}
