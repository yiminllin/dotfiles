-- Lightweight Neovim: basic editing and searching.
if vim.fn.has("nvim-0.12") == 0 then
  error("This Neovim config requires Neovim 0.12 or newer (vim.pack).")
end

vim.loader.enable()
require("settings")
require("keymaps")
require("autocmds")

local paper = vim.fn.expand("~/.config/paper/nvim")
if vim.uv.fs_stat(paper) then
  vim.opt.runtimepath:prepend(paper)
  vim.cmd.colorscheme("paper")
end

require("plugins")
