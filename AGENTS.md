# Development guidelines

Personal dotfiles for macOS, Debian/Ubuntu, and Fedora. Main languages: Lua and shell.

- Install with `./bootstrap`; use `./bootstrap --minimal` for the lightweight setup.
- Manage symlinks with Stow and platform packages with Homebrew, APT, or DNF.
- Neovim uses `vim.pack` (0.12+). Keep the package list in `lua/plugins/init.lua` and revisions in `nvim-pack-lock.json`. In the full profile, group small setups by topic and keep larger setups in separate files under `lua/plugins/`.
- Keep Neovim entry, settings, mappings, and events in `init.lua`, `lua/settings.lua`, `lua/keymaps.lua`, and `lua/autocmds.lua`.
- Lua: use 2-space indentation, local variables, descriptive names, `vim.opt`/`vim.g`, and `pcall()` for error handling. Format with Stylua.
- Run `scripts/check_dotfiles.sh` and test affected workflows, plugin interactions, and macOS compatibility. No global formatter is prescribed for other languages.
- Keep commits small and descriptive. Never commit secrets.
- License new in-house code under the repository's MIT license; preserve third-party licenses and attribution when adapting code.
- Keep Markdown concise: simple technical English, short active sentences, and no repeated context. Preserve commands, behavior, requirements, and uncertainty. Link detailed guides instead of repeating them.
- Update `docs/PLUGINS.md` when installed tools or plugins change.
- When removing, replacing, deprecating, or making a dependency optional, add it to `docs/GONE_BUT_NOT_FORGOTTEN.md`: one table with linked names and short technical descriptions. Avoid duplicates; exclude version, install-method, and file-location changes.
- Keep shell setup in tracked config. Disable installer profile edits and leave generated plugin files ignored.
