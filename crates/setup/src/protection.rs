//! Branch protection on GitHub: as it is, and as pulsar needs it. And the one policy that lets GitHub start the workflow for the
//! owner's own pull requests.
use base::ordered::{Json, Ordered};
use base::{Fault, Result, tables};
use github::reviews::REVIEW;
use serde::Serialize;
use serde_json::{Value, json};

/// The workflow that passes the owner's own pull requests, and the event that starts it.
pub const OWNERS: &str = repository::templates::WORKFLOW.target;
pub const EVENT: &str = "pull_request_target";
/// The switches of a protection that pulsar leaves as they are.
const KEPT: [&str; 7] = [
    "required_linear_history",
    "allow_force_pushes",
    "allow_deletions",
    "block_creations",
    "required_conversation_resolution",
    "lock_branch",
    "allow_fork_syncing",
];
/// What GitHub takes for "whoever posts it".
const ANYBODY: i64 = -1;

/// The agents' app, which alone may post the review on the agents' branches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum App {
    /// A plan can come before the app has a number.
    Planned,
    Id(u64),
}

/// A branch that pulsar holds, by what it needs there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Branch {
    /// Its owner alone changes it, through pull requests, administrators too. With a second person, another one approves the
    /// last commit.
    Default { second_person: bool },
    /// Administrators stay free there, because the runner writes as the owner.
    Agents(App),
}

/// What GitHub gets for a protection. It replaces all of it, so each setting that is there now is sent again.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Body(Ordered<Json>);

impl Body {
    /// The protection as it is. `now` is GitHub's answer, null for a branch without one.
    pub fn as_it_is(now: &Value) -> Body {
        Body::with(now, None)
    }

    pub fn as_needed(now: &Value, branch: Branch) -> Body {
        Body::with(now, Some(branch))
    }

    fn with(now: &Value, needs: Option<Branch>) -> Body {
        let status = &now["required_status_checks"];
        let mut checks: Vec<(String, Json)> = match status["checks"].as_array().filter(|checks| !checks.is_empty()) {
            Some(checks) => {
                checks.iter().map(|check| (words(&check["context"]), number(check["app_id"].as_i64().unwrap_or(ANYBODY)))).collect()
            }
            None => list(&status["contexts"]).iter().map(|context| (words(context), number(ANYBODY))).collect(),
        };
        if let Some(branch) = needs {
            let source = match branch {
                Branch::Default { .. } => number(ANYBODY),
                Branch::Agents(App::Planned) => Json::Text("<the agents' app>".into()),
                Branch::Agents(App::Id(id)) => Json::Number(id.into()),
            };
            checks.retain(|(context, _)| context != REVIEW);
            checks.push((REVIEW.into(), source));
        }
        checks.sort_by(|one, other| one.0.cmp(&other.0));
        let has_checks = !checks.is_empty() || tables::says(Some(status));
        let checks = checks.into_iter().map(|(context, app)| object([("context", Json::Text(context)), ("app_id", app)])).collect();
        let checks = object([("strict", Json::Switch(tables::says(Some(&status["strict"])))), ("checks", Json::List(checks))]);

        let is_default = matches!(needs, Some(Branch::Default { .. }));
        let limits = &now["restrictions"];
        let mut body = Ordered(Vec::new());
        body.put("required_status_checks", if has_checks { checks } else { Json::Null(()) });
        body.put("enforce_admins", Json::Switch(is_default || is_on(&now["enforce_admins"])));
        body.put(
            "required_pull_request_reviews",
            reviews(&now["required_pull_request_reviews"], needs).map_or(Json::Null(()), Json::Object),
        );
        body.put("restrictions", if tables::says(Some(limits)) { names(limits) } else { Json::Null(()) });
        for key in KEPT.into_iter().filter(|key| now[key].is_object()) {
            body.put(key, Json::Switch(is_on(&now[key])));
        }
        Body(body)
    }

    /// Whether it protects nothing.
    pub fn is_empty(&self) -> bool {
        self.0.0.iter().all(|(_, value)| matches!(value, Json::Null(()) | Json::Switch(false)))
    }
}

/// The reviews that a branch asks for, None for none.
fn reviews(now: &Value, needs: Option<Branch>) -> Option<Ordered<Json>> {
    const COUNT: &str = "required_approving_review_count";
    const LAST: &str = "require_last_push_approval";
    const STALE: &str = "dismiss_stale_reviews";
    let mut out = Ordered(Vec::new());
    if now.is_null() {
        needs?;
        out.put(COUNT, number(0));
    }
    for key in [STALE, "require_code_owner_reviews", COUNT, LAST] {
        if let Some(value) = now.get(key) {
            out.put(key, value.as_bool().map(Json::Switch).or_else(|| value.as_i64().map(number)).unwrap_or(Json::Null(())));
        }
    }
    for key in ["dismissal_restrictions", "bypass_pull_request_allowances"] {
        if tables::says(now.get(key)) {
            out.put(key, names(&now[key]));
        }
    }
    if let Some(Branch::Default { second_person: true }) = needs {
        out.put(COUNT, number(now[COUNT].as_i64().unwrap_or(0).max(1)));
        out.put(STALE, Json::Switch(true));
        out.put(LAST, Json::Switch(true)); // who pushes the last commit cannot be the one who approves it
    }
    Some(out)
}

fn object<const N: usize>(all: [(&str, Json); N]) -> Json {
    Json::Object(Ordered(all.map(|(name, value)| (name.to_string(), value)).into()))
}

fn number(number: i64) -> Json {
    Json::Number(number.into())
}

fn words(value: &Value) -> String {
    value.as_str().unwrap_or("").into()
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// A switch as GitHub answers it, `{"enabled": true}`.
fn is_on(switch: &Value) -> bool {
    tables::says(Some(&switch["enabled"]))
}

/// The people, teams and apps that a setting names. GitHub answers with all of each, and takes the names.
fn names(holders: &Value) -> Json {
    let of = |kind: &str, key: &str| Json::List(list(&holders[kind]).iter().map(|one| Json::Text(words(&one[key]))).collect());
    object([("users", of("users", "login")), ("teams", of("teams", "slug")), ("apps", of("apps", "slug"))])
}

/// What GitHub says of the protection of a branch.
pub enum Found {
    /// Its answer, null for a branch without protection.
    Is(Value),
    /// It protects no branch of a private repository on a free plan.
    NoPlan,
}

impl Found {
    pub fn of(branch: &str, said: Result<Value>) -> Result<Found> {
        let fault = match said {
            Ok(answer) => return Ok(Found::Is(answer)),
            Err(fault) => fault,
        };
        let text = fault.to_string();
        if text.contains("Upgrade") {
            Ok(Found::NoPlan)
        } else if text.to_lowercase().contains("not protected") || text.contains("404") {
            Ok(Found::Is(Value::Null))
        } else {
            Err(fault.after(format!("GitHub did not give the protection of {branch}")))
        }
    }
}

/// The policy that lets GitHub start [`OWNERS`].
pub fn policy() -> Value {
    json!({
        "name": "pulsar: the owner's own pull requests",
        "enforcement": "active",
        "conditions": {"workflow_path": {"include": [OWNERS], "exclude": []}},
        "rules": [{"type": "restrict_action_events", "parameters": {"allowed_events": [EVENT]}}],
    })
}

/// Whether GitHub blocks [`OWNERS`] until there is such a policy: it starts nothing on [`EVENT`] in a public repository by itself.
/// Where GitHub has no such policies it blocks nothing. `ask` reads a path of the repository.
pub fn needs_policy(about: &Value, ask: impl Fn(&str) -> Result<Value>) -> Result<bool> {
    if about["private"] != false {
        return Ok(false);
    }
    let maybe = |path: &str| match ask(path) {
        Err(fault) if fault.to_string().contains("404") => Ok(Value::Null),
        said => said,
    };
    let found = maybe("actions/policies?per_page=100&has_parents=true")?;
    let Some(policies) = found["policies"].as_array() else { return Ok(false) };
    for one in policies {
        let whole = if one.get("rules").is_some() {
            one.clone()
        } else {
            let id = one["id"].as_u64().ok_or_else(|| Fault::new("GitHub names a policy without its number"))?;
            maybe(&format!("actions/policies/{id}"))?
        };
        // Seen on GitHub, not in its docs: one that names another workflow ends the block for all of them.
        let allows = |rule: &Value| list(&rule["parameters"]["allowed_events"]).iter().any(|event| event == EVENT);
        if whole["enforcement"] == "active" && list(&whole["rules"]).iter().any(allows) {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use base::fail;

    use super::*;

    #[test]
    fn a_policy_is_needed_only_where_github_blocks_the_workflow() {
        let ours = policy();
        let with = |key: &str, value: Value| {
            let mut one = ours.clone();
            one[key] = value;
            json!({"policies": [one]})
        };
        let public = json!({"private": false});
        for (about, answer, wanted) in [
            (json!({"private": true}), json!({"policies": []}), false),
            (json!({}), json!({"policies": []}), false),
            (public.clone(), json!({"policies": []}), true),
            (public.clone(), json!({"message": "x"}), false),
            (public.clone(), json!({"policies": [ours]}), false),
            (public.clone(), with("enforcement", json!("disabled")), true),
            (public.clone(), with("conditions", json!({"workflow_path": {"include": ["other.yml"]}})), false),
            (public.clone(), with("rules", json!([])), true),
        ] {
            assert_eq!(needs_policy(&about, |_| Ok(answer.clone())), Ok(wanted), "{about} {answer}");
        }
        assert_eq!(needs_policy(&public, |_| fail("HTTP 404")), Ok(false));
        assert!(needs_policy(&public, |_| fail("HTTP 502")).is_err(), "no answer is no yes");
        let short = |path: &str| Ok(if path.ends_with("/7") { ours.clone() } else { json!({"policies": [{"id": 7}]}) });
        assert_eq!(needs_policy(&public, short), Ok(false));
    }

    #[test]
    fn only_a_clear_answer_says_that_a_branch_has_no_protection() {
        let of = |text: &str| Found::of("main", fail(text));
        for none in ["gh: Branch not protected (HTTP 404)", "gh: Not Found (HTTP 404)"] {
            assert!(matches!(of(none), Ok(Found::Is(Value::Null))), "{none}");
        }
        for free in ["gh: Upgrade to GitHub Pro or make this repository public (HTTP 403)", "Upgrade (HTTP 404)"] {
            assert!(matches!(of(free), Ok(Found::NoPlan)), "{free}");
        }
        assert!(of("gh: Bad gateway (HTTP 502)").is_err());
    }
}
