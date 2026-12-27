#!/usr/bin/env bash
# Offline launcher, worker, UI, and real Diffview checks. No provider or GitHub calls.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../../../../../.."
export TMPDIR="$PWD/.pi/review-test-tmp"
mkdir -p "$TMPDIR"
fish -n stow/full/fish/.config/fish/functions/review.fish
python3 stow/full/fish/.config/fish/tests/review_cli.py
node stow/full/pi/.pi/agent/extensions/review-service/test.mjs
export XDG_STATE_HOME="$TMPDIR/state"
for suite in agent anchor workflow guide chunks integration tui; do
  nvim --headless -u NONE -i NONE -l "stow/full/nvim/.config/nvim/tests/diffview_review_${suite}.lua"
done
git diff --check
