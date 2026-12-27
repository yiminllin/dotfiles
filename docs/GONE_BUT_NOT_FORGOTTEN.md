| Name | Description |
|---|---|
| [td-sessions.py](../tools/td/src/agent/sessions.rs) | TD now reads Pi pane status and progress directly from tmux. |
| [git_history.py](../tools/fish-tools/src/bin/fish-git-history.rs) | Replaced by fish-git-history to reduce prompt latency. |
| [review_pr.py and review_rust_project.py](../tools/td/src/agent/review_plan) | TD handles PR checkout and Rust target selection. |
| [Fish review, qr and fish-review](../tools/td/REFERENCE.md#task-agents) | Replaced by `c` in TD for branch and PR reviews. |
| [Comment.nvim](https://github.com/numToStr/Comment.nvim) | Toggled line and block comments. Neovim now handles line comments. |
| [neoscroll.nvim](https://github.com/karb94/neoscroll.nvim) | Animated scrolling. Replaced by Snacks Scroll. |
| [zen-mode.nvim](https://github.com/folke/zen-mode.nvim) | Centered the editing window. Replaced by Snacks Zen. |
| [indent-blankline.nvim](https://github.com/lukas-reineke/indent-blankline.nvim) | Drew indentation guides and highlighted the current scope. Replaced by Snacks Indent. |
| [tmux-sensible](https://github.com/tmux-plugins/tmux-sensible) | Set tmux defaults and navigation shortcuts. |
| [tmux-fzf](https://github.com/sainnhe/tmux-fzf) | Fuzzy menu for tmux commands and sessions. |
| [tmux-resurrect](https://github.com/tmux-plugins/tmux-resurrect) | Saved and restored tmux layouts. |
| [tmux-continuum](https://github.com/tmux-plugins/tmux-continuum) | Automated tmux-resurrect saves and restores. |
| [tmux-copycat](https://github.com/tmux-plugins/tmux-copycat) | Searched scrollback with predefined patterns. |
| [lazygit](https://github.com/jesseduffield/lazygit) | Terminal interface for Git. |
| [tokei](https://github.com/XAMPPRocky/tokei) | Counts lines of code by language. |
| [tldr](https://tldr.sh/) | Shows command examples. |
| [ncdu](https://dev.yorhel.nl/ncdu) | Interactive disk usage browser. |
| [wget](https://www.gnu.org/software/wget/) | Downloads files over HTTP, HTTPS, and FTP. |
| [ImageMagick](https://imagemagick.org/) | Converts images for picker previews. |
| [rexi](https://pypi.org/project/rexi/) | Interactive regular expression tester. |
| [vivid](https://github.com/sharkdp/vivid) | Generates LS_COLORS from themes. |
| [Pi Agent Board and Agent Board TUI](../tools/td/README.md#board-and-table) | Standalone Python grid and Rust session list. TD now shows agent progress on tasks. |
| [Pierre Diffs](https://diffs.com), [markdown-it](https://github.com/markdown-it/markdown-it) | Rendered diffs and discussions in the retired browser review prototype. |
| [esbuild](https://esbuild.github.io/), [Playwright](https://playwright.dev/) | Bundled and tested the browser review prototype. |
| [Neovim Markdown review panels](../stow/full/nvim/.config/nvim/REVIEW.md) | Replaced by the docked Review TUI for Diffview Guide and Threads. |
| [gruvbox.nvim](https://github.com/ellisonleao/gruvbox.nvim) | Neovim colorscheme; replaced by Paper. |
| [vim-solarized8](https://github.com/lifepillar/vim-solarized8) | Diffview colorscheme; replaced by Paper. |
| [kitty-scrollback.nvim](https://github.com/mikesmithgh/kitty-scrollback.nvim) | Replaced by Kitty's built-in scrollback pager with a small Neovim config. |
| [lazy.nvim](https://github.com/folke/lazy.nvim) | Plugin manager; replaced by Neovim's built-in `vim.pack`. |
| [wilder.nvim](https://github.com/gelguy/wilder.nvim) | Shows command-line suggestions; replaced by native completion in Neovim 0.12. |
| [nvim-cmp](https://github.com/hrsh7th/nvim-cmp) | Shows insert-mode completion from multiple sources. |
| [LuaSnip](https://github.com/L3MON4D3/LuaSnip) | Expands snippets and moves between placeholders. |
| [cmp_luasnip](https://github.com/saadparwaiz1/cmp_luasnip) | Adds LuaSnip snippets to nvim-cmp. |
| [cmp-nvim-lsp](https://github.com/hrsh7th/cmp-nvim-lsp) | Adds LSP completion items to nvim-cmp. |
| [cmp-path](https://github.com/hrsh7th/cmp-path) | Adds filesystem paths to nvim-cmp. |
| [lspkind.nvim](https://github.com/onsails/lspkind.nvim) | Adds icons for completion item types. |
| [mason-lspconfig.nvim](https://github.com/mason-org/mason-lspconfig.nvim) | Connects Mason packages to LSP server configs. |
| [mason-tool-installer.nvim](https://github.com/WhoIsSethDaniel/mason-tool-installer.nvim) | Installs a configured list of Mason tools automatically. |
| [fidget.nvim](https://github.com/j-hui/fidget.nvim) | Displays LSP progress notifications. |
| [Pi Permission System](https://github.com/gotgenes/pi-packages/tree/main/packages/pi-permission-system) | Permission gates; temporarily disabled because Bazel labels and API routes trigger false external-path prompts. |
| [Black](https://github.com/psf/black) | Formats Python code with a consistent style. |
| [isort](https://github.com/PyCQA/isort) | Sorts and groups Python import statements. |
| [zoxide](https://github.com/ajeetdsouza/zoxide) | Tracks visited directories and jumps to them by partial name. |
| [Jupytext](https://github.com/mwouts/jupytext) | Converts Jupyter notebooks to text files and keeps the formats in sync. |
| [jupyter-client](https://github.com/jupyter/jupyter_client) | Provides Python APIs to start Jupyter kernels and exchange messages with them. |
| [pynvim / python3-neovim](https://github.com/neovim/pynvim) | Lets Python plugins and programs control Neovim through its RPC API. |
| [MagickWand](https://imagemagick.org/script/magick-wand.php) | Provides a C API for reading, converting, and editing images with ImageMagick. |
| [Pandoc](https://github.com/jgm/pandoc) | Converts documents between Markdown, HTML, Word, LaTeX, and other formats. |
| [tdf](https://github.com/itsjunetime/tdf) | Displays PDF documents in the terminal with search and asynchronous rendering. |
| [JiraTUI](https://github.com/whyisdifficult/jiratui) | Provides a terminal interface for viewing and managing Jira issues. |
| [IPython](https://github.com/ipython/ipython) | Provides an interactive Python shell with completion, history, and object inspection. |
| [tmuxinator](https://github.com/tmuxinator/tmuxinator) | Creates tmux sessions, windows, and panes from YAML configuration. |
| [Ruby](https://www.ruby-lang.org/) | Runs Ruby programs and tools such as tmuxinator. |
| [MacTeX](https://www.tug.org/mactex/) | Packages TeX Live and document tools for macOS. |
| [TeX Live](https://www.tug.org/texlive/) | Provides TeX engines, fonts, and packages for typesetting documents. |
| [Telescope.nvim](https://github.com/nvim-telescope/telescope.nvim) | Provides searchable pickers for files, text, buffers, and other Neovim data. |
| [Telescope FZF Native](https://github.com/nvim-telescope/telescope-fzf-native.nvim) | Adds a compiled C fuzzy matcher to Telescope pickers. |
| [Telescope UI Select](https://github.com/nvim-telescope/telescope-ui-select.nvim) | Displays Neovim selection dialogs through Telescope. |
| [LeetCode.nvim](https://github.com/kawre/leetcode.nvim) | Lets you browse, solve, test, and submit LeetCode problems inside Neovim. |
| [nui.nvim](https://github.com/MunifTanjim/nui.nvim) | Provides Lua components for Neovim popups, menus, inputs, and layouts. |
| [Taskwarrior](https://github.com/GothenburgBitFactory/taskwarrior) | Manages tasks from the command line with priorities, projects, filters, and reports. |
| [AIChat](https://github.com/sigoden/aichat) | Provides terminal AI chat, shell assistance, and access to multiple model providers. |
| [OpenCode](https://opencode.ai/) | Runs an AI coding agent in the terminal. |
| [Codex CLI](https://github.com/openai/codex) | Runs an AI agent that reads, edits, and executes code from the terminal. |
| [Cursor Agent](https://cursor.com/cli) | Runs Cursor coding agents from the terminal. |
| [opencode.nvim](https://github.com/NickvanDyke/opencode.nvim) | Connects Neovim buffers, selections, and prompts to OpenCode. |
| [tmux-powerline](https://github.com/erikw/tmux-powerline) | Builds tmux status lines from configurable shell segments. |
| [markview.nvim](https://github.com/OXY2DEV/markview.nvim) | Renders Markdown formatting and document elements inside Neovim buffers. |
| [image.nvim](https://github.com/3rd/image.nvim) | Displays images inside Neovim using terminal graphics protocols. |
| [Lua magick](https://github.com/leafo/magick) | Provides Lua bindings for ImageMagick image processing. |
| [telekasten.nvim](https://github.com/renerocksai/telekasten.nvim) | Manages linked Markdown notes, daily notes, tags, and templates in Neovim. |
| [nvim-tree.lua](https://github.com/nvim-tree/nvim-tree.lua) | Displays and manages files through a Neovim directory tree. |
| [copilot.vim](https://github.com/github/copilot.vim) | Adds GitHub Copilot inline code suggestions to Vim and Neovim. |
| [git-blame.nvim](https://github.com/f-person/git-blame.nvim) | Shows Git commit and author information for the current line. |
| [gitlinker.nvim (original)](https://github.com/ruifm/gitlinker.nvim) | Generates repository web links for files and selected lines in Neovim. |
| [CodeCompanion.nvim](https://github.com/olimorris/codecompanion.nvim) | Provides AI chat and code-editing workflows inside Neovim. |
| [CopilotChat.nvim](https://github.com/CopilotC-Nvim/CopilotChat.nvim) | Provides GitHub Copilot chat with Neovim buffer and selection context. |
| [leap.nvim](https://github.com/ggandor/leap.nvim) | Jumps to visible text targets using short character sequences. |
| [toggleterm-manager.nvim](https://github.com/ryanmsnyder/toggleterm-manager.nvim) | Lists, creates, opens, and deletes ToggleTerm terminals through Telescope. |
| [toggleterm.nvim](https://github.com/akinsho/toggleterm.nvim) | Manages embedded terminals in floating windows, splits, and tabs. |
| [Neorg](https://github.com/nvim-neorg/neorg) | Provides structured notes, document navigation, and task organization in Neovim. |
| [pathlib.nvim](https://github.com/pysan3/pathlib.nvim) | Provides Lua objects and utilities for filesystem paths in Neovim. |
| [quarto-nvim](https://github.com/quarto-dev/quarto-nvim) | Adds Quarto document editing, code-cell execution, and language integration to Neovim. |
| [jupytext.nvim](https://github.com/GCBallesteros/jupytext.nvim) | Converts notebooks to editable text when opening and saving them in Neovim. |
| [molten-nvim](https://github.com/benlubas/molten-nvim) | Executes code through Jupyter kernels and displays results inside Neovim. |
| [otter.nvim](https://github.com/jmbuhr/otter.nvim) | Provides language-server features for code embedded inside other documents. |
| [nvim-colorizer.lua (original)](https://github.com/norcalli/nvim-colorizer.lua) | Highlights color values with their corresponding colors inside Neovim. |
| [Pi Tool Display](https://www.npmjs.com/package/pi-tool-display) | Customizes the display of Pi tool calls and results. |
| [Pi Background Tasks](https://www.npmjs.com/package/pi-background-tasks) | Runs and tracks background tasks in Pi sessions. |
| [Pi Subagents](https://www.npmjs.com/package/pi-subagents) | Delegates Pi tasks to specialized agents. |
| [Pi MCP Adapter](https://www.npmjs.com/package/pi-mcp-adapter) | Connects Pi to tools exposed by MCP servers. |
| [Pi Lens](https://www.npmjs.com/package/pi-lens) | Adds language-server, lint, format, and type-check feedback to Pi workflows. |
| [RPIV Todo](https://www.npmjs.com/package/@juicesharp/rpiv-todo) | Tracks a task list during Pi coding sessions. |
| [nvim-dap](https://github.com/mfussenegger/nvim-dap) | Connects Neovim to debug adapters for breakpoints, stepping, and variable inspection. |
| [LuaRocks](https://github.com/luarocks/luarocks) | Installs Lua libraries and builds native Lua modules. |
| [luarocks.nvim](https://github.com/vhyrro/luarocks.nvim) | Creates a local LuaRocks environment and loads its libraries into Neovim. |
| [hererocks](https://github.com/luarocks/hererocks) | Builds isolated Lua and LuaRocks environments. |
| [Lua (standalone)](https://www.lua.org/) | Runs Lua scripts outside applications that embed a Lua runtime. |
| [bazel.nvim](https://github.com/alexander-born/bazel.nvim) | Navigates Bazel definitions and BUILD files and retrieves target labels in Neovim. |
| [fzf.fish](https://github.com/PatrickF1/fzf.fish) | Adds Fish shortcuts to search files, history, Git changes, processes, and variables. |
| [Fisher](https://github.com/jorgebucaran/fisher) | Installs and updates Fish plugins. |
