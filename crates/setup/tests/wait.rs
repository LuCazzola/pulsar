//! The wait for a usage limit is the owner's to end: an agent's session ends none.
#[path = "../../base/tests/shared/mod.rs"]
mod shared;

use base::limit;
use jiff::{SignedDuration, Timestamp};
use setup::account::end_wait;
use shared::{computer, once_more};

/// A session is told by a variable of the process, so each look is this test program once more.
#[test]
fn an_agent_session_ends_no_wait_and_the_person_does() {
    let Some(at) = std::env::var_os("CHILD").map(std::path::PathBuf::from) else {
        let folder = tempfile::tempdir().expect("a folder");
        for session in [Some("code"), None] {
            once_more("an_agent_session_ends_no_wait_and_the_person_does", |child| {
                child.env("CHILD", folder.path()).env_remove("PULSAR_CAN");
                if let Some(role) = session {
                    child.env("PULSAR_CAN", role);
                }
            });
        }
        return;
    };
    let computer = computer(&at, &at);
    let account = at.join(".claude");
    if base::computer::in_session_of_an_agent() {
        let then = Timestamp::now() + SignedDuration::from_hours(3);
        assert_eq!(limit::note(&computer, &account, then), Ok(true));
        let refused = end_wait(&computer, "demo", "").expect_err("an agent's session ended the wait");
        assert!(refused.to_string().contains("an agent session ends none"), "{refused}");
        assert!(limit::until(&computer, &account).expect("a note").is_some(), "the wait is gone");
    } else {
        assert_eq!(end_wait(&computer, "demo", ""), Ok(true));
        assert_eq!(limit::until(&computer, &account), Ok(None));
    }
}
