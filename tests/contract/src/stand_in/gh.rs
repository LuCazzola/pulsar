//! `gh api`: it asks the GitHub of the case. The login is `GH_TOKEN`, else the one in `GH_CONFIG_DIR`, else the owner's.
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;

use contract::github::{OWNER, REPOSITORY};
use serde_json::{Map, Value};

pub fn main(world: &Path, args: &[String]) -> i32 {
    if args.starts_with(&["auth".into(), "status".into()]) {
        println!("  - Token scopes: 'repo', 'workflow'");
        return 0;
    }
    match ask(world, args) {
        Ok(()) => 0,
        Err(why) => {
            eprintln!("gh: {why}");
            1
        }
    }
}

fn ask(world: &Path, args: &[String]) -> Result<(), String> {
    let (mut method, mut path, mut body, mut fields, mut heads) = (None, None, Vec::new(), Map::new(), false);
    let (mut words, mut silent, mut wanted) = (args.iter(), false, None);
    if words.next().is_none_or(|first| first != "api") {
        return Err("the stand-in knows `gh api` and `gh auth status` only".into());
    }
    while let Some(word) = words.next() {
        let mut value = || words.next().ok_or(format!("{word} needs a value"));
        match word.as_str() {
            "-X" | "--method" => method = Some(value()?.clone()),
            "-H" | "--header" => drop(value()?),
            "-i" | "--include" => heads = true,
            "--silent" => silent = true,
            "--jq" => wanted = Some(value()?.replace('.', "/")), // the way to one text, such as `.owner.type`
            "-f" | "-F" | "--field" | "--raw-field" => {
                let (name, text) = value()?.split_once('=').ok_or("a field is <name>=<value>")?;
                fields.insert(name.to_string(), Value::from(text));
            }
            "--input" => {
                match value()?.as_str() {
                    "-" => std::io::stdin().read_to_end(&mut body).map_err(|error| error.to_string())?,
                    file => {
                        std::fs::File::open(file).and_then(|mut file| file.read_to_end(&mut body)).map_err(|error| error.to_string())?
                    }
                };
            }
            other if other.starts_with('-') => return Err(format!("the stand-in does not know {other}")),
            other => path = Some(other.replace("{owner}/{repo}", REPOSITORY)),
        }
    }
    if !fields.is_empty() {
        body = Value::Object(fields).to_string().into_bytes();
    }
    let method = method.unwrap_or_else(|| if body.is_empty() { "GET" } else { "POST" }.to_string());
    let path = path.ok_or("no path")?;
    let (status, head, answer) = send(world, &method, path.trim_start_matches('/'), &body)?;
    if heads {
        print!("{}\r\n\r\n", head.replace("HTTP/1.1", "HTTP/2.0")); // as `gh` ends the headers
    }
    let said: Value = serde_json::from_str(&answer).unwrap_or_default();
    match wanted.filter(|_| status < 400) {
        Some(at) => println!("{}", said.pointer(&at).and_then(Value::as_str).unwrap_or("")),
        None if !silent => println!("{answer}"),
        None => {}
    }
    if status < 400 {
        return Ok(());
    }
    Err(format!("{} (HTTP {status})", said["message"].as_str().unwrap_or("")))
}

fn send(world: &Path, method: &str, path: &str, body: &[u8]) -> Result<(u16, String, String), String> {
    let fault = |error: std::io::Error| format!("error connecting to the GitHub of the case: {error}");
    let url = std::fs::read_to_string(world.join("github")).map_err(fault)?;
    let host = url.trim_start_matches("http://");
    let mut stream = TcpStream::connect(host).map_err(fault)?;
    let head = format!(
        "{method} /{path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        login(),
        body.len()
    );
    stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body)).map_err(fault)?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer).map_err(fault)?;
    let (head, text) = answer.split_once("\r\n\r\n").ok_or("half an answer")?;
    let status = head.split(' ').nth(1).and_then(|status| status.parse().ok()).ok_or("an answer with no status")?;
    Ok((status, head.to_string(), text.to_string()))
}

fn login() -> String {
    if let Some(token) = std::env::var("GH_TOKEN").ok().filter(|token| !token.is_empty()) {
        return token;
    }
    match std::env::var_os("GH_CONFIG_DIR") {
        None => OWNER.to_string(),
        Some(folder) => {
            let hosts = std::fs::read_to_string(Path::new(&folder).join("hosts.yml")).unwrap_or_default();
            hosts.lines().find_map(|line| line.trim().strip_prefix("oauth_token: ")).unwrap_or("").to_string()
        }
    }
}
