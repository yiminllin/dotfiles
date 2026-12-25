-- Keep a separate package store when switching between the two Stow profiles.
local full_site = vim.fn.stdpath("data") .. "/site"
vim.env.XDG_DATA_HOME = vim.fs.dirname(vim.fn.stdpath("data")) .. "/dotfiles-lightweight"
local site = vim.fn.stdpath("data") .. "/site"
vim.opt.packpath:remove(full_site)
vim.opt.runtimepath:remove({ full_site, full_site .. "/after" })
vim.opt.packpath:prepend(site)
vim.opt.runtimepath:prepend(site)

vim.pack.add({
  "https://github.com/ellisonleao/gruvbox.nvim.git",
  "https://github.com/folke/snacks.nvim.git",
  "https://github.com/numToStr/Comment.nvim.git",
  "https://github.com/tpope/vim-sleuth.git",
  "https://github.com/windwp/nvim-autopairs.git",
}, { confirm = false })

require("gruvbox").setup({})
vim.o.background = "light"
vim.cmd.colorscheme("gruvbox")

require("Comment").setup({})
require("nvim-autopairs").setup({})
require("snacks").setup({
  picker = { enabled = true },
  explorer = { enabled = true },
  input = { enabled = true },
  notifier = { enabled = true, timeout = 3000 },
  styles = { notification = { wo = { wrap = true } } },
})

for _, map in ipairs({
  { "<leader>sh", "help", "[S]earch [H]elp" },
  { "<leader>sk", "keymaps", "[S]earch [K]eymaps" },
  { "<leader>sf", "files", "[S]earch [F]iles" },
  { "<leader>sg", "grep", "[S]earch by [G]rep" },
  { "<leader>sb", "buffers", "[S]earch [B]uffers" },
  { "<leader>s.", "recent", "[S]earch recent files" },
  { "<leader>sw", "grep_word", "[S]earch current [W]ord", { "n", "x" } },
}) do
  vim.keymap.set(map[4] or "n", map[1], function()
    Snacks.picker[map[2]]()
  end, { desc = map[3] })
end
vim.keymap.set("n", "<leader>e", function()
  Snacks.explorer()
end, { desc = "File [E]xplorer" })
