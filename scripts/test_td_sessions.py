"""TD reads only live, published Pi sessions and dims by session identity."""

import os
from pathlib import Path
import runpy
import unittest
from unittest.mock import patch

sessions = runpy.run_path(str(Path(__file__).resolve().parents[1] / "tmux/.tmux/td-sessions.py"))


def row(**fields):
    pane = {"pane_id": "%1", "@pi_session_id": "example", "@pi_session_owner": str(os.getpid()),
            "@pi_agent_run_state": "WAIT", **fields}
    return sessions["SEPARATOR"].join(pane.get(key, "") for key in sessions["FIELDS"])


class SessionTests(unittest.TestCase):
    def test_only_live_non_worker_sessions(self):
        panes = [row(), row(**{"@pi_session_owner": ""}), row(**{"@pi_session_id": ""}),
                 row(pane_start_command="pi --review-worker --session child")]
        with patch("subprocess.check_output", return_value="\n".join(panes)) as tmux:
            self.assertEqual(len(list(sessions["published_sessions"]())), 1)
            tmux.assert_called_once()

    def test_reused_pane_is_not_dimmed(self):
        with patch("subprocess.check_output", return_value=row()) as tmux:
            sessions["toggle_pane_dim"]("%1", "other")
            tmux.assert_called_once()

    def test_only_explicit_dim_is_restored(self):
        for current, expected in [("", "1"), ("bright:100", "1"), ("1", "0")]:
            with patch("subprocess.check_output", return_value=row(**{"@pi_agent_dimmed": current})) as tmux:
                sessions["toggle_pane_dim"]("%1", "example")
                self.assertEqual(tmux.call_args.args[0][-2:], ["@pi_agent_dimmed", expected])
