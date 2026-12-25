# Dotfiles Plugins & CLI Tools Summary

## Neovim Plugins

| Category | Plugin | Purpose | Config File |
| ---------- | ---------------- | --------- | ------------- |
| Essential/Core | `vim.pack` | Built-in plugin manager | [plugins/init.lua](nvim/.config/nvim/lua/plugins/init.lua) |
| Essential/Core | nvim-lspconfig | LSP configuration | [lsp.lua](nvim/.config/nvim/lua/plugins/lsp.lua) |
| Essential/Core | mason.nvim | LSP/tool installer | [lsp.lua](nvim/.config/nvim/lua/plugins/lsp.lua) |
| Essential/Core | mini.hipatterns | Highlight patterns in text | [editing.lua](nvim/.config/nvim/lua/plugins/editing.lua) |
| Essential/Core | nvim-treesitter | Syntax highlighting & parsing | [treesitter.lua](nvim/.config/nvim/lua/plugins/treesitter.lua) |
| Essential/Core | nvim-treesitter-context | Show code context | [treesitter.lua](nvim/.config/nvim/lua/plugins/treesitter.lua) |
| Essential/Core | snacks.nvim | Modern picker/explorer/UI utilities | [snacks.lua](nvim/.config/nvim/lua/plugins/snacks.lua) |
| Essential/Core | trouble.nvim | Diagnostics & quickfix list | [ui.lua](nvim/.config/nvim/lua/plugins/ui.lua) |
| Essential/Core | aerial.nvim | Code outline/symbol navigator | [ui.lua](nvim/.config/nvim/lua/plugins/ui.lua) |
| Essential/Core | plenary.nvim | Lua utility library | [git.lua](nvim/.config/nvim/lua/plugins/git.lua), [editing.lua](nvim/.config/nvim/lua/plugins/editing.lua) |
| Essential/Core | nvim-web-devicons | File icons | Multiple plugins |
| Essential/Core | vim-tmux-navigator | Seamless tmux/vim navigation | [plugins/init.lua](nvim/.config/nvim/lua/plugins/init.lua) |
| Essential/Core | persistence.nvim | Session management | [ui.lua](nvim/.config/nvim/lua/plugins/ui.lua) |
| Editing | conform.nvim | Code formatter | [editing.lua](nvim/.config/nvim/lua/plugins/editing.lua) |
| Editing | Comment.nvim | Toggle comments | [editing.lua](nvim/.config/nvim/lua/plugins/editing.lua) |
| Editing | nvim-autopairs | Auto-close brackets | [editing.lua](nvim/.config/nvim/lua/plugins/editing.lua) |
| Editing | which-key.nvim | Keymap helper | [ui.lua](nvim/.config/nvim/lua/plugins/ui.lua) |
| Editing | todo-comments.nvim | Highlight TODO/FIXME | [editing.lua](nvim/.config/nvim/lua/plugins/editing.lua) |
| Editing | vim-sleuth | Auto-detect indentation | [plugins/init.lua](nvim/.config/nvim/lua/plugins/init.lua) |
| Editing | venn.nvim | ASCII diagram drawing | [editing.lua](nvim/.config/nvim/lua/plugins/editing.lua) |
| Editing | debugprint.nvim | Debug print statements | [editing.lua](nvim/.config/nvim/lua/plugins/editing.lua) |
| Editing | render-markdown.nvim | Render Markdown in the editing buffer | [editing.lua](nvim/.config/nvim/lua/plugins/editing.lua) |
| Git | gitsigns.nvim | Git signs in gutter | [git.lua](nvim/.config/nvim/lua/plugins/git.lua) |
| Git | diffview.nvim | Diff viewer with [code-centered guides and parallel Pi threads](nvim/.config/nvim/REVIEW.md) | [diffview.lua](nvim/.config/nvim/lua/plugins/diffview.lua) |
| Git | gitlinker.nvim | Generate git links | [git.lua](nvim/.config/nvim/lua/plugins/git.lua) |
| UI/Visual | Paper | Shared light theme | [paper](paper/README.md) |
| UI/Visual | lualine.nvim | Status line | [ui.lua](nvim/.config/nvim/lua/plugins/ui.lua) |
| UI/Visual | indent-blankline.nvim | Indent guides | [ui.lua](nvim/.config/nvim/lua/plugins/ui.lua) |
| UI/Visual | nvim-colorizer.lua | Color code highlighting | [ui.lua](nvim/.config/nvim/lua/plugins/ui.lua) |
| UI/Visual | neoscroll.nvim | Smooth scrolling | [ui.lua](nvim/.config/nvim/lua/plugins/ui.lua) |
| UI/Visual | oil.nvim | File browser | [ui.lua](nvim/.config/nvim/lua/plugins/ui.lua) |
| UI/Visual | zen-mode.nvim | Distraction-free mode | [ui.lua](nvim/.config/nvim/lua/plugins/ui.lua) |
| Languages | godbolt.nvim | Compiler explorer integration | [editing.lua](nvim/.config/nvim/lua/plugins/editing.lua) |

---

## CLI Tools

### Rust Tools (via Cargo)

| Tool | Purpose | Install File |
| ------ | --------- | -------------- |
| ripgrep | Fast grep replacement | [Cargofile](Cargofile) |
| fd-find | Fast find replacement | [Cargofile](Cargofile) |
| bat | Cat with syntax highlighting | [Cargofile](Cargofile) |
| eza | Modern ls replacement | [Cargofile](Cargofile) |
| git-delta | Better git diff | [Cargofile](Cargofile) |
| du-dust | Disk usage analyzer | [Cargofile](Cargofile) |
| tokei | Line counter | [Cargofile](Cargofile) |
| vivid | LS_COLORS generator | [Cargofile](Cargofile) |
| td | Task Board and Table with live Pi progress and PR reviews in worktree tmux workspaces | [install.sh](install.sh), [td/README.md](td/README.md) |
| review-tui | Docked Guide and Threads for Diffview reviews | [REVIEW.md](nvim/.config/nvim/REVIEW.md) |

### Python Tools

| Tool | Purpose | Install File |
| ------ | --------- | -------------- |
| rexi | Interactive regex testing | [Uvfile](Uvfile) |
| visidata | CSV/data visualization & editing | [Uvfile](Uvfile) |

### System Packages

| Category | Tool | Purpose | Install File |
| ---------- | ------ | --------- | -------------- |
| Essential | tmux | Terminal multiplexer | [install.sh](install.sh) (latest upstream), [install_minimal.sh](install_minimal.sh) (system package) |
| Essential | neovim | Text editor | [Brewfile](Brewfile), [Aptfile](Aptfile), [Dnffile](Dnffile) |
| Essential | fish | Shell | [Brewfile](Brewfile), [Aptfile](Aptfile), [Dnffile](Dnffile) |
| Essential | curl | HTTP client | [Brewfile](Brewfile), [Aptfile](Aptfile), [Dnffile](Dnffile) |
| Essential | wget | File downloader | [Brewfile](Brewfile), [Aptfile](Aptfile), [Dnffile](Dnffile) |
| Essential | stow | Symlink manager | [Brewfile](Brewfile), [Aptfile](Aptfile), [Dnffile](Dnffile) |
| Essential | unzip | Archive extractor | [Brewfile](Brewfile), [Aptfile](Aptfile), [Dnffile](Dnffile) |
| Essential | tldr | Command documentation | [Brewfile](Brewfile), [Aptfile](Aptfile), [Dnffile](Dnffile) |
| Utilities | ncdu | Disk usage analyzer (TUI) | [Brewfile](Brewfile), [Aptfile](Aptfile), [Dnffile](Dnffile) |
| Utilities | btop | System monitor | [Brewfile](Brewfile), [Aptfile](Aptfile), [Dnffile](Dnffile) |
| Utilities | nvtop | GPU monitor | [Brewfile](Brewfile), [Dnffile](Dnffile) |
| Utilities | lazygit | Git TUI | [Brewfile](Brewfile), [install.sh](install.sh) (Debian/Ubuntu), [Dnffile](Dnffile) |
| Utilities | gh | GitHub CLI | [Brewfile](Brewfile), [Aptfile](Aptfile), [Dnffile](Dnffile) |
| Clipboard | xsel | X11 clipboard (Linux) | [Aptfile](Aptfile), [Dnffile](Dnffile) |
| Clipboard | xclip | X11 clipboard (Linux) | [Aptfile](Aptfile), [Dnffile](Dnffile) |
| Clipboard | wl-clipboard | Wayland clipboard (Fedora) | [Dnffile](Dnffile) |

---

## Languages & Development Tools

### Language Runtimes

| Language | Tool | Install Method |
| ---------- | ------ | ---------------- |
| Rust | rustup | [install.sh](install.sh) |
| Julia | juliaup | [install.sh](install.sh) |
| Node.js | fnm (Fast Node Manager) | [install.sh](install.sh) |
| Python | uv | [install.sh](install.sh) |
| Python | python@3.12 | [Brewfile](Brewfile) |

### Language Servers

On a fresh setup, run this in Neovim. Omit tools you already provide on `PATH`:

```vim
:MasonInstall clangd lua-language-server rust-analyzer pyright marksman stylua prettier ruff
```

For Julia, use the upstream `julials` recipe. It loads `LanguageServer.jl` from the `nvim-lspconfig` Julia environment or the regular load path. To install it in that environment, run this in a shell:

```sh
julia --project=@nvim-lspconfig -e 'using Pkg; Pkg.add("LanguageServer")'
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
| clang-format | C/C++ formatter | Via Mason, [Brewfile](Brewfile), [Aptfile](Aptfile), [Dnffile](Dnffile) |
| ruff | Python formatter | Via Mason |
| rustfmt | Rust formatter | Via rustup ([install.sh](install.sh)) |
| prettier | Multi-language formatter | Via Mason |

### Build Tools & Compilers

| Tool | Purpose | Install Method |
| ------ | --------- | ---------------- |
| cmake | Build system generator | [Dnffile](Dnffile) |
| llvm/clang | C/C++ compiler | [Brewfile](Brewfile), [Dnffile](Dnffile) |
| gcc/gcc-c++ | C/C++ compiler | [Aptfile](Aptfile), [Dnffile](Dnffile) |
| make | Build automation | [Aptfile](Aptfile), [Dnffile](Dnffile) |

### Dependencies

| Tool | Purpose | Install Method |
|------|---------|----------------|
| imagemagick | Image conversion for Snacks picker previews | [Brewfile](Brewfile), [Aptfile](Aptfile) |
| pkg-config/pkgconf-pkg-config | Build dependency metadata lookup | [Aptfile](Aptfile), [Dnffile](Dnffile) |
| libfontconfig1-dev/fontconfig-devel | Fontconfig development files | [Aptfile](Aptfile), [Dnffile](Dnffile) |
| uuid-dev/libuuid-devel | UUID development files | [Aptfile](Aptfile), [Dnffile](Dnffile) |

### Optional Document Tools

| Tool | Purpose | Install Method |
|------|---------|----------------|
| MacTeX / TeX Live | Full TeX distribution; excluded from the default installation | Run `bash scripts/install_tex.sh` ([script](scripts/install_tex.sh)) |

### Fonts

| Font | Purpose | Install Method |
|------|---------|----------------|
| CommitMono Nerd Font | Nerd font with icons | [Brewfile](Brewfile), [install.sh](install.sh) (Fedora) |
| [Ioskeley Mono Term Nerd Font](https://github.com/ahatem/IoskeleyMono) | Kitty font with terminal glyphs and Nerd Font icons | [Brewfile](Brewfile) |

---

## Tmux Plugins

| Plugin | Purpose | Config File |
| -------- | --------- | ------------- |
| tpm | Tmux Plugin Manager | [.tmux.conf](tmux/.tmux.conf) |
| tmux-sensible | Better defaults | [.tmux.conf](tmux/.tmux.conf) |
| tmux-fzf | Fuzzy finder for tmux | [.tmux.conf](tmux/.tmux.conf) |
| tmux-resurrect | Save/restore sessions | [.tmux.conf](tmux/.tmux.conf) |
| tmux-continuum | Auto-save sessions | [.tmux.conf](tmux/.tmux.conf) |
| tmux-copycat | Enhanced search in copy mode | [.tmux.conf](tmux/.tmux.conf) |
| vim-tmux-navigator | Seamless vim/tmux navigation | [.tmux.conf](tmux/.tmux.conf) |

---

## Additional Tools

| Tool | Purpose | Install Method |
| ------ | --------- | ---------------- |
| kitty | Terminal emulator | [install.sh](install.sh) |
| tmux file hints | `prefix + e`: open visible paths and `file://` hyperlinks in Neovim on the tmux host; requires Python 3 | [tmux_file_hints.py](scripts/tmux_file_hints.py), [.tmux.conf](tmux/.tmux.conf) |
| fzf | Fuzzy finder | [install.sh](install.sh) |
| Pi (`@earendil-works/pi-coding-agent`) | AI coding agent; skills, prompts, Neovim/tmux/Fish workflows, and pre-push documentation check | [install.sh](install.sh), [pi/.pi/agent](pi/.pi/agent) |
| Pi BTW | Ephemeral side questions without interrupting the main session | [pi/.pi/agent/settings.json](pi/.pi/agent/settings.json) |
| Pi Quiet Tools (`pi-quiet-tools`) | Compact tool output and richer edit/write diffs | [pi/.pi/agent/settings.json](pi/.pi/agent/settings.json) |
| Pi Web Access | Web search, content extraction, GitHub cloning, and video understanding | [pi/.pi/agent/settings.json](pi/.pi/agent/settings.json) |
| Pi Permission System (disabled) | Permission gates; temporarily disabled due to false path prompts | [pi/.pi/agent/extensions/pi-permission-system/config.json](pi/.pi/agent/extensions/pi-permission-system/config.json) |
| Pi Hermes Memory | Persistent memory, session search, and reusable skills | [pi/.pi/agent/hermes-memory-config.json](pi/.pi/agent/hermes-memory-config.json) |
| Pi FFF | Fuzzy file/content search; initially tools-only | [pi/.pi/agent/settings.json](pi/.pi/agent/settings.json) |
| Pi RPIV Ask User Question (`@juicesharp/rpiv-ask-user-question`) | Structured choices, custom answers, and decision dialogs for existing skills | [pi/.pi/agent/settings.json](pi/.pi/agent/settings.json) |
| Pi Vim (`pi-vim`) | Vim prompt editing. In Normal mode, `G` jumps to the bottom of the fullscreen transcript and `m` toggles a bookmark on the latest reply. | [Pi settings](pi/.pi/agent/settings.json), [binding](pi/.pi/agent/extensions/vim-transcript/binding.ts) |
| Pi Transcript Prompts (local extension) | Ctrl+r searches prompts in the current session; Enter recalls a prompt without sending it. In pi-vim, this replaces Normal-mode redo. Alt+p opens near the current transcript position. Press `/` to filter, Enter to lock the filter, `j`/`k` to move, and Enter to jump. `m` toggles a bookmark (`Tab` while editing the filter). Alt+m shows only marked messages. | [extension](pi/.pi/agent/extensions/transcript-prompts/index.ts) |
| Pi Progress (local extension) | Persistent session goals and nested tasks shown in TD | [pi/.pi/agent/extensions/progress](pi/.pi/agent/extensions/progress) |
| Pi Paper Footer (local extension) | Two-row footer with project, branch, model, and color-coded context usage | [extension](pi/.pi/agent/extensions/paper-footer/index.ts) |
| Pi Compaction Inventory (local extension) | Externalize large file inventories during compaction and apply configured per-model compaction reserves | [pi/.pi/agent/extensions/compaction-inventory](pi/.pi/agent/extensions/compaction-inventory) |
| keyd | Key remapping (Linux) | [install.sh](install.sh) (Fedora) |

---
