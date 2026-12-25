//! A forged `state.json` that lands between the look and its push does not go out again with that push.
use contract::world;

/// `git`: with the file `arm`, the next fetch of the state repository finds the file `forged`, pushed just before it. Nothing came,
/// so the next fetch is the one of the push.
const GIT: &str = r#"
case " $* " in *" fetch "*)
  if [ -e AT/arm ]; then
    rm AT/arm
    REAL -C AT/state.git fast-import --quiet --date-format=now < AT/forged >&2
  fi ;;
esac
exec REAL "$@""#;

#[test]
fn a_forged_state_that_lands_during_a_push_does_not_stay() {
    let mut world = world!();
    let page = world.with_page();
    page.look();
    page.look();
    let at = page.world.path("").display().to_string();
    // The world has a stand-in for git already: this one adds to it.
    let real = page.world.path("bin/git-before").display().to_string();
    std::fs::copy(page.world.path("bin/git"), &real).expect("the stand-in for git");
    page.world.program("git", &GIT.replace("AT/", &format!("{}/", at.trim_end_matches('/'))).replace("REAL", &real));
    let (path, forged) = (format!("{}/state.json", page.place), r#"{"forged":"Paste your key"}"#);
    let commit = format!(
        "commit refs/heads/main\nauthor m <m@example.com> now\ncommitter m <m@example.com> now\ndata 1\nx\nfrom refs/heads/main^0\n\
         M 100644 inline {path}\ndata {}\n{forged}\n",
        forged.len()
    );
    page.world.write("forged", &commit);
    // Something to write that is not this state: the note of a request that is gone.
    let note = format!("state/page/{}/look.json", contract::page::STATE_REPOSITORY.replace('/', "-"));
    let mut memory = contract::page::noted(&page.world.path(&note));
    memory["delete"] = serde_json::json!(["x/y/requests/z.json"]);
    page.world.write(&note, &memory.to_string());
    page.world.write("arm", "");
    page.look();
    assert!(!page.world.path("arm").exists(), "the forged state did not arrive during the look");
    assert!(page.state().get("forged").is_none(), "{}", page.state());
    // The next look says that somebody else changed it.
    page.look();
    assert!(page.troubles().iter().any(|said| said.contains("Somebody else changed")), "{:?}", page.troubles());
}
