#!/usr/bin/env python3
"""Read published Pi sessions for TD and toggle pane dimming. MIT licensed."""

import json
import os
import re
import subprocess
import sys
import unicodedata

SEPARATOR = "\x1f"
FIELDS = (
    "pane_id", "pane_start_command", "pane_title", "@pi_agent_name",
    "@pi_agent_status", "@pi_agent_status_owner", "pane_pipe", "@pi_agent_input_wait",
    "@pi_agent_dimmed", "@pi_agent_progress", "@pi_session_id", "@pi_session_cwd",
    "@pi_session_owner", "@pi_agent_run_state",
)
PANE_FORMAT = SEPARATOR.join("#{" + field + "}" for field in FIELDS)
WORKER = re.compile(r"--review-worker(?:\s|$)")


def tmux(*args):
    return subprocess.check_output(["tmux", *args], text=True, stderr=subprocess.DEVNULL).rstrip("\n")


def alive(pid):
    try:
        number = int(pid)
        if number <= 0:
            return False
        os.kill(number, 0)
        return True
    except (ValueError, TypeError, ProcessLookupError):
        return False
    except PermissionError:
        return True


def clean(text):
    printable = (c if not unicodedata.category(c).startswith("C") or c == "\u200d" else " " for c in str(text))
    return " ".join("".join(printable).split())


def agent_state(pane):
    if alive(pane["@pi_agent_input_wait"]):
        return "BLOCKED"
    owner, _, status = pane["@pi_agent_status"].rpartition(":")
    if owner and owner == pane["@pi_agent_status_owner"] and pane["pane_pipe"] == "1":
        state = {"working": "RUN", "blocked": "BLOCKED", "idle": "WAIT", "done": "WAIT", "error": "ERR"}.get(status)
        if state:
            return state
    state = pane["@pi_agent_run_state"]
    if state in ("RUN", "WAIT") and alive(pane["@pi_session_owner"]):
        return state
    try:
        content = "\n".join(tmux("capture-pane", "-p", "-t", pane["pane_id"]).splitlines()[-7:])
    except subprocess.CalledProcessError:
        return "UNKNOWN"
    if re.search(r"^\s*──\s*[^\s─]+\s+(Working|Retrying|Compacting|Auto-compacting|Summarizing)(?:[\s.(]|$)", content, re.M):
        return "RUN"
    if re.search(r"^\s*(Error:|Retry failed after|No models available)", content, re.M):
        return "ERR"
    return "WAIT" if "──" in content else "UNKNOWN"


def live_pane(row):
    """Discard malformed rows and stale Pi metadata before reading or changing a pane."""
    values = row.split(SEPARATOR)
    if len(values) != len(FIELDS):
        return None
    pane = dict(zip(FIELDS, values))
    if pane["@pi_session_id"] and alive(pane["@pi_session_owner"]):
        return pane
    return None


def toggle_pane_dim(pane_id, session_id):
    pane = live_pane(tmux("display-message", "-p", "-t", pane_id, PANE_FORMAT))
    if not pane or pane["@pi_session_id"] != session_id:
        return
    value = "0" if pane["@pi_agent_dimmed"] == "1" else "1"
    tmux("set-option", "-pt", pane_id, "@pi_agent_dimmed", value)


def pin_lines(raw):
    try:
        snapshot = json.loads(raw)
        if not alive(snapshot["pid"]):
            raise ValueError("Publisher exited")
        plan = snapshot["plan"]
        if plan is None:
            return ["No pinned progress"]
        lines = [clean(plan["goal"])]
        glyph = {"done": "✓", "current": "▶", "pending": "○"}
        for item in plan["milestones"]:
            label = clean(item["label"])
            # Older Pi snapshots put a category emoji before the label.
            head, _, rest = label.partition(" ")
            if rest and head.rstrip("\ufe0f") in {"🔍", "📦", "👀", "🚀", "📝"}:
                label = rest
            lines.append(f"{glyph[item['status']]} {label}")
            if item["status"] != "done":
                for task in item.get("tasks", []):
                    lines.append(f"  {glyph[task['status']]} {clean(task['label'])}")
        if plan.get("blocker"):
            lines.append(f"! Blocked: {clean(plan['blocker'])}")
        return lines
    except (ValueError, TypeError, KeyError):
        return ["Progress unavailable", "Run /reload in Pi"]


def published_sessions():
    for row in tmux("list-panes", "-a", "-F", PANE_FORMAT).splitlines():
        pane = live_pane(row)
        if pane and not WORKER.search(pane["pane_start_command"]):
            yield pane


def td_sessions():
    print(json.dumps([{
        "id": pane["@pi_session_id"],
        "pane": pane["pane_id"],
        "state": agent_state(pane),
        "dimmed": pane["@pi_agent_dimmed"] == "1",
        "pin": pin_lines(pane["@pi_agent_progress"]),
    } for pane in published_sessions()]))


def select_session():
    choices = {}
    for pane in published_sessions():
        worktree = pane["@pi_session_cwd"]
        if not worktree:
            continue
        name = clean(pane["@pi_agent_name"] or pane["pane_title"] or pane["pane_id"])
        session = pane["@pi_session_id"]
        label = f'{name}  {clean(worktree)}  {clean(session)}  {pane["pane_id"]}'
        choices[label] = {"session_id": session, "worktree": worktree, "name": name}
    result = subprocess.run(
        ["fzf", "--no-multi", "--prompt=Link Pi session > "],
        input="\n".join(choices), text=True, stdout=subprocess.PIPE,
    )
    if result.returncode == 0:
        print(json.dumps(choices[result.stdout.rstrip("\n")]))
    elif result.returncode not in (1, 130):
        raise SystemExit(result.returncode)


if __name__ == "__main__":
    if sys.argv[1:] == ["--td-sessions"]:
        td_sessions()
    elif sys.argv[1:] == ["--select-session"]:
        select_session()
    elif len(sys.argv) == 4 and sys.argv[1] == "--toggle-dim":
        toggle_pane_dim(*sys.argv[2:])
    else:
        raise SystemExit("Expected --td-sessions, --select-session or --toggle-dim PANE SESSION")
