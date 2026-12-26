"""Exercise first login and repeat installs without accounts, services or network access."""

import os
import pty
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
URL = "https://github.com/yiminllin/notes.git"


class Bootstrap(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        target = ROOT / "dotfiles-cli/target"
        subprocess.run(
            ["cargo", "build", "--offline", "--locked", "--target-dir", target],
            cwd=ROOT / "dotfiles-cli",
            check=True,
        )
        cls.install = (target / "debug/dotfiles", "install", "notes")

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name)
        self.notes = self.home / "notes"
        (self.home / "dotfiles").symlink_to(ROOT)
        self.env = dict(
            HOME=tmp.name,
            DOTFILES_HOST="home-mac" if sys.platform == "darwin" else "work-fs",
            PATH=f'{tmp.name}:{os.environ["PATH"]}',
            GIT_CONFIG_NOSYSTEM="1",
            GIT_ALLOW_PROTOCOL="file",
            REAL_GIT=shutil.which("git"),
            URL=URL,
            EMAIL="test@example.invalid",
        )
        master, self.terminal = pty.openpty()
        self.addCleanup(os.close, master)
        self.addCleanup(os.close, self.terminal)
        for tool in ("tmux", "launchctl", "systemctl", "loginctl"):
            self.stub(
                tool,
                'echo "${0##*/} $*" >> "$HOME/calls"\n'
                "case $1 in print) exit 1;; show-user) echo no;; esac",
            )
        self.stub(
            "gh",
            """
if [[ -z ${GH_CONFIG_DIR:-} ]]; then
    echo work
elif [[ $1 == api ]]; then
    [[ -f $HOME/signed-in ]] && echo yiminllin
else
    [[ $1 == auth && $2 == login && $GH_CONFIG_DIR == "$HOME/.config/gh-notes" ]]
    touch "$HOME/signed-in"
fi""",
        )
        self.stub(
            "git",
            """
case " $* " in
    *" clone "*|*" fetch "*) set -- -c "url.$HOME/seed.insteadOf=$URL" "$@" ;;
esac
exec "$REAL_GIT" "$@"
""",
        )
        self.stub(
            "pi",
            """
[[ $1 == auth ]]
if [[ $2 == login ]]; then
    [[ $* == 'auth login openai-codex --no-browser' && ! -f $HOME/pi-ready ]]
    touch "$HOME/pi-ready"
else
    [[ $* == 'auth check --provider openai-codex --no-refresh --json' ]] || exit 2
    [[ ! -f $HOME/pi-ready ]] || exit 0
    printf '{"reason":"%s"}' "${REASON:-credentials_not_configured}"
    exit "${CHECK_CODE:-1}"
fi""",
        )

    def stub(self, name, body):
        path = self.home / name
        path.write_text("#!/bin/bash\nset -eu\n" + body + "\n")
        path.chmod(0o700)

    def run_setup(self, *args, terminal=True):
        return subprocess.call(
            args,
            cwd=ROOT,
            env=self.env,
            timeout=10,
            stdin=self.terminal if terminal else subprocess.DEVNULL,
            stdout=self.terminal,
            stderr=subprocess.DEVNULL,
        )

    def test_private_clone_and_update(self):
        # SETUP: A work account is active and only the local seed can be cloned.
        seed = self.home / "seed"
        seed.mkdir()

        def git(*args):
            subprocess.run(
                ["git", *args], cwd=seed, env=self.env, check=True, capture_output=True
            )

        git("init", "-b", "main")
        git("config", "user.name", "Test")
        doc = seed / "doc.md"
        doc.write_text("first")
        git("add", ".")
        git("commit", "-m", "seed")
        setup = self.install
        # TEST: Bootstrap first without a terminal, then with interactive login.
        self.assertNotEqual(self.run_setup(*setup, terminal=False), 0)
        self.assertFalse(self.notes.exists())
        self.assertEqual(self.run_setup(*setup), 0)
        # VERIFY: Only the private clone uses the personal GitHub config.
        self.assertIn("gh-notes", (self.notes / ".git/config").read_text())
        marker = self.home / ".config/dotfiles/notes-sync"
        self.assertEqual(marker.read_text().strip(), self.env["DOTFILES_HOST"])
        scheduler = (
            "launchctl bootstrap" if sys.platform == "darwin" else "tmux run-shell"
        )
        self.assertIn(scheduler, (self.home / "calls").read_text())
        # TEST: Reinstall after an upstream change, then with local edits.
        doc.write_text("second")
        git("commit", "-am", "new")
        self.assertEqual(self.run_setup(*setup, terminal=False), 0)
        self.assertEqual((self.notes / "doc.md").read_text(), "second")
        (self.notes / "doc.md").write_text("local")
        self.assertEqual(self.run_setup(*setup), 0)
        # VERIFY: Dirty files survive bootstrap.
        self.assertEqual((self.notes / "doc.md").read_text(), "local")

    def test_protect_existing_directory(self):
        # SETUP: An existing non-repository directory belongs to the user.
        self.notes.mkdir()
        # TEST: Refuse the checkout.
        self.assertNotEqual(self.run_setup(*self.install), 0)
        # VERIFY: No login was attempted.
        self.assertFalse((self.home / "signed-in").exists())

    def test_pi_login(self):
        # SETUP: Pi starts without a login.
        setup = ("bash", "scripts/setup_pi_login.sh")
        marker = self.home / "pi-ready"
        # TEST: Defer headless sign-in and never replace invalid credentials.
        self.assertEqual(self.run_setup(*setup, terminal=False), 0)
        self.assertFalse(marker.exists())
        self.env["CHECK_CODE"] = "2"
        self.assertNotEqual(self.run_setup(*setup), 0)
        self.assertFalse(marker.exists())
        self.env["CHECK_CODE"] = "1"
        self.env["REASON"] = "provider_not_found"
        self.assertNotEqual(self.run_setup(*setup), 0)
        self.assertFalse(marker.exists())
        del self.env["REASON"]
        self.assertEqual(self.run_setup(*setup), 0)
        repeat = self.run_setup(*setup)
        # VERIFY: Sign in once. The stub rejects a second login.
        self.assertTrue(marker.exists())
        self.assertEqual(repeat, 0)


if __name__ == "__main__":
    unittest.main()
