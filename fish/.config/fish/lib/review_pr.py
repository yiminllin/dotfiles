"""Resolve the pinned commits and checkout for a GitHub PR review."""

import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys


def git(root, *args):
    return subprocess.check_output(["git", "-C", str(root), *args]).rstrip(b"\n")


def clean_match(root, head):
    if not root.is_dir():
        return False
    current = subprocess.run(["git", "-C", str(root), "rev-parse", "--verify", "HEAD"],
                             stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    if current.returncode != 0 or current.stdout.rstrip("\n") != head:
        return False
    return subprocess.run(["git", "-C", str(root), "diff", "--quiet", "HEAD", "--"]).returncode == 0


def review_worktree(root, number, head, task):
    if clean_match(root, head):
        if task is None:
            return root
        admin = Path(os.fsdecode(git(root, "rev-parse", "--absolute-git-dir")))
        owner = admin / "pi-review-task"
        if owner.is_file() and owner.read_text().strip() == task:
            return root
    registered = set()
    for record in git(root, "worktree", "list", "--porcelain", "-z").split(b"\0\0"):
        fields = record.split(b"\0")
        if not fields[0].startswith(b"worktree "):
            continue
        path = Path(os.fsdecode(fields[0][len(b"worktree "):]))
        registered.add(path)
        if task is None and path != root and b"HEAD " + head.encode() in fields and clean_match(path, head):
            return path

    common_dir = git(root, "rev-parse", "--path-format=absolute", "--git-common-dir")
    repo_id = hashlib.sha256(common_dir).hexdigest()[:12]
    directory = Path.home() / ".pi" / "review-worktrees" / repo_id
    directory.mkdir(parents=True, exist_ok=True)
    directory = directory.resolve()
    name = f"pr-{number}-{head[:12]}"
    path = directory / name
    suffix = 2
    while path in registered or os.path.lexists(path):
        path = directory / f"{name}-{suffix}"
        suffix += 1
    print(f"review: creating detached worktree {path}", file=sys.stderr)
    subprocess.run(["git", "-C", str(root), "worktree", "add", "--detach", "--", str(path), head],
                   check=True, stdout=sys.stderr)
    admin = Path(os.fsdecode(git(path, "rev-parse", "--absolute-git-dir")))
    (admin / "pi-review-head").write_text(head + "\n")
    if task is not None:
        (admin / "pi-review-task").write_text(task + "\n")
    return path.resolve()


def prepare(root, selector, task=None):
    root = Path(root).resolve()
    print(f"review: looking up PR {selector}...", file=sys.stderr)
    metadata = json.loads(subprocess.check_output([
        "gh", "pr", "view", "--json", "number,title,url,body,baseRefName", "--", selector,
    ], cwd=root))
    number, branch = int(metadata["number"]), metadata["baseRefName"]
    base_ref, head_ref = f"refs/remotes/origin/{branch}", f"refs/remotes/origin/pr/{number}"
    print(f"review: fetching PR {number} and its base...", file=sys.stderr)
    git(root, "fetch", "origin", f"+refs/heads/{branch}:{base_ref}", f"+refs/pull/{number}/head:{head_ref}")
    head = git(root, "rev-parse", f"{head_ref}^{{commit}}").decode()
    base = git(root, "merge-base", base_ref, head).decode()
    path = review_worktree(root, number, head, task)
    print(json.dumps(dict(worktree=str(path), base=base, head=head, pr=metadata)))


def unpack(root, encoded):
    plan = json.loads(encoded)
    if plan["worktree"] != root:
        sys.exit("review: launch from the prepared worktree")
    base, head = plan["base"], plan["head"]
    if not all(re.fullmatch(r"[0-9a-f]{40}|[0-9a-f]{64}", oid) for oid in (base, head)):
        sys.exit("review: invalid prepared review revisions")
    if not clean_match(Path(root), head):
        sys.exit("review: prepared checkout changed; start the review again")
    print(base, head, int(plan["pr"]["number"]), json.dumps(plan["pr"]), sep="\n")


if __name__ == "__main__":
    try:
        if sys.argv[1] == "prepare":
            prepare(*sys.argv[2:])
        else:
            unpack(*sys.argv[2:])
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        sys.exit(f"review: could not resolve PR worktree: {error}")
