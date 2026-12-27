vim.opt.modeline = false
vim.opt.termguicolors = true
vim.opt.runtimepath:prepend(vim.fn.expand("~/.config/paper/nvim"))
pcall(vim.cmd.colorscheme, "paper")

if vim.fn.has("mac") == 1 then
  vim.g.clipboard = "pbcopy"
end
vim.opt.clipboard = "unnamedplus"

vim.keymap.set("n", "q", "<Cmd>qa!<CR>")
vim.opt.laststatus = 3
vim.api.nvim_set_hl(0, "KittyScrollbackFooter", {
  fg = "#fdfcf6",
  bg = "#2563eb",
  bold = true,
})
vim.opt.statusline = "%#KittyScrollbackFooter#%= KITTY SCROLLBACK · q: close %="
