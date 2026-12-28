# Dotfiles Plugins & CLI Tools Summary

## Neovim Plugins

| Category | Plugin | Purpose | Config File |
| ---------- | ---------------- | --------- | ------------- |
| Essential/Core | `vim.pack` | Built-in plugin manager | [plugins/init.lua](../stow/full/nvim/.config/nvim/lua/plugins/init.lua) |
| Essential/Core | nvim-lspconfig | LSP configuration | [lsp.lua](../stow/full/nvim/.config/nvim/lua/plugins/lsp.lua) |
| Essential/Core | mason.nvim | LSP/tool installer | [lsp.lua](../stow/full/nvim/.config/nvim/lua/plugins/lsp.lua) |
| Essential/Core | mini.hipatterns | Highlight patterns in text | [editing.lua](../stow/full/nvim/.config/nvim/lua/plugins/editing.lua) |
| Essential/Core | nvim-treesitter | Syntax highlighting & parsing | [treesitter.lua](../stow/full/nvim/.config/nvim/lua/plugins/treesitter.lua) |
| Essential/Core | nvim-treesitter-context | Show code context | [treesitter.lua](../stow/full/nvim/.config/nvim/lua/plugins/treesitter.lua) |
| Essential/Core | snacks.nvim | Picker, explorer, indent guides, smooth scrolling and Zen mode | [snacks.lua](../stow/full/nvim/.config/nvim/lua/plugins/snacks.lua) |
| Essential/Core | trouble.nvim | Diagnostics & quickfix list | [ui.lua](../stow/full/nvim/.config/nvim/lua/plugins/ui.lua) |
| Essential/Core | aerial.nvim | Code outline/symbol navigator | [ui.lua](../stow/full/nvim/.config/nvim/lua/plugins/ui.lua) |
| Essential/Core | plenary.nvim | Lua utility library | [git.lua](../stow/full/nvim/.config/nvim/lua/plugins/git.lua), [editing.lua](../stow/full/nvim/.config/nvim/lua/plugins/editing.lua) |
| Essential/Core | nvim-web-devicons | File icons | Multiple plugins |
| Essential/Core | vim-tmux-navigator | Seamless stow/full/tmux/vim navigation | [plugins/init.lua](../stow/full/nvim/.config/nvim/lua/plugins/init.lua) |
| Essential/Core | persistence.nvim | Session management | [ui.lua](../stow/full/nvim/.config/nvim/lua/plugins/ui.lua) |
| Editing | conform.nvim | Code formatter | [editing.lua](../stow/full/nvim/.config/nvim/lua/plugins/editing.lua) |
| Editing | nvim-autopairs | Auto-close brackets | [editing.lua](../stow/full/nvim/.config/nvim/lua/plugins/editing.lua) |
| Editing | which-key.nvim | Keymap helper | [ui.lua](../stow/full/nvim/.config/nvim/lua/plugins/ui.lua) |
| Editing | todo-comments.nvim | Highlight TODO/FIXME | [editing.lua](../stow/full/nvim/.config/nvim/lua/plugins/editing.lua) |
| Editing | vim-sleuth | Auto-detect indentation | [plugins/init.lua](../stow/full/nvim/.config/nvim/lua/plugins/init.lua) |
| Editing | venn.nvim | ASCII diagram drawing | [editing.lua](../stow/full/nvim/.config/nvim/lua/plugins/editing.lua) |
| Editing | debugprint.nvim | Debug print statements | [editing.lua](../stow/full/nvim/.config/nvim/lua/plugins/editing.lua) |
| Editing | render-markdown.nvim | Render Markdown in the editing buffer | [editing.lua](../stow/full/nvim/.config/nvim/lua/plugins/editing.lua) |
| Git | gitsigns.nvim | Git signs in gutter | [git.lua](../stow/full/nvim/.config/nvim/lua/plugins/git.lua) |
| Git | diffview.nvim | Diff viewer with [code-centered guides and parallel Pi threads](../stow/full/nvim/.config/nvim/REVIEW.md) | [diffview.lua](../stow/full/nvim/.config/nvim/lua/plugins/diffview.lua) |
| Git | gitlinker.nvim | Generate git links | [git.lua](../stow/full/nvim/.config/nvim/lua/plugins/git.lua) |
| UI/Visual | Paper | Shared light theme | [paper](../stow/shared/paper/README.md) |
| UI/Visual | lualine.nvim | Status line | [ui.lua](../stow/full/nvim/.config/nvim/lua/plugins/ui.lua) |
| UI/Visual | nvim-colorizer.lua | Color code highlighting | [ui.lua](../stow/full/nvim/.config/nvim/lua/plugins/ui.lua) |
| UI/Visual | oil.nvim | File browser | [ui.lua](../stow/full/nvim/.config/nvim/lua/plugins/ui.lua) |
| Languages | godbolt.nvim | Compiler explorer integration | [editing.lua](../stow/full/nvim/.config/nvim/lua/plugins/editing.lua) |

---

## CLI Tools

### Rust Tools (via Cargo)

| Tool | Purpose | Install File |
| ------ | --------- | -------------- |
| ripgrep | Fast grep replacement | [cargo](../setup.toml) |
| fd-find | Fast find replacement | [cargo](../setup.toml) |
| bat | Cat with syntax highlighting | [cargo](../setup.toml) |
| eza | Modern ls replacement | [cargo](../setup.toml) |
| git-delta | Better git diff | [cargo](../setup.toml) |
| du-dust | Disk usage analyzer | [cargo](../setup.toml) |
| fish-git-history | Save worktree labels for Fish Ctrl+R | [fish-tools](../tools/fish-tools), [cargo_local](../setup.toml) |
| td | Task Board and Table with isolated development and PR review workspaces | [cargo_local](../setup.toml), [tools/td/README.md](../tools/td/README.md) |
| td-status-server | Share live agent status between hosts (home-fedora only) | [td_status.rs](../tools/dotfiles-cli/src/td_status.rs), [README](../tools/td-status-server/README.md) |
| review-tui | Docked Guide and Threads for Diffview reviews | [cargo_local](../setup.toml), [REVIEW.md](../stow/full/nvim/.config/nvim/REVIEW.md) |
| tex2text | LaTeX to plain text with stacked fractions and inline scripts | [cargo_local](../setup.toml) |

### Python Tools

| Tool | Purpose | Install File |
| ------ | --------- | -------------- |
| visidata | CSV/data visualization & editing | [uv](../setup.toml) |

### System Packages

| Category | Tool | Purpose | Install File |
| ---------- | ------ | --------- | -------------- |
| Essential | tmux | Terminal multiplexer | [install.rs](../tools/dotfiles-cli/src/install.rs) (latest upstream), [minimal](../setup.toml) (system package) |
| Essential | neovim | Text editor | [brew, apt, dnf](../setup.toml) |
| Essential | fish | Shell | [brew, apt, dnf](../setup.toml) |
| Essential | curl | HTTP client | [brew, apt, dnf](../setup.toml) |
| Essential | stow | Symlink manager | [brew, apt, dnf](../setup.toml) |
| Essential | unzip | Archive extractor | [brew, apt, dnf](../setup.toml) |
| Utilities | btop | System monitor | [brew, apt, dnf](../setup.toml) |
| Utilities | nvtop | GPU monitor | [brew, dnf](../setup.toml) |
| Utilities | gh | GitHub CLI | [brew, apt, dnf](../setup.toml) |
| Utilities | jq | Filter Jira results for the Fish picker | [brew, apt, dnf](../setup.toml) |
| Clipboard | xsel | X11 clipboard (Linux) | [apt, dnf](../setup.toml) |
| Clipboard | xclip | X11 clipboard (Linux) | [apt, dnf](../setup.toml) |
| Clipboard | wl-clipboard | Wayland clipboard (Fedora) | [dnf](../setup.toml) |
| Web | [Nginx](https://nginx.org/) | Serve website files | [dnf](../setup.toml) |

---

## Languages & Development Tools

### Language Runtimes

| Language | Tool | Install Method |
| ---------- | ------ | ---------------- |
| Rust | rustup | [bootstrap](../bootstrap) |
| Julia | juliaup | [install.rs](../tools/dotfiles-cli/src/install.rs) |
| Node.js | fnm (Fast Node Manager) | [install.rs](../tools/dotfiles-cli/src/install.rs) |
| Python | uv | [install.rs](../tools/dotfiles-cli/src/install.rs) |
| Python | python@3.12 | [brew](../setup.toml) |

### Language Servers

The full installer and Neovim share [one server list](../stow/full/nvim/.config/nvim/lua/lsp_servers.lua).
Mason installs missing servers except Julia. If `clangd` is on `PATH`, the installer skips it.
An existing Mason copy still takes precedence in Neovim.
Julia installs `LanguageServer.jl` in `@nvim-lspconfig` unless it is already on the load path.

To install the optional formatters and linters, run this in Neovim:

```vim
:MasonInstall stylua prettier ruff
```

| Language | LSP | Purpose |
| ---------- | ----- | --------- |
| C/C++ | clangd | C/C++ language server |
| Lua | lua_ls | Lua language server |
| Julia | julials | Julia language server |
| Rust | rust_analyzer | Rust language server |
| Python | pyright | Python language server |
| Markdown | marksman | Markdown language server |

### Formatters & Linters

| Tool | Purpose | Install Method |
| ------ | --------- | ---------------- |
| stylua | Lua formatter | Via Mason |
| clang-format | C/C++ formatter | Via Mason, [brew, apt, dnf](../setup.toml) |
| ruff | Python formatter | Via Mason |
| rustfmt | Rust formatter | Via rustup ([bootstrap](../bootstrap)) |
| prettier | Multi-language formatter | Via Mason |

### Build Tools & Compilers

| Tool | Purpose | Install Method |
| ------ | --------- | ---------------- |
| cmake | Build system generator | [dnf](../setup.toml) |
| llvm/clang | C/C++ compiler | [brew, dnf](../setup.toml) |
| gcc/gcc-c++ | C/C++ compiler | [apt, dnf](../setup.toml) |
| make | Build automation | [apt, dnf](../setup.toml) |

### Dependencies

| Tool | Purpose | Install Method |
|------|---------|----------------|
| pkg-config/pkgconf-pkg-config | Build dependency metadata lookup | [apt, dnf](../setup.toml) |
| libfontconfig1-dev/fontconfig-devel | Fontconfig development files | [apt, dnf](../setup.toml) |
| uuid-dev/libuuid-devel | UUID development files | [apt, dnf](../setup.toml) |

### Optional Document Tools

| Tool | Purpose | Install Method |
|------|---------|----------------|
| MacTeX / TeX Live | Full TeX distribution; excluded from the default installation | Run `dotfiles install tex` ([optional.tex](../setup.toml)) |

### Fonts

| Font | Purpose | Install Method |
|------|---------|----------------|
| CommitMono Nerd Font | Nerd font with icons | [cask](../setup.toml), [install.rs](../tools/dotfiles-cli/src/install.rs) (Fedora) |
| [Ioskeley Mono Term Nerd Font](https://github.com/ahatem/IoskeleyMono) | Kitty font with terminal glyphs and Nerd Font icons | [cask](../setup.toml) |

---

## Tmux Plugins

| Plugin | Purpose | Config File |
| -------- | --------- | ------------- |
| tpm | Tmux Plugin Manager | [.tmux.conf](../stow/full/tmux/.tmux.conf) |
| vim-tmux-navigator | Seamless vim/tmux navigation | [.tmux.conf](../stow/full/tmux/.tmux.conf) |

---

## Additional Tools

| Tool | Purpose | Install Method |
| ------ | --------- | ---------------- |
| kitty | Terminal emulator | [install.rs](../tools/dotfiles-cli/src/install.rs) |
| tmux file hints | `prefix + e`: open visible paths and `file://` hyperlinks in Neovim on the tmux host; requires Python 3 | [tmux_file_hints.py](../scripts/tmux_file_hints.py), [.tmux.conf](../stow/full/tmux/.tmux.conf) |
| fzf | Fuzzy finder | [install.rs](../tools/dotfiles-cli/src/install.rs) |
| Pi (`@earendil-works/pi-coding-agent`) | AI coding agent; skills, prompts, Neovim/tmux/Fish workflows, and pre-push documentation check | [packages.rs](../tools/dotfiles-cli/src/packages.rs), [stow/full/pi/.pi/agent](../stow/full/pi/.pi/agent) |
| [Claude Code](https://code.claude.com/docs/en/setup) | Claude coding CLI and Claude Pro sign-in for Pi Claude Bridge | [tools.rs](../tools/dotfiles-cli/src/install/tools.rs) |
| [Pi Claude Bridge](https://github.com/elidickinson/pi-claude-bridge) | Claude models in Pi through the Claude Code login | [stow/full/pi/.pi/agent/settings.json](../stow/full/pi/.pi/agent/settings.json) |
| Pi BTW | Ephemeral side questions without interrupting the main session | [stow/full/pi/.pi/agent/settings.json](../stow/full/pi/.pi/agent/settings.json) |
| Pi Quiet Tools (`pi-quiet-tools`) | Compact tool output and richer edit/write diffs | [stow/full/pi/.pi/agent/settings.json](../stow/full/pi/.pi/agent/settings.json) |
| Pi Codemode Index (local extension) | Replace large Codemode previews with line ranges in the saved output | [extension](../stow/full/pi/.pi/agent/lib/codemode-index.ts) |
| Pi Web Access | Web search, content extraction, GitHub cloning, and video understanding | [stow/full/pi/.pi/agent/settings.json](../stow/full/pi/.pi/agent/settings.json) |
| [Pi Usage](https://pi.dev/packages/@patrick-lindemann/pi-usage) | Live subscription limits and reset times for signed-in Codex, Claude Code, and OpenCode Go accounts. Use `/usage` to switch between providers. | [stow/full/pi/.pi/agent/settings.json](../stow/full/pi/.pi/agent/settings.json) |
| Pi Permission System (disabled) | Permission gates; temporarily disabled due to false path prompts | [stow/full/pi/.pi/agent/extensions/pi-permission-system/config.json](../stow/full/pi/.pi/agent/extensions/pi-permission-system/config.json) |
| Pi Shared Knowledge (local extension) | Adds optional preferences and read-only Markdown matches to Hermes memory search | [extension](../stow/full/pi/.pi/agent/extensions/shared-knowledge/) |
| Pi Hermes Memory | Persistent memory, session search, and reusable skills | [stow/full/pi/.pi/agent/hermes-memory-config.json](../stow/full/pi/.pi/agent/hermes-memory-config.json) |
| Pi FFF | Fuzzy file/content search; initially tools-only | [stow/full/pi/.pi/agent/settings.json](../stow/full/pi/.pi/agent/settings.json) |
| Pi RPIV Ask User Question (`@juicesharp/rpiv-ask-user-question`) | Structured choices, custom answers, and decision dialogs for existing skills | [stow/full/pi/.pi/agent/settings.json](../stow/full/pi/.pi/agent/settings.json) |
| Pi Vim (`pi-vim`) | Vim prompt editing. In Normal mode, `G` jumps to the bottom of the fullscreen transcript and `m` toggles a bookmark on the latest reply. | [Pi settings](../stow/full/pi/.pi/agent/settings.json), [binding](../stow/full/pi/.pi/agent/extensions/vim-transcript/binding.ts) |
| Pi Transcript Prompts (local extension) | Ctrl+r searches prompts in the current session; Enter recalls a prompt without sending it. In pi-vim, this replaces Normal-mode redo. Alt+p opens near the current transcript position. Press `/` to filter, Enter to lock the filter, `j`/`k` to move, and Enter to jump. `m` toggles a bookmark (`Tab` while editing the filter). Alt+m shows only marked messages. | [extension](../stow/full/pi/.pi/agent/extensions/transcript-prompts/index.ts) |
| Pi Progress (local extension) | Persistent session goals and nested tasks shown in TD | [stow/full/pi/.pi/agent/extensions/progress](../stow/full/pi/.pi/agent/extensions/progress) |
| Pi Paper Footer (local extension) | Project, branch, model, context usage, and the active provider's quota from Pi Usage | [extension](../stow/full/pi/.pi/agent/extensions/paper-footer/index.ts) |
| Pi Compaction Inventory (local extension) | Externalize large file inventories during compaction and apply configured per-model compaction reserves | [stow/full/pi/.pi/agent/extensions/compaction-inventory](../stow/full/pi/.pi/agent/extensions/compaction-inventory) |
| keyd | Key remapping (Linux) | [install.rs](../tools/dotfiles-cli/src/install.rs) (Fedora) |

---
