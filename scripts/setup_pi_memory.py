"""Set up one host's Hermes store. Only --migrate moves a legacy store."""

import argparse
import filecmp
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

TEMPLATE = Path(__file__).resolve().parents[1] / "pi/.pi/agent/hermes-memory-config.json"
CONFIG = TEMPLATE.name
GLOBAL = ("USER.md", "MEMORY.md", "failures.md")
DATABASE = ("sessions.db", "sessions.db-wal", "sessions.db-shm", "sessions.db-journal")


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def present(path):
    return path.is_symlink() or path.exists()


def check_closed(root):
    # Running Hermes processes cache canonical paths, even across link changes.
    files = [str(root / name) for name in DATABASE if (root / name).exists()]
    require(files, "Expected a legacy SQLite database")
    require(shutil.which("lsof"), "Install lsof before migrating Pi memory.")
    result = subprocess.run(["lsof", "-t", *files], capture_output=True)
    require(
        result.returncode == 1 and not result.stdout and not result.stderr,
        "Cannot confirm the database is idle. Close all Pi sessions and retry with lsof installed.",
    )


def fingerprint(root):
    return {
        str(p.relative_to(root)): hashlib.sha256(p.read_bytes()).hexdigest()
        for p in root.rglob("*.md")
        if p.is_file() and not p.is_symlink()
    }


def migrate(home, root, store, state, config, projects, generated):
    require(not present(store), f"Refusing to merge into {store}")
    for name in (*GLOBAL, "projects", *DATABASE):
        require(not (root / name).is_symlink(), f"Unexpected link: {name}")
    for name in DATABASE:
        require(not present(state / name), f"Existing local index: {state / name}")
    require(
        (root / "projects").is_dir() and (root / "sessions.db").is_file(), "Incomplete legacy store"
    )
    backups = home / ".pi/artifacts/dotfiles/pi-memory-migration"
    backups.mkdir(parents=True, exist_ok=True)
    backup = Path(tempfile.mkdtemp(prefix="cutover-", dir=backups))
    print(f"Backup: {backup}")
    shutil.copytree(root, backup / "pi-memory", symlinks=True)
    original = fingerprint(root)
    require(original == fingerprint(backup / "pi-memory"), "Backup verification failed")
    (backup / "sha256.json").write_text(json.dumps(original, indent=2))
    old_links = {config: os.readlink(config), projects: os.readlink(projects)}
    (backup / "links.json").write_text(json.dumps({str(p): v for p, v in old_links.items()}))
    check_closed(root)
    moved = []
    changed_links = []
    store.mkdir()
    try:
        for name in (*GLOBAL, "projects", ".skills-migrated-to-extension-storage", *DATABASE):
            src = root / name
            if not src.exists():
                continue
            dest = (state if name in DATABASE else store) / name
            shutil.move(src, dest)
            moved.append((src, dest))
            if name in DATABASE:
                require(
                    filecmp.cmp(dest, backup / "pi-memory" / name, shallow=False),
                    f"Database changed during migration: {name}",
                )
        (store / "sessions.db").symlink_to(state / "sessions.db")
        (store / "skills").symlink_to(root / "skills")
        for name, digest in original.items():
            path = (store if name in GLOBAL or name.startswith("projects/") else root) / name
            require(hashlib.sha256(path.read_bytes()).hexdigest() == digest, f"Mismatch: {name}")
        for link, dest in [(projects, store / "projects"), (config, generated)]:
            replace_link(link, dest)
            changed_links.append(link)
    except BaseException:
        for link in reversed(changed_links):
            replace_link(link, old_links[link])
        for src, dest in reversed(moved):
            shutil.move(dest, src)
        for name in ("sessions.db", "skills"):
            if (store / name).is_symlink():
                (store / name).unlink()
        store.rmdir()
        raise
    print(f"Verified {len(original)} Markdown files. Restart Pi.")


def replace_link(link, target):
    with tempfile.TemporaryDirectory(dir=link.parent) as tmp:
        pending = Path(tmp) / "link"
        pending.symlink_to(target)
        pending.replace(link)


def backup_template(config, root, state):
    """Only adopt an unmodified template with no legacy store to migrate."""
    require(config.read_bytes() == TEMPLATE.read_bytes(), f"Refusing to replace {config}")
    require(
        not any(present(root / name) for name in (*GLOBAL, "projects", *DATABASE)),
        "Legacy Pi data found. Inspect it before switching to host storage.",
    )
    backup = Path(tempfile.mkdtemp(prefix="backup-", dir=state)) / CONFIG
    shutil.copy2(config, backup, follow_symlinks=False)
    require(
        not backup.is_symlink() and backup.read_bytes() == TEMPLATE.read_bytes(),
        "Config changed during setup",
    )
    print(f"Backed up Pi config: {backup}")


def setup(home, host, migrate_legacy=False):
    require(host != "events" and re.fullmatch("[a-z0-9]+(-[a-z0-9]+)*", host), "Invalid host")
    root = home / "notes/pi-memory"
    agent = Path(os.getenv("PI_CODING_AGENT_DIR") or home / ".pi/agent").expanduser().absolute()
    config, projects = agent / CONFIG, agent / "projects-memory"
    store = root / "hosts" / host
    state = home / ".local/state/pi-memory/hosts" / host
    generated = state / CONFIG
    legacy_config = config.is_symlink() and config.resolve() == TEMPLATE
    legacy_projects = projects.is_symlink() and projects.resolve() == (root / "projects").resolve()
    if legacy_config or legacy_projects:
        require(
            legacy_config and legacy_projects,
            "Incomplete legacy Pi links. Inspect before migration.",
        )
        if not migrate_legacy:
            print(
                "Legacy Pi store unchanged. Close Pi before running scripts/setup_pi_memory.py --migrate."
            )
            return
    elif migrate_legacy:
        raise SystemExit("Expected both legacy Pi links. Nothing moved.")

    if migrate_legacy:
        check_closed(root)
    require(
        not any(present(state / name) for name in (*GLOBAL, "projects", "skills")),
        f"Existing local Markdown store at {state}. Inspect it before switching.",
    )
    for directory in (home / ".pi/agent", agent, root, root / "hosts", root / "skills", state):
        require(not directory.is_symlink(), f"Unexpected directory link: {directory}")
        directory.mkdir(parents=True, exist_ok=True)
    require(not store.is_symlink(), f"Unexpected store link: {store}")
    if not migrate_legacy:
        require(not (store / "projects").is_symlink(), "Unexpected project store link")
        links = [
            (store / "sessions.db", state / "sessions.db"),
            (store / "skills", root / "skills"),
            (projects, store / "projects"),
        ]
        adopt_config = not config.is_symlink() and config.is_file()
        if not adopt_config:
            links.append((config, generated))
        for link, target in links:
            require(
                not present(link) or (link.is_symlink() and link.readlink() == target),
                f"Refusing to replace {link}",
            )
        if adopt_config:
            backup_template(config, root, state)
    settings = json.loads(TEMPLATE.read_text())
    settings["memoryDir"] = str(store)
    with tempfile.NamedTemporaryFile(mode="w", dir=state, delete=False) as output:
        json.dump(settings, output, indent=2)
    Path(output.name).replace(generated)
    if migrate_legacy:
        migrate(home, root, store, state, config, projects, generated)
    else:
        (store / "projects").mkdir(parents=True, exist_ok=True)
        for link, target in links:
            if not link.is_symlink():
                link.symlink_to(target)
        if adopt_config:
            replace_link(config, generated)


if __name__ == "__main__":
    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--host")
    mode.add_argument("--migrate", action="store_true")
    args = parser.parse_args()
    home = Path.home()
    host = args.host or (home / ".config/dotfiles/host").read_text().strip()
    require(os.getenv("DOTFILES_HOST", host) == host, "Conflicting DOTFILES_HOST")
    setup(home, host, args.migrate)
