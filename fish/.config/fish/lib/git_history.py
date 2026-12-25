"""Attach Git labels to Fish history without storing a second copy of commands."""

import hashlib
import os
from pathlib import Path
import sys
import unicodedata


def entry_key(entry):
    return hashlib.sha256(entry).hexdigest().encode()


def save_label(file, entry, location, branch):
    home = str(Path.home())
    if branch:
        location = f"{location}:{branch}"
    elif location == home or location.startswith(home + "/"):
        location = "~" + location[len(home):]
    label = "".join(c if c.isprintable() else "?" for c in location)
    try:
        file.parent.mkdir(parents=True, exist_ok=True)
        fd = os.open(file, os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600)
        with os.fdopen(fd, "ab") as log:
            command = entry.partition(b"\t")[2]
            log.write(b"\t".join((entry_key(entry), os.fsencode(label), entry_key(command))) + b"\n")
    except OSError:
        pass


def shorten_label(label):
    chars = []
    for char in os.fsdecode(label):
        wide = unicodedata.east_asian_width(char) in {"W", "F"}
        chars.append((char, 0 if unicodedata.combining(char) else 1 + wide))
    if sum(cells for _, cells in chars) <= 30:
        return label

    def take(chars, budget):
        result = []
        for char, cells in chars:
            budget -= cells
            if budget < 0:
                break
            result.append(char)
        return "".join(result)

    return os.fsencode(take(chars, 19) + "…" + take(reversed(chars), 10)[::-1])


def show_history(file):
    columns = os.environ.get("FISH_GIT_HISTORY_COLUMNS")
    right = columns == "right"
    ansi = right or os.environ.get("FISH_GIT_HISTORY_ANSI") == "1"
    if right:
        try:
            width = os.get_terminal_size(sys.stderr.fileno()).columns
        except OSError:
            width = 80
        # Force overflow so fzf can pin the last field to the right edge.
        gap = b" " * width
    entry_labels = {}
    command_labels = {}
    try:
        with file.open("rb") as log:
            for line in log:
                entry_digest, sep, rest = line.rstrip(b"\n").partition(b"\t")
                if not sep:
                    continue
                label, _, command_digest = rest.partition(b"\t")
                entry_labels[entry_digest] = label
                # Older records only have the timestamped entry digest.
                if command_digest:
                    command_labels.setdefault(command_digest, {}).setdefault(label, None)
    except OSError:
        pass

    output = sys.stdout.buffer
    for entry in sys.stdin.buffer.read().split(b"\0"):
        _, sep, command = entry.partition(b"\t")
        if not sep:
            continue
        latest = entry_labels.get(entry_key(entry), b"")
        # Fish returns one entry per command. Expand it using recorded Git contexts.
        labels = dict.fromkeys((latest, *command_labels.get(entry_key(command), ())))
        for label in labels:
            label = label or b"unknown"
            display = shorten_label(label) if right else label
            if ansi:
                display = b"\x1b[2m" + display + b"\x1b[0m"
            fields = [display]
            # Older open shells still expect their original field count.
            if columns:
                fields.append(label)
            if right:
                visible_command = command.replace(b"\t", b" ").replace(b"\n", b" ")
                fields.append(visible_command + gap)
            output.write(b"\t".join((*fields, command)) + b"\0")


if __name__ == "__main__":
    context_file = Path(sys.argv[1])
    if len(sys.argv) > 2:
        save_label(context_file, sys.stdin.buffer.read(), *sys.argv[2:])
    else:
        show_history(context_file)
