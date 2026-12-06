#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Keep temporary td agent windows out of tmux-resurrect layouts."""

import subprocess
import sys
from pathlib import Path


def main(layout: Path) -> None:
    windows = subprocess.check_output(
        [
            "tmux", "list-windows", "-a", "-f", "#{!=:#{@td_agent_session},}",
            "-F", "#{session_name}\t#{window_index}\t:#{window_name}",
        ],
        text=True,
    )
    if not windows:
        return

    tagged = {tuple(line.split("\t", 2)) for line in windows.rstrip("\n").split("\n")}
    rows = layout.read_text().splitlines(keepends=True)
    # Check the saved name too, in case a window index was reused during the save.
    skip = set()
    for row in rows:
        fields = row.split("\t", 4)
        if fields[0] == "window" and tuple(fields[1:4]) in tagged:
            skip.add(tuple(fields[1:3]))

    if skip:
        layout.write_text(
            "".join(
                row
                for row in rows
                if (fields := row.split("\t", 3))[0] not in {"pane", "window"}
                or tuple(fields[1:3]) not in skip
            )
        )


if __name__ == "__main__":
    main(Path(sys.argv[1]))
