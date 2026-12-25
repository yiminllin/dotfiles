require("Comment").setup({})
require("nvim-autopairs").setup({})

require("conform").setup({
  notify_on_error = true,
  format_on_save = {
    timeout_ms = 500,
    lsp_fallback = true,
  },
  formatters_by_ft = {
    lua = { "stylua" },
    cpp = { "clang_format" },
    python = { "ruff" },
    rust = { "rustfmt", lsp_format = "fallback" },
    markdown = { "prettier" },
  },
})

require("debugprint").setup({
  keymaps = {
    normal = {
      plain_below = "<leader>dp",
      plain_above = "<leader>dP",
      variable_below = "<leader>dv",
      variable_above = "<leader>dV",
      surround_plain = "<leader>dsp",
      surround_variable = "<leader>dsv",
      toggle_comment_debug_prints = "<leader>dc",
      delete_debug_prints = "<leader>dd",
    },
    visual = {
      variable_below = "<leader>dv",
      variable_above = "<leader>dV",
    },
  },
  print_tag = "===== DEBUG =====",
})

require("render-markdown").setup({
  anti_conceal = { enabled = false },
  pipe_table = { preset = "round", grid = false, row = "Comment" },
  heading = { width = "block", right_pad = 1 },
  code = { width = "block" },
  sign = { enabled = false },
})

require("todo-comments").setup({ signs = false })

function toggle_venn()
  local venn_enabled = vim.b.venn_enabled
  if not venn_enabled then
    vim.b.venn_enabled = true
    vim.cmd("setlocal virtualedit=all")

    -- Set keymaps when venn is enabled
    vim.keymap.set("n", "J", "<C-v>j:VBox<CR>", { buffer = true })
    vim.keymap.set("n", "K", "<C-v>k:VBox<CR>", { buffer = true })
    vim.keymap.set("n", "L", "<C-v>l:VBox<CR>", { buffer = true })
    vim.keymap.set("n", "H", "<C-v>h:VBox<CR>", { buffer = true })

    vim.keymap.set("v", "f", ":VBox<CR>", { buffer = true })

    vim.notify("Venn Mode ON")
  else
    vim.b.venn_enabled = false
    vim.cmd('setlocal virtualedit=""')

    -- Remove the keymaps
    vim.keymap.del("n", "J", { buffer = true })
    vim.keymap.del("n", "K", { buffer = true })
    vim.keymap.del("n", "L", { buffer = true })
    vim.keymap.del("n", "H", { buffer = true })

    vim.keymap.del("v", "f", { buffer = true })

    vim.notify("Venn Mode OFF")
  end
end

vim.keymap.set(
  "n",
  "<leader>v<space>",
  ":lua toggle_venn()<CR>",
  { noremap = true, silent = true, desc = "Go to [V]enn (Box diagram) mode" }
)

require("godbolt").setup({
  languages = {
    cpp = { compiler = "g122", options = {} },
    c = { compiler = "cg122", options = {} },
    rust = { compiler = "r1650", options = {} },
  },
  auto_cleanup = true,
  highlight = {
    cursor = "Visual",
    static = { "#FF6B6B", "#FFB366", "#FFEB99", "#90EE90", "#80EDED", "#6BA3D9", "#D8A5D9" },
  },
  url = "https://godbolt.org",
})

vim.keymap.set("n", "<leader>ge", "<cmd>Godbolt<CR>", { desc = "[G]odbolt [E]xplorer" })
