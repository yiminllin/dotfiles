"""Exercise Pi storage setup and cutover without loading Pi or using real notes."""

import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import setup_pi_memory as setup
import setup_pi_settings as settings
import workspace_health


class MemorySetupTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name).resolve()
        self.agent = self.home / ".pi/agent"
        self.agent.mkdir(parents=True)
        env = patch.dict(os.environ, PI_CODING_AGENT_DIR=str(self.agent))
        env.start()
        self.addCleanup(env.stop)
        windows = patch.object(settings, "model_windows", return_value=None)
        self.model_windows = windows.start()
        self.addCleanup(windows.stop)
        self.root = self.home / "notes/pi-memory"
        self.store = self.root / "hosts/work-fs"
        self.state = self.home / ".local/state/pi-memory/hosts/work-fs"

    def legacy(self):
        for name in (
            "MEMORY.md",
            "USER.md",
            "failures.md",
            "skills/a/SKILL.md",
            "projects/demo/MEMORY.md",
            "projects/demo/skills/b/SKILL.md",
            "sessions.db",
        ):
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(name)
        (self.agent / setup.CONFIG).symlink_to(setup.TEMPLATE)
        (self.agent / "projects-memory").symlink_to(self.root / "projects")

    def test_detach_pi_settings_and_preserve_local_changes(self):
        defaults = self.home / "defaults.json"
        local = self.agent / "settings.json"
        defaults.write_text(json.dumps({"theme": "paper", "model": "one", "deviceId": "local"}))
        local.symlink_to(defaults)
        with patch.object(settings, "DEFAULTS", defaults):
            settings.setup_settings(self.agent)
            self.assertFalse(local.is_symlink())
            self.assertEqual(local.stat().st_mode & 0o777, 0o600)
            data = json.loads(local.read_text())
            self.assertEqual(data["deviceId"], "local")
            data.update(theme="custom", extensionChangelogVersions={"example": "2"})
            local.write_text(json.dumps(data))
            defaults.write_text(json.dumps({"theme": "new", "model": "two"}))
            settings.setup_settings(self.agent)
            self.assertEqual(json.loads(local.read_text()), dict(data, model="two"))
            self.assertFalse(settings.RUNTIME.intersection(json.loads(defaults.read_text())))
            local.unlink()
            local.symlink_to(self.home / "unrelated")
            with self.assertRaisesRegex(SystemExit, "Unexpected Pi settings link"):
                settings.setup_settings(self.agent)

    def test_regenerate_compaction_when_catalog_changes(self):
        # SETUP: Install one generated reserve before the model catalog grows.
        defaults = self.home / "defaults.json"
        defaults.write_text('{"compaction": {"reserveTokens": 16384, "triggerPercent": 60}}')
        with patch.object(settings, "DEFAULTS", defaults):
            self.model_windows.return_value = {"test/first": 100001}
            settings.setup_settings(self.agent)

            # TEST: Refresh the catalog, then run setup without Pi available.
            self.model_windows.return_value = {"test/first": 200000, "test/new": 500000}
            updated = settings.setup_settings(self.agent)
            self.model_windows.return_value = None
            without_pi = settings.setup_settings(self.agent)

            # VERIFY: Pi gets native reserves and keeps them when the catalog is unavailable.
            self.assertEqual(updated["compaction"], {"reserveTokens": 16384, "modelOverrides": {
                "test/first": {"reserveTokens": 80000}, "test/new": {"reserveTokens": 200000},
            }})
            self.assertEqual(without_pi, updated)

    def test_refuse_agent_inside_checkout(self):
        with self.assertRaisesRegex(SystemExit, "Refusing to write"):
            settings.setup_settings(settings.DEFAULTS.parent)

    def test_repair_misplaced_hermes_link(self):
        paths = setup.Paths(self.home, "work-mac")
        setup.setup(self.home, "work-mac")
        paths.config.unlink()
        template = self.home / "dotfiles" / setup.CONFIG
        template.parent.mkdir()
        template.symlink_to(paths.generated)
        original = setup.TEMPLATE.read_bytes()
        generated = paths.generated.read_bytes()
        with patch.object(setup, "TEMPLATE", template), patch.object(setup, "REPO", template.parent), \
                patch.object(setup.subprocess, "check_output", return_value=original):
            paths.generated.write_text("{}")
            with self.assertRaisesRegex(SystemExit, "Unexpected Hermes template link"):
                setup.setup(self.home, "work-mac")
            self.assertTrue(template.is_symlink())
            self.assertEqual(paths.generated.read_text(), "{}")
            paths.generated.write_bytes(generated)
            setup.setup(self.home, "work-mac")
            self.assertEqual(paths.config.readlink(), paths.generated)
            self.assertFalse(template.is_symlink())
            self.assertEqual(template.read_bytes(), original)

    def test_fresh_and_restow(self):
        setup.setup(self.home, "work-fs")
        setup.setup(self.home, "work-fs")
        self.assertEqual(
            json.loads((self.agent / setup.CONFIG).read_text())["memoryDir"], str(self.store)
        )
        self.assertEqual((self.store / "sessions.db").resolve(), self.state / "sessions.db")
        self.assertEqual((self.store / "skills").resolve(), self.root / "skills")
        with self.assertRaises(SystemExit):
            setup.setup(self.home, "home-fedora")

    def test_doctor_checks_memory_without_repairing_it(self):
        setup.setup(self.home, "work-fs")
        paths = setup.Paths(self.home, "work-fs")
        shared = self.root / "shared"
        shared.mkdir()
        for name in ("knowledge.md", "preferences.md"):
            (shared / name).touch()
        self.assertFalse(any(workspace_health.memory(paths).values()))
        paths.projects.unlink()
        database = self.store / "sessions.db"
        database.unlink()
        database.touch()
        errors = workspace_health.memory(paths)
        self.assertTrue(errors["Session database"])
        self.assertTrue(errors["Project memory"])
        self.assertFalse(paths.projects.is_symlink())
        self.assertFalse(database.is_symlink())

    def test_adopt_template_copy(self):
        # SETUP: Even a trailing newline makes the config a local edit.
        config = self.agent / setup.CONFIG
        template = setup.TEMPLATE.read_bytes()
        config.write_bytes(template + b"\n")
        # TEST: Protect local changes, then retry with an exact copy.
        with self.assertRaisesRegex(SystemExit, "Refusing to replace"):
            setup.setup(self.home, "home-fedora")
        self.assertEqual(config.read_bytes(), template + b"\n")

        config.write_bytes(template)
        setup.setup(self.home, "home-fedora")
        setup.setup(self.home, "home-fedora")
        # VERIFY: Reinstall keeps the host link and a single original backup.
        state = self.state.parent / "home-fedora"
        self.assertEqual(config.readlink(), state / setup.CONFIG)
        backups = list(state.glob(f"backup-*/{setup.CONFIG}"))
        self.assertEqual([p.read_bytes() for p in backups], [template])

    @patch.object(setup, "check_pi_closed")
    def test_import_local_projects(self, closed):
        source = self.agent / "projects-memory"
        target = self.root / "hosts/work-mac/projects"
        config = self.agent / setup.CONFIG
        config.write_bytes(setup.TEMPLATE.read_bytes())
        for path in (source / "demo/MEMORY.md", source / "demo/skills/test/SKILL.md",
                     target / "demo/MEMORY.md", target / "remote/MEMORY.md"):
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"original\r\n")
        locks = [".pi-hermes-locks.sqlite" + suffix for suffix in ("", "-wal", "-shm", "-journal")]
        for name in locks:
            (source / name).write_bytes(b"local lock")
        before = setup.fingerprint(source)
        with self.assertRaisesRegex(SystemExit, "Refusing to replace"):
            setup.setup(self.home, "work-mac")  # No import without a prepared destination.

        # Simulate an interruption after copying but before linking.
        closed.side_effect = [None, SystemExit("interrupted")]
        with self.assertRaisesRegex(SystemExit, "interrupted"):
            setup.setup(self.home, "work-mac", import_local=True)
        self.assertFalse(source.is_symlink())
        self.assertFalse(config.is_symlink())
        self.assertEqual(setup.fingerprint(source), before)
        closed.side_effect = None
        for _ in range(2):
            setup.setup(self.home, "work-mac", import_local=True)
        self.assertEqual(source.readlink(), target)
        self.assertEqual(json.loads(config.read_text())["memoryDir"], str(target.parent))
        backup, = self.agent.glob(".pi-memory-backup-*/projects-memory")
        self.assertEqual(setup.fingerprint(backup), before)
        for name in locks:
            self.assertEqual((backup / name).read_bytes(), b"local lock")
            self.assertFalse((target / name).exists())
        self.assertEqual((target / "remote/MEMORY.md").read_bytes(), b"original\r\n")
        self.assertEqual((target / "demo/skills/test/SKILL.md").read_bytes(), b"original\r\n")

    def test_unknown_database_is_not_a_lock(self):
        (self.agent / ".pi-hermes-locks.sqlite.backup").touch()
        with self.assertRaisesRegex(SystemExit, "Unexpected project file"):
            dict(setup.project_files(self.agent))

    def test_local_import_guards(self):
        source = self.agent / "projects-memory"
        target = self.store / "projects"
        for folder in (source / "new", source / "demo", target / "demo"):
            folder.mkdir(parents=True)
            (folder / "MEMORY.md").write_text(str(folder))
        before = setup.fingerprint(target)
        with patch.object(setup.subprocess, "run") as pgrep:
            pgrep.return_value.returncode = 0
            with self.assertRaisesRegex(SystemExit, "Close all Pi"):
                setup.setup(self.home, "work-fs", import_local=True)
            pgrep.return_value.returncode = 1
            with self.assertRaisesRegex(SystemExit, "Conflicting project"):
                setup.setup(self.home, "work-fs", import_local=True)
            self.assertEqual(setup.fingerprint(target), before)
            (source / "demo/MEMORY.md").write_text(str(target / "demo"))
            (target / "new").symlink_to(self.home)
            with self.assertRaisesRegex(SystemExit, "Unsafe project"):
                setup.setup(self.home, "work-fs", import_local=True)
        self.assertFalse(source.is_symlink())
        self.assertFalse((self.home / "MEMORY.md").exists())

    def test_busy_store(self):
        self.legacy()
        with (self.root / "sessions.db").open("rb"), self.assertRaisesRegex(SystemExit, "idle"):
            setup.setup(self.home, "work-fs", True)
        self.assertFalse(self.store.exists())
        self.assertEqual((self.agent / setup.CONFIG).resolve(), setup.TEMPLATE)

    def test_rollback_then_migrate(self):
        self.legacy()
        before = setup.fingerprint(self.root)
        replace = setup.replace_link

        def fail_config(link, target):
            if link.name == setup.CONFIG:
                raise OSError("simulated failure")
            replace(link, target)

        with patch.object(setup, "replace_link", fail_config), self.assertRaises(OSError):
            setup.setup(self.home, "work-fs", True)
        self.assertEqual(before, setup.fingerprint(self.root))
        self.assertEqual((self.root / "sessions.db").read_text(), "sessions.db")
        self.assertEqual((self.agent / "projects-memory").resolve(), self.root / "projects")
        setup.setup(self.home, "work-fs", True)
        setup.setup(self.home, "work-fs")
        self.assertEqual((self.state / "sessions.db").read_text(), "sessions.db")
        for path in before:
            self.assertEqual((self.store / path).read_text(), path)


if __name__ == "__main__":
    unittest.main()
