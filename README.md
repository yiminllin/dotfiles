# Dotfiles

Neovim, Fish, tmux, and Kitty configuration for macOS, Debian/Ubuntu, and Fedora.
See [installed tools](PLUGINS.md) and [past tools](GONE_BUT_NOT_FORGOTTEN.md).

Original code and configuration use the [MIT license](LICENSE).
Third-party material retains its own license and notices.

## Install

On macOS, install the Xcode Command Line Tools first. Use HTTPS to clone without an SSH key.

```bash
git clone https://github.com/yiminllin/dotfiles.git ~/dotfiles
cd ~/dotfiles
./bootstrap  # or ./bootstrap --minimal
```

Bootstrap shows the current tool, stage times and remaining steps. Set `NO_COLOR=1` to hide icons and colors. Install, sync and update logs stay private under `~/.local/state/dotfiles/` for 30 days.
If a stage fails, fix the reported error and rerun `./bootstrap`. If installation finishes with unresolved checks, run `dotfiles doctor`. The first scheduled sync may still be pending.

Bootstrap upgrades installed Homebrew casks and installs missing ones. If a font file already exists outside Homebrew, bootstrap skips that cask without replacing the file.

On first install, enter a unique host name or pass `--host home-mac` after any
`--minimal` flag. Use lowercase letters and digits separated by single hyphens.
Reinstalls keep the name in `~/.config/dotfiles/host`. To rename it, edit that
file and start a fresh login session. Fish exports `DOTFILES_HOST` unless already
set. The `fs` launcher sets `work-fs` inside the container. Run `dotfiles doctor`
to see the effective name.

On the four named hosts, bootstrap tries the existing `~/notes` remote first. It fast-forwards a clean checkout. During the first Pi project import, it also tries to fast-forward with unrelated local edits. Git stops on overlapping edits.

For a new clone or an access failure, bootstrap reuses a `yiminllin` GitHub CLI login (including `~/.config/gh-notes`) or prompts you to sign in with `~/.config/gh-personal`. It verifies write access before setting up HTTPS for `~/notes` and the matching `~/dotfiles` checkout. Git uses a local credential helper, not a token in the remote URL. Your default GitHub login and global Git and SSH settings stay unchanged.

After system packages and Node, bootstrap installs Pi. It reuses configured credentials. If credentials are missing, open the device link in any browser and enter the code. Unattended installs require GitHub access and defer Pi login. To sign in later, run `pi auth login openai-codex --no-browser`.

Full installs update stable Rust for Cargo tools without changing your default toolchain.

```text
./bootstrap
    │
    ├── Install Rust if missing
    ├── Build ~/.local/bin/dotfiles
    │
    └── dotfiles install
            ├── Detect platform
            ├── Read setup.toml
            ├── Install system packages
            │
            ├── Full (default)
            │   ├── Install Node and Pi, then check Pi sign-in
            │   ├── Prepare private notes with GitHub
            │   ├── Install desktop tools, runtimes and CLI tools
            │   ├── Stow configs
            │   ├── Set up language servers, tmux plugins and notes sync
            │   └── Report setup health
            │
            └── Minimal (--minimal)
                ├── Install fzf
                └── Stow lightweight Fish, Neovim and tmux configs
```

| Setup                                         | Command                               |
| --------------------------------------------- | ------------------------------------- |
| Optional full TeX distribution                | `dotfiles install tex`                |
| Local validation                              | `scripts/check_dotfiles.sh`           |
| GitHub authentication                         | `gh auth login`                       |
| Git pre-push hook                             | `git config core.hooksPath .githooks` |

The full setup backs up conflicts under `~/.dotfiles-backups/`. The minimal setup
backs up conflicting files and directories in place with a `.bak.<pid>` suffix.
On macOS, use `chsh -s /bin/bash` for the login shell; Bash starts Fish.
Kitty opens scrollback with Ctrl+Shift+H using Neovim 0.12 or newer. It does not load plugins.
Both Neovim profiles require Neovim 0.12 or newer. Open `nvim` once to install
pinned plugins. The full profile builds Tree-sitter
parsers and needs `tree-sitter` CLI 0.26.1+ and a C compiler. Run `:checkhealth`
to check your setup.

The full setup installs [Neovim language servers](PLUGINS.md#language-servers), including Julia.
To retry just this step, run `nvim --headless -u NONE -i NONE -l scripts/install_nvim_lsp.lua`.

For Ubuntu containers, install Git first with `apt update -y && apt upgrade -y && apt install -y git`.
To test in a container: `docker run -it -v ~/dotfiles:/root/dotfiles ubuntu bash`.

## Daily use

Start `tmux`. Prefix is Ctrl-Space.

| Action                               | Command / key                                |
| ------------------------------------ | -------------------------------------------- |
| Select home (`~`) or a Git workspace | prefix + f                                   |
| Open tasks                           | prefix + t or `td` ([guide](td/README.md))   |
| Open current Pi session's task       | prefix + t                                   |
| Open or resume a task agent          | `c` in TD; `C` to link a session             |
| Toggle agent dimming                 | `d` on TD Board                              |
| Start Pi                             | `pi`, then `/login`                          |
| Reload Pi configuration              | `/reload`                                    |
| Cycle Pi models                      | Ctrl-P / Ctrl-Shift-P or Alt-] / Alt-[       |
| Open or prompt the Pi pane           | Neovim `<leader>cp`                          |
| Review a branch or PR                | `review [PR-number-or-URL]`                  |

Stow links Pi resources from `pi/.pi/agent/` into `~/.pi/agent/`. Bootstrap and restow generate a private `settings.json` there. They update top-level defaults that still match the previous template and preserve local edits. Device IDs, changelog versions, credentials and sessions stay local.
For Pi-only setup: `npm install -g --ignore-scripts @earendil-works/pi-coding-agent`,
then run `dotfiles restow pi` from `~/dotfiles`.
Clone notes first. Each host writes Hermes Markdown and project skills in
`~/notes/pi-memory/hosts/<host>/`. Global skills stay in `~/notes/pi-memory/skills/`.
The SQLite index and generated config stay under `~/.local/state/pi-memory/hosts/<host>/`.
If `~/.pi/agent/projects-memory/` is a real directory, close Pi before applying configuration.
Full bootstrap, full-profile sync and restow, and `dotfiles restow pi` import local projects on supported hosts.
Before import, setup fast-forwards `~/notes`, checks for conflicts, copies and verifies the files,
then links the host store. It keeps the original directory under `~/.pi/agent/.pi-memory-backup-*/`.
Staged notes changes or conflicting files stop the import. Restow requires an existing notes checkout
for import. It never starts login or enables automatic sync. Once linked, restow works offline.
Setup backs up an unchanged Hermes template only if no legacy data is present. If the tracked template links to this host's generated configuration, setup verifies it against the committed template before restoring the file and linking the agent configuration.
For the original notes-backed setup, close all Pi sessions and run
`python3 ~/dotfiles/scripts/setup_pi_memory.py --migrate` once. Restow does not convert this legacy layout.
See [shared knowledge](pi/.pi/agent/extensions/shared-knowledge/README.md) for the proposal process.
Check Pi offline with `pi --offline --version`.
The pre-push hook requires Pi and blocks if inventory verification fails or `PLUGINS.md` needs a commit.

## Notes sync

Full bootstrap enables automatic commits and pushes to `yiminllin/notes` on the four named hosts. Use Git 2.39 or newer and noninteractive access to `main`. Minimal installs skip sync.

- From `~/dotfiles`, run `dotfiles install notes` to prepare `~/notes` and enable sync without reinstalling other tools.
- To stop sync across reinstalls, put `disabled` in `~/.config/dotfiles/notes-sync`.

macOS uses launchd. Keep tmux running on `work-fs`. On `home-fedora`, bootstrap enables a systemd timer and lingering so all user services can run without login. Stopping sync does not disable lingering.

The scheduler checks every 15 minutes. It syncs at 08:00 and 20:00 local time, catches up once after downtime and retries failed runs. At 03:00, `home-fedora` also syncs and sends screened memory changes to the configured Pi model for [local proposals](pi/.pi/agent/extensions/shared-knowledge/README.md). It never applies them automatically.

Each host publishes its own task log, scratchpad, Pi history and `projects/<repo>/drafts/<host>/` Markdown. Only Fedora publishes shared knowledge and global skills. Shared documents and review archives keep stable paths. If edits conflict in `docs/` or a project, sync keeps the remote document in place and saves the local copy under the corresponding `conflicts/<host>/<commit>/`. Concurrent review JSON edits always use separate copies. Check `dotfiles doctor` for copies and failures.

Sync skips generated reports and artifacts. Staged changes, unpublished manual commits, eligible deletions, suspected credentials and conflicting host histories stop sync. Screening cannot detect every secret. Keep private data outside synced paths.

## Keyboard setup

Map Caps Lock to Escape on tap and Control on hold.
On Fedora, after installing keyd:

```bash
sudo systemctl daemon-reload
sudo systemctl enable keyd
sudo systemctl start keyd
sudo keyd reload
```

On macOS, use [Karabiner-Elements](https://karabiner-elements.pqrs.org/) with the
[Caps Lock modification](https://ke-complex-modifications.pqrs.org/?q=caps#tap4caps_hold4ctrl).
On Fedora, set Resize Window to Cmd + Shift + \.

## Dotfiles CLI

Run these commands from `~/dotfiles`. To rebuild only the CLI, run
`cargo install --locked --path dotfiles-cli --root "$HOME/.local"`.

| Command | Action |
| --- | --- |
| `dotfiles doctor` | Check local workspace health without changes. Show scheduler status, the last successful sync, Pi memory, tools, links and plugins. Expand failures with repair steps. |
| `dotfiles restow` | Reapply and verify the active configuration. Use `dotfiles restow pi` for Pi configuration and memory only. |
| `dotfiles install` | Install the full setup. Add `--minimal` for the lightweight setup. |
| `dotfiles install notes` | Prepare the private notes checkout and enable [automatic sync](#notes-sync). |
| `dotfiles update` | Update OS packages, Rust, Go tools, Cargo tools, uv tools, Node, Pi and tmux plugins (full only). |
| `dotfiles sync` | Fast-forward dotfiles, refresh the CLI, reapply configuration, restore pinned Neovim plugins, reload running tmux and run doctor. Full setups also refresh local tools and install missing language servers. |

The CLI detects the setup from Neovim, Fish or tmux links, in that order.

Sync rebuilds the CLI and local Rust tools only when source files, Cargo manifests, lockfiles or embedded Paper assets change, an executable is missing, or the local cache is empty. After a CLI rebuild, the new binary finishes the same sync without pulling again. `dotfiles update` upgrades external dependencies only.

Edit [setup.toml](setup.toml) to change packages, Stow links or doctor checks.
`[system]` and `[minimal]` select packages by manager: APT, DNF or Homebrew (formulae and casks).
`[tools]` lists full setup tools from Cargo, uv, Go and local Rust crates.
Run `dotfiles install NAME` to install only the packages in `[optional.NAME]`.

## Updates

Sync requires a fast-forward pull. The full setup also rebuilds the local Rust tools
in `tools.cargo_local` and installs missing language servers. Every sync checks active Neovim plugins against
the lockfile and restores only mismatched revisions. To choose new
plugin revisions, run `:lua vim.pack.update()`, review and write the update
buffer, then commit that profile's `nvim-pack-lock.json`.
Bootstrap records each successful Go, Cargo and uv tool install in `~/.cache/dotfiles/`. It skips recorded tools only when the executable still exists. Local builds run on every install.
Set `DOTFILES_RUN_ONCHANGE_FORCE=1` or remove a matching cache stamp to rerun a skipped step.
