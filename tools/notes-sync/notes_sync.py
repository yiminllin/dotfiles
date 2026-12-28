"""Synchronize approved notes from a dedicated main checkout. Never force-push."""

import fcntl
import json
import os
import re
import signal
import subprocess
import sys
import tempfile
from datetime import datetime, timedelta
from pathlib import Path
from threading import Event

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "pi-memory"))

FEDORA = "home-fedora"
POLL_MINUTES = 5
FULL_HOURS = (8, 20)
CONSOLIDATION_HOUR = 3
SECRET = re.compile(
    rb"-----BEGIN [A-Z ]*PRIVATE KEY|\b(?:gh[pousr]_|github_pat_|glpat-|xox[baprs]-|sk-|AKIA|ASIA)[\w-]{12,}"
    rb'|\b(?:password|passwd|api[_-]?key|access[_-]?token|client[_-]?secret|authorization)["\']?\s*[:=]\s*["\']?[^\s"\'$]{5,}'
    rb"|://[^/\s:@]+:[^/\s@]+@",
    re.I,
)


def require(ok, reason):
    if not ok:
        raise RuntimeError(reason)


def fast_paths(host):
    return (f"todo/{host}.jsonl", f"scratch/{host}.md")


def eligible(path, host):
    parts = path.split("/")
    if any(p.startswith(".") or not p for p in parts):
        return False
    if path in fast_paths(host) or path in ("README.md", "template.md"):
        return True
    if parts[0] == "pi-memory":
        if parts[1:3] == ["hosts", host]:
            return bool(
                re.fullmatch(
                    r"USER\.md|MEMORY\.md|failures\.md|projects/[^/]+/(?:MEMORY\.md|skills/[^/]+/SKILL\.md)",
                    "/".join(parts[3:]),
                )
            )
        return host == FEDORA and bool(
            re.fullmatch(
                r"pi-memory/(?:shared/(?:knowledge|preferences|projects/[^/]+)\.md|skills/[^/]+/SKILL\.md)",
                path,
            )
        )
    if parts[0] == "projects" and (
        len(parts) < 4
        or parts[2]
        not in {
            "drafts",
            "docs",
            "plans",
            "bugs",
            "designs",
            "templates",
            "pr_descriptions",
            "prod-nav",
            "pr-reviews",
            "branch-reviews",
        }
    ):
        return False
    if parts[0] not in ("docs", "projects") or {"reports", "artifacts"} & set(parts):
        return False
    if parts[0] == "projects" and parts[2] == "drafts":
        return len(parts) > 4 and parts[3] == host and path.endswith(".md")
    if parts[0] == "docs" and len(parts) > 1 and parts[1] == "conflicts":
        return False
    if parts[0] == "projects" and parts[2] in ("pr-reviews", "branch-reviews"):
        return len(parts) == 5 and parts[-1] in (
            "guide.json",
            "review-history.json",
            "guide.md",
            "manual-comments.md",
        )
    return path.endswith(".md")


def git(*args, data=None, index=None, codes=(0,)):
    env = dict(os.environ, GIT_TERMINAL_PROMPT="0", GIT_LITERAL_PATHSPECS="1")
    if index:
        env["GIT_INDEX_FILE"] = str(index)
    p = subprocess.run(
        ["git", *args],
        input=data,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        env=env,
        timeout=120,
    )
    require(p.returncode in codes, f"git {args[0]} failed")
    return p.stdout


def rev(name):
    return git("rev-parse", "--verify", name).decode().strip()


def paths(command, *args):
    return {os.fsdecode(p) for p in git(command, "-z", *args).split(b"\0") if p}


def diff(base, tip):
    return paths("diff", "--no-renames", "--name-only", base, tip)


def check_repo():
    require(
        Path(".git").is_dir() and git("branch", "--show-current") == b"main\n",
        "Expected notes on main",
    )
    for name in (
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "rebase-merge",
        "rebase-apply",
        "sequencer",
        "index.lock",
    ):
        require(not (Path(".git") / name).exists(), "Git operation in progress")
    require(
        not git("diff", "--cached", "--name-only", "HEAD"), "Staged changes need review"
    )


def agent_snapshot(host, head, remote):
    # Use the installed td even when launchd has a minimal PATH.
    td = Path.home() / ".cargo/bin/td"
    folder = Path("todo")
    if not td.is_file() or not folder.is_dir() or folder.is_symlink():
        return None
    path = folder / f"agents-{host}.json"
    if path.is_symlink() or (path.exists() and not path.is_file()):
        return None
    try:
        result = subprocess.run(
            [td, "--events", folder, "agent-snapshots"],
            env=dict(os.environ, DOTFILES_HOST=host), capture_output=True, timeout=10,
        )
        # An older td or unavailable tmux must not erase the last observation.
        data = result.stdout
        if result.returncode or len(data) > 256 * 1024 or SECRET.search(data):
            return None
        previous = path.read_bytes() if path.exists() else None
        if data == previous:
            return None
        entries = json.loads(data)
        if not isinstance(entries, dict) or (not entries and previous is None):
            return None
        if any(not isinstance(v, dict) or v.keys() != {"state", "pin"} for v in entries.values()):
            return None
        # Leave local edits alone and pull incoming snapshots before replacing them.
        if (previous or b"") != git("show", f"{head}:{path}", codes=(0, 128)):
            return None
        if head != remote and git("diff", "--name-only", f"{head}...{remote}", "--", path):
            return None
        with tempfile.TemporaryDirectory(dir=folder) as tmp:
            new = Path(tmp) / "snapshot"
            new.write_bytes(data)
            if previous is not None:
                if path.is_symlink() or path.read_bytes() != previous:
                    return None
                new.replace(path)
            else:
                os.link(new, path)
        return str(path), data
    except (OSError, subprocess.TimeoutExpired, ValueError):
        return None


def snapshot(host, head, remote, *, full):
    scope = [] if full else ["--", *fast_paths(host)]
    changed = paths("ls-files", "--modified", "--others", "--exclude-standard", *scope)
    selected = {}
    for path in sorted(changed):
        if not eligible(path, host):
            continue
        p = Path(path)
        require(
            p.is_file() and p.resolve() == p.absolute(),
            "Deletion or symlink needs review",
        )
        data = p.read_bytes()
        require(
            not SECRET.search(data) and b"\0" not in data,
            "Possible credential or binary needs review",
        )
        if path.endswith(".json"):
            json.loads(data)
        if path.startswith("todo/"):
            old = git("show", f"{head}:{path}", codes=(0, 128))
            require(
                data.startswith(old) and data.endswith(b"\n"),
                "Task log is not append-only",
            )
            for line in data[len(old) :].splitlines():
                json.loads(line)
        selected[path] = git("hash-object", "--stdin", data=data).strip()
    # Only stage generated snapshots, never arbitrary JSON from the worktree.
    if update := agent_snapshot(host, head, remote):
        path, data = update
        selected[path] = git("hash-object", "--stdin", data=data).strip()
    if not selected:
        return head
    check_repo()
    git(
        "add",
        "--pathspec-from-file=-",
        "--pathspec-file-nul",
        data=b"".join(os.fsencode(p) + b"\0" for p in selected),
    )
    tree = git("write-tree").decode().strip()
    require(
        diff(head, tree) == selected.keys()
        and all(rev(f"{tree}:{p}").encode() == oid for p, oid in selected.items()),
        "Files changed during staging",
    )
    git("commit", "-m", f"Sync notes from {host}")
    tip = rev("HEAD")
    require(
        rev(tip + "^") == head and rev(tip + "^{tree}") == tree,
        "Unexpected commit contents",
    )
    return tip


def preserve_conflicts(tree, collisions, local, remote, host):
    """Keep the remote document in place and save our version beside it."""
    copies = []
    with tempfile.TemporaryDirectory() as tmp:
        index = Path(tmp) / "index"
        git("read-tree", tree, index=index)
        for path in sorted(collisions):
            left, right = rev(f"{local}:{path}"), rev(f"{remote}:{path}")
            if left == right:
                continue
            require(
                all(
                    git("ls-tree", tip, "--", path).startswith(b"100644 blob ")
                    for tip in (local, remote)
                ),
                "Unexpected document type",
            )
            parts = path.split("/")
            at = 2 if parts[0] == "projects" else 1
            copy = "/".join(
                parts[:at] + ["conflicts", host, local[:12]] + parts[at:]
            )
            require(
                not git("ls-tree", tree, "--", copy), "Conflict copy already exists"
            )
            for blob, dest in ((left, copy), (right, path)):
                git("update-index", "--add", "--cacheinfo", "100644", blob, dest, index=index)
            copies.append(copy)
        tree = git("write-tree", index=index).decode().strip()
    return tree, copies


def merge(local, remote, host):
    base = git("merge-base", local, remote).decode().strip()
    if base == local:
        return remote, []
    if base == remote:
        return local, []
    both = diff(base, local) & diff(base, remote)
    require(
        all(
            (p in ("README.md", "template.md") or p.startswith(("docs/", "projects/")))
            and "/drafts/" not in p
            for p in both
        ),
        "Multiple writers for host or maintenance files",
    )
    raw = git(
        "merge-tree",
        "--write-tree",
        "--no-messages",
        "--name-only",
        "-z",
        local,
        remote,
        codes=(0, 1),
    )
    tree, *names = raw.split(b"\0")
    tree = tree.decode()
    collisions = {os.fsdecode(p) for p in names if p}
    # JSON histories cannot safely be merged line by line, even by a clean text merge.
    collisions.update(p for p in both if p.endswith(".json"))
    require(
        all(
            p.startswith(("projects/", "docs/")) and p in both and eligible(p, host)
            for p in collisions
        ),
        "Non-document conflict needs review",
    )
    copies = []
    if collisions:
        tree, copies = preserve_conflicts(tree, collisions, local, remote, host)
    merged = git("commit-tree", tree, "-p", local, "-p", remote, "-m", f"Merge notes on {host}")
    return merged.decode().strip(), copies


def fetch_remote(pending):
    check_repo()
    git("fetch", "--no-tags", "origin", "refs/heads/main")
    remote = rev("FETCH_HEAD")
    head = rev("HEAD")
    require(
        head == pending
        or git("merge-base", head, remote).decode().strip() == head,
        "Unpublished manual commits need review",
    )
    return head, remote


def sync(host, state, save, *, full=True):
    head, remote = fetch_remote(state.get("pending"))
    local = snapshot(host, head, remote, full=full)
    if local != head:
        save(pending=local)
    tip, copies = merge(local, remote, host)
    if tip != local:
        check_repo()
        require(rev("HEAD") == local, "Branch changed during sync")
        git("merge", "--ff-only", "--no-overwrite-ignore", tip)
        save(pending=tip, conflicts=state.get("conflicts", []) + copies)
    if tip != remote:
        git("push", "origin", f"{tip}:refs/heads/main")
    stamp = datetime.now().isoformat(timespec="seconds")
    # A full sync also covers tasks. Older status files only have last_sync.
    if full:
        save(pending=None, last_fast_sync=stamp, last_sync=stamp)
    else:
        save(pending=None, last_fast_sync=stamp)


def due(now, hours):
    today = now.replace(minute=0, second=0, microsecond=0)
    slots = [today.replace(hour=h) for h in hours]
    return max(
        [s for s in slots if s <= now] or [slots[-1] - timedelta(days=1)]
    ).isoformat()


def fetch_dotfiles(home):
    # td shows how many commits are missing. Never pull, and never hold up notes.
    try:
        subprocess.run(
            ["git", "-C", home / "dotfiles", "fetch", "--quiet"],
            stdin=subprocess.DEVNULL, capture_output=True, timeout=60,
        )
    except (OSError, subprocess.TimeoutExpired):
        pass


def tick(home, host, folder, *, force=False):
    now = datetime.now()
    status = folder / "status.json"
    state = json.loads(status.read_text()) if status.exists() else {}

    def save(**updates):
        state.update(updates)
        pending = folder / "status.tmp"
        pending.write_text(json.dumps(state, indent=2))
        pending.replace(status)

    slot = due(now, FULL_HOURS)
    night = due(now, [CONSOLIDATION_HOUR])
    maintain = not force and host == FEDORA and state.get("night", "") < night
    full = force or maintain or state.get("slot", "") < slot
    interval = now.replace(minute=now.minute - now.minute % POLL_MINUTES, second=0, microsecond=0)
    if not full and interval.isoformat() <= state.get("last_fast_sync", "") <= now.isoformat():
        return
    try:
        os.chdir(home / "notes")
        sync(host, state, save, full=full)
        if maintain:
            import consolidate_memory

            changed = consolidate_memory.main()
            # At 03:00 the previous 20:00 slot may already be complete. Leave
            # sync due until publication succeeds, without repeating the model call.
            save(night=night, last_consolidation=datetime.now().isoformat(timespec="seconds"), slot="")
            if changed:
                sync(host, state, save)
        save(slot=slot, error=None)
    except Exception as exc:
        save(error=str(exc) if isinstance(exc, RuntimeError) else type(exc).__name__)
        raise


def main():
    os.umask(0o077)
    home = Path.home()
    config = home / ".config/dotfiles"
    enabled = config / "notes-sync"
    force = sys.argv[1:] == ["--now"]
    if not enabled.is_file():
        require(not force, "Notes sync is not configured. Run dotfiles install notes.")
        return
    os.environ["GIT_SSH_COMMAND"] = "ssh -o BatchMode=yes"
    host = (config / "host").read_text().strip()
    require(
        re.fullmatch("[a-z0-9]+(-[a-z0-9]+)*", host)
        and host != "events"
        and os.getenv("DOTFILES_HOST", host) == host,
        "Invalid host",
    )
    require(
        not any(
            k in os.environ
            for k in ("GIT_INDEX_FILE", "GIT_WORK_TREE", "GIT_DIR", "GIT_COMMON_DIR")
        ),
        "Unexpected Git environment",
    )
    folder = home / ".local/state/notes-sync" / host
    folder.mkdir(parents=True, exist_ok=True)

    def configured():
        return (
            enabled.is_file()
            and enabled.read_text().strip() == host
            and (config / "host").read_text().strip() == host
        )

    def once():
        with (folder / "lock").open("a") as lock:
            try:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                require(not force, "Notes sync is busy. Retry after the current run.")
                return
            if configured():
                fetch_dotfiles(home)
                tick(home, host, folder, force=force)
            else:
                require(not force, "Notes sync is disabled or the host does not match.")

    if "--watch" not in sys.argv:
        return once()

    # Only one watcher, but allow manual sync between ticks.
    with (folder / "watch.lock").open("a") as watcher:
        try:
            fcntl.flock(watcher, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return
        # Finish any active sync, then exit cleanly so tmux doesn't open view-mode.
        stop = Event()
        signal.signal(signal.SIGTERM, lambda *_: stop.set())
        while not stop.is_set() and configured():
            try:
                once()
            except Exception:
                pass  # tick records the error for doctor. Retry next poll.
            stop.wait(POLL_MINUTES * 60)


if __name__ == "__main__":
    try:
        main()
    except RuntimeError as error:
        raise SystemExit(str(error)) from None
