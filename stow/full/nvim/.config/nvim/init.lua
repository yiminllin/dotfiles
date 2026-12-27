if vim.fn.has("nvim-0.12") == 0 then
  error("This Neovim config requires Neovim 0.12 or newer (vim.pack).")
end

local paper = vim.fn.expand("~/.config/paper/nvim")
local has_paper = vim.uv.fs_stat(paper) ~= nil
if has_paper then
  vim.opt.runtimepath:prepend(paper)
end

vim.loader.enable()

require("settings")
require("keymaps")
require("autocmds")
vim.opt.background = "light"
pcall(vim.cmd.colorscheme, "paper")

require("plugins")
