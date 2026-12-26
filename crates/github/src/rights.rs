//! What the workflows of a repository may do: the agents' work starts them.
use base::repository::Clone;
use base::{Result, fail, github, routines};
use serde_json::Value;

/// A fault when GitHub gives each workflow a login that writes code. A protected branch does not hold that login: it can post
/// the status and merge. Only an approval that a person must give does. No answer about the login stops nothing here: the look
/// at the default branch finds what such a login did.
pub fn no_workflow_writes(clone: &Clone, url: &str) -> Result<()> {
    let Some((owner, name)) = routines::github_name(url) else { return Ok(()) };
    let branch = &clone.default;
    let ask = |path: &str| github::ask(&clone.folder, &format!("repos/{owner}/{name}/{path}")).unwrap_or(Value::Null);
    let given = ask("actions/permissions/workflow");
    if given["default_workflow_permissions"] != "write" {
        return Ok(());
    }
    let approvals =
        ask(&format!("branches/{branch}/protection"))["required_pull_request_reviews"]["required_approving_review_count"].as_u64();
    if approvals.is_some_and(|count| count > 0) && given["can_approve_pull_request_reviews"] == false {
        return Ok(());
    }
    fail(format!(
        "GitHub gives each workflow a login that writes code, and no person must approve a change of `{branch}`, so the agents' work could \
         change it. Run: gh api -X PUT repos/{owner}/{name}/actions/permissions/workflow -f default_workflow_permissions=read"
    ))
}
