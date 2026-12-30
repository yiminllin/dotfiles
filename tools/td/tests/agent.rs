use serde_json::Value;
use std::{
    fs,
    io::Write,
    os::unix::fs::{symlink, PermissionsExt},
    path::Path,
    process::{Command, Output, Stdio},
};
use tempfile::tempdir;

fn td(path: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_td"))
        .arg("--events")
        .arg(path)
        .args(args)
        .output()
        .unwrap()
}

fn ok(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn done_only_removes_safe_managed_review_worktrees() {
    fn git(root: &Path, args: &[&str]) -> String {
        ok(Command::new("git")
            .current_dir(root)
            .args([
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .output()
            .unwrap())
        .trim_end()
        .to_owned()
    }

    let dir = tempdir().unwrap();
    let home = dir.path().canonicalize().unwrap();
    let repo = home.join("repo");
    let managed = home.join(".pi/review-worktrees/repo");
    fs::create_dir_all(&managed).unwrap();
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    fs::write(repo.join("tracked.txt"), "reviewed\n").unwrap();
    fs::write(
        repo.join(".gitignore"),
        "/rust-project.json\n/ignored-data\n",
    )
    .unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "reviewed head"]);
    let head = git(&repo, &["rev-parse", "HEAD"]);
    let tmux = home.join("tmux");
    fs::write(&tmux, "#!/bin/sh\n[ \"$1\" != -u ] || shift\ncase \"$4\" in *pane_current_path*) if test -n \"$REVIEW_EDITOR\"; then printf '@99\\t%s\\tnvim\\n' \"$REVIEW_EDITOR\"; fi;; esac\n").unwrap();
    fs::set_permissions(&tmux, fs::Permissions::from_mode(0o755)).unwrap();
    let events = home.join("events.jsonl");
    let link_review = |worktree: &Path| {
        let id = ok(td(&events, &["add", "Review PR"]));
        let id = id.trim();
        td::data::append_event(
            &events,
            &td::data::new_envelope(
                uuid::Uuid::parse_str(id).unwrap(),
                "fixture",
                td::data::Event::TaskUpdated {
                    description: None,
                    title: None,
                    project: None,
                    priority: None,
                    estimate: None,
                    state: None,
                    blocked: None,
                    improve_category: None,
                    category: None,
                    pinned: None,
                    work: Some(td::work::WorkDetails {
                        category: td::work::WorkCategory::Review,
                        prs: "42".into(),
                        ..Default::default()
                    }),
                },
            )
            .unwrap(),
        )
        .unwrap();
        ok(td(
            &events,
            &[
                "agent",
                id,
                "--worktree",
                worktree.to_str().unwrap(),
                "--link-only",
            ],
        ));
        id.to_owned()
    };

    let downloads = home.join(".cache/bazelisk/downloads");
    let metadata = downloads.join("metadata/bazelbuild");
    let digest = "a".repeat(64);
    let bin = downloads.join("sha256").join(&digest).join("bin");
    fs::create_dir_all(&metadata).unwrap();
    fs::create_dir_all(&bin).unwrap();
    for platform in [
        "linux-x86_64",
        "linux-arm64",
        "darwin-x86_64",
        "darwin-arm64",
    ] {
        fs::write(metadata.join(format!("bazel-9.3.3-{platform}")), &digest).unwrap();
    }
    let bazel = bin.join("bazel");
    fs::write(&bazel, "#!/bin/sh\nset -eu\n[ \"$*\" = \"--ignore_all_rc_files --noblock_for_lock --output_base=$BAZEL_TEST_BASE clean --expunge\" ]\n[ \"${PWD##*/}\" != bazel-busy ] || exit 1\nmv \"$BAZEL_TEST_BASE\" \"$BAZEL_TEST_BASE.removed\"\nrm bazel-out\n").unwrap();
    fs::set_permissions(&bazel, fs::Permissions::from_mode(0o755)).unwrap();

    for (i, (case, answer, prompt, removed)) in [
        ("clean", "y\n", true, true),
        ("clean-keep", "", true, false),
        ("keep", "n\n", true, false),
        ("discard", "y\n", true, true),
        ("ignored", "n\n", true, false),
        ("tracked", "y\n", false, false),
        ("committed", "y\n", false, false),
        ("unmarked", "y\n", false, false),
        ("shared", "y\n", false, false),
        ("editor", "y\n", false, false),
        ("bazel", "y\n", true, true),
        ("bazel-keep", "n\n", true, false),
        ("bazel-other", "y\n", true, true),
        ("bazel-busy", "y\n", true, false),
    ]
    .into_iter()
    .enumerate()
    {
        let tree = managed.join(case);
        git(
            &repo,
            &["worktree", "add", "--detach", tree.to_str().unwrap(), &head],
        );
        let marker =
            Path::new(&git(&tree, &["rev-parse", "--absolute-git-dir"])).join("pi-review-head");
        if case != "unmarked" {
            fs::write(marker, format!("{head}\n")).unwrap();
        }
        match case {
            "clean" => fs::write(tree.join("rust-project.json"), "{}\n").unwrap(),
            "keep" | "discard" => {
                fs::write(tree.join("local-notes"), "keep unless approved").unwrap()
            }
            "ignored" => fs::write(tree.join("ignored-data"), "local-only notes").unwrap(),
            "tracked" => fs::write(tree.join("tracked.txt"), "local edit").unwrap(),
            "committed" => {
                git(&tree, &["commit", "--allow-empty", "-qm", "new commit"]);
            }
            "shared" => {
                link_review(&tree);
            }
            _ => {}
        }
        let base = home.join(format!(".cache/bazel/_bazel_test/{i:032x}"));
        if case.starts_with("bazel") {
            let out = base.join("execroot/_main/bazel-out");
            fs::create_dir_all(&out).unwrap();
            fs::create_dir(base.join("install")).unwrap();
            fs::write(base.join("install/build-label.txt"), "9.3.3\n").unwrap();
            let owner = if case == "bazel-other" { &repo } else { &tree };
            fs::write(
                base.join("README"),
                format!("WORKSPACE: {}\n", owner.display()),
            )
            .unwrap();
            symlink(out, tree.join("bazel-out")).unwrap();
        }
        let id = link_review(&tree);
        let mut child = Command::new(env!("CARGO_BIN_EXE_td"))
            .arg("--events")
            .arg(&events)
            .args(["done", &id])
            .env("HOME", &home)
            .env("TMUX", "fixture")
            .env("BAZEL_TEST_BASE", &base)
            .env(
                "REVIEW_EDITOR",
                if case == "editor" {
                    tree.as_path()
                } else {
                    Path::new("")
                },
            )
            .env(
                "PATH",
                format!("{}:{}", home.display(), std::env::var("PATH").unwrap()),
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(answer.as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(
            String::from_utf8_lossy(&output.stderr).contains("Remove review worktree"),
            prompt,
            "{case}"
        );
        if case.starts_with("bazel") {
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert_eq!(
                stderr.contains("and Bazel outputs"),
                case != "bazel-other",
                "{case}"
            );
            assert_eq!(!base.exists(), case == "bazel", "{case}");
        }
        if case == "bazel-busy" {
            assert!(!output.status.success());
            assert!(
                String::from_utf8_lossy(&output.stderr).contains("could not clean Bazel output")
            );
        } else {
            ok(output);
        }
        assert_eq!(!tree.exists(), removed, "{case}");
        let task: Value = serde_json::from_str(&ok(td(&events, &["show", &id]))).unwrap();
        assert_eq!(task["status"], "completed", "{case}");
    }
    assert!(repo.join("tracked.txt").is_file());
    assert_eq!(git(&repo, &["rev-parse", "HEAD"]), head);
}

#[test]
fn links_replace_and_unlink_without_losing_task_fields() {
    let dir = tempdir().unwrap();
    let events = dir.path().join("events.jsonl");
    let id = ok(td(
        &events,
        &[
            "add",
            "Review PR",
            "--project",
            "work",
            "--state",
            "waiting",
        ],
    ));
    let id = id.trim();
    for (session, name) in [
        ("first-session", "review-pr"),
        ("replacement-session", "review-pr-details"),
    ] {
        ok(td(
            &events,
            &[
                "agent",
                id,
                "--worktree",
                dir.path().to_str().unwrap(),
                "--session",
                session,
                "--link-only",
            ],
        ));
        ok(td(
            &events,
            &["edit", id, "--description", "Review PR details"],
        ));
        let task: Value = serde_json::from_str(&ok(td(&events, &["show", id]))).unwrap();
        assert_eq!(task["agent"]["session_id"], session);
        assert_eq!(task["agent"]["name"], name);
        assert_eq!(
            task["agent"]["worktree"],
            dir.path().canonicalize().unwrap().to_str().unwrap()
        );
        assert_eq!(task["state"], "waiting");
        assert_eq!(task["project"], "work");
    }
    let before = fs::read(&events).unwrap();
    let bad = td(
        &events,
        &[
            "agent",
            id,
            "--worktree",
            dir.path().to_str().unwrap(),
            "--session",
            "bad/session",
            "--link-only",
        ],
    );
    assert!(!bad.status.success());
    assert_eq!(fs::read(&events).unwrap(), before);
    ok(td(&events, &["agent", id, "--unlink"]));
    let task: Value = serde_json::from_str(&ok(td(&events, &["show", id]))).unwrap();
    assert!(task["agent"].is_null());
    assert_eq!(task["description"], "Review PR details");
}

#[test]
fn opens_new_resumes_saved_and_focuses_only_live_matching_sessions() {
    let dir = tempdir().unwrap();
    let events = dir.path().join("events.jsonl");
    let calls = dir.path().join("calls");
    let panes = dir.path().join("panes");
    fs::write(&panes, "").unwrap();
    let scripts = dir.path().join(".tmux");
    fs::create_dir(&scripts).unwrap();
    let sessionizer = scripts.join("tmux-sessionizer");
    fs::write(
        &sessionizer,
        "#!/bin/sh\ntest \"$1\" = --ensure || exit 2\nprintf '%s\\n' '$19'\n",
    )
    .unwrap();
    fs::set_permissions(&sessionizer, fs::Permissions::from_mode(0o755)).unwrap();
    let stub = dir.path().join("tmux");
    fs::write(&stub, "#!/bin/sh\n[ \"$1\" != -u ] || shift\nprintf '%s\\n' \"$@\" >> \"$CALLS\"\ncase \"$1\" in\nlist-panes) cat \"$PANES\";;\nlist-windows) printf '󰚩 agent-1\\n󰚩 agent-3\\n󰚩 review-1\\n';;\nnew-window) printf '%%42\\n';;\nesac\n").unwrap();
    fs::set_permissions(&stub, fs::Permissions::from_mode(0o755)).unwrap();
    let git = dir.path().join("git");
    fs::write(
        &git,
        r#"#!/bin/sh
case "$1:$3:$4" in
remote:origin:*) echo git@github.com:example/repo.git;;
-C:rev-parse:--absolute-git-dir) echo "$2";;
-C:rev-parse:--path-format=absolute) echo "$HOME";;
-C:rev-parse:*) echo aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa;;
-C:merge-base:*) echo bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb;;
-C:worktree:add) mkdir -p "$7";;
-C:worktree:list|-C:fetch:*|-C:diff:*) ;;
*) exit 1;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).unwrap();
    let review_tree = dir.path().join("other worktree");
    fs::create_dir(&review_tree).unwrap();
    let gh = dir.path().join("gh");
    fs::write(
        &gh,
        r#"#!/bin/sh
printf '%s\n' "$@" >> "$CALLS"
echo '{"number":42,"url":"https://github.com/example/repo/pull/42","baseRefName":"main"}'
"#,
    )
    .unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
    let id = ok(td(
        &events,
        &["add", "Task with 'quotes'; $(not-a-command)"],
    ));
    let id = id.trim();
    let run_agent = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_td"))
            .arg("--events")
            .arg(&events)
            .args(args)
            .env("TMUX", "test")
            .env("HOME", dir.path())
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    dir.path().display(),
                    std::env::var("PATH").unwrap()
                ),
            )
            .env("CALLS", &calls)
            .env("PANES", &panes)
            .output()
            .unwrap()
    };
    let run = |args: &[&str]| {
        ok(run_agent(args));
        let result = fs::read_to_string(&calls).unwrap();
        fs::write(&calls, "").unwrap();
        result
    };
    let launch = run(&[
        "agent",
        id,
        "--worktree",
        dir.path().to_str().unwrap(),
        "--name",
        "Chosen agent",
    ]);
    assert!(launch.contains("new-window\n-d\n-t\n$19:\n"));
    assert!(launch.contains("list-windows\n-t\n$19\n"));
    assert!(launch.contains("-n\n󰚩 agent-2\n"));
    assert!(launch.contains("automatic-rename\noff\n"));
    assert!(launch.contains("@td_agent_session\n"));
    assert!(launch.contains("--name\nChosen agent\n"));
    assert!(launch.contains("@pi_agent_name\nChosen agent\n"));
    assert!(launch.contains("pi\n--session-id\n"));
    assert!(!launch.contains("Task:"));
    assert!(!launch.contains("Task ID:"));
    assert!(launch.contains("--name\nChosen agent\nset-option\n"));
    let task: Value = serde_json::from_str(&ok(td(&events, &["show", id]))).unwrap();
    assert_eq!(task["agent"]["name"], "Chosen agent");
    let session = task["agent"]["session_id"].as_str().unwrap();
    let resume = run(&["agent", id]);
    assert!(resume.contains(&format!("--session-id\n{session}\n")));
    assert!(!resume.contains("Task: "));
    assert!(resume.contains("--name\nChosen agent\n"));
    for (pid, cwd, focus) in [
        (std::process::id(), dir.path().to_path_buf(), true),
        (std::process::id(), dir.path().join("other"), true),
        (i32::MAX as u32, dir.path().to_path_buf(), false),
    ] {
        fs::write(
            &panes,
            format!("%7\t{session}\t{pid}\t{}\t\t@9\n", cwd.display()),
        )
        .unwrap();
        let result = run(&["agent", id]);
        assert_eq!(result.contains("switch-client\n-t\n%7\n"), focus);
        assert_eq!(result.contains("new-window\n"), !focus);
    }
    let pid = std::process::id();
    fs::write(
        &panes,
        format!(
            "%7\t{session}\t{pid}\t{}\t\t@9\n%8\t{session}\t{pid}\t{}\t\t@10\n",
            dir.path().display(),
            review_tree.display(),
        ),
    )
    .unwrap();
    let duplicate = run_agent(&["agent", id]);
    assert!(!duplicate.status.success());
    assert!(String::from_utf8_lossy(&duplicate.stderr).contains("Multiple live Pi panes"));
    let duplicate_calls = fs::read_to_string(&calls).unwrap();
    assert!(!duplicate_calls.contains("switch-client\n"));
    assert!(!duplicate_calls.contains("new-window\n"));
    fs::write(&calls, "").unwrap();
    fs::write(
        &panes,
        format!(
            "%7\tswitched\t{pid}\t{}\t{session}\t@9\n",
            dir.path().display()
        ),
    )
    .unwrap();
    let before = fs::read(&events).unwrap();
    let switched = run_agent(&["agent", id]);
    assert!(!switched.status.success());
    assert!(String::from_utf8_lossy(&switched.stderr).contains("another Pi conversation"));
    let switched_calls = fs::read_to_string(&calls).unwrap();
    assert!(!switched_calls.contains("switch-client\n"));
    assert!(!switched_calls.contains("new-window\n"));
    assert_eq!(fs::read(&events).unwrap(), before);
    fs::write(&calls, "").unwrap();
    fs::write(&panes, "").unwrap();
    td::data::append_event(
        &events,
        &td::data::new_envelope(
            uuid::Uuid::parse_str(id).unwrap(),
            "test",
            td::data::Event::TaskUpdated {
                description: None,
                title: None,
                project: None,
                priority: None,
                estimate: None,
                state: None,
                blocked: None,
                improve_category: None,
                category: None,
                pinned: None,
                work: Some(td::work::WorkDetails {
                    category: td::work::WorkCategory::Review,
                    prs: "https://github.com/example/repo/pull/42 > #43".into(),
                    ..Default::default()
                }),
            },
        )
        .unwrap(),
    )
    .unwrap();
    let review = run(&["agent", id]);
    assert!(review.contains("-n\n󰚩 review-2\n"));
    assert!(review.contains("https://github.com/example/repo/pull/42\n"));
    let review_tree = std::path::PathBuf::from(
        review
            .lines()
            .find(|line| line.ends_with("/pr-42-aaaaaaaaaaaa"))
            .unwrap(),
    );
    assert_eq!(
        fs::read_to_string(review_tree.join("pi-review-task"))
            .unwrap()
            .trim(),
        id
    );
    assert!(review.contains("TD_REVIEW_CONTEXT="));
    assert!(review.contains(&format!("pi\n--session-id\n{session}\n")));
    assert!(review.contains(r#"TD_REVIEW_STACK=["https://github.com/example/repo/pull/42","43"]"#));
    assert!(review.contains("--review-dir\n"));
    let saved: Value = serde_json::from_str(&ok(td(&events, &["show", id]))).unwrap();
    assert_eq!(
        saved["agent"]["worktree"],
        serde_json::json!(review_tree.canonicalize().unwrap())
    );
    assert_eq!(saved["agent"]["session_id"], session);
    fs::write(
        &panes,
        format!(
            "%17\t{session}\t{}\t{}\t{session}\t@9\n",
            std::process::id(),
            review_tree.display()
        ),
    )
    .unwrap();
    let resumed = run(&["agent", id]);
    assert!(resumed.contains("switch-client\n-t\n%17\n"));
    assert!(!resumed.contains("pr\nview") && !resumed.contains("new-window"));
    let legacy: td::agent::AgentSession = serde_json::from_value(serde_json::json!({
        "session_id": "legacy", "worktree": dir.path(),
    }))
    .unwrap();
    assert!(legacy.name.is_empty());
    let mut task = td::data::load_tasks(&events)
        .unwrap()
        .into_values()
        .next()
        .unwrap();
    task.work.prs = "https://github.com/example/repo/pull/12345".into();
    assert_eq!(td::agent::default_name(&task), "review-12345");
    task.work.prs = "#678 > #789".into();
    assert_eq!(td::agent::default_name(&task), "review-678");
    task.work.prs.clear();
    task.work.jira = "https://example.net/browse/FSW-456".into();
    assert_eq!(td::agent::default_name(&task), "fsw-456");
    task.work.jira.clear();
    task.description = "More details".into();
    task.title = Some("Simulator Startup / Timeout for slow machines".into());
    assert_eq!(
        td::agent::default_name(&task),
        "simulator-startup-timeout-for"
    );
    task.title = None;
    assert_eq!(td::agent::default_name(&task), "more-details");
    task.description = "界".repeat(40);
    assert_eq!(td::agent::default_name(&task).chars().count(), 32);
    task.description = "…".into();
    assert_eq!(td::agent::default_name(&task), "agent");
}

#[test]
fn done_confirms_before_closing_only_the_owned_window_or_linked_pane() {
    for (owned, linked_pane, other_pane, expected_close) in [
        (true, true, false, Some("kill-window:@9")),
        (false, true, false, Some("kill-pane:%7")),
        (true, false, false, Some("kill-window:@9")),
        (true, false, true, None),
        (true, true, true, Some("kill-pane:%7")),
    ] {
        let dir = tempdir().unwrap();
        let events = dir.path().join("events.jsonl");
        let killed = dir.path().join("killed");
        let id = ok(td(&events, &["add", "Agent task"]));
        let id = id.trim();
        ok(td(
            &events,
            &[
                "agent",
                id,
                "--worktree",
                dir.path().to_str().unwrap(),
                "--session",
                "existing",
                "--link-only",
            ],
        ));
        let stub = dir.path().join("tmux");
        fs::write(&stub, "#!/bin/sh\n[ \"$1\" != -u ] || shift\ncase \"$1\" in\nlist-panes)\n  if [ \"$LINKED\" = 1 ]; then printf '%%7\\texisting\\t%s\\t%s\\t%s\\t@9\\n' \"$OWNER_PID\" \"$CWD\" \"$OWNED\"; fi\n  if [ \"$OTHER\" = 1 ]; then printf '%%8\\tswitched\\t%s\\t%s\\t%s\\t@9\\n' \"$OWNER_PID\" \"$CWD\" \"$OWNED\"; fi;;\nlist-windows) printf '@8\\tother\\n@9\\t%s\\n' \"$OWNED\";;\nkill-*) printf '%s:%s' \"$1\" \"$3\" > \"$KILLED\";;\nesac\n").unwrap();
        fs::set_permissions(&stub, fs::Permissions::from_mode(0o755)).unwrap();
        let done = |answer: &[u8]| {
            let mut child = Command::new(env!("CARGO_BIN_EXE_td"))
                .arg("--events")
                .arg(&events)
                .args(["done", id])
                .env("TMUX", "test")
                .env("OWNER_PID", std::process::id().to_string())
                .env("CWD", dir.path())
                .env("OWNED", if owned { "existing" } else { "" })
                .env("LINKED", if linked_pane { "1" } else { "0" })
                .env("OTHER", if other_pane { "1" } else { "0" })
                .env("KILLED", &killed)
                .env(
                    "PATH",
                    format!(
                        "{}:{}",
                        dir.path().display(),
                        std::env::var("PATH").unwrap()
                    ),
                )
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(answer).unwrap();
            child.wait_with_output().unwrap()
        };
        if let Some(expected_close) = expected_close {
            let before = fs::read(&events).unwrap();
            let cancelled = done(b"n\n");
            assert!(!cancelled.status.success());
            assert!(String::from_utf8_lossy(&cancelled.stderr).contains("[y/N]"));
            assert_eq!(fs::read(&events).unwrap(), before);
            assert!(!killed.exists());
            ok(done(b"y\n"));
            assert_eq!(fs::read_to_string(&killed).unwrap(), expected_close);
        } else {
            let completed = done(b"n\n");
            assert!(!String::from_utf8_lossy(&completed.stderr).contains("[y/N]"));
            ok(completed);
            assert!(!killed.exists());
        }
        let task: Value = serde_json::from_str(&ok(td(&events, &["show", id]))).unwrap();
        assert_eq!(task["status"], "completed");
        assert_eq!(task["agent"]["session_id"], "existing");
    }
}
