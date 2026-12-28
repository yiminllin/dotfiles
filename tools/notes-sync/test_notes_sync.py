"""Exercise notes sync against only disposable local Git remotes."""

import os
import json
from datetime import datetime
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import notes_sync as ns
import workspace_health


class NotesSync(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name).resolve()
        env = patch.dict(
            os.environ,
            HOME=str(self.home),
            GIT_CONFIG_GLOBAL=os.devnull,
            GIT_CONFIG_NOSYSTEM="1",
            GIT_ALLOW_PROTOCOL="file",
            GIT_AUTHOR_NAME="Test",
            GIT_COMMITTER_NAME="Test",
            GIT_COMMITTER_EMAIL="test@example.invalid",
            GIT_AUTHOR_EMAIL="test@example.invalid",
        )
        env.start()
        self.addCleanup(env.stop)
        self.addCleanup(os.chdir, Path.cwd())
        os.chdir(self.home)
        ns.git("init", "-q", "--bare", "-b", "main", "origin")
        ns.git("clone", "-q", "origin", "notes")
        os.chdir("notes")
        self.doc = Path("projects/example/docs/a.md")
        self.doc.parent.mkdir(parents=True)
        self.doc.write_text("original\n")
        ns.git("add", ".")
        ns.git("commit", "-m", "seed")
        ns.git("push", "origin", "main")
        ns.git("clone", "-q", "../origin", "../other")
        self.state = {}

    def sync(self):
        ns.sync("work-fs", self.state, lambda **kw: self.state.update(kw))

    def remote(self, text):
        (self.home / "other" / self.doc).write_text(text)
        for args in [("commit", "-am", "other"), ("push", "origin", "main")]:
            ns.git("-C", "../other", *args)

    def test_ownership(self):
        for path in [
            "scratch/work-fs.md",
            "todo/work-fs.jsonl",
            "projects/demo/drafts/work-fs/doc.md",
            "pi-memory/hosts/work-fs/projects/demo/MEMORY.md",
        ]:
            self.assertTrue(ns.eligible(path, "work-fs"))
            self.assertFalse(ns.eligible(path, "work-mac"))
        for name in ["pi-memory/shared/preferences.md", "pi-memory/skills/a/SKILL.md"]:
            self.assertFalse(ns.eligible(name, "work-fs"))
            self.assertTrue(ns.eligible(name, "home-fedora"))
        for name in [
            ".env",
            "projects/p/reports/a.md",
            "docs/file.csv",
            "pi-memory/hosts/work-fs/sessions.db",
        ]:
            self.assertFalse(ns.eligible(name, "work-fs"))

    def test_concurrent_changes_and_noop(self):
        self.remote("remote\n")
        Path("scratch").mkdir()
        Path("scratch/work-fs.md").write_text("mine")
        Path("scratch/work-mac.md").write_text("not mine")
        self.sync()
        head = ns.rev("HEAD")
        self.assertEqual(self.doc.read_text(), "remote\n")
        self.assertEqual(ns.git("ls-files", "scratch"), b"scratch/work-fs.md\n")
        self.sync()
        self.assertEqual(head, ns.rev("HEAD"))

    def test_conflict(self):
        self.remote("remote\n")
        self.doc.write_text("local\n")
        self.sync()
        self.assertEqual(self.doc.read_text(), "remote\n")
        (copy,) = self.state["conflicts"]
        self.assertEqual(Path(copy).read_text(), "local\n")
        self.assertEqual(ns.git("show", "origin/main:" + copy), b"local\n")
        self.assertFalse(ns.git("ls-files", "-u"))

    def test_review_and_push_race(self):
        self.doc = Path("projects/example/pr-reviews/42/guide.json")
        self.doc.parent.mkdir(parents=True)
        self.doc.write_text('{"local":true}')
        real_git = ns.git

        def race(*args, **kwargs):
            if args[0] == "push":
                other = self.home / "other" / self.doc
                other.parent.mkdir(parents=True)
                other.write_text('{"remote":true}')
                for command in [
                    ("add", "."),
                    ("commit", "-m", "review"),
                    ("push", "origin", "main"),
                ]:
                    real_git("-C", "../other", *command)
            return real_git(*args, **kwargs)

        with patch.object(ns, "git", race), self.assertRaisesRegex(
            RuntimeError, "push"
        ):
            self.sync()
        self.assertEqual(self.state["pending"], ns.rev("HEAD"))
        self.sync()
        self.assertEqual(json.loads(self.doc.read_text()), {"remote": True})
        self.assertEqual(
            json.loads(Path(self.state["conflicts"][0]).read_text()), {"local": True}
        )

    def test_opt_in_and_lock(self):
        config = self.home / ".config/dotfiles"
        config.mkdir(parents=True)
        (config / "host").write_text("work-fs")
        folder = self.home / ".local/state/notes-sync/work-fs"
        folder.mkdir(parents=True)
        status = folder / "status.json"
        with patch.dict(os.environ, DOTFILES_HOST="work-fs"):
            ns.main()
            self.assertFalse(status.exists())
            (config / "notes-sync").write_text("work-fs")
            with (folder / "lock").open("a") as lock:
                ns.fcntl.flock(lock, ns.fcntl.LOCK_EX)
                ns.main()
                self.assertFalse(status.exists())
                with patch("sys.argv", ["notes_sync.py", "--now"]), self.assertRaisesRegex(
                    RuntimeError, "busy"
                ):
                    ns.main()
            ns.main()
            self.assertIsNone(json.loads(status.read_text())["error"])

    def test_fetch_dotfiles_without_pulling(self):
        # SETUP: ~/dotfiles is one commit behind its remote.
        os.chdir(self.home)
        ns.git("init", "-q", "--bare", "-b", "main", "dots")
        for name in ("author", "dotfiles"):
            ns.git("clone", "-q", "dots", name)
            if name == "author":
                ns.git("-C", name, "commit", "-q", "--allow-empty", "-m", "one")
                ns.git("-C", name, "push", "-q", "origin", "HEAD:main")
        before = ns.git("-C", "dotfiles", "rev-parse", "HEAD")
        ns.git("-C", "author", "commit", "-q", "--allow-empty", "-m", "two")
        ns.git("-C", "author", "push", "-q", "origin", "HEAD:main")

        # TEST: Fetch, and also run where no checkout exists.
        ns.fetch_dotfiles(self.home)
        ns.fetch_dotfiles(self.home / "missing")

        # VERIFY: The missing commit is known, but the checkout did not move.
        behind = ns.git("-C", "dotfiles", "rev-list", "--count", "HEAD..@{upstream}")
        self.assertEqual(behind.strip(), b"1")
        self.assertEqual(ns.git("-C", "dotfiles", "rev-parse", "HEAD"), before)

    def test_manual_sync_between_watch_ticks(self):
        config = self.home / ".config/dotfiles"
        config.mkdir(parents=True)
        (config / "host").write_text("work-fs")
        (config / "notes-sync").write_text("work-fs")

        def between_ticks(seconds):
            self.assertEqual(seconds, 300)
            self.doc.write_text("manual")
            with patch("sys.argv", ["notes_sync.py", "--now"]):
                ns.main()
            self.assertEqual(ns.git("show", "origin/main:" + str(self.doc)), b"manual")
            signum, handler = register.call_args.args
            self.assertEqual(signum, ns.signal.SIGTERM)
            handler(signum, None)

        with patch.dict(os.environ, DOTFILES_HOST="work-fs"), patch(
            "sys.argv", ["notes_sync.py", "--watch"]
        ), patch.object(ns.signal, "signal") as register, patch.object(
            ns.Event, "wait", side_effect=between_ticks
        ) as wait:
            ns.main()
            wait.assert_called_once()

    def test_schedule(self):
        self.assertEqual(
            ns.due(datetime(2026, 1, 1, 7), [8, 20]), "2025-12-31T20:00:00"
        )
        self.assertEqual(
            ns.due(datetime(2026, 1, 1, 8), [8, 20]), "2026-01-01T08:00:00"
        )
        with patch("consolidate_memory.main", return_value=False) as model, patch.object(
            ns, "sync", wraps=ns.sync
        ) as sync:
            for host in ["work-fs", "home-mac", "work-mac", ns.FEDORA]:
                folder = self.home / host
                folder.mkdir()
                for _ in range(2):
                    ns.tick(self.home, host, folder)
                self.assertEqual(model.call_count, int(host == ns.FEDORA))
            self.assertEqual(sync.call_count, 4)
            ns.tick(self.home, ns.FEDORA, self.home / ns.FEDORA, force=True)
            self.assertEqual(sync.call_count, 5)
            model.assert_called_once()

    def test_agent_snapshots_publish_changes_only(self):
        # SETUP: simulate the installed td without touching live tmux sessions.
        td = self.home / ".cargo/bin/td"
        td.parent.mkdir(parents=True)
        td.write_text('#!/bin/sh\nprintf "%s" "$SNAPSHOTS"\n')
        td.chmod(0o700)
        folder = Path("todo")
        folder.mkdir()
        path = folder / "agents-work-fs.json"
        other = folder / "agents-home-fedora.json"
        other.write_text("{}")

        def poll(entries):
            with patch.dict(os.environ, SNAPSHOTS=json.dumps(entries)):
                ns.sync("work-fs", self.state, lambda **kw: self.state.update(kw), full=False)
            return ns.rev("origin/main")

        # TEST: poll unchanged, unsafe, unavailable and closed sessions.
        agents = {"a": {"state": "RUN", "pin": []}}
        first = poll(agents)
        same = poll(agents)
        unsafe = poll({"a": {"state": "WAIT", "pin": ["password=synthetic-test"]}})
        td.chmod(0o600)
        unavailable = poll({})
        td.chmod(0o700)
        closed = poll({})
        path.write_text("manual")
        edited = poll(agents)

        # VERIFY: only the first observation and closure update the remote.
        self.assertEqual([same, unsafe, unavailable], [first] * 3)
        self.assertNotEqual(first, closed)
        self.assertEqual(json.loads(ns.git("show", f"{first}:{path}")), agents)
        self.assertEqual(json.loads(ns.git("show", f"{closed}:{path}")), {})
        self.assertEqual(edited, closed)
        self.assertEqual(path.read_text(), "manual")
        self.assertFalse(ns.git("ls-files", str(other)))

    def test_fast_ticks_pull_everything_but_publish_only_tasks_and_scratch(self):
        folder = self.home / "state"
        folder.mkdir()
        status = folder / "status.json"
        host = "work-fs"

        def tick(hour, minute):
            with patch.object(ns, "datetime") as clock:
                clock.now.return_value = datetime(2026, 1, 2, hour, minute)
                ns.tick(self.home, host, folder)
            return json.loads(status.read_text())

        first = tick(8, 0)
        self.remote("remote document")
        files = {
            "todo/work-fs.jsonl": "{}\n",
            "scratch/work-fs.md": "mine",
            "todo/work-mac.jsonl": "{}\n",
            "docs/later.md": "draft",
            "pi-memory/hosts/work-fs/MEMORY.md": "lesson",
        }
        for name, data in files.items():
            path = Path(name)
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(data)
        fast = tick(8, 5)
        self.assertEqual(self.doc.read_text(), "remote document")
        self.assertEqual(fast["last_sync"], first["last_sync"])
        self.assertNotEqual(fast["last_fast_sync"], first["last_fast_sync"])
        self.assertEqual(ns.paths("ls-files") - {str(self.doc)}, set(ns.fast_paths(host)))
        self.assertEqual(ns.rev("HEAD"), ns.rev("origin/main"))
        with patch.object(ns, "git", wraps=ns.git) as git:
            tick(8, 6)
            tick(8, 10)
            commands = [call.args[0] for call in git.call_args_list]
            self.assertEqual(commands.count("fetch"), 1)
            self.assertNotIn("commit", commands)
            self.assertNotIn("push", commands)
        full = tick(20, 0)
        self.assertNotEqual(full["last_sync"], first["last_sync"])
        self.assertEqual(ns.paths("ls-files") - {str(self.doc)}, set(files) - {"todo/work-mac.jsonl"})

    def test_fedora_publishes_and_another_host_can_review(self):
        host = ns.FEDORA
        config = self.home / ".config/dotfiles"
        config.mkdir(parents=True)
        (config / "host").write_text(host)
        folder = self.home / ".local/state/notes-sync" / host
        folder.mkdir(parents=True)
        shared = Path("pi-memory/shared")
        shared.mkdir(parents=True)
        (shared / "knowledge.md").write_text("- Original lesson.\n")
        memory = Path("pi-memory/hosts/work-fs/MEMORY.md")
        memory.parent.mkdir(parents=True)
        lesson = "Cargo fingerprints include the compiler version."
        memory.write_text(lesson + "\n§\nA conflicting observation.")

        def propose(batch, state):
            first, second = batch["changes"]
            return {"decisions": [
                dict(action="add", sources=[first["id"]], kind="lesson", text=lesson),
                dict(action="review", sources=[second["id"]], reason="Check version scope."),
            ]}

        with patch.dict(os.environ, DOTFILES_HOST=host), patch(
            "consolidate_memory.propose", side_effect=propose
        ) as model:
            ns.tick(self.home, host, folder)
            ns.tick(self.home, host, folder)
            model.assert_called_once()
        self.assertEqual(ns.rev("HEAD"), ns.rev("origin/main"))
        os.chdir(self.home / "other")
        self.sync()
        self.assertEqual((shared / "knowledge.md").read_text(), f"- Original lesson.\n- {lesson}\n")
        queue, = Path("docs/pi-review").glob("*.md")
        text = queue.read_text()
        self.assertIn("Check version scope.", text)
        self.assertNotIn("conflicting observation", text)
        self.assertFalse(list(Path(".").rglob("proposal-*.json")))
        queue.write_text(text.replace("[ ]", "[x]"))
        self.sync()
        self.assertIn(b"[x]", ns.git("show", f"origin/main:{queue}"))

    def test_failed_publication_retries_without_another_proposal(self):
        folder = self.home / "scheduler"
        folder.mkdir()
        now = datetime(2026, 1, 2, 3, 1)
        status = folder / "status.json"
        status.write_text(json.dumps({"slot": ns.due(now, [8, 20])}))
        with patch.object(ns, "datetime") as clock, patch(
            "consolidate_memory.main", return_value=True
        ) as model, patch.object(ns, "sync", side_effect=[None, RuntimeError("offline"), None]) as sync:
            clock.now.return_value = now
            with self.assertRaisesRegex(RuntimeError, "offline"):
                ns.tick(self.home, ns.FEDORA, folder)
            ns.tick(self.home, ns.FEDORA, folder)
            model.assert_called_once()
            self.assertEqual(sync.call_count, 3)
            self.assertIsNone(json.loads(status.read_text())["error"])

    def test_doctor_uses_last_success_and_allows_one_poll(self):
        state = {"last_sync": "2026-01-01T20:05:00", "last_fast_sync": "2026-01-02T08:05:00"}
        for minute in (14, 16):
            now = datetime(2026, 1, 2, 8, minute)
            result = workspace_health.schedule(state, "work-mac", now)
            self.assertEqual(result["last_sync"]["recent"], minute == 14)
            self.assertEqual(result["last_fast_sync"]["recent"], minute == 14)
            self.assertEqual(result["next"], "Today 20:00")
            self.assertEqual(result["last_sync"]["time"], "Yesterday 20:05:00")
            self.assertEqual(result["last_fast_sync"]["time"], "Today 08:05:00")
            self.assertEqual(result["last_sync"]["schedule"], "08:00, 20:00")
            self.assertNotIn("last_consolidation", result)
        late = workspace_health.schedule({}, ns.FEDORA, datetime(2026, 1, 2, 21))
        self.assertEqual(late["next"], "Tomorrow 03:00")
        self.assertEqual(late["last_sync"]["schedule"], "03:00, 08:00, 20:00")
        self.assertEqual(late["last_consolidation"]["schedule"], "Daily at 03:00")
        state["last_fast_sync"] = "2026-01-02T08:15:00"
        result = workspace_health.schedule(state, "work-mac", now)
        self.assertTrue(result["last_fast_sync"]["recent"])
        self.assertFalse(result["last_sync"]["recent"])
        now = datetime(2026, 1, 2, 4)
        self.assertTrue(workspace_health.schedule(state, "work-fs", now)["last_sync"]["recent"])
        self.assertFalse(workspace_health.schedule(state, ns.FEDORA, now)["last_sync"]["recent"])

    def test_single_writer(self):
        self.doc = Path("scratch/work-fs.md")
        for root in [self.home / "notes", self.home / "other"]:
            p = root / self.doc
            p.parent.mkdir()
            p.write_text(root.name)
        for args in [
            ("add", "."),
            ("commit", "-m", "other"),
            ("push", "origin", "main"),
        ]:
            ns.git("-C", "../other", *args)
        with self.assertRaisesRegex(RuntimeError, "Multiple writers"):
            self.sync()
        self.assertEqual(self.doc.read_text(), "notes")
        self.assertFalse(ns.git("ls-files", "-u"))

    def test_offline_and_retry(self):
        self.doc.write_text("local")
        (self.home / "origin").rename(self.home / "offline")
        with self.assertRaises(RuntimeError):
            self.sync()
        self.assertFalse(ns.git("diff", "--cached"))
        (self.home / "offline").rename(self.home / "origin")
        self.sync()
        self.assertEqual(ns.git("show", "origin/main:" + str(self.doc)), b"local")

    def test_protect_index(self):
        self.doc.write_text("password=synthetic-test")
        with self.assertRaises(RuntimeError):
            self.sync()
        self.assertFalse(ns.git("diff", "--cached"))
        ns.git("add", str(self.doc))
        staged = ns.git("write-tree")
        with self.assertRaises(RuntimeError):
            self.sync()
        self.assertEqual(staged, ns.git("write-tree"))


if __name__ == "__main__":
    unittest.main()
