"""Exercise Pi storage setup and cutover without loading Pi or using real notes."""

import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import setup_pi_memory as setup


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
