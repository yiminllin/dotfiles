-- Install plugins and their dependencies before running setup.
vim.pack.add({
  "https://github.com/andrewferrier/debugprint.nvim.git",
  "https://github.com/catgoose/nvim-colorizer.lua.git",
  "https://github.com/christoomey/vim-tmux-navigator.git",
  "https://github.com/folke/persistence.nvim.git",
  "https://github.com/folke/snacks.nvim.git",
  "https://github.com/folke/todo-comments.nvim.git",
  "https://github.com/folke/trouble.nvim.git",
  "https://github.com/folke/which-key.nvim.git",
  "https://github.com/folke/zen-mode.nvim.git",
  "https://github.com/jbyuki/venn.nvim.git",
  "https://github.com/karb94/neoscroll.nvim.git",
  "https://github.com/lewis6991/gitsigns.nvim.git",
  "https://github.com/linrongbin16/gitlinker.nvim.git",
  "https://github.com/lukas-reineke/indent-blankline.nvim.git",
  "https://github.com/MeanderingProgrammer/render-markdown.nvim.git",
  "https://github.com/neovim/nvim-lspconfig.git",
  "https://github.com/numToStr/Comment.nvim.git",
  "https://github.com/nvim-lua/plenary.nvim.git",
  "https://github.com/nvim-lualine/lualine.nvim.git",
  "https://github.com/nvim-mini/mini.hipatterns.git",
  "https://github.com/nvim-tree/nvim-web-devicons.git",
  "https://github.com/nvim-treesitter/nvim-treesitter-context.git",
  { src = "https://github.com/nvim-treesitter/nvim-treesitter.git", version = "main" },
  "https://github.com/p00f/godbolt.nvim.git",
  "https://github.com/sindrets/diffview.nvim.git",
  "https://github.com/stevearc/aerial.nvim.git",
  "https://github.com/stevearc/conform.nvim.git",
  "https://github.com/stevearc/oil.nvim.git",
  "https://github.com/tpope/vim-sleuth.git",
  "https://github.com/williamboman/mason.nvim.git",
  "https://github.com/windwp/nvim-autopairs.git",
}, { confirm = false })

require("plugins.snacks")
require("plugins.treesitter")
require("plugins.lsp")
require("plugins.editing")
require("plugins.diffview")
require("plugins.git")
require("plugins.ui")
