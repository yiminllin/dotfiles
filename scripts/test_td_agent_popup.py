#!/usr/bin/env python3
"""Exercise task-agent controls inside the real td tmux popup, without model calls."""

import fcntl
import json
import os
from pathlib import Path
import pty
import re
import select
import shlex
import shutil
import struct
import subprocess
import tempfile
import termios
import time
import unittest
import uuid


ROOT = Path(__file__).resolve().parents[1]
BINARY = ROOT / "td/target/debug/td"
FINDER = ROOT / "tmux/.tmux/tmux-session-finder"
SESSIONIZER = ROOT / "tmux/.tmux/tmux-sessionizer"


@unittest.skipUnless(shutil.which("tmux") and shutil.which("fzf") and BINARY.exists(),
                     "requires tmux, fzf, and cargo build --manifest-path td/Cargo.toml")
class AgentPopupTests(unittest.TestCase):
    def test_desk_height_follows_tallest_column(self):
        with tempfile.TemporaryDirectory() as home:
            env = {**os.environ, "HOME": home}
            td = [str(BINARY), "--events", str(Path(home) / "events.jsonl")]

            def height():
                return int(subprocess.check_output(td + ["--desk-height", "160", "40"], env=env))

            self.assertEqual(height(), 30)  # Empty Table
            # Sparse, content-sized, then capped at 75% of the terminal.
            expected = {1: 16, 15: 22, 25: 30}
            for count in range(1, 26):
                subprocess.check_output(td + ["add", f"Task {count}", "--state", "next"], env=env)
                if count in expected:
                    self.assertEqual(height(), expected[count])

    def test_task_linked_agent_lifecycle(self):
        base = ["tmux", "-L", f"td-popup-test-{os.getpid()}"]
        client = fd = None
        with tempfile.TemporaryDirectory(prefix="td-popup-test-") as directory:
            root = Path(directory)
            home, bindir, worktree = (root / name for name in ("home", "bin", "chosen-worktree"))
            events, launch = root / "events.jsonl", root / "launch"
            review_tree = home / ".pi/review-worktrees/repo/pr-123-head"
            review_plan = json.dumps({"worktree": str(review_tree)})
            for path in (home, bindir, worktree, home / ".tmux"):
                path.mkdir()
            review_tree.parent.mkdir(parents=True)
            git_binary = shutil.which("git")

            def git(*args, cwd=worktree):
                return subprocess.check_output([
                    git_binary, "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
                    "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null", *args,
                ], cwd=cwd, text=True, stderr=subprocess.DEVNULL).strip()

            git("init", "-q")
            git("remote", "add", "origin", "git@github.com:example/example.git")
            git("commit", "--allow-empty", "-qm", "reviewed head")
            head = git("rev-parse", "HEAD")
            git("worktree", "add", "--detach", str(review_tree), head)
            (Path(git("rev-parse", "--absolute-git-dir", cwd=review_tree)) / "pi-review-head").write_text(head + "\n")
            (home / ".tmux/tmux-session-finder").symlink_to(FINDER)
            (home / ".tmux/tmux-sessionizer").symlink_to(SESSIONIZER)
            for helper in ("td-sessions.py", "td-desk"):
                (home / ".tmux" / helper).symlink_to(ROOT / "tmux/.tmux" / helper)
            scripts = {
                "fd": "printf '/work/repo/.git\\n'",
                "git": 'if test "$1" = --git-dir || test "$1" = remote || test "$2" = ' + shlex.quote(str(review_tree))
                       + '; then exec ' + shlex.quote(git_binary) + ' "$@"; fi; '
                       + "printf 'worktree %s\\n' " + shlex.quote(str(worktree)),
                "gh": "exit 1",
                "fish": 'if test "$2" = ' + shlex.quote('review --prepare-pr "$argv[1]" --td-task "$argv[2]"')
                        + '; then printf "%s\\n" "$@" > ' + shlex.quote(str(root / "prepare-call"))
                        + '; sleep .5; printf "%s\\n" ' + shlex.quote(review_plan) + '; exit 0; fi; '
                        + 'printf "%s\\n" "$@" > ' + shlex.quote(str(root / "review-call"))
                        + '; exec pi --session-id "$TD_PI_SESSION_ID" --name "$TD_PI_AGENT_NAME"',
                "pi": 'printf "%s\\n" "$@" > ' + shlex.quote(str(launch))
                      + '; tmux set-option -pt "$TMUX_PANE" @pi_session_id "$2"'
                      + '; tmux set-option -pt "$TMUX_PANE" @pi_agent_name "$4"'
                      + '; tmux set-option -pt "$TMUX_PANE" @pi_session_owner "$$"'
                      + '; tmux set-option -pt "$TMUX_PANE" @pi_session_cwd "$PWD"'
                      + '; if test -n "$TD_PI_SESSION_ID"; then tmux set-option -pt "$TMUX_PANE" @pi_review_repo "$PWD"; fi; sleep 60',
            }
            for name, script in scripts.items():
                path = bindir / name
                path.write_text("#!/bin/sh\n" + script + "\n")
                path.chmod(0o755)
            (home / ".cargo/bin").mkdir(parents=True)
            (home / ".cargo/bin/td").symlink_to(BINARY)
            env = {**os.environ, "HOME": str(home), "PATH": f"{bindir}:{os.environ['PATH']}",
                   "TD_EVENTS_PATH": str(events)}
            for key in ("TMUX", "TMUX_PANE", "FZF_DEFAULT_OPTS", "FZF_DEFAULT_OPTS_FILE"):
                env.pop(key, None)

            def tmux(*args):
                return subprocess.check_output(base + list(args), env=env, text=True).strip()

            task = subprocess.check_output(
                [str(BINARY), "--events", str(events), "add", "Review a very long PR title for agent naming", "--project", "work"],
                env=env, text=True,
            ).strip()
            with events.open("a") as stream:
                stream.write(json.dumps({
                    "schema_version": 1, "event_id": str(uuid.uuid4()), "task_id": task,
                    "at": "2026-11-15T00:00:00Z", "source": "test",
                    "event": {"type": "task_updated", "work": {
                        "category": "review", "prs": "https://github.com/example/example/pull/123",
                    }},
                }) + "\n")
            chunks = []

            def drain(seconds):
                end = time.monotonic() + seconds
                while time.monotonic() < end:
                    if select.select([fd], [], [], .04)[0]:
                        data = os.read(fd, 65536)
                        chunks.append(data)
                        if b"\x1b[6n" in data:
                            os.write(fd, b"\x1b[1;1R")

            def wait_for(text):
                end = time.monotonic() + 8
                while time.monotonic() < end:
                    drain(.1)
                    data = b"".join(chunks)
                    if (text.search(data) if isinstance(text, re.Pattern) else text in data):
                        return
                self.fail(f"Not rendered: {text!r}; terminal tail: {b''.join(chunks)[-400:]!r}")

            def wait_for_agent(active):
                color, icon = (b"75;105;77", "●") if active else (b"150;105;40", "○")
                # tmux can move the cursor after setting the cell color.
                wait_for(re.compile(rb"\x1b\[38;2;" + color + rb"m(?:\x1b\[[0-9;]*[mCH])*" + icon.encode() + rb"(?= |\x1b)"))

            def wait_for_settings():
                tmux("refresh-client")  # Unchanged popup cells may not be sent again.
                wait_for(b"Save settings")

            def wait_for_dashboard():
                drain(.15)  # Let a standalone Esc resolve before reading the dashboard behind a popup.
                tmux("refresh-client")
                wait_for(b"Pending")

            def send(keys):
                chunks.clear()
                os.write(fd, keys)

            try:
                tmux("-f", "/dev/null", "new-session", "-d", "-s", "test")
                tmux("set-option", "-g", "default-shell", "/bin/bash")
                tmux("set-option", "-s", "escape-time", "0")
                config = (ROOT / "tmux/.tmux.conf").read_text()
                start = config.index("bind-key -N 'Open Desk")
                end = config.index("\nbind-key g ", start)
                (root / "td.conf").write_text(config[start:end] + "\n")
                tmux("source-file", str(root / "td.conf"))
                client, fd = pty.fork()
                if client == 0:
                    os.environ.pop("TMUX", None)
                    os.environ["TERM"] = "xterm-256color"
                    os.execvp("tmux", base + ["attach", "-t", "test"])
                fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 120, 0, 0))
                drain(.4)
                command = shlex.join(["env", "TD_POPUP=1", f"HOME={home}", f"PATH={env['PATH']}", str(BINARY), "--events", str(events)])

                def open_popup():
                    chunks.clear()
                    return subprocess.Popen(base + ["display-popup", "-E", "-w", "75%", "-h", "65%", command], env=env)

                popup = open_popup()
                wait_for_dashboard()
                send(b"pw")
                wait_for_dashboard()
                wait_for(b"Agent")
                send(b"c")
                wait_for(b"review-123")
                self.assertNotIn(b"Session Finder", b"".join(chunks), "first c must not open a picker")
                self.assertFalse(launch.exists())
                send(b"\r")  # Worktree picker is opt-in.
                wait_for(b"chosen-worktree")
                send(b"chosen-worktree\r")
                wait_for(b"review-123")
                self.assertFalse(launch.exists())
                send(b"\x10")  # Ctrl-P from the agent form, not the underlying shell.
                wait_for(b"Session Finder")
                send(b"\x1b")
                wait_for_settings()
                send(b"\x1b[Z\r")  # BackTab to Worktree, then Enter to browse.
                wait_for(b"Session Finder")
                send(b"\x1b")
                wait_for_settings()
                send(b"\t\r")  # Continue from Name to Save settings.
                drain(.2)
                self.assertFalse(launch.exists())
                self.assertNotIn(b'"state":"in_progress"', events.read_bytes())
                tmux("display-popup", "-C")
                popup.wait(timeout=5)
                tmux("new-window", "-d", "-c", str(worktree))
                self.assertIn(str(worktree), tmux("list-panes", "-a", "-F", "#{pane_current_path}"))
                original_window = tmux("display-message", "-p", "#{window_id}")
                subprocess.check_call([
                    str(BINARY), "--events", str(events), "agent", task, "--worktree", str(worktree),
                    "--session", "existing-link", "--link-only",
                ], env=env)
                popup = open_popup()
                wait_for_dashboard()
                send(b"pw")
                wait_for_dashboard()
                def task_data():
                    return json.loads(subprocess.check_output(
                        [str(BINARY), "--events", str(events), "show", task], env=env, text=True,
                    ))

                def unlink():
                    subprocess.check_call(
                        [str(BINARY), "--events", str(events), "agent", task, "--unlink"], env=env,
                    )

                before_quick = events.read_bytes()
                send(b"R")
                wait_for(b"Replace linked Pi session?")
                send(b"n")
                wait_for_dashboard()
                self.assertEqual(events.read_bytes(), before_quick)
                self.assertFalse(launch.exists())
                state = task_data()["state"]
                send(b"R")
                wait_for(b"Replace linked Pi session?")
                send(b"y")
                end = time.monotonic() + 8
                while popup.poll() is None and time.monotonic() < end:
                    drain(.1)
                self.assertEqual(popup.poll(), 0, b"".join(chunks)[-2000:])
                quick_window = tmux("display-message", "-p", "#{window_id}")
                self.assertNotEqual(quick_window, original_window)
                self.assertEqual(tmux("display-message", "-p", "#{@td_review_task}"), task)
                quick = task_data()["agent"]
                self.assertEqual(quick["worktree"], str(review_tree))
                self.assertEqual(task_data()["state"], state)
                self.assertEqual(tmux("display-message", "-p", "#{@td_agent_session}"), quick["session_id"])
                quick_pane = tmux("display-message", "-p", "#{pane_id}")
                end = time.monotonic() + 5
                while not tmux("display-message", "-pt", quick_pane, "#{@pi_session_cwd}") and time.monotonic() < end:
                    drain(.1)
                self.assertEqual(launch.read_text().splitlines(),
                                 ["--session-id", quick["session_id"], "--name", "quick-review-123"])
                self.assertEqual((root / "review-call").read_text().splitlines(), [
                    "-c", 'review --quick --prepared-pr "$argv[1]"; or read -P \'Press Enter to close: \'',
                    "--", review_plan,
                ])

                send(b"\x02t")  # Default prefix in the private server.
                wait_for(b"Agent")  # Review task opens in Work, not All projects.
                wait_for_agent(True)
                send(b"R")
                wait_for(b"Replace linked Pi session?")
                send(b"y")
                end = time.monotonic() + 5
                while tmux("display-message", "-p", "#{window_id}") == quick_window and time.monotonic() < end:
                    drain(.1)
                self.assertNotEqual(task_data()["agent"]["session_id"], quick["session_id"])
                self.assertEqual(tmux("display-message", "-pt", quick_pane, "#{@pi_session_id}"), quick["session_id"])
                replacement = tmux("display-message", "-p", "#{window_id}")
                self.assertNotEqual(replacement, quick_window)
                end = time.monotonic() + 5
                while not tmux("display-message", "-pt", replacement, "#{@pi_session_cwd}") and time.monotonic() < end:
                    drain(.1)
                tmux("select-window", "-t", original_window)
                tmux("kill-window", "-t", quick_window)
                tmux("kill-window", "-t", replacement)
                unlink()
                launch.unlink()
                popup = open_popup()
                wait_for_dashboard()
                send(b"pw")
                wait_for_dashboard()
                wait_for(b"Agent")
                send(b"c")  # A matching repo is now open. No settings are needed.
                wait_for(b"Preparing PR worktree")
                end = time.monotonic() + 5
                while not launch.exists() and time.monotonic() < end:
                    drain(.1)
                self.assertTrue(launch.exists(), b"".join(chunks)[-2000:])
                arguments = launch.read_text().splitlines()
                self.assertEqual(arguments[::2], ["--session-id", "--name"])
                self.assertEqual(arguments[3], "review-123")
                self.assertEqual((root / "prepare-call").read_text().splitlines(),
                                 ["-c", 'review --prepare-pr "$argv[1]" --td-task "$argv[2]"',
                                  "--", "https://github.com/example/example/pull/123", task])
                self.assertEqual((root / "review-call").read_text().splitlines(),
                                 ["-c", 'review --prepared-pr "$argv[1]"', "--", review_plan])
                self.assertEqual(popup.wait(timeout=5), 0)
                self.assertIn(b'"state":"in_progress"', events.read_bytes())
                agent_pane = tmux("display-message", "-p", "#{pane_id}")
                self.assertEqual(tmux("display-message", "-p", "#{session_name}"), review_tree.name)
                self.assertEqual(tmux("show-option", "-qv", "@workspace_path"), str(review_tree))
                saved = json.loads(subprocess.check_output(
                    [str(BINARY), "--events", str(events), "show", task], env=env, text=True,
                ))["agent"]
                self.assertEqual(saved["worktree"], str(review_tree))
                self.assertEqual(saved["session_id"], arguments[1])
                self.assertEqual(tmux("display-message", "-pt", agent_pane, "#{@pi_session_cwd}"), str(review_tree))
                editor = tmux("split-window", "-P", "-F", "#{pane_id}", "-t", agent_pane, "sleep 60")
                # Match a regular td-owned window with no review tag or active-pane Pi ID.
                tmux("set-option", "-wut", agent_pane, "@td_review_task")
                send(b"\x02t")
                wait_for(b"Board")
                self.assertNotIn(b"All projects", b"".join(chunks))
                send(b"C")
                wait_for(b"review-123")  # Desk selected the launched task from its window tag.
                tmux("display-popup", "-C")
                tmux("set-option", "-wt", agent_pane, "@td_review_task", task)
                tmux("set-option", "-pt", agent_pane, "@pi_agent_run_state", "RUN")
                # SETUP: Publish a legacy pin with a completed milestone and subtask.
                progress = {
                    "pid": os.getpid(), "plan": {"goal": "Trace test progress", "milestones": [
                        {"status": "done", "label": "🔍 Find the entry point"},
                        {"status": "current", "label": "📦 Trace active work", "tasks": [
                            {"status": "done", "label": "Inspect the input"},
                        ]},
                        {"status": "pending", "label": "🚀 Verify the result"},
                    ]},
                }
                tmux("set-option", "-pt", agent_pane, "@pi_agent_progress", json.dumps(progress))
                before_board = events.read_bytes()
                chunks.clear()
                # TEST: Open the compact board.
                send(b"\x02t")
                # VERIFY: Only the current milestone shows; subtasks do not count.
                wait_for(b"Trace active work")
                wait_for(b"1/3")
                wait_for(b"RUNNING")
                self.assertNotIn(b"Find the entry point", b"".join(chunks))
                self.assertNotIn("📦".encode(), b"".join(chunks))
                send(b"L")
                wait_for(b"Trace test progress")
                wait_for(b"Find the entry point")
                send(b"L")
                chunks.clear()
                progress["plan"]["blocker"] = "Need input"
                tmux("set-option", "-pt", agent_pane, "@pi_agent_progress", json.dumps(progress))
                wait_for(b"Blocked: Need input")
                tmux("set-option", "-pt", agent_pane, "@pi_agent_input_wait", str(os.getpid()))
                wait_for(b"INPUT")
                tmux("set-option", "-upt", agent_pane, "@pi_agent_input_wait")
                send(b"d")
                wait_for("❯".encode())
                send(b"L")
                wait_for("󰒲 DIM".encode())
                self.assertEqual(tmux("display-message", "-pt", agent_pane, "#{@pi_agent_dimmed}"), "1")
                self.assertEqual(events.read_bytes(), before_board)
                send(b"C")
                wait_for(b"review-123")
                tmux("display-popup", "-C")
                tmux("kill-pane", "-t", editor)

                subprocess.check_call(
                    [str(BINARY), "--events", str(events), "edit", task, "--state", "next"], env=env,
                )
                # SETUP: Start outside the agent workspace with stale worktree metadata.
                tmux("set-option", "-pt", agent_pane, "@pi_session_cwd", str(worktree))
                tmux("switch-client", "-t", original_window)
                tmux("select-window", "-t", original_window)
                current_window = tmux("list-clients", "-F", "#{session_id}:#{window_id}")
                popup = open_popup()
                wait_for(b"Board")
                send(b" ")
                wait_for_dashboard()
                send(b"pw")
                wait_for_agent(True)

                # TEST: Save a new name from settings.
                send(b"C")
                wait_for_settings()
                send(b"\t\x15Review notes\r\r")
                wait_for_dashboard()

                # VERIFY: Save updates the linked pane without switching windows.
                self.assertEqual(tmux("list-clients", "-F", "#{session_id}:#{window_id}"), current_window)
                self.assertEqual(tmux("display-message", "-pt", agent_pane, "#{@pi_agent_name}"), "Review notes")
                renamed = json.loads(subprocess.check_output(
                    [str(BINARY), "--events", str(events), "show", task], env=env, text=True,
                ))["agent"]
                self.assertEqual(renamed, {**saved, "name": "Review notes"})

                self.assertEqual(task_data()["state"], "next")
                send(b" ")
                wait_for(b"Board")
                send(b"c")
                self.assertEqual(popup.wait(timeout=5), 0)
                self.assertEqual(tmux("display-message", "-p", "#{pane_id}"), agent_pane)
                self.assertEqual(launch.read_text().splitlines(), arguments)
                self.assertEqual(task_data()["state"], "in_progress")
                self.assertNotIn(b"Preparing PR worktree", b"".join(chunks))
                arguments[3] = "Review notes"
                tmux("set-option", "-pt", agent_pane, "@pi_session_cwd", str(review_tree))

                popup = open_popup()
                wait_for(b"Board")
                send(b" ")
                wait_for_dashboard()
                send(b"pw")
                wait_for_agent(True)
                chunks.clear()
                tmux("kill-pane", "-t", agent_pane)
                wait_for_agent(False)
                send(b"c")
                self.assertEqual(popup.wait(timeout=5), 0)
                self.assertEqual(launch.read_text().splitlines(), arguments)
                owned_pane = tmux("display-message", "-p", "#{pane_id}")
                owned_window = tmux("display-message", "-pt", owned_pane, "#{window_id}")

                external = root / "external-worktree"
                external.mkdir()
                target = tmux("new-window", "-d", "-P", "-F", "#{pane_id}", "-c", str(external),
                              "pi", "--session-id", "external-session", "--name", "external")
                end = time.monotonic() + 5
                while tmux("show-option", "-pqv", "-t", target, "@pi_session_id") != "external-session" and time.monotonic() < end:
                    drain(.1)
                sibling = tmux("split-window", "-d", "-P", "-F", "#{pane_id}", "-t", target, "sleep 60")
                target_pid = tmux("display-message", "-pt", target, "#{pane_pid}")
                current_window = tmux("list-clients", "-F", "#{session_id}:#{window_id}")
                before_launch = launch.read_text()
                before_events = events.read_bytes()
                popup = open_popup()
                wait_for(b"Board")
                send(b" ")
                wait_for_dashboard()
                send(b"pw")
                wait_for_dashboard()
                send(b"C")
                wait_for_settings()
                send(b"\t\t\r")  # Session ID opens the picker, not Pi.
                wait_for(b"Link Pi session")
                send(b"\x1b")
                wait_for_settings()
                self.assertEqual(events.read_bytes(), before_events)
                send(b"\r")
                wait_for(b"Link Pi session")
                send(b"external-session\r")
                wait_for_settings()
                self.assertIsNone(popup.poll(), "linking must stay in td, not jump")
                # Newer tmux versions represent the popup itself as the active pane.
                self.assertEqual(tmux("list-clients", "-F", "#{session_id}:#{window_id}"), current_window)
                saved = json.loads(subprocess.check_output(
                    [str(BINARY), "--events", str(events), "show", task], env=env, text=True,
                ))["agent"]
                self.assertEqual(saved, {"session_id": "external-session", "worktree": str(external), "name": "external"})
                self.assertEqual(launch.read_text(), before_launch, "linking must not launch Pi")
                self.assertEqual(tmux("display-message", "-pt", target, "#{pane_pid}"), target_pid)
                send(b"\x1b")  # Leave Insert mode before unlinking.
                drain(.1)
                send(b"dd")
                wait_for(b"New session")
                self.assertIsNone(popup.poll(), "unlinking must stay in td")
                unlinked = json.loads(subprocess.check_output(
                    [str(BINARY), "--events", str(events), "show", task], env=env, text=True,
                ))
                self.assertIsNone(unlinked["agent"])
                self.assertEqual(tmux("display-message", "-pt", target, "#{pane_pid}"), target_pid)
                self.assertEqual(launch.read_text(), before_launch, "unlinking must not launch or stop Pi")
                send(b"\r")
                wait_for(b"Link Pi session")
                send(b"external-session\r")
                wait_for_settings()
                relinked = json.loads(subprocess.check_output(
                    [str(BINARY), "--events", str(events), "show", task], env=env, text=True,
                ))["agent"]
                self.assertEqual(relinked, saved)
                send(b"\t\r")  # Save settings and return to the dashboard.
                wait_for_dashboard()
                send(b"c")
                end = time.monotonic() + 5
                while popup.poll() is None and time.monotonic() < end:
                    drain(.1)
                self.assertEqual(popup.poll(), 0, b"".join(chunks)[-2000:])
                self.assertEqual(tmux("display-message", "-p", "#{pane_id}"), target)
                self.assertEqual(tmux("display-message", "-pt", target, "#{pane_pid}"), target_pid)


                def finish_from_popup(expected_title, confirm_label=b"Confirm"):
                    nonlocal popup
                    popup = open_popup()
                    if task_data()["state"] != "none":
                        wait_for(b"Board")
                        send(b" ")
                    wait_for_dashboard()
                    send(b"pw")
                    wait_for_dashboard()
                    before = events.read_bytes()
                    send(b"sd")
                    drain(.2)
                    tmux("refresh-client")
                    wait_for(expected_title)
                    send(b"n")
                    wait_for_dashboard()
                    self.assertEqual(events.read_bytes(), before, "cancel must not complete the item")
                    send(b"sd")
                    drain(.2)
                    tmux("refresh-client")
                    wait_for(expected_title)
                    wait_for(confirm_label)
                    send(b"y")
                    end = time.monotonic() + 5
                    while task_data()["status"] != "completed" and time.monotonic() < end:
                        drain(.1)
                    self.assertEqual(task_data()["status"], "completed")
                    if popup.poll() is None:
                        send(b"q")
                    popup.wait(timeout=5)

                finish_from_popup(b"Done + close Pi pane?")
                remaining = tmux("list-panes", "-a", "-F", "#{pane_id}").splitlines()
                self.assertNotIn(target, remaining)
                self.assertIn(sibling, remaining, "an imported session must not close other panes")
                subprocess.check_call([str(BINARY), "--events", str(events), "agent", task,
                    "--worktree", str(review_tree), "--session", arguments[1], "--name", "review-123", "--link-only"], env=env)
                tmux("switch-client", "-t", owned_window)
                editor = tmux("new-window", "-d", "-P", "-F", "#{pane_id}", "-c", str(review_tree), "sleep 60")
                tmux("set-option", "-wt", editor, "@td_agent_session", arguments[1])
                tmux("set-option", "-wt", editor, "@td_review_task", task)
                tmux("set-option", "-pt", editor, "@review_pi", owned_pane)
                tmux("set-option", "-pt", owned_pane, "@review_editor", editor)
                popup = open_popup()
                wait_for_dashboard()
                send(b"pw")
                wait_for_dashboard()
                send(b"ss")
                drain(.2)
                send(b"q")
                popup.wait(timeout=5)
                self.assertEqual(task_data()["status"], "pending")
                (review_tree / "untracked-notes.txt").write_text("confirm before discarding\n")
                finish_from_popup(b"Done + close review and Pi windows?", b"untracked or ignored")
                end = time.monotonic() + 5
                while review_tree.exists() and time.monotonic() < end:
                    time.sleep(.1)
                self.assertFalse(review_tree.exists(), "cleanup must survive closing td's own window")
                self.assertNotIn(owned_window, tmux("list-windows", "-a", "-F", "#{window_id}").splitlines())
                self.assertNotIn(editor, tmux("list-panes", "-a", "-F", "#{pane_id}").splitlines())
                self.assertEqual(task_data()["agent"]["session_id"], arguments[1], "Done must preserve session history linkage")
            finally:
                subprocess.run(base + ["kill-server"], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                if fd is not None:
                    os.close(fd)
                if client:
                    os.waitpid(client, 0)
                if "popup" in locals():
                    popup.wait(timeout=5)


if __name__ == "__main__":
    unittest.main()
