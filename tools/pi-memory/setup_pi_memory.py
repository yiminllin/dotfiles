"""Set up a host's Hermes store. Full bootstrap can import local project memories."""

import argparse
import filecmp
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "pi-settings"))
from setup_pi_settings import REPO, agent_dir, setup_settings

TEMPLATE = REPO / "stow/full/pi/.pi/agent/hermes-memory-config.json"
CONFIG = TEMPLATE.name
GLOBAL = ("USER.md", "MEMORY.md", "failures.md")
DATABASE = ("sessions.db", "sessions.db-wal", "sessions.db-shm", "sessions.db-journal")


def require(condition, message):
    if not condition:
        raise SystemExit(message)


class Paths:
    def __init__(self, home, host):
        self.home = home
        self.root = home / "notes/pi-memory"
        self.store = self.root / "hosts" / host
        self.state = home / ".local/state/pi-memory/hosts" / host
        self.agent = agent_dir(home)
        self.config = self.agent / CONFIG
        self.projects = self.agent / "projects-memory"
        self.generated = self.state / CONFIG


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


def migrate(paths):
    home, root, store, state = paths.home, paths.root, paths.store, paths.state
    config, projects, generated = paths.config, paths.projects, paths.generated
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


def check_pi_closed():
    # Hermes caches resolved paths even when it has no files open.
    pi = r"^([^ ]*/)?pi( |$)|^([^ ]*/)?node .*[/]pi-coding-agent/dist/cli\.js( |$)"
    running = subprocess.run(["pgrep", "-u", str(os.getuid()), "-f", pi], stdout=subprocess.DEVNULL)
    require(running.returncode == 1, "Close all Pi sessions before importing project memory.")


def digest(path):
    return hashlib.sha256(path.read_bytes()).digest()


def project_files(folder, prefix=Path()):
    # Use iterdir so a directory we cannot read fails the import.
    for path in folder.iterdir():
        require(not path.is_symlink(), f"Unexpected project link: {path}")
        name = prefix / path.name
        if path.is_dir():
            yield from project_files(path, name)
        elif path.is_file() and re.fullmatch(r"\.pi-hermes-locks\.sqlite(?:-wal|-shm|-journal)?", path.name):
            # Hermes recreates its locks. Keep the originals only in the local backup.
            continue
        elif path.name != ".DS_Store":
            require(
                path.is_file()
                and re.fullmatch(r"[^./][^/]*/(MEMORY\.md|skills/[^./][^/]*/SKILL\.md)", str(name)),
                f"Unexpected project file: {path}. Inspect before importing.",
            )
            yield name, digest(path)


def import_projects(source, target):
    check_pi_closed()
    original = dict(project_files(source))
    # Check every collision before adding anything. Never follow a destination link.
    for name, expected in original.items():
        for parent in reversed(name.parents):
            directory = target / parent
            require(
                not present(directory) or (not directory.is_symlink() and directory.is_dir()),
                f"Unsafe project directory: {directory}",
            )
        dest = target / name
        if present(dest):
            require(
                not dest.is_symlink() and dest.is_file() and digest(dest) == expected,
                f"Conflicting project memory: {dest}. Nothing replaced.",
            )

    for name, expected in original.items():
        dest = target / name
        if not present(dest):
            dest.parent.mkdir(parents=True, exist_ok=True)
            # Publish complete files exclusively. A retry can reuse identical copies.
            with tempfile.NamedTemporaryFile(dir=dest.parent) as tmp:
                tmp.write((source / name).read_bytes())
                tmp.flush()
                require(digest(Path(tmp.name)) == expected, f"Project changed during import: {name}")
                os.link(tmp.name, dest)
        require(not dest.is_symlink() and digest(dest) == expected, f"Verification failed: {dest}")

    check_pi_closed()
    # Keep the original directory on the same filesystem for an atomic rename.
    backup = Path(tempfile.mkdtemp(prefix=".pi-memory-backup-", dir=source.parent)) / source.name
    source.rename(backup)
    try:
        print(f"Original Pi projects: {backup}")
        require(dict(project_files(backup)) == original, f"Projects changed during import: {backup}")
        source.symlink_to(target)
    except BaseException:
        if not present(source):
            backup.rename(source)
        raise


def legacy_store(paths):
    config = paths.config.is_symlink() and paths.config.resolve() == TEMPLATE
    projects = paths.projects.is_symlink() and paths.projects.resolve() == (paths.root / "projects").resolve()
    require(config == projects, "Incomplete legacy Pi links. Inspect before migration.")
    return config


def prepare_directories(paths):
    home, agent = paths.home, paths.agent
    root, store, state = paths.root, paths.store, paths.state
    require(
        not any(present(state / name) for name in (*GLOBAL, "projects", "skills")),
        f"Existing local Markdown store at {state}. Inspect it before switching.",
    )
    for directory in (home / ".pi/agent", agent, root, root / "hosts", root / "skills", state):
        require(not directory.is_symlink(), f"Unexpected directory link: {directory}")
        directory.mkdir(parents=True, exist_ok=True)
    require(not store.is_symlink(), f"Unexpected store link: {store}")


def repair_template(paths):
    # Only repair the known inversion: the checkout points at this host's generated config.
    if not TEMPLATE.is_symlink():
        return
    error = f"Unexpected Hermes template link: {TEMPLATE}. Inspect before setup."
    require(TEMPLATE.readlink() == paths.generated and not paths.generated.is_symlink()
            and paths.generated.is_file(), error)
    source = TEMPLATE.relative_to(REPO)
    original = subprocess.check_output(["git", "show", f"HEAD:{source}"], cwd=REPO)
    expected = json.loads(original)
    expected["memoryDir"] = str(paths.store)
    require(json.loads(paths.generated.read_bytes()) == expected, error)
    with tempfile.TemporaryDirectory(dir=TEMPLATE.parent) as folder:
        pending = Path(folder) / CONFIG
        pending.write_bytes(original)
        require(TEMPLATE.is_symlink() and TEMPLATE.readlink() == paths.generated, error)
        pending.replace(TEMPLATE)
    print(f"Restored Hermes template: {source}")


def write_config(paths):
    settings = json.loads(TEMPLATE.read_text())
    settings["memoryDir"] = str(paths.store)
    with tempfile.NamedTemporaryFile(mode="w", dir=paths.state, delete=False) as output:
        json.dump(settings, output, indent=2)
    Path(output.name).replace(paths.generated)


def validate_links(paths, importing, adopt_config):
    projects = paths.store / "projects"
    require(not projects.is_symlink(), "Unexpected project store link")
    links = [
        (paths.store / "sessions.db", paths.state / "sessions.db"),
        (paths.store / "skills", paths.root / "skills"),
    ]
    if not importing:
        links.append((paths.projects, projects))
    if not adopt_config:
        links.append((paths.config, paths.generated))
    for link, target in links:
        require(
            not present(link) or (link.is_symlink() and link.readlink() == target),
            f"Refusing to replace {link}",
        )

    return links


def link_store(links):
    for link, target in links:
        if not link.is_symlink():
            link.symlink_to(target)


def setup(home, host, migrate_legacy=False, import_local=False):
    require(host != "events" and re.fullmatch("[a-z0-9]+(-[a-z0-9]+)*", host), "Invalid host")
    paths = Paths(home, host)
    setup_settings(paths.agent)
    legacy = legacy_store(paths)
    if legacy and not migrate_legacy:
        print("Legacy Pi store unchanged. Close Pi before running tools/pi-memory/setup_pi_memory.py --migrate.")
        return
    if migrate_legacy:
        require(legacy, "Expected both legacy Pi links. Nothing moved.")
        check_closed(paths.root)
        prepare_directories(paths)
        require(not TEMPLATE.is_symlink(), f"Unexpected Hermes template link: {TEMPLATE}")
        write_config(paths)
        migrate(paths)
        return

    prepare_directories(paths)
    importing = import_local and not paths.projects.is_symlink() and paths.projects.is_dir()
    adopt_config = not paths.config.is_symlink() and paths.config.is_file()
    links = validate_links(paths, importing, adopt_config)
    repair_template(paths)
    if adopt_config:
        backup_template(paths.config, paths.root, paths.state)
    write_config(paths)

    projects = paths.store / "projects"
    projects.mkdir(parents=True, exist_ok=True)
    if importing:
        import_projects(paths.projects, projects)
    link_store(links)
    if adopt_config:
        replace_link(paths.config, paths.generated)


if __name__ == "__main__":
    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--host")
    mode.add_argument("--migrate", action="store_true")
    parser.add_argument("--import-local", action="store_true")
    args = parser.parse_args()
    if args.import_local and args.migrate:
        parser.error("--import-local requires --host")
    home = Path.home()
    host = args.host or (home / ".config/dotfiles/host").read_text().strip()
    require(os.getenv("DOTFILES_HOST", host) == host, "Conflicting DOTFILES_HOST")
    setup(home, host, args.migrate, args.import_local)
