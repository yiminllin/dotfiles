local paper = vim.fn.expand("~/.config/paper/nvim")
local has_paper = vim.uv.fs_stat(paper) ~= nil
if has_paper then
  vim.opt.runtimepath:prepend(paper)
end

require("settings")
require("keymaps")
require("autocmds")
vim.opt.background = "light"
pcall(vim.cmd.colorscheme, "paper")

-- Install plugin manager
local lazypath = vim.fn.stdpath("data") .. "/lazy/lazy.nvim"
if not vim.loop.fs_stat(lazypath) then
	vim.fn.system({
		"git",
		"clone",
		"--filter=blob:none",
		"https://github.com/folke/lazy.nvim.git",
		"--branch=stable", -- latest stable release
		lazypath,
	})
end
vim.opt.rtp:prepend(lazypath)

-- Install & configure plugins
require("lazy").setup("plugins", {
	performance = { rtp = { paths = has_paper and { paper } or {} } },
	rocks = {
		enabled = false,
	},
})
