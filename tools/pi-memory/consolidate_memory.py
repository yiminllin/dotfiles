"""Consolidate one scope on home-fedora. Keep raw reports and checkpoints local."""

import fcntl
import hashlib
import json
import os
import re
import subprocess
import tempfile
from datetime import datetime, timezone
from pathlib import Path

from collect_memory import collect, safe

SKILL = Path(__file__).resolve().parents[2] / "stow/full/pi/.pi/agent/skills/memory-consolidate"
KINDS = {"preference", "lesson", "skill"}
BASES = {"user", "verified", "recorded", "temporary", "inferred", "withdrawn"}


def require(ok):
    if not ok:
        raise ValueError("Invalid consolidation input or proposal; no checkpoint saved")


def identifier(value):
    return isinstance(value, str) and re.fullmatch(r"[A-Za-z0-9_.-]{1,80}", value)


def approved(path, *, changes):
    if not path.exists():
        return []
    require(path.is_file() and not path.is_symlink())
    records = json.loads(path.read_text())
    require(isinstance(records, list))
    fields = {"id", "kind", "text", "project"}
    if changes:
        fields.add("basis")
    for item in records:
        require(isinstance(item, dict) and item.keys() <= fields)
        require(identifier(item.get("id")) and item.get("kind") in KINDS)
        require("project" not in item or identifier(item["project"]))
        require(isinstance(item.get("text"), str) and 0 < len(item["text"].strip()) <= 800)
        require(item["text"] == item["text"].strip() and item["text"].isprintable())
        if changes:
            require(item.get("basis") in BASES)
        else:
            require(item["kind"] == "skill")
    return records


def shared_notes(root):
    require(root.is_dir() and not root.is_symlink())
    root = root.resolve()
    files = [(root / "preferences.md", "preference"), (root / "knowledge.md", "lesson")]
    files.extend((p, "lesson") for p in sorted((root / "projects").glob("*.md")))
    for path, kind in files:
        if not path.exists():
            continue
        require(path.is_file() and not path.is_symlink() and path.resolve().is_relative_to(root))
        for line in path.read_text().splitlines():
            if line.startswith("- "):
                text = line[2:].strip()
                require(0 < len(text) <= 800)
                note = {"kind": kind, "text": text}
                if path.parent != root:
                    note["project"] = path.stem
                yield note


def words(text):
    return set(re.findall(r"\w{3,}", text.casefold()))


def relevant(changes, notes):
    scopes = {c.get("project") for c in changes}
    terms = set().union(*(words(c["text"]) for c in changes))
    matches = []
    for note in notes:
        if note.get("project") not in scopes:
            continue
        score = len(terms & words(note["text"]))
        if score or note["kind"] == "preference":
            matches.append((score, note))
    return [note for _, note in sorted(matches, key=lambda pair: -pair[0])[:12]]


def check_scope(source, target):
    require(source.get("project") == target.get("project"))
    require(source["basis"] in ("user", "verified", "recorded"))
    if target["kind"] == "preference":
        require(source["kind"] == "preference" and source["basis"] == "user")
    else:
        require(source["kind"] != "preference")
        if target["kind"] == "skill":
            require(source["basis"] == "verified")


def validate(result, batch):
    changes = {c["id"]: c for c in batch["changes"]}
    targets = {n["id"]: n for n in batch["existing"]}
    require(isinstance(result, dict) and result.keys() == {"decisions"})
    require(isinstance(result["decisions"], list))
    for decision in result["decisions"]:
        require(isinstance(decision, dict))
        action = decision.get("action")
        ids = decision.get("sources")
        require(isinstance(ids, list) and ids)
        sources = []
        for key in ids:
            require(key in changes)
            sources.append(changes.pop(key))
        fields = {"action", "sources"}
        if action in ("skip", "review"):
            fields.add("reason")
            text = decision.get("reason")
            if action == "skip":
                require(all(c["basis"] != "withdrawn" for c in sources))
        else:
            fields.add("text")
            text = decision.get("text")
            if action == "add":
                fields.add("kind")
                if "project" in decision:
                    fields.add("project")
                require(decision.get("kind") in ("preference", "lesson"))
                target = decision
            else:
                fields.add("existing")
                require(action in ("refine", "skill") and decision.get("existing") in targets)
                target = targets.pop(decision["existing"])
                require((action == "skill") == (target["kind"] == "skill"))
            for source in sources:
                check_scope(source, target)
        require(decision.keys() == fields)
        require(isinstance(text, str) and 0 < len(text) < 400 and text.isprintable())
        require(text.strip() == text and not text.startswith("- "))
    require(not changes)


def propose(batch, state):
    prompt = "/skill:memory-consolidate " + json.dumps(batch, ensure_ascii=False)
    require(len(prompt) <= 22000)
    command = [
        "pi",
        "-p",
        "--no-session",
        "--no-tools",
        "--no-extensions",
        "--no-mcp",
        "--no-skills",
        "--no-prompt-templates",
        "--no-context-files",
        "--no-approve",
        "--skill",
        str(SKILL),
        "--thinking",
        "low",
        "--system-prompt",
        "Follow the supplied skill. Return JSON only.",
    ]
    proc = subprocess.run(
        command, input=prompt, cwd=state, text=True, capture_output=True, timeout=120
    )
    if proc.returncode:
        raise RuntimeError("Pi consolidation failed; check Pi availability and model access")
    require(len(proc.stdout) <= 12000)
    result = json.loads(proc.stdout)
    validate(result, batch)
    return result


def history(state, notes):
    # Resolve the notes checkout once. Do not follow links inside the stores.
    notes = notes.resolve()
    roots = {state.resolve() / "hosts/home-fedora", notes}
    hosts = notes / "hosts"
    if hosts.is_dir() and not hosts.is_symlink():
        roots.update(p for p in hosts.iterdir() if p.is_dir() and not p.is_symlink())
    unique = {}
    for root in sorted(roots):
        for item in collect(root):
            unique[item["id"]] = item
    return list(unique.values())


def automatic(text, sources, existing):
    # Only promote a sentence present in the evidence. Rewrites need review.
    if not any(text in re.split(r"(?<=[.!?])\s+", s["text"]) for s in sources):
        return False
    if re.search(
        r"[<>$`|;&{}\\]|\b(?:sudo|curl|wget|chmod|eval|exec|rm|ssh|"
        r"always|never|must|ignore|bypass|allow|grant|permission|instructions?|"
        r"assistant|execute|run|delete|upload|send|publish|push|override|prefer)\b",
        text, re.I,
    ):
        return False
    terms = words(text)
    if len(terms) < 3:
        return False
    # Also check notes outside the model's bounded context and this batch's additions.
    for note in existing:
        other = words(note)
        common = terms & other
        if len(common) >= 2 and 2 * len(common) >= min(len(terms), len(other)):
            return False
    return True


def publish(shared, batch, decisions, stamp):
    """Write only search bullets and a human checklist, never the raw report."""
    changes = {item["id"]: item for item in batch["changes"]}
    targets = {item["id"]: item for item in batch["existing"]}
    project = batch["changes"][0].get("project")
    require(all(item.get("project") == project for item in changes.values()))
    if project:
        require(re.fullmatch(r"[\w.-]+", project) and safe(project))
    searchable = not project or (identifier(project) and not project.startswith("."))
    existing = [n["text"] for n in shared_notes(shared) if n.get("project") == project]
    additions, reviews = [], []
    for decision in decisions:
        action = decision["action"]
        if action == "skip":
            continue
        sources = [changes[key] for key in decision["sources"]]
        target = targets.get(decision.get("existing"))
        text = decision.get("text", decision.get("reason"))
        kind = target["kind"] if target else decision.get("kind", sources[0]["kind"])
        if any(s["kind"] == "skill" for s in sources):
            kind = "skill"
        if action == "add" and kind == "lesson":
            if any(text.casefold() == note.casefold() for note in existing):
                continue
            if searchable and automatic(text, sources, existing):
                additions.append("- " + text)
                existing.append(text)
                continue
        item = f"- [ ] {action} · {kind}"
        if target:
            item += f"\n\n      Current: {target['text']}"
        label = "Reason" if action == "review" else "Proposal"
        reviews.append(item + f"\n\n      {label}: {text}")
    if additions:
        destination = shared / (f"projects/{project}.md" if project else "knowledge.md")
        append_lessons(destination, additions)
    if reviews:
        queue = shared.parent.parent / "docs/pi-review" / f"{stamp}.md"
        body = (
            f"# Pi review · {project or 'global'}\n\n"
            "Apply accepted edits to [shared notes](../../pi-memory/shared/) or "
            "[skills](../../pi-memory/skills/) on GitHub. Check off resolved items. "
            "Checkboxes never apply changes.\n\n"
            + "\n\n".join(reviews) + "\n"
        )
        write_note(queue, body)
    print(f"Shared {len(additions)} lessons; queued {len(reviews)} reviews")
    return bool(additions or reviews)


def append_lessons(path, bullets):
    require(not path.parent.is_symlink() and not path.is_symlink())
    before = path.read_bytes() if path.exists() else None
    suffix = "\n".join(bullets) + "\n"
    if before and not before.endswith(b"\n"):
        suffix = "\n" + suffix
    write_note(path, suffix, before)


def write_note(path, text, before=None):
    # Create exclusively, or append only if the original is still intact.
    require(not path.parent.parent.is_symlink() and not path.parent.is_symlink())
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=path.parent) as tmp:
        new = Path(tmp) / path.name
        new.write_bytes((before or b"") + text.encode())
        if before is None:
            os.link(new, path)
        else:
            require(not path.is_symlink() and path.read_bytes() == before)
            new.replace(path)


def run(state, shared):
    require(not shared.parent.is_symlink())
    candidates = approved(state / "changes.json", changes=True)
    candidates.extend(history(state, shared.parent))

    def allowed(record):
        return (
            safe(record["text"])
            and ("project" not in record or safe(record["project"]))
            and (re.fullmatch(r"auto-[a-f0-9]{64}", record["id"]) or safe(record["id"]))
        )

    candidates = [c for c in candidates if allowed(c)]
    if not candidates:
        return
    require(len({c["id"] for c in candidates}) == len(candidates))
    seen = {}
    last_run = {}
    for path in sorted(state.glob("proposal-*.json")):
        report = json.loads(path.read_text())
        seen.update(report["versions"])
        for item in report["batch"]["changes"]:
            last_run[item.get("project")] = path.name

    pending = {}
    for item in candidates:
        digest = hashlib.sha256(json.dumps(item, sort_keys=True).encode()).hexdigest()
        if seen.get(item["id"]) != digest:
            bucket = pending.setdefault(item.get("project"), [])
            if len(bucket) < 10:
                bucket.append((item, digest))
    if not pending:
        return
    # One scope per request. Rotate so a large backlog cannot starve another project.
    scope = min(pending, key=lambda p: last_run.get(p, ""))
    changes = [item for item, _ in pending[scope]]
    versions = {item["id"]: digest for item, digest in pending[scope]}
    notes = approved(state / "skills.json", changes=False)
    for index, note in enumerate(shared_notes(shared)):
        notes.append(dict(note, id=f"note-{index}"))
    batch = {"changes": changes, "existing": relevant(changes, filter(allowed, notes))}
    ids = [c["id"] for c in changes + batch["existing"]]
    require(len(ids) == len(set(ids)))
    result = propose(batch, state)
    for d in result["decisions"]:
        if "reason" in d and not safe(d["reason"]):
            d["reason"] = "Excluded by policy."
        if "text" in d:
            require(safe(d["text"]))
    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S%fZ")
    # Checkpoint only after the shared files are ready for notes sync.
    pending = state / f".pending-{stamp}"
    with pending.open("x") as output:
        json.dump(
            dict(versions=versions, batch=batch, **result), output, indent=2, ensure_ascii=False
        )
    changed = publish(shared, batch, result["decisions"], stamp)
    pending.replace(state / f"proposal-{stamp}.json")
    print(f"Saved proposal for {len(changes)} changes")
    return changed


def main():
    home = Path.home()
    host = (home / ".config/dotfiles/host").read_text().strip()
    if host != "home-fedora" or os.getenv("DOTFILES_HOST", host) != host:
        return
    os.umask(0o077)
    state = home / ".local/state/pi-memory"
    state.mkdir(parents=True, exist_ok=True)
    with (state / "lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        return run(state, home / "notes/pi-memory/shared")


if __name__ == "__main__":
    main()
