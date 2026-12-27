-- Focus the original revision buffers with folds and restore each section's reading position.
local M = {}
local chunks = require("utils.diffview_review_chunks")
local scope_view = require("utils.diffview_review_scope")
local OPTIONS = { "foldmethod", "foldenable", "foldlevel", "foldcolumn", "foldminlines", "foldtext" }
local capture

local function restore(win, record)
  if vim.api.nvim_win_is_valid(win) then
    vim.api.nvim_win_call(win, function()
      if vim.wo.foldmethod == "manual" then
        vim.cmd("normal! zE")
      end
      for _, name in ipairs(OPTIONS) do
        vim.wo[name] = record.options[name]
      end
    end)
  end
end

function M.leave(ctx)
  local workspace = ctx.view.review_chunks
  if not workspace then
    return
  end
  capture(ctx, workspace)
  for win, record in pairs(workspace.windows) do
    if vim.api.nvim_win_is_valid(win) and vim.api.nvim_win_get_buf(win) == record.buffer then
      restore(win, record)
    end
  end
  workspace.windows, workspace.active, workspace.hunk = {}, nil, nil
  local scope = ctx.view.review_scope
  if scope then
    scope.chunk_paths, scope.chunk_order, scope.order_key = nil, nil, nil
  end
  scope_view.apply_order(ctx.view, workspace.guide)
end

function M.visible(ctx, chunk)
  local scope, result, paths = ctx.view.review_scope, {}, {}
  if not scope or not scope.enabled then
    return chunk.hunks
  end
  for _, hunk in ipairs(chunk.hunks) do
    if paths[hunk.path] == nil then
      paths[hunk.path] = scope_view.includes(scope, hunk.path)
    end
    if paths[hunk.path] then
      table.insert(result, hunk)
    end
  end
  return result
end

local function restrict(ctx, workspace)
  local chunk = workspace.plan and workspace.plan.by_id[workspace.active]
  if not chunk then
    return
  end
  local paths, order = {}, {}
  for _, hunk in ipairs(M.visible(ctx, chunk)) do
    if not paths[hunk.path] then
      paths[hunk.path] = true
      table.insert(order, { path = hunk.path })
    end
  end
  local scope = ctx.view.review_scope
  if scope then
    scope.chunk_paths, scope.chunk_order, scope.order_key = paths, order, nil
    scope_view.apply_order(ctx.view, workspace.guide)
  end
end

function M.publish_inventory(catalog, guide_path)
  if not catalog then return false end
  local path = vim.fs.joinpath(vim.fn.fnamemodify(guide_path, ":h"), "review-hunks.json")
  local document = { context = catalog.context, hunks = catalog.hunks }
  vim.fn.mkdir(vim.fn.fnamemodify(path, ":h"), "p")
  local ok, result = pcall(vim.fn.writefile, { vim.json.encode(document) }, path .. ".tmp")
  return ok and result == 0 and vim.uv.fs_rename(path .. ".tmp", path)
end

function M.sync(ctx, guide, context)
  local view = ctx.view
  local base, head = view and view.left and view.left.commit, view and view.right and view.right.commit
  local workspace = view and view.review_chunks
  if
    workspace
    and (
      workspace.base ~= base
      or workspace.head ~= head
      or workspace.root ~= ctx.root
      or workspace.state_path ~= ctx.state_path
    )
  then
    M.leave(ctx)
    workspace.error, workspace.plan = "Review context changed; reopen review before using sections", nil
    return workspace
  end
  if not base or not head or (not context and not (guide and guide.chunks and #guide.chunks > 0)) then
    return workspace
  end
  if not workspace then
    local catalog, err = view.review_catalog
    view.review_catalog = nil
    if not catalog then catalog, err = chunks.inventory(ctx.root, base, head, view.path_args) end
    workspace = {
      catalog = catalog,
      error = err,
      windows = {},
      positions = {},
      base = base,
      head = head,
      root = ctx.root,
      state_path = ctx.state_path,
    }
    view.review_chunks = workspace
    -- Live snapshots publish only at dispatch, so an older request keeps its pinned inventory.
    if context and context.assistant_name and context.path and not context.auto_guide then
      M.publish_inventory(catalog, context.path)
    end
  end
  workspace.visible = function(chunk)
    return M.visible(ctx, chunk)
  end
  if workspace.catalog and workspace.observed ~= guide then
    workspace.observed = guide
    local plan, err = chunks.plan(workspace.catalog, guide)
    workspace.error = err
    if plan then
      local old_hunk = workspace.hunk
      workspace.plan, workspace.guide = plan, guide
      if old_hunk then
        workspace.active = plan.owner[old_hunk]
      end
      if workspace.active and not plan.by_id[workspace.active] then
        workspace.active = nil
      end
      restrict(ctx, workspace)
    end
  end
  if workspace.active and #M.visible(ctx, workspace.plan.by_id[workspace.active]) == 0 then
    M.leave(ctx)
  end
  return workspace
end

local function source_windows(ctx, callback)
  local entry = ctx.view.cur_entry
  if not entry or not entry.layout or not entry.opened then
    return
  end
  for _, file in ipairs(entry.layout:files()) do
    if file.bufnr and vim.api.nvim_buf_is_valid(file.bufnr) then
      for _, win in ipairs(vim.api.nvim_tabpage_list_wins(ctx.view.tabpage)) do
        if vim.api.nvim_win_get_buf(win) == file.bufnr then
          callback(win, file, entry.path)
        end
      end
    end
  end
end

function M.apply(ctx)
  local workspace = ctx.view.review_chunks
  local chunk = workspace and workspace.plan and workspace.plan.by_id[workspace.active]
  if not chunk then
    return
  end
  local ids = {}
  for _, hunk in ipairs(chunk.hunks) do
    table.insert(ids, hunk.id)
  end
  table.sort(ids)
  local signature = table.concat(ids, ":")
  workspace.source_error = nil
  source_windows(ctx, function(win, file, path)
    local record = workspace.windows[win]
    local key = tostring(file.bufnr) .. signature
    if record and record.key == key and vim.wo[win].foldmethod == "manual" then
      return
    end
    if record then
      restore(win, record)
      workspace.windows[win] = nil
    end
    local side = file.symbol == "a" and "LEFT" or "RIGHT"
    local hidden, err = chunks.hidden_ranges(chunk.hunks, path, side, vim.api.nvim_buf_line_count(file.bufnr))
    if not hidden then
      workspace.source_error = err
      return
    end
    local options = {}
    for _, name in ipairs(OPTIONS) do
      options[name] = vim.wo[win][name]
    end
    workspace.windows[win] = { key = key, buffer = file.bufnr, options = options }
    vim.api.nvim_win_call(win, function()
      local position = vim.fn.winsaveview()
      vim.wo.foldmethod, vim.wo.foldenable, vim.wo.foldlevel = "manual", true, 0
      vim.wo.foldcolumn, vim.wo.foldminlines = "0", 0
      vim.wo.foldtext = "' '"
      vim.cmd("normal! zE")
      for _, range in ipairs(hidden) do
        vim.cmd(range[1] .. "," .. range[2] .. "fold")
      end
      vim.fn.winrestview(position)
    end)
  end)
end

function M.can_read(ctx, hunk)
  local workspace = ctx.view.review_chunks
  local chunk = workspace and workspace.plan and workspace.plan.by_id[workspace.active]
  if not chunk or not hunk or workspace.source_error then
    return false
  end
  for _, visible in ipairs(M.visible(ctx, chunk)) do
    if visible.id == hunk.id then
      return true
    end
  end
  return false
end

function M.current(ctx, any_section, win, changed_only)
  local workspace = ctx.view.review_chunks
  local plan = workspace and workspace.plan
  local chunk = plan and plan.by_id[workspace.active]
  local hunks = any_section and workspace and workspace.catalog and workspace.catalog.hunks or (chunk and chunk.hunks)
  if not hunks then
    return
  end
  local current_win = win or vim.api.nvim_get_current_win()
  local row = vim.api.nvim_win_get_cursor(current_win)[1]
  local landing = workspace.after_landing
  if
    ctx.view.review_after_only
    and landing
    and landing.win == current_win
    and landing.row == row
    and workspace.hunk == landing.hunk
    and landing.buf == vim.api.nvim_win_get_buf(current_win)
  then
    return workspace.catalog.by_id[landing.hunk]
  end
  local result
  source_windows(ctx, function(win, file, path)
    if win ~= current_win then
      return
    end
    local side = file.symbol == "a" and "LEFT" or "RIGHT"
    for _, hunk in ipairs(hunks) do
      if hunk.path == path then
        local first = side == "LEFT" and hunk.left_start or hunk.right_start
        local count = side == "LEFT" and hunk.left_count or hunk.right_count
        local changed = workspace.catalog.changed_lines[hunk.id]
        if hunk.kind == "file"
          or (changed_only and changed and vim.tbl_contains(changed[side], row))
          or (not changed_only and count > 0 and row >= first and row < first + count)
        then
          result = hunk
          break
        end
      end
    end
  end)
  return result
end

function M.guide_hunk(ctx)
  local current = vim.api.nvim_get_current_win()
  local previous = vim.fn.win_getid(vim.fn.winnr("#"))
  local layout = ctx.view.cur_layout
  local source, last
  for _, win in ipairs(layout and layout.windows or {}) do
    if win.id == current then
      ctx.view.review_source_win = current
      return M.current(ctx, true, current, true)
    elseif win.id == previous then
      source = previous
    elseif win.id == ctx.view.review_source_win then
      last = win.id
    end
  end
  local main = layout and layout:get_main_win()
  source = last or source or (main and main.id)
  if source and vim.api.nvim_win_is_valid(source) then
    ctx.view.review_source_win = source
    return M.current(ctx, true, source, true)
  end
end

capture = function(ctx, workspace)
  if not workspace.active then
    return
  end
  local current = M.current(ctx) or M.guide_hunk(ctx)
  local saved = { hunk = current and current.id or workspace.hunk, views = {} }
  source_windows(ctx, function(win, file, path)
    saved.views[path .. ":" .. file.symbol] = vim.api.nvim_win_call(win, vim.fn.winsaveview)
  end)
  workspace.positions[workspace.active] = saved
end

function M.activate(ctx, id, hunk_id, state, source, keep_focus, on_open)
  local workspace = ctx.view.review_chunks
  local chunk = workspace and workspace.plan and workspace.plan.by_id[id]
  if not chunk then
    return false, workspace and workspace.error or "Generate a section plan first"
  end
  local visible = M.visible(ctx, chunk)
  if #visible == 0 then
    return false, "This section has no hunks in the current ownership scope"
  end
  local same_section_preview = keep_focus and workspace.active == id
  if not same_section_preview or not hunk_id then capture(ctx, workspace) end
  local saved = workspace.positions[id]
  local wanted = hunk_id or (saved and saved.hunk)
  local hunk
  for _, item in ipairs(visible) do
    if item.id == wanted then
      hunk = item
    end
  end
  if hunk_id and not hunk then
    return false, "This hunk is outside the current section/scope"
  end
  if not hunk then
    for _, item in ipairs(visible) do
      if not (state.read_hunks or {})[item.id] then
        hunk = item
        break
      end
    end
  end
  hunk = hunk or visible[1]
  local entries = {}
  if not source then
    -- The file panel is only a filtered presentation of the native entries.
    for _, set in ipairs(ctx.view.files.sets) do
      for _, entry in ipairs(set) do
        if entry.path == hunk.path then
          table.insert(entries, { path = entry.path, entry = entry })
        end
      end
    end
    if #entries == 0 then
      return false, "No native Diffview file for " .. hunk.path .. " in this pinned review"
    end
  end
  workspace.active, workspace.hunk, workspace.after_landing = id, hunk.id, nil
  if not same_section_preview then restrict(ctx, workspace) end
  if source then
    for _, entry in ipairs(ctx.view.panel:ordered_file_list()) do
      table.insert(entries, { path = entry.path, entry = entry })
    end
  end
  local target = source or chunks.jump_source(hunk, workspace.catalog)
  if not source then
    target.revision = target.side == "LEFT" and workspace.base or workspace.head
  end
  local opened, err = require("utils.diffview_review_navigation").open({
    root = ctx.root,
    view = ctx.view,
    base = workspace.base,
    head = workspace.head,
    entries = entries,
    native_only = not source or keep_focus,
    keep_focus = keep_focus,
    before_open = function()
      M.apply(ctx)
    end,
    on_open = function(win)
      if not hunk_id and saved and saved.hunk == hunk.id then
        source_windows(ctx, function(win, file, path)
          local position = saved.views[path .. ":" .. file.symbol]
          if position then
            vim.api.nvim_win_call(win, function()
              vim.fn.winrestview(position)
            end)
          end
        end)
      end
      if ctx.view.review_after_only and not source then
        local layout = ctx.view.cur_layout
        local left, right = layout.a.id, layout.b.id
        if win == left then
          local buf = vim.api.nvim_win_get_buf(right)
          local row = chunks.deletion_line(hunk, workspace.catalog, vim.api.nvim_buf_line_count(buf))
          vim.api.nvim_win_set_cursor(right, { row, 0 })
          vim.api.nvim_win_call(right, function()
            vim.cmd(keep_focus and "normal! zv" or "normal! zvzz")
          end)
          workspace.after_landing = { win = right, buf = buf, row = row, hunk = hunk.id }
          ctx.view.review_source_win = right
        end
        require("utils.diffview_review_tui").after_only(left, right, true)
      end
      if on_open then
        on_open(win)
      end
    end,
  }, target)
  if not opened then
    return false, err or "Could not open this hunk in the pinned Diffview"
  end
  return true
end

function M.next(ctx, direction, kind, read_hunks)
  local workspace = ctx.view.review_chunks
  if not (workspace and workspace.plan) then
    return nil
  end
  local route = {}
  for _, chunk in ipairs(workspace.plan.chunks) do
    local visible = M.visible(ctx, chunk)
    if kind == "chunk" then
      if #visible > 0 then
        table.insert(route, { chunk_id = chunk.id })
      end
    elseif chunk.id == workspace.active then
      for _, hunk in ipairs(visible) do
        table.insert(route, { chunk_id = chunk.id, hunk_id = hunk.id })
      end
    end
  end
  local current = M.current(ctx)
  local current_id = current and current.id or workspace.hunk
  local start = direction > 0 and 0 or #route + 1
  for index, item in ipairs(route) do
    if kind == "chunk" and item.chunk_id == workspace.active or kind ~= "chunk" and item.hunk_id == current_id then
      start = index
      break
    end
  end
  for step = 1, #route do
    local item = route[(start - 1 + direction * step) % #route + 1]
    if kind ~= "unviewed" or not read_hunks[item.hunk_id] then
      return item
    end
  end
end

return M
