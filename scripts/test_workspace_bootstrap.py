"""Exercise first login and repeat installs without accounts, services or network access."""

import os
import pty
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
URL = "https://github.com/yiminllin/notes.git"


class Bootstrap(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        target = ROOT / "tools/dotfiles-cli/target"
        subprocess.run(
            ["cargo", "build", "--offline", "--locked", "--target-dir", target],
            cwd=ROOT / "tools/dotfiles-cli",
            check=True,
        )
        cls.install = (target / "debug/dotfiles", "install", "notes")

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name)
        self.notes = self.home / "notes"
        self.repo = self.home / "dotfiles"
        self.repo.mkdir()
        for name in ("tools", "scripts", "setup.toml"):
            (self.repo / name).symlink_to(ROOT / name)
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
        self.git(self.repo, "init", "-b", "main")
        self.git(self.repo, "remote", "add", "origin", "git@github.com:yiminllin/dotfiles.git")
        master, self.terminal = pty.openpty()
        self.addCleanup(os.close, master)
        self.addCleanup(os.close, self.terminal)
        for tool in ("tmux", "launchctl", "systemctl", "loginctl"):
            self.stub(
                tool,
                'echo "${0##*/} $*" >> "$HOME/calls"\n'
                "case $1 in print) exit 1;; show-user) echo no;; esac",
            )
        self.stub("curl", '[[ -z ${OFFLINE:-} ]]')
        self.stub(
            "gh",
            """
[[ -z ${GH_TOKEN:-}${GITHUB_TOKEN:-}${GH_HOST:-} ]] || exit 2
case "$1 $2" in
    "api user")
        if [[ -z ${GH_CONFIG_DIR:-} ]]; then echo "${DEFAULT_USER:-work}"
        elif [[ $GH_CONFIG_DIR == "$HOME/.config/gh-personal" && -f $HOME/signed-in ]]; then
            echo "${PERSONAL_USER:-yiminllin}"
        elif [[ $GH_CONFIG_DIR == "$HOME/.config/gh-notes" && -f $HOME/legacy ]]; then
            echo yiminllin
        else exit 1; fi ;;
    "api repos/yiminllin/"*) echo "${ACCESS:-true}" ;;
    "auth git-credential")
        [[ $GH_CONFIG_DIR == "$HOME/.config/gh-personal" && $3 == get ]] || exit 2
        echo username=yiminllin
        echo password=fixture-only ;;
    "auth login")
        [[ $GH_CONFIG_DIR == "$HOME/.config/gh-personal" && ! -f $HOME/signed-in ]] || exit 2
        [[ $GIT_CONFIG_GLOBAL == "$GH_CONFIG_DIR/gitconfig" ]] || exit 2
        echo private-login-code
        touch "$HOME/signed-in" ;;
    *) exit 2 ;;
esac""",
        )
        self.stub(
            "git",
            """
case " $* " in
    *" fetch "*|*" ls-remote "*)
        if [[ $("$REAL_GIT" remote get-url origin) == git@* ]]; then
            echo "${SSH_FAILURE:-ERROR: Repository not found.}" >&2; exit 128
        fi ;;
esac
case " $* " in
    *" clone "*|*" fetch "*|*" ls-remote "*|*" push "*) set -- -c "url.$HOME/seed.insteadOf=$URL" "$@" ;;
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

    def git(self, repo, *args):
        return subprocess.check_output(
            [self.env["REAL_GIT"], *args], cwd=repo, env=self.env, text=True
        ).strip()

    def stub(self, name, body):
        path = self.home / name
        path.write_text("#!/bin/bash\nset -eu\n" + body + "\n")
        path.chmod(0o700)

    def run_setup(self, *args, terminal=True):
        return subprocess.call(
            args,
            cwd=self.repo if args[0] == self.install[0] else ROOT,
            env=self.env,
            timeout=10,
            stdin=self.terminal if terminal else subprocess.DEVNULL,
            stdout=self.terminal,
            stderr=subprocess.DEVNULL,
        )

    def seed(self):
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
        return doc, git

    def test_private_clone_and_update(self):
        doc, git = self.seed()
        setup = self.install
        # TEST: Bootstrap first without a terminal, then with interactive login.
        self.assertNotEqual(self.run_setup(*setup, terminal=False), 0)
        self.assertFalse(self.notes.exists())
        self.assertEqual(self.run_setup(*setup), 0)
        self.assertIn("gh-personal", (self.notes / ".git/config").read_text())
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

    def existing_notes(self):
        self.seed()
        self.git(self.home, "clone", "-q", str(self.home / "seed"), "notes")
        self.git(self.notes, "remote", "set-url", "origin", "git@github.com:yiminllin/notes.git")

    def test_manual_notes_sync(self):
        self.existing_notes()
        self.git(self.notes, "remote", "set-url", "origin", URL)
        self.git(self.notes, "config", "user.name", "Test")
        self.git(self.home / "seed", "config", "receive.denyCurrentBranch", "updateInstead")
        cmd = [self.install[0], "sync", "notes"]
        self.assertNotEqual(self.run_setup(*cmd, terminal=False), 0)
        self.assertEqual(self.run_setup(*self.install, terminal=False), 0)
        self.assertEqual(self.run_setup(*cmd, terminal=False), 0)
        doc = self.notes / "docs/manual.md"
        doc.parent.mkdir()
        doc.write_text("full sync")
        self.assertEqual(self.run_setup(*cmd, terminal=False), 0)
        self.assertEqual((self.home / "seed/docs/manual.md").read_text(), "full sync")
        self.git(self.notes, "remote", "set-url", "origin", "git@github.com:other/notes.git")
        self.assertNotEqual(self.run_setup(*cmd, terminal=False), 0)

    def test_work_ssh_fallback(self):
        self.existing_notes()
        self.git(self.notes, "remote", "set-url", "--push", "origin", "git@github.com:yiminllin/notes.git")
        self.env.update(GH_TOKEN="work-only", GITHUB_TOKEN="work-only", GH_HOST="work", GIT_TERMINAL_PROMPT="0")
        self.assertEqual(self.run_setup(*self.install), 0)
        self.assertTrue((self.home / "signed-in").exists())
        self.assertFalse((self.home / ".gitconfig").exists())
        for repo in (self.notes, self.repo):
            url = URL.replace("notes", repo.name)
            self.assertEqual(self.git(repo, "remote", "get-url", "origin"), url)
            self.assertEqual(self.git(repo, "remote", "get-url", "--push", "origin"), url)
            result = subprocess.run(
                [self.env["REAL_GIT"], "credential", "fill"], cwd=repo, env=self.env,
                input=f"url={url}\n\n", text=True, capture_output=True, check=True,
            )
            self.assertIn("password=fixture-only", result.stdout)
            config = (repo / ".git/config").read_text()
            self.assertIn("gh-personal", config)
            self.assertNotIn("work-only", config)
        for log in (self.home / ".local/state/dotfiles").glob("*.log"):
            self.assertNotIn("private-login-code", log.read_text())
            self.assertNotIn("work-only", log.read_text())
        self.assertEqual(self.run_setup(*self.install, terminal=False), 0)

    def test_reuse_personal_access(self):
        self.existing_notes()
        (self.home / "legacy").touch()
        self.assertEqual(self.run_setup(*self.install, terminal=False), 0)
        self.assertIn("gh-notes", (self.notes / ".git/config").read_text())
        self.assertFalse((self.home / "signed-in").exists())

    def test_personal_default_and_unrelated_dotfiles(self):
        self.existing_notes()
        self.env["DEFAULT_USER"] = "yiminllin"
        self.git(self.repo, "remote", "set-url", "origin", "git@github.com:other/dotfiles.git")
        original = (self.repo / ".git/config").read_bytes()
        self.assertEqual(self.run_setup(*self.install, terminal=False), 0)
        self.assertEqual((self.repo / ".git/config").read_bytes(), original)
        self.assertFalse((self.home / "signed-in").exists())

    def test_no_login_on_network_failure(self):
        self.existing_notes()
        self.env["SSH_FAILURE"] = "Could not resolve hostname github.com"
        self.assertNotEqual(self.run_setup(*self.install), 0)
        self.assertFalse((self.home / "signed-in").exists())
        del self.env["SSH_FAILURE"]
        self.env["OFFLINE"] = "1"
        self.assertNotEqual(self.run_setup(*self.install), 0)
        self.assertFalse((self.home / "signed-in").exists())

    def test_reject_wrong_account_or_missing_access(self):
        self.existing_notes()
        self.env["PERSONAL_USER"] = "work"
        before = [(repo / ".git/config").read_bytes() for repo in (self.repo, self.notes)]
        self.assertNotEqual(self.run_setup(*self.install), 0)
        self.env.update(PERSONAL_USER="yiminllin", ACCESS="false")
        self.assertNotEqual(self.run_setup(*self.install), 0)
        self.assertEqual(before, [(repo / ".git/config").read_bytes() for repo in (self.repo, self.notes)])

    def test_protect_existing_directory(self):
        # SETUP: An existing non-repository directory belongs to the user.
        self.notes.mkdir()
        # TEST: Refuse the checkout.
        self.assertNotEqual(self.run_setup(*self.install), 0)
        # VERIFY: No login was attempted.
        self.assertFalse((self.home / "signed-in").exists())

    @unittest.skipUnless(shutil.which("stow"), "requires GNU Stow")
    def test_restow_pi_import(self):
        self.existing_notes()
        self.git(self.notes, "remote", "set-url", "origin", URL)
        package = self.repo / "stow/full/pi"
        (package / ".pi/agent").mkdir(parents=True)
        shutil.copy(ROOT / "stow/full/pi/.stow-local-ignore", package)
        (package / ".pi/agent/APPEND_SYSTEM.md").touch()
        host = self.env["DOTFILES_HOST"]
        relative = Path("pi-memory/hosts") / host / "projects/demo/MEMORY.md"
        source = self.home / ".pi/agent/projects-memory"
        (source / "demo").mkdir(parents=True)
        (source / "demo/MEMORY.md").write_text("local")
        (self.notes / "doc.md").write_text("unrelated edit")
        seed = self.home / "seed"
        (seed / relative).parent.mkdir(parents=True)
        (seed / relative).write_text("remote")
        self.git(seed, "add", ".")
        self.git(seed, "commit", "-qm", "remote project")
        restow = (self.install[0], "restow", "pi")
        self.stub("pgrep", "exit 1")

        # Refresh before copying. A remote collision must leave both versions intact.
        self.assertNotEqual(self.run_setup(*restow, terminal=False), 0)
        self.assertFalse(source.is_symlink())
        self.assertEqual((source / "demo/MEMORY.md").read_text(), "local")
        self.assertEqual((self.notes / relative).read_text(), "remote")
        (source / "demo").rename(source / "other")
        self.assertEqual(self.run_setup(*restow, terminal=False), 0)
        self.assertEqual(source.resolve(), (self.notes / relative).parents[1].resolve())
        self.assertEqual((source / "other/MEMORY.md").read_text(), "local")
        self.assertEqual((self.notes / "doc.md").read_text(), "unrelated edit")
        self.assertTrue((source.parent / "hermes-memory-config.json").is_symlink())

        # Once linked, restow works offline and never enables sync or starts login.
        self.git(self.notes, "remote", "set-url", "origin", "git@github.com:yiminllin/notes.git")
        self.assertEqual(self.run_setup(*restow, terminal=False), 0)
        self.assertFalse((self.home / ".config/dotfiles/notes-sync").exists())
        self.assertFalse((self.home / "signed-in").exists())

    def check_restow_layout(self, profile):
        shutil.copytree(ROOT / "stow", self.repo / "stow")
        packages = tomllib.loads((self.repo / "setup.toml").read_text())["stow"][profile]
        (self.home / ".config").mkdir()
        keep = self.home / ".config/custom-file"
        keep.write_text("keep")
        for name in packages:
            if name != "tmux":
                flags = ["--no-folding"] if name in {"fish", "pi"} else []
                subprocess.run(
                    ["stow", *flags, "-d", self.repo / "stow" / profile, "-t", self.home, name],
                    check=True,
                )
        for _ in range(2):
            self.assertEqual(self.run_setup(self.install[0], "restow", terminal=False), 0)
            self.assertEqual((self.home / ".tmux.conf").resolve(), self.repo / "stow" / profile / "tmux/.tmux.conf")
            self.assertEqual((self.home / ".config/paper/fish.fish").resolve(), self.repo / "stow/shared/paper/.config/paper/fish.fish")
            self.assertEqual(keep.read_text(), "keep")

    @unittest.skipUnless(shutil.which("stow"), "requires GNU Stow")
    def test_restow_full_layout(self):
        self.existing_notes()
        self.stub("pgrep", "exit 1")
        self.check_restow_layout("full")

    @unittest.skipUnless(shutil.which("stow"), "requires GNU Stow")
    def test_restow_minimal_layout(self):
        self.check_restow_layout("minimal")

    def test_sync_restarts_once_and_skips_unchanged_cli(self):
        # Minimal sync needs only the CLI. Simulate an install using the test binary.
        self.env["TEST_CLI"] = str(self.install[0])
        for package, file in (
            ("stow/minimal/nvim", ".config/nvim/init.lua"),
            ("stow/minimal/nvim", ".config/nvim/nvim-pack-lock.json"),
            ("stow/minimal/fish", ".config/fish/config.fish"),
            ("stow/minimal/tmux", ".tmux.conf"),
            ("stow/shared/paper", ".config/paper/fish.fish"),
        ):
            source = self.repo / package / file
            source.parent.mkdir(exist_ok=True, parents=True)
            source.write_text('{"plugins":{}}')
            target = self.home / file
            target.parent.mkdir(exist_ok=True, parents=True)
            target.symlink_to(source)
        for file in ("icons.rs", ".config/paper/icons.json", ".config/paper/colors.json"):
            (self.repo / "stow/shared/paper" / file).touch()
        for tool in ("stow", "nvim", "fish", "fzf", "rg"):
            self.stub(tool, "exit 0")
        self.stub("git", 'case $1 in pull) echo pull >> "$HOME/events";; rev-list) echo 0;; esac')
        self.stub("rustup", """
case $4 in
    metadata) echo '{"packages":[{"targets":[{"kind":["bin"],"name":"dotfiles"}]}]}' ;;
    install)
        echo install >> "$HOME/events"
        mkdir -p "$HOME/.local/bin"
        cp "$TEST_CLI" "$HOME/.local/bin/dotfiles" ;;
    *) exit 1 ;;
esac""")
        def sync(expected):
            events = self.home / "events"
            events.write_text("")
            self.assertEqual(self.run_setup(self.install[0], "sync", terminal=False), 0)
            self.assertEqual(events.read_text().splitlines(), expected)

        sync(["pull", "install"])
        sync(["pull"])
        (self.repo / "stow/shared/paper/icons.rs").write_text("// changed")
        sync(["pull", "install"])
        (self.home / ".local/bin/dotfiles").unlink()
        sync(["pull", "install"])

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
