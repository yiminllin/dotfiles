"""Keep Pi's writable settings separate from the defaults in Git."""

import json
import os
from pathlib import Path
import tempfile

REPO = Path(__file__).resolve().parents[2]
DEFAULTS = REPO / "stow/full/pi/.pi/agent/settings.json"
RUNTIME = {"deviceId", "lastChangelogVersion", "extensionChangelogVersions"}


def agent_dir(home):
    return Path(os.getenv("PI_CODING_AGENT_DIR") or home / ".pi/agent").expanduser().absolute()


def read_settings(path):
    data = json.loads(path.read_text())
    if not isinstance(data, dict):
        raise SystemExit(f"Expected a JSON object in {path}")
    return data


def write_settings(path, data):
    with tempfile.TemporaryDirectory(dir=path.parent) as folder:
        pending = Path(folder) / path.name
        pending.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n")
        pending.chmod(0o600)
        pending.replace(path)


def setup_settings(agent):
    location = agent.resolve()
    if agent.is_symlink() or REPO in location.parents or location == REPO:
        raise SystemExit(f"Refusing to write Pi settings in {agent}")
    agent.mkdir(parents=True, exist_ok=True)
    local = agent / "settings.json"
    previous = agent / ".dotfiles-defaults.json"
    if DEFAULTS.is_symlink() or previous.is_symlink():
        raise SystemExit("Unexpected Pi defaults link")
    if local.is_symlink() and local.resolve() != DEFAULTS:
        raise SystemExit(f"Unexpected Pi settings link: {local}")

    defaults = read_settings(DEFAULTS)
    for key in RUNTIME:
        defaults.pop(key, None)
    current = read_settings(local) if local.exists() else {}
    old = read_settings(previous) if previous.exists() else {}
    # Update only defaults the user has not customized. Pi owns all other keys.
    merged = dict(current)
    for key in old.keys() - defaults.keys() - RUNTIME:
        if current.get(key) == old[key]:
            merged.pop(key, None)
    for key, value in defaults.items():
        if key not in current or (key in old and current[key] == old[key]):
            merged[key] = value
    if local.is_symlink() or merged != current:
        write_settings(local, merged)
    if old != defaults:
        write_settings(previous, defaults)
    return merged


if __name__ == "__main__":
    print(setup_settings(agent_dir(Path.home()))["defaultProvider"])
