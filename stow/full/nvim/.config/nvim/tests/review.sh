#!/usr/bin/env bash
# Offline launcher, worker, UI, and real Diffview checks. No provider or GitHub calls.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../../../../../.."
export TMPDIR="$PWD/.pi/review-test-tmp"
mkdir -p "$TMPDIR"
node stow/full/pi/.pi/agent/extensions/review-service/test.mjs
# Prefer this checkout over the installed Neovim configuration.
export XDG_CONFIG_HOME="$PWD/stow/full/nvim/.config" XDG_STATE_HOME="$TMPDIR/state"
export PATH="$PWD/tools/review-tui/target/debug:$PWD/tools/td/target/debug:$PATH"
for suite in agent anchor workflow guide chunks integration task tui; do
  nvim --headless -u NONE -i NONE -l "stow/full/nvim/.config/nvim/tests/diffview_review_${suite}.lua"
done
git diff --check
