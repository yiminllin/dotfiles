"""Offline launcher checks: python3 fish/.config/fish/tests/review_cli.py."""
import ast
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import time
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[4]
SOURCE = ROOT / "fish/.config/fish/functions/review.fish"
BASE, HEAD = "a" * 40, "b" * 40
STUB = '''#!/usr/bin/env python3
import json, os, shutil, sys
name = os.path.basename(sys.argv[0])
args = sys.argv[1:]
with open(os.environ["CALLS"], "a") as out:
    out.write(json.dumps([name, *args]) + "\\n")
if name == "git":
    if os.environ.get("REVIEW_REAL_GIT"):
        os.execv(os.environ["REVIEW_REAL_GIT"], ["git", *args])
    if args[:1] == ["-C"]: args = args[2:]
    if args == ["rev-parse", "--show-toplevel"]: print(os.environ["REVIEW_ROOT"])
    elif args[:2] == ["remote", "get-url"]: print("git@github.com:owner/repo.git")
    elif args == ["branch", "--show-current"]: print("feature/review")
    elif args[:1] == ["merge-base"]: print("a" * 40)
    elif args == ["rev-parse", "--verify", "HEAD"]: print(os.environ.get("REVIEW_CHECKOUT", "b" * 40))
    elif args == ["diff", "--quiet", "HEAD", "--"]: sys.exit(int(os.environ.get("REVIEW_DIRTY", "0")))
    elif args[:3] == ["diff", "--name-only", "-z"]:
        for path in json.loads(os.environ.get("REVIEW_CHANGED", "[]")):
            sys.stdout.buffer.write(os.fsencode(path) + b"\\0")
    elif args[:1] == ["rev-parse"]: print("b" * 40)
elif name == "gh":
    print(json.dumps(dict(number=42, title="Review", body="Author's claim", url="https://github.com/owner/repo/pull/42", baseRefName="main", headRefName="feature/review")))
elif name == "git-spice": sys.exit(1)
elif name == "tmux":
    if args[0] == "list-panes": print(os.environ.get("PANES", ""))
    elif args[0] == "show-option": print(os.environ.get("BOUNDARY", ""))
    elif args[0] == "split-window": print("%2")
    elif args[0] == "display-message":
        if args[-1] == "#{window_id}":
            pane = args[args.index("-t") + 1]
            print("@1" if os.environ.get("SAME_WINDOW") or pane != "%9" else "@2")
        elif args[-1] == "#{session_id}": print("$0")
        elif args[-1] == "#{window_zoomed_flag}:#{pane_active}": print(os.environ.get("ZOOM", "0:1"))
        else: print("%1")
    elif args[0] == "move-pane" and os.environ.get("MOVE_FAIL"): sys.exit(1)
elif name == "pi": sys.exit("Pi must not run synchronously")
elif name == "rust_analyzer_json":
    if os.environ.get("REVIEW_REAL_GIT"):
        print(os.environ["BUILD_WORKSPACE_DIRECTORY"])
    else:
        assert os.environ["BUILD_WORKSPACE_DIRECTORY"] == os.environ["REVIEW_ROOT"]
    sys.exit(int(os.environ.get("REVIEW_RUST_FAILURE", "0")))
elif name == "nvim" and os.environ.get("CHECK_CARGO"): print(shutil.which("cargo"))
elif name == "nvim" and os.environ.get("REVIEW_REAL_GIT"): print(os.getcwd())
'''


class ReviewCLI(unittest.TestCase):
    def setUp(self):
        # SETUP: Stub commands and artifacts are isolated from user sessions and data.
        self.temp = tempfile.TemporaryDirectory(dir=ROOT / ".pi")
        self.addCleanup(self.temp.cleanup)
        self.directory = Path(self.temp.name)
        bin_dir = self.directory / "bin"
        bin_dir.mkdir()
        for command in ("git", "gh", "git-spice", "tmux", "pi", "nvim", "rust_analyzer_json"):
            script = bin_dir / command
            script.write_text(STUB)
            script.chmod(0o755)
        self.calls = self.directory / "calls.jsonl"
        self.env = dict(os.environ, HOME=str(self.directory),
                        PATH=str(bin_dir) + os.pathsep + os.environ["PATH"],
                        REVIEW_ROOT=str(ROOT), CALLS=str(self.calls), TMUX="fixture", TMUX_PANE="%1")
        for key in ("TD_PI_SESSION_ID", "TD_PI_AGENT_NAME"):
            self.env.pop(key, None)

    def run_fish(self, command, *args, expected_exit=0, cwd=ROOT):
        # TEST: Exercise the real Fish function, not a reimplementation.
        result = subprocess.run(["fish", "-c", 'source "$argv[1]"; ' + command,
                                 "--", str(SOURCE), *args], cwd=cwd, env=self.env,
                                text=True, capture_output=True, timeout=10)
        self.assertEqual(result.returncode, expected_exit, result.stderr)
        return result

    def recorded(self):
        return [json.loads(line) for line in self.calls.read_text().splitlines()]

    def context(self):
        nvim = next(call for call in self.recorded() if call[0] == "nvim")
        match = re.search(r"set_active_guide_context\(vim.json.decode\('((?:\\.|[^'])*)'\)", nvim[1])
        return json.loads(ast.literal_eval("'" + match[1] + "'")), nvim

    def run_deferred_agent(self, nvim):
        match = re.search(r"vim.system\(vim.json.decode\('((?:\\.|[^'])*)'\)", nvim[2])
        args = json.loads(ast.literal_eval("'" + match[1] + "'"))
        subprocess.run(args, env=self.env, check=True, capture_output=True, timeout=10)
        return next(call[-1] for call in self.recorded() if call[:2] == ["tmux", "split-window"])

    def test_local_opens_before_agent_and_pins_boundary(self):
        self.run_fish("review")
        context, nvim = self.context()
        self.assertEqual(context["base_oid"], BASE)
        self.assertEqual(context["head_oid"], HEAD)
        self.assertEqual(context["diffview_rev_arg"], BASE + ".." + HEAD)
        self.assertEqual(context["assistant_name"], "review-feature/review")
        self.assertIn("table.insert(args, 1, '--imply-local=false')", nvim[1])
        self.assertIn("pattern='DiffviewViewPostLayout', once=true", nvim[1])
        self.assertLess(nvim[1].index("open_review_tui('scrollview')"), nvim[1].index("cmd='DiffviewOpen'"))
        self.assertIn("vim.system", nvim[2])
        self.assertIn(str(SOURCE), nvim[2])
        self.assertFalse(any(call[0] in ("pi", "tmux", "rust_analyzer_json") for call in self.recorded()))
        guide_dir = self.directory / "notes/projects/repo/branch-reviews/feature-review"
        bootstrap = (guide_dir / "assistant-bootstrap.md").read_text()
        self.assertIn(BASE + ".." + HEAD, bootstrap)
        self.assertNotIn("--imply-local", bootstrap)
        self.assertIn("Overview → Section → Hunk contract in references/output-templates.md", bootstrap)
        self.assertIn("Reuse the flow in each section with that section highlighted", bootstrap)
        self.assertIn("Read review-hunks.json and assign every exact hunk ID once", bootstrap)
        self.assertIn("explicitly authorizes creating and updating", bootstrap)
        self.assertIn(str(guide_dir / "guide.json.tmp"), bootstrap)
        self.assertIn("Do not ask for this permission again", bootstrap)
        self.assertNotIn("Stay within", bootstrap)

    def test_quick_pr_opens_pinned_diff_and_fresh_pi_without_guide(self):
        self.env.update(TD_PI_SESSION_ID="full-session", TD_PI_AGENT_NAME="full-review")
        self.run_fish("review --quick 42")
        context, nvim = self.context()
        self.assertEqual(context["diffview_rev_arg"], BASE + ".." + HEAD)
        self.assertIsNone(context["path"])
        self.assertIsNone(context["assistant_name"])
        self.assertNotIn("open_review_tui", nvim[1])

        launch = self.run_deferred_agent(nvim)
        tmux = [call for call in self.recorded() if call[0] == "tmux"]
        self.assertIn("--name 'quick_review:repo#42' --append-system-prompt", launch)
        self.assertIn(BASE + ".." + HEAD, launch)
        self.assertIn("Read-only GitHub queries for this PR", launch)
        self.assertIn("does not authorize source edits, GitHub writes, login", launch)
        self.assertNotIn("--review-dir", launch)
        self.assertNotIn("--session", launch)
        self.assertFalse(any(call[1] in ("send-keys", "list-panes") for call in tmux))
        self.assertFalse((self.directory / "notes").exists())

    def test_quick_local_review_uses_the_same_diff_as_full_review(self):
        self.run_fish("review --quick")
        quick_context, quick_nvim = self.context()
        self.assertIn("quick_review:repo/feature/review", quick_nvim[2])
        launch = self.run_deferred_agent(quick_nvim)
        self.assertIn("authorizes read-only inspection of the pinned Git range", launch)
        self.assertNotIn("Read-only GitHub queries", launch)
        self.calls.write_text("")
        self.run_fish("review")
        full_context, full_nvim = self.context()
        self.assertEqual(quick_context["diffview_rev_arg"], full_context["diffview_rev_arg"])
        self.assertEqual(quick_nvim[1].split("; local args = ")[1],
                         full_nvim[1].split("; local args = ")[1])

    def test_quick_review_requires_tmux(self):
        self.env.pop("TMUX", None)
        result = self.run_fish("review --quick 42", expected_exit=1)
        self.assertIn("--quick requires tmux and pi", result.stderr)
        self.assertFalse(self.calls.exists())

    def test_pr_uses_fetched_revision_not_checked_out_branch(self):
        self.run_fish("review 42")
        context, _ = self.context()
        self.assertEqual(context["pr_number"], 42)
        self.assertEqual(context["assistant_name"], "review-42")
        self.assertEqual(context["pr_body"], "Author's claim")
        self.assertTrue(any("+refs/pull/42/head:refs/remotes/origin/pr/42" in call for call in self.recorded()))

    def test_pr_reuses_or_creates_a_detached_worktree_and_keeps_the_pins(self):
        binary = shutil.which("git")
        self.env["REVIEW_REAL_GIT"] = binary
        origin = self.directory / "origin.git"
        root = self.directory / "repo"
        existing = self.directory / "existing checkout"
        root.mkdir()

        def git(*args, cwd=root):
            return subprocess.check_output([
                binary, "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
                "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null", *args,
            ], cwd=cwd, text=True, stderr=subprocess.DEVNULL, timeout=10).strip()

        git("init", "--bare", str(origin))
        git("init", "-b", "main")
        build = root / "sim"
        build.mkdir()
        (build / "BUILD.bazel").touch()
        (root / "tools/ide").mkdir(parents=True)
        (root / "tools/ide/rust_analyzer_json.py").touch()
        (build / "lib.rs").write_text("fn before() {}\n")
        git("add", ".")
        git("commit", "-m", "base")
        base = git("rev-parse", "HEAD")
        git("remote", "add", "origin", str(origin))
        git("push", "origin", "HEAD:refs/heads/main")
        git("worktree", "add", "-b", "feature", str(existing))
        changed = existing / "sim/lib.rs"
        changed.write_text("fn reviewed() {}\n")
        git("commit", "-am", "reviewed change", cwd=existing)
        head = git("rev-parse", "HEAD", cwd=existing)
        git("push", "origin", "HEAD:refs/pull/42/head", cwd=existing)

        opened = self.run_fish("review --no-agent 42", cwd=root)
        self.assertEqual(opened.stdout.splitlines()[-2:], [str(existing), str(existing)])
        self.assertEqual(self.context()[0]["repo"], str(existing))
        self.assertNotIn("creating detached worktree", opened.stderr)
        self.assertEqual(git("rev-parse", "HEAD"), base)

        dedicated = json.loads(self.run_fish("review --prepare-pr 42 --td-task task-one", cwd=existing).stdout)
        dedicated_path = Path(dedicated["worktree"])
        self.assertNotEqual(dedicated_path, existing)
        self.assertEqual(git("rev-parse", "HEAD", cwd=dedicated_path), head)
        self.assertEqual(git("branch", "--show-current", cwd=dedicated_path), "")
        self.assertEqual(json.loads(self.run_fish(
            "review --prepare-pr 42 --td-task task-one", cwd=dedicated_path,
        ).stdout), dedicated)
        other = json.loads(self.run_fish("review --prepare-pr 42 --td-task task-two", cwd=dedicated_path).stdout)
        self.assertNotEqual(other["worktree"], str(dedicated_path))
        git("worktree", "remove", dedicated["worktree"])
        git("worktree", "remove", other["worktree"])

        changed.write_text("fn unsaved_review_change() {}\n")
        prepared = self.run_fish("review --prepare-pr 42", cwd=root)
        plan = json.loads(prepared.stdout)
        created = Path(plan["worktree"])
        self.assertIn("creating detached worktree", prepared.stderr)
        self.assertTrue(created.is_relative_to(self.directory / ".pi/review-worktrees"))
        self.assertEqual((plan["base"], plan["head"]), (base, head))
        self.assertEqual(git("rev-parse", "HEAD", cwd=created), head)
        self.assertEqual(git("branch", "--show-current", cwd=created), "")
        admin = Path(git("rev-parse", "--absolute-git-dir", cwd=created))
        self.assertEqual((admin / "pi-review-head").read_text().strip(), head)
        self.assertEqual(changed.read_text(), "fn unsaved_review_change() {}\n")
        self.assertEqual(json.loads(self.run_fish("review --prepare-pr 42", cwd=root).stdout), plan)

        self.calls.write_text("")
        opened = self.run_fish('review --no-agent --prepared-pr "$argv[2]"', prepared.stdout.strip(), cwd=created)
        self.assertEqual(opened.stdout.splitlines()[-2:], [str(created), str(created)])
        self.assertEqual(self.context()[0]["head_oid"], head)
        self.assertTrue(any(call == ["rust_analyzer_json", "//sim:all"] for call in self.recorded()))
        self.assertFalse(any(call[0] == "gh" or "fetch" in call for call in self.recorded()))

        self.calls.write_text("")
        self.env.update(TD_PI_SESSION_ID="quick-session", TD_PI_AGENT_NAME="quick-review-42")
        self.run_fish('review --quick --prepared-pr "$argv[2]"', prepared.stdout.strip(), cwd=created)
        context, nvim = self.context()
        self.assertEqual(context["repo"], str(created))
        self.assertIsNone(context["path"])
        launch = self.run_deferred_agent(nvim)
        self.assertIn("--session-id 'quick-session'", launch)
        self.assertIn("--name 'quick-review-42' --append-system-prompt", launch)
        self.assertFalse(any(call[0] == "gh" or "fetch" in call for call in self.recorded()))

    def test_no_agent_needs_no_artifacts(self):
        self.run_fish("review --no-agent")
        context, nvim = self.context()
        self.assertIsNone(context["assistant_name"])
        self.assertNotIn("vim.system", nvim[2])
        self.assertFalse((self.directory / "notes").exists())

    def rust_fixture(self):
        root = self.directory / "workspace"
        crate = root / "sim/physics"
        (crate / "src").mkdir(parents=True)
        (root / "tools/ide").mkdir(parents=True)
        (root / "tools/ide/rust_analyzer_json.py").touch()
        (root / "MODULE.bazel").touch()
        (root / "BUILD.bazel").touch()
        (crate / "BUILD.bazel").touch()
        (crate / "src/lib.rs").touch()
        (crate / "src/config.rs").touch()
        self.env.update(REVIEW_ROOT=str(root), REVIEW_CHANGED=json.dumps(["sim/physics/src/config.rs"]))
        return root, crate

    def test_review_automatically_prepares_changed_rust_packages(self):
        root, _ = self.rust_fixture()
        (root / "sim/other").mkdir()
        (root / "sim/other/BUILD").touch()
        (root / "sim/other/lib.rs").touch()
        self.env["REVIEW_CHANGED"] = json.dumps(["sim/physics/src/config.rs", "sim/other/lib.rs"])
        for command in ("review", "review 42"):
            with self.subTest(command=command):
                self.calls.write_text("")
                self.run_fish(command)
                context, nvim = self.context()
                self.assertEqual((context["base_oid"], context["head_oid"]), (BASE, HEAD))
                calls = self.recorded()
                self.assertLess(
                    calls.index(["rust_analyzer_json", "//sim/other:all", "//sim/physics:all"]), calls.index(nvim)
                )

    def test_quick_review_only_prepares_rust_when_requested(self):
        self.rust_fixture()
        self.run_fish("review --quick")
        context, _ = self.context()
        self.assertEqual((context["base_oid"], context["head_oid"]), (BASE, HEAD))
        self.assertFalse(any(call[0] == "rust_analyzer_json" for call in self.recorded()))

        self.calls.write_text("")
        self.run_fish("review --quick --rust-target //sim/physics:all")
        _, nvim = self.context()
        calls = self.recorded()
        self.assertLess(calls.index(["rust_analyzer_json", "//sim/physics:all"]), calls.index(nvim))

    def test_review_reuses_covered_graph_until_build_metadata_changes(self):
        root, crate = self.rust_fixture()
        project = root / "rust-project.json"
        project.write_text(json.dumps({"crates": [{"root_module": str(crate / "src/lib.rs")}]}))
        # Use explicit mtimes so the test also works on filesystems with coarse timestamps.
        stamp = time.time()
        os.utime(project, (stamp + 1, stamp + 1))
        os.utime(crate / "src/config.rs", (stamp + 2, stamp + 2))
        self.run_fish("review")
        self.assertFalse(any(call[0] == "rust_analyzer_json" for call in self.recorded()))
        self.calls.write_text("")
        os.utime(crate / "BUILD.bazel", (stamp + 2, stamp + 2))
        self.run_fish("review")
        self.assertIn(["rust_analyzer_json", "//sim/physics:all"], self.recorded())

    def test_review_refreshes_graph_with_a_missing_crate_root(self):
        root, crate = self.rust_fixture()
        (root / "rust-project.json").write_text(json.dumps({"crates": [{
            "root_module": str(crate / "src/old_lib.rs"),
            "source": {"include_dirs": [str(crate)]},
        }]}))
        self.run_fish("review")
        self.assertIn(["rust_analyzer_json", "//sim/physics:all"], self.recorded())

    def test_review_opens_if_rust_preparation_is_not_possible(self):
        self.rust_fixture()
        for variable, value, generates in (
            ("REVIEW_CHECKOUT", BASE, False),
            ("REVIEW_DIRTY", "1", False),
            ("REVIEW_CHANGED", json.dumps(["README.md"]), False),
            ("REVIEW_RUST_FAILURE", "1", True),
        ):
            with self.subTest(variable=variable):
                self.calls.write_text("")
                previous = self.env.get(variable)
                self.env[variable] = value
                self.run_fish("review")
                if previous is None:
                    self.env.pop(variable)
                else:
                    self.env[variable] = previous
                calls = self.recorded()
                self.assertTrue(any(call[0] == "nvim" for call in calls))
                self.assertEqual(any(call[0] == "rust_analyzer_json" for call in calls), generates)

    def test_rust_target_refreshes_before_opening_the_same_pins(self):
        self.env["BUILD_WORKSPACE_DIRECTORY"] = "/wrong/worktree"
        self.run_fish("review --no-agent --rust-target //sim:example")
        context, nvim = self.context()
        self.assertEqual((context["base_oid"], context["head_oid"]), (BASE, HEAD))
        calls = self.recorded()
        self.assertLess(calls.index(["rust_analyzer_json", "//sim:example"]), calls.index(nvim))

    def test_rust_target_refuses_nonmatching_or_dirty_checkout(self):
        for variable, value in (("REVIEW_CHECKOUT", BASE), ("REVIEW_DIRTY", "1")):
            with self.subTest(variable=variable):
                self.env[variable] = value
                result = self.run_fish("review --rust-target //sim:example", expected_exit=1)
                self.env.pop(variable)
                self.assertIn("requires a clean checkout of the reviewed head", result.stderr)
                self.assertFalse(any(call[0] in ("rust_analyzer_json", "nvim") for call in self.recorded()))

    def test_rust_target_failure_does_not_open_review(self):
        self.env["REVIEW_RUST_FAILURE"] = "1"
        self.run_fish("review --rust-target //sim:example", expected_exit=1)
        self.assertIn(["rust_analyzer_json", "//sim:example"], self.recorded())
        self.assertFalse(any(call[0] == "nvim" for call in self.recorded()))

    def test_prefers_standard_cargo_only_for_bazel_wrapper(self):
        standard_cargo = self.directory / ".cargo/bin/cargo"
        original_path = self.env["PATH"]
        self.env["CHECK_CARGO"] = "1"
        for cargo_dir, use_standard in (("bazel/tools/bazel_env/bin", True), ("custom/bin", False)):
            with self.subTest(cargo_dir=cargo_dir):
                original_cargo = self.directory / cargo_dir / "cargo"
                for cargo in (original_cargo, standard_cargo):
                    cargo.parent.mkdir(parents=True, exist_ok=True)
                    cargo.write_text("#!/bin/sh\nexit 1\n")
                    cargo.chmod(0o755)
                self.env["PATH"] = str(original_cargo.parent) + os.pathsep + original_path
                result = self.run_fish("review --no-agent; command -s cargo")
                self.assertEqual(result.stdout.splitlines(), [
                    str(standard_cargo if use_standard else original_cargo),
                    str(original_cargo),
                ])

    def test_outside_tmux_opens_without_agent_or_generation(self):
        self.env.pop("TMUX", None)
        result = self.run_fish("review")
        context, nvim = self.context()
        self.assertIsNone(context["assistant_name"])
        self.assertNotIn("vim.system", nvim[2])
        self.assertIn("without the Pi agent", result.stderr)
        self.assertIn("open_review_tui('scrollview')", nvim[1])
        self.assertFalse((self.directory / "notes").exists())

    def test_td_review_preserves_session_identity_and_name(self):
        self.env.update(TD_PI_SESSION_ID="td-session", TD_PI_AGENT_NAME="camera")
        self.run_fish("review 42")
        context, _ = self.context()
        self.assertEqual(context["assistant_name"], "camera")
        self.calls.write_text("")
        self.env["PANES"] = f"%9|camera|{ROOT}|pi|exec pi|{ROOT}|another-session"
        self.run_fish('__review_start_pi $argv[2..-1]', str(ROOT), "camera",
                      "/fixture/bootstrap.md", BASE + ".." + HEAD, "0")
        calls = self.recorded()
        launch = next(call[-1] for call in calls if "split-window" in call)
        self.assertIn("--session-id 'td-session'", launch)
        self.assertIn(["tmux", "resize-pane", "-Z", "-t", "%1"], calls)
        self.calls.write_text("")
        self.env.update(PANES=f"%9|camera|{ROOT}|node|pi --session-id td-session|{ROOT}|td-session",
                        BOUNDARY=BASE + ".." + HEAD, SAME_WINDOW="1", ZOOM="1:1")
        self.run_fish('__review_start_pi $argv[2..-1]', str(ROOT), "camera",
                      "/fixture/bootstrap.md", BASE + ".." + HEAD, "0")
        self.assertFalse(any(call[1] in ("split-window", "resize-pane") for call in self.recorded()))

    def test_existing_agent_is_reused_and_refresh_is_explicit(self):
        # SETUP: The running agent already owns this pinned comparison.
        self.env["SAME_WINDOW"] = "1"
        self.env["PANES"] = "%9|review-42|" + str(ROOT) + "|pi|exec pi --name review-42"
        self.env["BOUNDARY"] = BASE + ".." + HEAD
        # TEST: Reconnect without requesting new guidance.
        self.run_fish('__review_start_pi $argv[2..-1]', str(ROOT), "review-42",
                      "/fixture/bootstrap.md", BASE + ".." + HEAD, "0")
        # VERIFY: Reconnect without restarting, moving or prompting Pi.
        self.assertFalse(any("split-window" in call for call in self.recorded()))
        self.assertIn(["tmux", "send-keys", "-t", "%9", "-l", "/review-service /fixture"], self.recorded())
        self.assertFalse(any("/skill:pr-human-review-guide" in part for call in self.recorded() for part in call))
        self.assertFalse(any("move-pane" in call or "new-window" in call for call in self.recorded()))
        self.assertIn(["tmux", "resize-pane", "-Z", "-t", "%1"], self.recorded())
        listing = next(call for call in self.recorded() if call[:2] == ["tmux", "list-panes"])
        self.assertEqual(listing[2:6], ["-s", "-t", "%1", "-F"])
        # TEST: Request a refresh and inspect only its calls.
        self.calls.write_text("")
        self.run_fish('__review_start_pi $argv[2..-1]', str(ROOT), "review-42",
                      "/fixture/bootstrap.md", BASE + ".." + HEAD, "1")
        # VERIFY: Refresh sends the guide prompt, not just the service command.
        self.assertTrue(any("/skill:pr-human-review-guide" in part for call in self.recorded() for part in call))
        self.assertFalse(any("split-window" in call for call in self.recorded()))

    def test_resume_saved_review_session(self):
        folder = self.directory / "persisted-review"
        folder.mkdir()
        session = folder / "review session.jsonl"
        session.touch()
        owner = folder / "review-service.json"
        owner.write_text(json.dumps({"cwd": str(ROOT), "session": str(session)}))
        (folder / "guide.json").write_text(json.dumps({"context": {"base_oid": BASE, "head_oid": HEAD}}))
        args = (str(ROOT), "review-42", str(folder / "bootstrap.md"), BASE + ".." + HEAD, "0")
        self.run_fish('__review_start_pi $argv[2..-1]', *args)
        launch = next(call[-1] for call in self.recorded() if "split-window" in call)
        self.assertIn(f"--session '{session}'", launch)
        self.assertNotIn("/skill:pr-human-review-guide", launch)

        self.calls.write_text("")
        owner.write_text(json.dumps({"cwd": str(ROOT), "session": str(session), "pid": os.getpid(),
                                     "updated_at": time.time() * 1000}))
        self.run_fish('__review_start_pi $argv[2..-1]; test $status -eq 1', *args)
        self.assertFalse(any("split-window" in call for call in self.recorded()))

    def test_reuse_from_another_invoking_pane(self):
        self.env["TMUX_PANE"] = "%7"
        self.env["PANES"] = "%9|review-42|" + str(ROOT) + "|pi|exec pi --name review-42"
        self.env["BOUNDARY"] = BASE + ".." + HEAD
        self.run_fish('__review_start_pi $argv[2..-1]', str(ROOT), "review-42",
                      "/fixture/bootstrap.md", BASE + ".." + HEAD, "0")
        self.assertIn(["tmux", "move-pane", "-d", "-v", "-l", "40%", "-s", "%9", "-t", "%7"], self.recorded())
        self.assertFalse(any("split-window" in call for call in self.recorded()))

    def test_move_failure_does_not_create_a_duplicate_agent(self):
        self.env["PANES"] = "%9|review-42|" + str(ROOT) + "|pi|exec pi --name review-42"
        self.env["MOVE_FAIL"] = "1"
        self.run_fish('__review_start_pi $argv[2..-1]; test $status -eq 1', str(ROOT), "review-42",
                      "/fixture/bootstrap.md", BASE + ".." + HEAD, "0")
        self.assertFalse(any("split-window" in call or "send-keys" in call for call in self.recorded()))

    def test_missing_pane_environment_uses_tmux_context(self):
        self.env.pop("TMUX_PANE", None)
        self.run_fish('__review_start_pi $argv[2..-1]', str(ROOT), "review-42",
                      "/fixture/bootstrap.md", BASE + ".." + HEAD, "0")
        self.assertIn(["tmux", "display-message", "-p", "#{pane_id}"], self.recorded())
        split = next(call for call in self.recorded() if "split-window" in call)
        self.assertEqual(split[2:8], ["-d", "-v", "-l", "40%", "-t", "%1"])

    @unittest.skipUnless(shutil.which("tmux"), "real tmux is not installed")
    def test_real_tmux_moves_the_same_process_to_the_invoking_pane(self):
        actual_tmux = shutil.which("tmux")
        socket = self.directory / "tmux.sock"
        env = dict(self.env)
        env.pop("TMUX", None)
        env.pop("TMUX_PANE", None)
        env["SHELL"] = "/bin/sh"
        env["XDG_CONFIG_HOME"] = str(self.directory / "config")
        def tmux(*args):
            result = subprocess.run([actual_tmux, "-S", str(socket), "-f", "/dev/null", *args],
                                    env=env, text=True, capture_output=True, timeout=10)
            self.assertEqual(result.returncode, 0, result.stderr)
            return result.stdout.strip()
        # A private server with self-expiring dummy processes; no live Pi or user panes.
        first = tmux("new-session", "-d", "-s", "review-fixture", "-x", "120", "-y", "40",
                     "-P", "-F", "#{pane_id}", "exec sleep 6")
        try:
            session = tmux("display-message", "-p", "-t", first, "#{session_id}")
            agent = tmux("new-window", "-t", session + ":", "-d", "-P", "-F", "#{pane_id}",
                         "exec sleep 6 # exec pi")
            caller = tmux("split-window", "-t", first, "-h", "-d", "-P", "-F", "#{pane_id}", "exec sleep 6")
            tmux("set-option", "-pt", agent, "@pi_agent_name", "review-42")
            tmux("set-option", "-pt", agent, "@pi_review_repo", str(ROOT))
            tmux("set-option", "-pt", agent, "@pi_review_boundary", BASE + ".." + HEAD)
            pid = tmux("display-message", "-p", "-t", agent, "#{pane_pid}")
            wrapper = self.directory / "bin/tmux"
            wrapper.write_text("#!/bin/sh\nexec " + shlex.quote(actual_tmux) + " -S " + shlex.quote(str(socket)) + ' "$@"\n')
            self.env["TMUX_PANE"] = caller
            self.run_fish('__review_start_pi $argv[2..-1]', str(ROOT), "review-42",
                          "/fixture/bootstrap.md", BASE + ".." + HEAD, "0")
            self.assertEqual(tmux("display-message", "-p", "-t", agent, "#{pane_pid}"), pid)
            def geometry(pane):
                return tmux("display-message", "-p", "-t", pane,
                            "#{window_id}|#{pane_left}|#{pane_top}|#{pane_height}").split("|")
            def assert_beside():
                agent_position, caller_position = geometry(agent), geometry(caller)
                self.assertEqual(agent_position[:2], caller_position[:2])
                self.assertEqual(int(agent_position[2]), int(caller_position[2]) + int(caller_position[3]) + 1)
            zoom = "#{window_zoomed_flag}:#{pane_active}"
            self.assertEqual(tmux("display-message", "-p", "-t", caller, zoom), "1:1")
            tmux("resize-pane", "-Z", "-t", caller)  # The default prefix + z binding.
            assert_beside()
            before = geometry(agent)
            self.run_fish('__review_start_pi $argv[2..-1]', str(ROOT), "review-42",
                          "/fixture/bootstrap.md", BASE + ".." + HEAD, "0")
            self.assertEqual(tmux("display-message", "-p", "-t", caller, zoom), "1:1")
            tmux("resize-pane", "-Z", "-t", caller)
            self.assertEqual(geometry(agent), before, "reuse preserves the split layout")
            self.assertEqual(tmux("display-message", "-p", "-t", agent, "#{pane_pid}"), pid)
            # The same session's other windows must also reuse, not duplicate, the agent.
            caller = tmux("new-window", "-t", "review-fixture", "-d", "-P", "-F", "#{pane_id}", "exec sleep 6")
            self.env["TMUX_PANE"] = caller
            self.run_fish('__review_start_pi $argv[2..-1]', str(ROOT), "review-42",
                          "/fixture/bootstrap.md", BASE + ".." + HEAD, "0")
            self.assertEqual(tmux("display-message", "-p", "-t", caller, zoom), "1:1")
            tmux("resize-pane", "-Z", "-t", caller)
            assert_beside()
            self.assertEqual(tmux("display-message", "-p", "-t", agent, "#{pane_pid}"), pid)
        finally:
            # Wait for the private fixture to exit naturally before removing its socket directory.
            deadline = time.monotonic() + 10
            while time.monotonic() < deadline:
                result = subprocess.run([actual_tmux, "-S", str(socket), "list-sessions"], env=env,
                                        capture_output=True, timeout=5)
                if result.returncode != 0:
                    break
                time.sleep(0.1)
            else:
                self.fail("private tmux fixture did not exit")

    def test_new_agent_registers_board_identity(self):
        self.run_fish('__review_start_pi $argv[2..-1]', str(ROOT), "review-42",
                      "/fixture/bootstrap.md", BASE + ".." + HEAD, "0")
        split = next(call for call in self.recorded() if "split-window" in call)
        self.assertIn("@pi_agent_name", split[-1])
        self.assertIn("--review-dir", split[-1])
        self.assertEqual(split[2:9], ["-d", "-v", "-l", "40%", "-t", "%1", "-P"])
        self.assertFalse(any("new-window" in call for call in self.recorded()))
        self.assertIn("review-42", split[-1])
        self.assertIn("explicitly authorizes creating and updating /fixture/guide.json and /fixture/guide.json.tmp", split[-1])
        self.assertIn("two files only", split[-1])
        self.assertTrue(any("@pi_review_repo" in call for call in self.recorded()))


    def test_start_does_not_reuse_another_repository(self):
        self.env["PANES"] = "%9|review-42|/another/repository|pi|exec pi --name review-42"
        self.run_fish('__review_start_pi $argv[2..-1]', str(ROOT), "review-42",
                      "/fixture/bootstrap.md", BASE + ".." + HEAD, "0")
        self.assertTrue(any("split-window" in call for call in self.recorded()))
        self.assertFalse(any("move-pane" in call or "send-keys" in call for call in self.recorded()))

if __name__ == "__main__":
    unittest.main()
