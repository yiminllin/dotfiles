local M = {}

local methods = {
  { "K", "textDocument/hover", "Hover" },
  { "gd", "textDocument/definition", "Definition" },
  { "gD", "textDocument/declaration", "Declaration" },
  { "gr", "textDocument/references", "References" },
  { "gI", "textDocument/implementation", "Implementations" },
  { "gt", "textDocument/typeDefinition", "Type definition" },
  { "gai", "callHierarchy/incomingCalls", "Incoming calls" },
  { "gao", "callHierarchy/outgoingCalls", "Outgoing calls" },
  { "<leader>ss", "textDocument/documentSymbol", "Document symbols" },
  { "<leader>sS", "workspace/symbol", "Workspace symbols" },
}

function M.map(buf, target_at_cursor)
  for _, mapping in ipairs(methods) do
    local key, method, label = unpack(mapping)
    vim.keymap.set("n", key, function()
      local target = target_at_cursor()
      if not target then
        return
      end
      if method == "workspace/symbol" then
        vim.ui.input({ prompt = "Workspace symbol: " }, function(query)
          if query and vim.trim(query) ~= "" then
            M.request(target, method, query)
          end
        end)
      else
        M.request(target, method)
      end
    end, { buffer = buf, nowait = key == "gr", desc = label .. " in matching checkout" })
  end
end

local function warn(message)
  vim.notify(message, vim.log.levels.WARN, { title = "Diffview review" })
end

local function matches_disk(root, revision, live)
  local args = { "git", "diff", "--quiet", revision, "--" }
  if not live then return vim.system(args, { cwd = root }):wait().code == 0 end
  -- Include new files in the comparison without staging them in the user's index.
  local index = vim.fn.tempname()
  local opts = { cwd = root, env = { GIT_INDEX_FILE = index } }
  local paths = require("utils.diffview_review_advance").paths()
  local matches = vim.system({ "git", "read-tree", "HEAD" }, opts):wait().code == 0
    and vim.system(vim.list_extend({ "git", "add", "-N", "--" }, paths), opts):wait().code == 0
    and vim.system(args, opts):wait().code == 0
  vim.uv.fs_unlink(index)
  return matches
end

function M.matching_path(target)
  if target.lsp_disabled then
    warn("Open this PR as the first PR in a TD review task for a matching LSP checkout")
    return
  end
  local root, revision, file = target.root, target.revision, target.path
  if not (root and revision and file) then
    return
  end
  -- A TD working-copy snapshot can match disk even when HEAD does not.
  local live = vim.env.TD_LOCAL_REVIEW == "1"
  local head = not live and vim.system({ "git", "rev-parse", "HEAD" }, { cwd = root, text = true }):wait()
  if
    (head and (head.code ~= 0 or vim.trim(head.stdout) ~= revision))
    or not matches_disk(root, revision, live)
  then
    warn("LSP needs a checkout matching the selected revision; the pinned diff is unchanged")
    return
  end
  for _, buf in ipairs(vim.api.nvim_list_bufs()) do
    if vim.bo[buf].modified and vim.startswith(vim.api.nvim_buf_get_name(buf), root .. "/") then
      warn("Save or discard modified source buffers before revision-matched LSP navigation")
      return
    end
  end
  local path = vim.fs.joinpath(root, file)
  if vim.fn.filereadable(path) == 1 then
    return path
  end
end

local return_tabs = {}
local entered_tab

function M.open_source_tab(path)
  local review_tab = vim.api.nvim_get_current_tabpage()
  vim.cmd.tabedit(vim.fn.fnameescape(path))
  if not entered_tab then
    vim.api.nvim_create_autocmd("TabEnter", {
      callback = function() entered_tab = vim.api.nvim_get_current_tabpage() end,
    })
    vim.api.nvim_create_autocmd("TabClosed", {
      callback = function()
        for source, review in pairs(return_tabs) do
          if not vim.api.nvim_tabpage_is_valid(source) then
            return_tabs[source] = nil
            if entered_tab == source and vim.api.nvim_tabpage_is_valid(review) then
              -- Return before the default next tab's TabEnter runs.
              vim.api.nvim_set_current_tabpage(review)
            end
          end
        end
      end,
    })
  end
  entered_tab = vim.api.nvim_get_current_tabpage()
  return_tabs[entered_tab] = review_tab
end

local function show_items(items)
  if #items == 0 then
    warn("No source locations returned by the language server")
    return
  end
  local first = items[1]
  M.open_source_tab(first.filename)
  vim.api.nvim_win_set_cursor(0, { first.lnum, first.col - 1 })
  if #items > 1 then
    vim.fn.setloclist(0, items, "r")
    vim.cmd.lopen()
  end
end

local function locations_for(method, result)
  if method == "workspace/symbol" then
    local locations = {}
    for _, symbol in ipairs(result) do
      if symbol.location and symbol.location.range then
        locations[#locations + 1] = symbol.location
      end
    end
    return locations
  end
  if method == "callHierarchy/incomingCalls" or method == "callHierarchy/outgoingCalls" then
    local locations = {}
    for _, call in ipairs(result) do
      local symbol = call.from or call.to
      local ranges = call.from and call.fromRanges or { symbol.selectionRange }
      for _, range in ipairs(ranges) do
        locations[#locations + 1] = { uri = symbol.uri, range = range }
      end
    end
    return locations
  end
  return (result.uri or result.targetUri) and { result } or result
end

function M.request(target, method, query)
  local path = M.matching_path(target)
  if not path then
    return
  end
  local win = vim.api.nvim_get_current_win()
  local origin = vim.api.nvim_win_get_buf(win)
  local cursor = vim.api.nvim_win_get_cursor(win)
  local buf = vim.fn.bufadd(path)
  vim.fn.bufload(buf)
  local line = vim.api.nvim_buf_get_lines(buf, target.line - 1, target.line, false)[1]
  if not line or line ~= target.text then
    warn("The loaded source does not match the pinned line. Reload the source buffer and retry.")
    return
  end
  local tick = vim.api.nvim_buf_get_changedtick(buf)
  local function current()
    return vim.api.nvim_buf_is_loaded(buf)
      and vim.api.nvim_buf_get_changedtick(buf) == tick
      and vim.api.nvim_get_current_win() == win
      and vim.api.nvim_win_get_buf(win) == origin
      and vim.deep_equal(vim.api.nvim_win_get_cursor(win), cursor)
  end
  local is_call = vim.startswith(method, "callHierarchy/")
  local request_method = is_call and "textDocument/prepareCallHierarchy" or method
  local function send(remaining)
    if not current() then
      return
    end
    local client = vim.lsp.get_clients({ bufnr = buf, method = request_method })[1]
    if not client then
      if remaining > 0 then
        vim.defer_fn(function()
          send(remaining - 1)
        end, 100)
      else
        warn("No language server is ready for this source file")
      end
      return
    end
    local params = {
      textDocument = { uri = vim.uri_from_bufnr(buf) },
      position = {
        line = target.line - 1,
        character = vim.str_utfindex(line, client.offset_encoding, math.min(target.col, #line), false),
      },
    }
    if method == "textDocument/references" then
      params.context = { includeDeclaration = true }
    elseif method == "textDocument/documentSymbol" then
      params.position = nil
    elseif method == "workspace/symbol" then
      params = { query = query }
    end
    local function show(err, result)
      if not current() then
        return
      end
      if err or not result or result == vim.NIL or vim.tbl_isempty(result) then
        warn("No result from the language server. If it is indexing, try again shortly.")
        return
      end
      if not M.matching_path(target) then
        return
      end
      if method == "textDocument/hover" then
        local lines = vim.lsp.util.convert_input_to_markdown_lines(result.contents)
        vim.lsp.util.open_floating_preview(lines, "markdown", { border = "rounded" })
      elseif method == "textDocument/documentSymbol" then
        show_items(vim.lsp.util.symbols_to_items(result, buf, client.offset_encoding))
      else
        show_items(vim.lsp.util.locations_to_items(locations_for(method, result), client.offset_encoding))
      end
    end
    client:request(request_method, params, function(err, result)
      if not is_call or err or not result or result == vim.NIL or #result == 0 then
        show(err, result)
        return
      end
      if not current() then
        return
      end
      local function follow(item)
        if item and current() then
          client:request(method, { item = item }, show, buf)
        end
      end
      if #result == 1 then
        follow(result[1])
      else
        vim.ui.select(result, {
          prompt = "Call hierarchy item",
          format_item = function(item)
            return item.name
          end,
        }, follow)
      end
    end, buf)
  end
  send(30)
end

return M
