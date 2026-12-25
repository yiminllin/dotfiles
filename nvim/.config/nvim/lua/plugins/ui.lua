
require("which-key").setup()

local wk = require("which-key")
-- Document existing key chains
wk.add({
  { "<leader>c", group = "Open[C]ode" },
  { "<leader>d", group = "[D]ebugPrint" },
  { "<leader>ds", group = "[D]ebugPrint [S]urround" },
  { "<leader>g", group = "[G]it / [G]odbolt" },
  { "<leader>gy", group = "[G]it [Y]ank" },
  { "<leader>gd", group = "[G]it [D]iffview" },
  { "<leader>gl", group = "[G]it [L]ink" },
  { "<leader>h", group = "Git [H]unk" },
  { "<leader>l", group = "[L]oad" },
  { "<leader>m", group = "[M]arkview" },
  { "<leader>o", group = "[O]il / [O]pen" },
  { "<leader>s", group = "[S]earch" },
  { "<leader>t", group = "[T]rouble" },
  { "<leader>v", group = "[V]enn / Diagram" },
  { "<leader>z", group = "[Z]ettlekasten / [Z]en" },
})

require("aerial").setup({
  on_attach = function(bufnr)
    vim.keymap.set("n", "(", "<cmd>AerialPrev<CR>", { buffer = bufnr, desc = "Aerial (Skim) Prev" })
    vim.keymap.set("n", ")", "<cmd>AerialNext<CR>", { buffer = bufnr, desc = "Aerial (Skim) Next" })
  end,
})

vim.keymap.set("n", "<leader>si", function()
  local opts
  if vim.bo.filetype == "markdown" then
    local bufnr = vim.api.nvim_get_current_buf()
    opts = {
      -- Preview the same buffer that provides the heading ranges, including unsaved edits.
      transform = function(item)
        item.buf = bufnr
      end,
    }
  end
  require("aerial").snacks_picker(opts)
end, { desc = "[S]earch Sk[i]m" })

require("persistence").setup({
  dir = vim.fn.stdpath("state") .. "/sessions/",
})
vim.api.nvim_create_autocmd("VimEnter", {
  desc = "Restore nvim session in the workspace",
  group = vim.api.nvim_create_augroup("restore_session", { clear = true }),
  callback = function()
    if #vim.v.argv == 0 then
      require("persistence").load()
    end
  end,
  nested = true,
})
vim.keymap.set("n", "<leader>ls", function()
  require("persistence").load()
end, { desc = "[L]oad [S]ession" })

require("trouble").setup({})

require("utils.plugin-keymaps")({
  {
    "<leader>tg",
    "<cmd>Trouble diagnostics toggle<cr>",
    desc = "[T]rouble Diagnostics [G]lobal",
  },
  {
    "<leader>tb",
    "<cmd>Trouble diagnostics toggle filter.buf=0<cr>",
    desc = "[T]rouble Diagnostics [B]uffer",
  },
  {
    "<leader>tl",
    "<cmd>Trouble loclist toggle<cr>",
    desc = "[T]rouble [L]oclist",
  },
  {
    "<leader>tq",
    "<cmd>Trouble qflist toggle<cr>",
    desc = "[T]rouble [Q]flist",
  },
})

require("ibl").setup({
  indent = { repeat_linebreak = true },
  scope = { show_start = false, show_end = false },
})

local function venn_mode()
  if vim.b.venn_enabled then
    return "VENN"
  else
    return ""
  end
end

local function lsp_servers()
  local names = vim.tbl_map(function(client)
    local status = client.rust_analyzer_status
    if status then
      if status.health == "ok" then
        return client.name .. " ✓"
      elseif status.health == "warning" or status.health == "error" then
        return client.name .. " !"
      end
    end
    return client.name
  end, vim.lsp.get_clients({ bufnr = 0 }))
  if #names > 0 then
    return table.concat(names, ", ")
  end
  return vim.bo.buftype == "" and vim.bo.filetype ~= "" and "No LSP" or ""
end

local lualine = require("lualine")
vim.api.nvim_create_autocmd({ "LspAttach", "LspDetach", "LspRequest" }, {
  group = vim.api.nvim_create_augroup("lualine-lsp", { clear = true }),
  callback = function(event)
    if event.event == "LspRequest" then
      local method = event.data.request.method
      if method ~= "textDocument/hover" and method ~= "textDocument/implementation" then
        return
      end
    end
    lualine.refresh({ place = { "statusline" } })
  end,
})

local config = lualine.get_config()
config.sections = vim.tbl_extend("force", config.sections, {
  lualine_a = {
    "mode",
    venn_mode,
  },
  lualine_c = {
    { "filename", path = 1 },
  },
  lualine_x = { lsp_servers, require("utils.rust_hover").status, "filetype" },
  lualine_y = { "progress" },
  lualine_z = {},
})
local function outside_review()
  return not (vim.w.review_indicators or vim.w.review_dock)
end
for _, sections in ipairs({ config.sections, config.inactive_sections }) do
  for _, components in pairs(sections) do
    for i, component in ipairs(components) do
      local item = type(component) == "table" and component or { component }
      item.cond = outside_review
      components[i] = item
    end
  end
end
lualine.setup(config)

require("neoscroll").setup({})

require("colorizer").setup({
  "*",
})

require("oil").setup({
  columns = { "icon" },
  view_options = { show_hidden = true },
  float = {
    border = "rounded",
  },
  confirmation = {
    border = "rounded",
  },
})
vim.keymap.set("n", "<leader>o<leader>", require("oil").toggle_float, { desc = "[O]pen Parent Directory" })
vim.keymap.set(
  "n",
  "<leader>oy",
  require("oil.actions").yank_entry.callback,
  { desc = "[O]pen Parent Directory, and [Y]ank entry" }
)

vim.keymap.set("n", "<leader>z<space>", require("zen-mode").toggle, { desc = "[Z]en Mode" })
