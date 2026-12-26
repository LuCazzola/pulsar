//! A repository on GitHub that keeps what is written to it: what `pulsar setup` needs, which looks at each thing again
//! after it made it. [`crate::GitHub::keep`] turns it on.
use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::github::{REPOSITORY, Request, bot, owner};

#[derive(Default)]
pub struct Kept {
    /// Branch to its protection, in the form in which GitHub answers it.
    pub protection: BTreeMap<String, Value>,
    policies: Vec<Value>,
    /// `labels`, `milestones`, `pulls` and `issues`.
    pub lists: BTreeMap<String, Vec<Value>>,
}

impl Kept {
    /// The answer to a request below the repository, or None for what is not kept.
    pub fn reply(&mut self, request: &Request, rest: &str) -> Option<(u16, Value)> {
        let (method, body) = (request.method.as_str(), &request.body);
        let parts: Vec<&str> = rest.trim_matches('/').split('/').collect();
        match (method, &parts[..]) {
            ("GET", [""]) => {
                let about = json!({"id": 10, "name": "demo", "full_name": REPOSITORY, "private": false, "owner": owner(),
                                   "default_branch": "main", "permissions": {"admin": true}, "open_issues_count": 0});
                Some((200, about))
            }
            ("GET", ["collaborators"]) => Some((200, json!([{"login": "acme", "permissions": {"push": true}}]))),
            (_, ["branches", branch @ .., "protection"]) => {
                let branch = branch.join("/");
                if method == "PUT" {
                    self.protection.insert(branch.clone(), stored(body));
                }
                Some(self.protection.get(&branch).map_or((404, json!({"message": "Branch not protected"})), |found| (200, found.clone())))
            }
            ("POST", ["actions", "policies"]) => {
                let policy = with(body, &json!({"id": self.policies.len() + 1}));
                self.policies.push(policy.clone());
                Some((201, policy))
            }
            ("GET", ["actions", "policies"]) => Some((200, json!({"policies": self.policies}))),
            ("GET", ["actions", "policies", id]) => {
                self.policies.iter().find(|one| one["id"].as_u64() == id.parse().ok()).map(|one| (200, one.clone()))
            }
            ("GET", [kind @ ("labels" | "milestones" | "pulls" | "issues")]) => {
                let mut all = self.lists.get(*kind).cloned().unwrap_or_default();
                if let Some(wanted) = request.query.split('&').find_map(|part| part.strip_prefix("milestone=")) {
                    all.retain(|one| one["milestone"]["number"].as_u64().map_or("none".into(), |number| number.to_string()) == wanted);
                }
                Some((200, Value::Array(all)))
            }
            ("PATCH", [kind @ ("milestones" | "issues"), number]) => {
                let mut all = self.lists.get_mut(*kind).into_iter().flatten();
                let one = all.find(|one| one["number"].as_u64() == number.parse().ok())?;
                *one = with(one, body);
                if let Some(number) = body["milestone"].as_u64() {
                    one["milestone"] = json!({"number": number});
                }
                Some((200, one.clone()))
            }
            ("GET", [kind @ ("milestones" | "pulls" | "issues"), number]) => {
                let mut all = self.lists.get(*kind).into_iter().flatten();
                all.find(|one| one["number"].as_u64() == number.parse().ok()).map(|one| (200, one.clone()))
            }
            ("POST", [kind @ ("labels" | "milestones" | "pulls" | "issues")]) => {
                let all = self.lists.entry((*kind).to_string()).or_default();
                let number = all.len() + 1;
                let url = format!("https://github.com/{REPOSITORY}/pull/{number}");
                let mut one = with(body, &json!({"number": number, "state": "open", "html_url": url, "user": owner()}));
                if *kind == "milestones" {
                    one["creator"] = if request.who == "owner" { owner() } else { bot() };
                }
                if *kind == "pulls" {
                    let repo = json!({"id": 10, "full_name": REPOSITORY});
                    let head = json!({"ref": body["head"], "sha": "0".repeat(40), "repo": repo});
                    let base = json!({"ref": body["base"], "repo": repo});
                    one = with(&one, &json!({"node_id": format!("P_{number}"), "head": head, "base": base}));
                }
                all.push(one.clone());
                Some((201, one))
            }
            _ => None,
        }
    }
}

/// An object with the keys of another one.
fn with(one: &Value, more: &Value) -> Value {
    let mut all = one.as_object().cloned().unwrap_or_default();
    all.extend(more.as_object().cloned().unwrap_or_default());
    Value::Object(all)
}

/// What GitHub answers later for a protection that was sent: a switch comes back as an object, and "any source" as null.
pub fn stored(sent: &Value) -> Value {
    let mut out = json!({});
    for (name, value) in sent.as_object().into_iter().flatten() {
        match value {
            Value::Bool(on) => out[name] = json!({ "enabled": on }),
            Value::Null => {}
            _ => out[name] = value.clone(),
        }
    }
    if let Some(checks) = out["required_status_checks"]["checks"].as_array_mut() {
        for check in checks.iter_mut().filter(|check| check["app_id"] == -1) {
            check["app_id"] = Value::Null;
        }
        let names: Vec<Value> = checks.iter().map(|check| check["context"].clone()).collect();
        out["required_status_checks"]["contexts"] = json!(names);
    }
    out
}
