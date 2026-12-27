# Paper

Dotfiles Stow the checked-in theme files. Edit `palette.toml`, then run `python3 stow/shared/paper/build.py` from the repository root (Python 3.11+). Use `--check` to verify the generated files. Reload Kitty, tmux, and Neovim, and restart Fish, Pi, and td to see changes. Reopen the review popup to load its generated `review-tui.json` port.

## Terminal icons

[`icons.json`](.config/paper/icons.json) catalogs the fixed icons we choose for Pi, td, the review UIs, and tmux. Stow installs it at `~/.config/paper/icons.json`. Edit it directly; the palette generator does not manage it.

Look up icons by category and meaning, such as `progress.done`, `roles.agent`, or `td_projects.work`. Meanings can share a glyph without sharing a key. Keep status data separate from its display glyph. Layout borders, keyboard labels, and plugin-managed file-type icons are outside this catalog. Do not add literal fallback glyphs to renderers; use the installed catalog or the repository copy.

Pi, td, Diffview, and Review TUI read the catalog on startup. tmux uses the generated `icons.sh` and `tmux.conf` adapters. After editing icons used by tmux, run `python3 stow/shared/paper/build.py`. Restart the affected tools (or run `/reload` in Pi) to pick up changes.
