local paper = vim.fn.expand("~/.config/paper/nvim")
local has_paper = vim.uv.fs_stat(paper) ~= nil
if has_paper then
  vim.opt.runtimepath:prepend(paper)
end

-- kitty-scrollback.nvim: minimal config (kitten sets KITTY_SCROLLBACK_NVIM=true)
if vim.env.KITTY_SCROLLBACK_NVIM == "true" then
	require("settings")
	vim.api.nvim_create_autocmd("User", {
		pattern = "KittyScrollbackLaunch",
		once = true,
		callback = function()
			require("kitty-scrollback").setup({
				ksb_builtin_get_text_all = { status_window = { enabled = false } },
			})
		end,
	})

	vim.api.nvim_create_autocmd("FileType", {
		pattern = "kitty-scrollback",
		callback = function()
			pcall(vim.cmd.colorscheme, "paper")
			vim.api.nvim_set_hl(0, "KittyScrollbackNvimVisual", { link = "Visual" })
			vim.api.nvim_set_hl(0, "KittyScrollbackNvimNormal", { link = "Normal" })
			vim.api.nvim_set_hl(0, "KittyScrollbackFooter", { fg = "#fdfcf6", bg = "#2563eb", bold = true })
			vim.o.laststatus = 3
			vim.o.statusline = "%#KittyScrollbackFooter# KITTY SCROLLBACK %="
		end,
	})
	return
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
