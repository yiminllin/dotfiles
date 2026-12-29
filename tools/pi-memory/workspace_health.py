"""Read local workspace state for dotfiles doctor. Never run sync or migration."""

import json
import os
import sys
from datetime import datetime, timedelta
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "notes-sync"))
import notes_sync as sync
from setup_pi_memory import Paths, TEMPLATE
from setup_pi_settings import DEFAULTS, RUNTIME


def read_json(path):
    try:
        data = json.loads(path.read_text())
        if isinstance(data, dict):
            return data
    except (OSError, ValueError):
        pass
    return {}


def memory(paths, *, check_shared=True):
    settings = read_json(paths.generated)
    database = paths.state / "sessions.db"
    projects = paths.store / "projects"
    skills = paths.root / "skills"
    issues = {"Global memory": None}

    issues["Pi templates"] = None
    defaults = {} if DEFAULTS.is_symlink() else read_json(DEFAULTS)
    if TEMPLATE.is_symlink() or not read_json(TEMPLATE) or not defaults or RUNTIME.intersection(defaults):
        issues["Pi templates"] = "Expected regular templates without runtime fields in stow/full/pi/.pi/agent"

    def check_link(label, link, target, valid):
        ok = link.is_symlink() and os.readlink(link) == str(target) and not target.is_symlink()
        issues[label] = None if ok and valid else f"Expected {link} → {target}"

    check_link("Hermes configuration", paths.config, paths.generated, bool(settings))
    check_link("Project memory", paths.projects, projects, projects.is_dir())
    check_link("Shared skills", paths.store / "skills", skills, skills.is_dir())
    # Hermes creates the database on first use. Its link must already be local.
    local = paths.state.is_dir() and not paths.state.is_symlink()
    check_link("Session database", paths.store / "sessions.db", database,
               local and (not database.exists() or database.is_file()))
    if (settings.get("memoryDir") != str(paths.store) or not paths.store.is_dir()
            or paths.store.is_symlink() or paths.store.parent.is_symlink()):
        issues["Global memory"] = f"Expected memoryDir: {paths.store}"
    if settings and settings.get("projectsMemoryDir") != "projects-memory":
        issues["Hermes configuration"] = "Expected projectsMemoryDir: projects-memory"
    if check_shared:
        shared = paths.root / "shared"
        issues["Shared knowledge"] = None
        if not all((shared / name).is_file() for name in ("preferences.md", "knowledge.md")):
            issues["Shared knowledge"] = f"Check preferences.md and knowledge.md in {shared}"
    return issues


def schedule(status, host, now):
    night = sync.CONSOLIDATION_HOUR
    hours = (night, *sync.FULL_HOURS) if host == sync.FEDORA else sync.FULL_HOURS
    # Allow one missed fast poll and 15 minutes for full sync and Fedora maintenance.
    cutoff = now - timedelta(minutes=15)
    schedules = {
        "last_fast_sync": (
            f"Every {sync.POLL_MINUTES} min",
            now - timedelta(minutes=2 * sync.POLL_MINUTES),
        ),
        "last_sync": (
            ", ".join(f"{h:02}:00" for h in hours),
            datetime.fromisoformat(sync.due(cutoff, hours)),
        ),
    }
    if host == sync.FEDORA:
        schedules["last_consolidation"] = (
            f"Daily at {night:02}:00", datetime.fromisoformat(sync.due(cutoff, [night]))
        )
    upcoming = next((h for h in hours if h > now.hour), None)
    result = {"next": f"Today {upcoming:02}:00" if upcoming is not None else f"Tomorrow {hours[0]:02}:00"}
    for key, (cadence, earliest) in schedules.items():
        result[key] = {"schedule": cadence}
        try:
            stamp = datetime.fromisoformat(status.get(key))
            recent = earliest <= stamp <= now
        except (ValueError, TypeError):
            continue
        days = (now.date() - stamp.date()).days
        day = {0: "Today", 1: "Yesterday"}.get(days, stamp.date().isoformat())
        result[key].update(
            time=f"{day} {stamp:%H:%M:%S}", recent=recent,
            within_day=now - timedelta(days=1) <= stamp <= now,
        )
    return result


def notes(home, host):
    state = home / ".local/state/notes-sync" / host / "status.json"
    status = read_json(state)
    result = schedule(status, host, datetime.now())
    if state.exists() and not status:
        result["error"] = "Invalid sync status.json"
    elif status.get("error"):
        result["error"] = status["error"]
    result["pending"] = bool(status.get("pending"))
    result["conflicts"] = [
        p for p in status.get("conflicts", []) if isinstance(p, str) and (home / "notes" / p).is_file()
    ]
    try:
        os.chdir(home / "notes")
        sync.check_repo()
        changed = sync.paths("ls-files", "--modified", "--others", "--exclude-standard")
        result["changes"] = sum(sync.eligible(p, host) for p in changed)
    except (OSError, RuntimeError) as error:
        result["repository"] = str(error)
    return result


if __name__ == "__main__":
    home, host = Path.home(), sys.argv[1]
    paths = Paths(home, host)
    verify = sys.argv[2:] == ["verify"]
    result = {"memory": memory(paths, check_shared=not verify)}
    local = paths.agent / "settings.json"
    provider = None if local.is_symlink() else read_json(local).get("defaultProvider")
    result["memory"]["Pi settings"] = None
    if isinstance(provider, str) and provider:
        result["provider"] = provider
    else:
        result["memory"]["Pi settings"] = f"Expected local settings with a default provider: {local}"
    if verify:
        errors = [error for error in result["memory"].values() if error]
        if errors:
            raise SystemExit("\n".join(errors))
        sys.exit(0)
    if sys.argv[2:] == ["notes"]:
        result["notes"] = notes(home, host)
    print(json.dumps(result))
