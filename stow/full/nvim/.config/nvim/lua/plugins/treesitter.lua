local ts = require("nvim-treesitter")

-- The old site directory can contain query links into lazy.nvim's cache.
ts.setup({ install_dir = vim.fn.stdpath("data") .. "/treesitter" })

vim.api.nvim_create_autocmd("PackChanged", {
  callback = function(ev)
    if ev.data.spec.name == "nvim-treesitter" and ev.data.kind == "update" then
      local task = ts.update()
      if #vim.api.nvim_list_uis() == 0 then
        assert(task:wait(120000), "Tree-sitter parser update failed")
      end
    end
  end,
})

-- Install parsers
local parsers = {
  "bash",
  "c",
  "cpp",
  "html",
  "julia",
  "lua",
  "markdown",
  "markdown_inline",
  "python",
  "rust",
  "vim",
  "vimdoc",
  "diff",
  "git_config",
}
ts.install(parsers, { skip = { installed = true } })

-- Enable treesitter highlighting for filetypes with parsers
vim.api.nvim_create_autocmd("FileType", {
  pattern = {
    "bash",
    "sh",
    "zsh",
    "c",
    "cpp",
    "cc",
    "cxx",
    "html",
    "htm",
    "julia",
    "lua",
    "markdown",
    "python",
    "rust",
    "vim",
    "diff",
    "gitconfig",
  },
  callback = function(ev)
    if vim.treesitter.get_parser(ev.buf) then
      vim.treesitter.start(ev.buf)
    end
  end,
})

-- Enable treesitter-based indentation for supported filetypes
vim.api.nvim_create_autocmd("FileType", {
  pattern = {
    "bash",
    "sh",
    "zsh",
    "c",
    "cpp",
    "cc",
    "cxx",
    "html",
    "htm",
    "julia",
    "lua",
    "markdown",
    "python",
    "rust",
    "vim",
  },
  callback = function()
    vim.bo.indentexpr = "v:lua.require'nvim-treesitter'.indentexpr()"
  end,
})

vim.keymap.set("n", "[]", function()
  require("treesitter-context").go_to_context(vim.v.count1)
end, { silent = true, desc = "Goto Context []" })
