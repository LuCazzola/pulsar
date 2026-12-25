//! What an earlier pulsar left on a computer. The texts are here as it wrote them, so no program under test made them.
use serde_json::json;

use crate::World;

const SETTINGS: &str = r#"[agents.zoe]
model = "haiku"
[constellations.squad]
runs = 2
[constellations.squad.agents.max]
max_minutes = 9

[constellations.squad.agents.zoe]
effort = "low"
"#;

const SQUAD: &str = r#"{
  "id": "demo-squad",
  "repo": "demo",
  "url": "https://github.com/acme/demo.git",
  "constellation": "squad",
  "description": "Work.",
  "agents": [
    "zoe:tiger",
    "max"
  ],
  "loop": [],
  "max_rounds": 3,
  "first": [],
  "lines": [],
  "schedule": "*-*-* 02:00:00 Europe/Rome",
  "target": "agents/pulsar/main",
  "runs": 2,
  "prefer": [],
  "enabled": true,
  "local": {
    "runs": 1
  }
}
"#;

const ZOE: &str = r#"{
  "id": "demo-zoe",
  "repo": "demo",
  "url": "https://github.com/acme/demo.git",
  "agent": "zoe",
  "can": "code",
  "method": "",
  "schedule": "",
  "model": "haiku",
  "effort": "",
  "max_minutes": 5,
  "max_tasks": 1,
  "about": "Do the work of zoe.",
  "enabled": true,
  "local": {
    "model": "opus"
  }
}
"#;

const MAX: &str = r#"{
  "id": "demo-max",
  "repo": "demo",
  "url": "https://github.com/acme/demo.git",
  "agent": "max",
  "can": "review",
  "method": "",
  "schedule": "",
  "model": "opus",
  "effort": "",
  "max_minutes": 5,
  "max_tasks": 1,
  "about": "Do the work of max.",
  "enabled": true,
  "local": {}
}
"#;

/// A run of an agent, a run of its constellation that worked, and one that the computer stopped.
const RUNS: [(&str, &str); 3] = [
    (
        "demo-zoe/20261222-093000",
        r##"{
  "id": "demo-zoe",
  "started": "2026-12-22T09:30:00",
  "outcome": "success",
  "session": "by hand 2026-12-22 09:30",
  "resumed": false,
  "ended": "2026-12-22T09:41:12",
  "exit_code": 0,
  "session_id": "5a1f6c1e-0000-4000-8000-000000000001",
  "cost_usd": 0.5,
  "summary": "#12: the parser reads an empty file.\nLeft: nothing.",
  "dropped": []
}
"##,
    ),
    (
        "demo-squad/20261222-020001",
        r#"{
  "id": "demo-squad",
  "started": "2026-12-22T02:00:01",
  "ended": "2026-12-22T02:30:00",
  "outcome": "success",
  "summary": "zoe: success\nmax: success",
  "sessions": [],
  "cost_usd": 1.25
}
"#,
    ),
    (
        "demo-squad/20261223-020001",
        r#"{
  "id": "demo-squad",
  "started": "2026-12-23T02:00:01",
  "ended": "2026-12-23T02:10:00",
  "outcome": "error",
  "summary": "the run ended in the middle: the computer or the system stopped it. What was pushed is safe, and the next start goes on",
  "sessions": [],
  "cost_usd": 0
}
"#,
    ),
];

/// The state folder of pulsar 0.3.22 after some days: a team with settings of this computer, runs and one with no end, the
/// pause of a person, the commit whose settings the person accepted, and the clone. The team itself is in `config/`.
pub fn state_of_0_3_22(world: &World) {
    world.agent("zoe", "code");
    world.agent("max", "review");
    world.write("config/demo/methods/tiger.md", "# Method: tiger\n");
    world.constellation("squad", "description = \"Work.\"\nschedule = \"*-*-* 02:00:00\"\nagents = [\"zoe:tiger\", \"max\"]\n");
    world.write("config/demo.toml", SETTINGS);
    for (id, text) in [("demo-squad", SQUAD), ("demo-zoe", ZOE), ("demo-max", MAX)] {
        world.write(&format!("state/routines/{id}.json"), text);
    }
    for (run, text) in RUNS {
        world.write(&format!("state/runs/{run}/meta.json"), text);
    }
    world.write("state/runs/demo-squad/20261224-020001/stderr.log", "");
    world.write("state/paused/demo", "");
    let clone = world.path("state/repos/demo/base");
    world.git(&["clone", "-q", "--no-tags", "https://github.com/acme/demo.git", &clone.display().to_string()], "");
    let settings = json!({
        "sandbox.bash_sandbox": true,
        "sandbox.allowed_domains": ["github.com", "api.github.com"],
        "sandbox.deny_read": ["~"],
        "identity.github_app": "pulsar-acme-demo",
        "limits.free_gb": 0,
    });
    let accepted = json!({"commit": world.main(), "settings": settings, "timezone": "Europe/Rome"});
    world.write("state/setup/demo.accepted.json", &accepted.to_string());
    world.write("state/setup/demo.team.json", r#"{"taken": "", "waits": {}}"#);
}
