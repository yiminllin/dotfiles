use std::{fs, path::Path, process::Command};

use serde_json::Value;
use tempfile::tempdir;

fn td(path: &Path, args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_td"))
        .arg("--events")
        .arg(path)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn host_logs_share_tasks_but_not_agent_control() {
    let dir = tempdir().unwrap();
    let run = |host: &str, args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_td"))
            .env("HOME", dir.path())
            .env("DOTFILES_HOST", host)
            .env_remove("TD_EVENTS_PATH")
            .args(args)
            .output()
            .unwrap()
    };
    let id = String::from_utf8(run("work-fs", &["add", "shared"]).stdout).unwrap();
    let id = id.trim();
    let link = [
        "agent",
        id,
        "--worktree",
        dir.path().to_str().unwrap(),
        "--link-only",
    ];
    assert!(run("work-fs", &link).status.success());
    let logs = dir.path().join("notes/todo");
    let work = fs::read(logs.join("work-fs.jsonl")).unwrap();
    let remote = run("home-mac", &["agent", id]);
    assert!(!remote.status.success());
    assert!(String::from_utf8_lossy(&remote.stderr).contains("work-fs"));
    assert!(!run("home-mac", &["agent", id, "--unlink"]).status.success());
    for args in [
        &["done", id][..],
        &["delete", id],
        &["edit", id, "--description", "blocked"],
    ] {
        let result = run("home-mac", args);
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("work-fs"));
    }
    assert_eq!(work, fs::read(logs.join("work-fs.jsonl")).unwrap());
    assert!(!logs.join("events.jsonl").exists());
    assert!(!logs.join("home-mac.jsonl").exists());
    let task: Value = serde_json::from_slice(&run("work-fs", &["show", id]).stdout).unwrap();
    assert_eq!(task["agent_host"], "work-fs");
    assert_eq!(task["status"], "pending");
    assert!(run("work-fs", &["agent", id, "--unlink"]).status.success());

    // Two offline edits observe the same clock, then arrive in either order.
    let home_log = logs.join("home-mac.jsonl");
    assert!(run("home-mac", &["edit", id, "--description", "home"])
        .status
        .success());
    let home_after = fs::read(&home_log).unwrap();
    let event: Value = serde_json::from_slice(&home_after).unwrap();
    assert_eq!(event["clock"], 4);
    fs::write(&home_log, []).unwrap();
    assert!(run("work-fs", &["edit", id, "--description", "work"])
        .status
        .success());
    fs::write(&home_log, home_after).unwrap();
    for host in ["home-mac", "work-fs"] {
        let view: Value = serde_json::from_slice(&run(host, &["show", id]).stdout).unwrap();
        assert_eq!(view["description"], "work");
    }
}

#[test]
fn edits_and_clears_fields_then_completes_a_task() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("events.jsonl");
    let id = td(
        &path,
        &["add", "task", "--project", "work", "--state", "waiting"],
    );
    let id = id.trim();
    assert!(uuid::Uuid::parse_str(id).is_ok());
    assert!(td(&path, &["list"]).contains(id));
    assert!(td(&path, &["list"]).contains("Waiting"));
    td(&path, &["edit", id, "--description", "first edit"]);
    let task: Value = serde_json::from_str(&td(&path, &["show", id])).unwrap();
    assert_eq!(task["state"], "waiting");
    td(
        &path,
        &[
            "edit",
            id,
            "--description",
            "updated",
            "--project",
            "",
            "--state",
            "none",
        ],
    );
    let task: Value = serde_json::from_str(&td(&path, &["show", id])).unwrap();
    assert_eq!(task["description"], "updated");
    assert!(task["project"].is_null());
    assert!(task["priority"].is_null());
    assert!(task["estimate"].is_null());
    assert_eq!(task["state"], "none");
    assert!(task.get("blocked").is_none());
    assert!(!fs::read_to_string(&path).unwrap().contains("\"blocked\""));
    let help = td(&path, &["add", "--help"]);
    assert!(help.contains("--state"));
    assert!(!help.contains("--blocked"));
    td(&path, &["done", id]);
    assert!(td(&path, &["list"]).is_empty());
    assert!(td(&path, &["list", "--status", "completed"]).contains(id));
}

#[test]
fn rejects_linking_one_session_to_two_tasks() {
    let dir = tempdir().unwrap();
    let events = dir.path().join("events.jsonl");
    let first = td(&events, &["add", "First task"]);
    let second = td(&events, &["add", "Second task"]);
    let link = |id: &str| {
        Command::new(env!("CARGO_BIN_EXE_td"))
            .arg("--events")
            .arg(&events)
            .args([
                "agent",
                id.trim(),
                "--worktree",
                dir.path().to_str().unwrap(),
                "--session",
                "shared",
                "--name",
                "Pi",
                "--link-only",
            ])
            .output()
            .unwrap()
    };

    assert!(link(&first).status.success());
    let before = fs::read(&events).unwrap();
    let conflict = link(&second);
    assert!(!conflict.status.success());
    assert!(String::from_utf8_lossy(&conflict.stderr).contains(first.trim()));
    assert_eq!(fs::read(&events).unwrap(), before);

    td(&events, &["agent", first.trim(), "--unlink"]);
    assert!(link(&second).status.success());
}

#[test]
fn scratch_paths_are_readable_stable_and_lazy() {
    let home = tempdir().unwrap();
    let events = home.path().join("events.jsonl");
    let id = td(&events, &["add", "Review PR #123 / café"]);
    let id = id.trim();
    let link = |name| {
        td(
            &events,
            &[
                "agent",
                id,
                "--worktree",
                home.path().to_str().unwrap(),
                "--session",
                "linked-session",
                "--name",
                name,
                "--link-only",
            ],
        );
    };
    link("Review / café");
    let resolve = |id, name| {
        Command::new(env!("CARGO_BIN_EXE_td"))
            .env("HOME", home.path())
            .arg("--events")
            .arg(&events)
            .args(["scratch-path", "--", id, name])
            .output()
            .unwrap()
    };
    let docs = home.path().join("notes/docs");
    let linked = docs.join(format!("td-scratch/{id}/review-café.md"));
    let standalone = docs.join("pi-scratch/standalone/testing-notes.md");
    let assert_path = |session, name, expected: &Path| {
        let output = resolve(session, name);
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap().trim(),
            expected.to_str().unwrap()
        );
    };
    assert_path("linked-session", "Pane name", &linked);
    assert_path("standalone", "Testing notes", &standalone);
    assert!(!home.path().join("notes").exists());
    assert!(!resolve("../invalid", "").status.success());

    let original = docs.join(format!("td-scratch/review-pr-123-café-{id}.md"));
    fs::create_dir_all(original.parent().unwrap()).unwrap();
    fs::write(&original, "existing notes").unwrap();
    td(&events, &["edit", id, "--description", "Renamed task"]);
    assert_path("linked-session", "", &original);
    fs::remove_file(original).unwrap();
    for note in [&linked, &standalone] {
        fs::create_dir_all(note.parent().unwrap()).unwrap();
        fs::write(note, "existing notes").unwrap();
    }
    link("Renamed agent");
    assert_path("linked-session", "", &linked);
    assert_path("standalone", "Renamed agent", &standalone);
}

#[test]
fn rejects_invalid_logs_before_appending() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("events.jsonl");
    td(&path, &["add", "task"]);
    let original = fs::read_to_string(&path).unwrap();
    let event: Value = serde_json::from_str(original.trim()).unwrap();
    let mut unsupported = event.clone();
    unsupported["schema_version"] = 2.into();
    let mut orphan = event.clone();
    orphan["event"] = serde_json::json!({"type": "task_completed"});
    let mut duplicate_creation = event;
    duplicate_creation["event_id"] = "11111111-1111-4111-8111-111111111111".into();
    for invalid in [
        "not json\n".to_string(),
        format!("{original}{original}"),
        format!("{unsupported}\n"),
        format!("{orphan}\n"),
        format!("{original}{duplicate_creation}\n"),
    ] {
        fs::write(&path, &invalid).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_td"))
            .arg("--events")
            .arg(&path)
            .args(["add", "another task"])
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert_eq!(fs::read_to_string(&path).unwrap(), invalid);
    }
}
