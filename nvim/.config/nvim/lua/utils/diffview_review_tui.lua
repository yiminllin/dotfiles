local M = {}
local running = {}

function M.listen(handler)
  -- Socket names have a short platform limit, independent of the repository path.
  local dir, err = vim.uv.fs_mkdtemp("/tmp/diffview-review.XXXXXX")
  if not dir then
    return nil, err
  end
  local path = dir .. "/review.sock"
  local server = vim.uv.new_pipe(false)
  local clients = {}
  local function close()
    for client in pairs(clients) do
      if not client:is_closing() then
        client:close()
      end
    end
    if not server:is_closing() then
      server:close()
      vim.uv.fs_unlink(path)
      vim.uv.fs_rmdir(dir)
    end
  end
  local ok
  ok, err = server:bind(path)
  if not ok then
    close()
    return nil, err
  end
  ok, err = server:listen(8, function(accept_err)
    if accept_err then
      return
    end
    local client = vim.uv.new_pipe(false)
    local function disconnect()
      clients[client] = nil
      if not client:is_closing() then
        client:close()
      end
    end
    if not server:accept(client) then
      disconnect()
      return
    end
    clients[client] = true
    local input = ""
    client:read_start(function(read_err, data)
      if read_err or not data or #input + #data > 65536 then
        disconnect()
        return
      end
      input = input .. data
      local newline = input:find("\n", 1, true)
      if not newline then
        return
      end
      client:read_stop()
      vim.schedule(function()
        if client:is_closing() then
          return
        end
        local decoded, request = pcall(vim.json.decode, input:sub(1, newline - 1))
        local reply
        if decoded and type(request) == "table" then
          local handled, result, reason = pcall(handler, request)
          if handled and result ~= nil then
            reply = { result = result }
          else
            reply = { error = handled and (reason or "Review action failed") or tostring(result) }
          end
        else
          reply = { error = "Invalid review request" }
        end
        local encoded, payload = pcall(vim.json.encode, reply)
        client:write((encoded and payload or '{"error":"Could not encode review reply"}') .. "\n", disconnect)
      end)
    end)
  end)
  if not ok then
    close()
    return nil, err
  end
  return { path = path, close = close }
end

local function dock_width()
  return math.max(24, math.min(58, math.floor(vim.o.columns * 0.36)))
end

local function split_anchor(server, tab)
  if tab == server.owner then
    local view = require("diffview.lib").tabpage_to_view(tab)
    local layout = view and view.cur_layout
    local before = layout and layout.a and layout.a.id
    if before and vim.api.nvim_win_is_valid(before) then
      if vim.api.nvim_win_get_config(before).hide then
        return layout.b.id, "left"
      end
      return before, "right"
    end
  end
  local before = server.scroll_before
  if before and vim.api.nvim_win_is_valid(before) and vim.api.nvim_win_get_tabpage(before) == tab then
    if vim.api.nvim_win_get_config(before).hide then
      local after = vim.w[before].review_after_win
      if after and vim.api.nvim_win_is_valid(after) then
        return after, "left"
      end
    end
    return before, "right"
  end
  return vim.api.nvim_tabpage_get_win(tab), "right"
end

function M.after_only(left, right, enabled)
  local hidden = vim.api.nvim_win_get_config(left).hide == true
  if enabled and vim.api.nvim_get_current_win() == left then
    vim.api.nvim_set_current_win(right)
  end
  if hidden == enabled then
    return
  end
  if enabled then
    vim.w[left].review_after_win = right
    vim.api.nvim_win_set_config(left, {
      relative = "editor",
      row = 0,
      col = 0,
      width = vim.api.nvim_win_get_width(left),
      height = math.max(2, vim.api.nvim_win_get_height(left)),
      hide = true,
      focusable = false,
    })
  else
    local anchor = vim.iter(vim.api.nvim_tabpage_list_wins(vim.api.nvim_win_get_tabpage(right))):find(function(win)
      return vim.w[win].review_dock and vim.api.nvim_win_get_config(win).relative == ""
    end) or right
    vim.api.nvim_win_set_config(left, { split = "left", win = anchor })
  end
end

function M.balance_horizontal(left, right)
  if vim.api.nvim_win_get_config(left).hide then
    return
  end
  local delta = math.floor((vim.api.nvim_win_get_width(left) + vim.api.nvim_win_get_width(right)) / 2)
    - vim.api.nvim_win_get_width(left)
  if delta == 0 then return end
  for _, win in ipairs(vim.api.nvim_tabpage_list_wins(vim.api.nvim_win_get_tabpage(left))) do
    if vim.w[win].review_dock and vim.api.nvim_win_get_config(win).relative == ""
      and vim.api.nvim_win_get_position(win)[2] > vim.api.nvim_win_get_position(left)[2]
      and vim.api.nvim_win_get_position(win)[2] < vim.api.nvim_win_get_position(right)[2]
    then
      -- Move both edges together so only the code pane widths change.
      if delta > 0 then vim.fn.win_move_separator(win, delta) end
      vim.fn.win_move_separator(left, delta)
      if delta < 0 then vim.fn.win_move_separator(win, delta) end
      return
    end
  end
  vim.fn.win_move_separator(left, delta)
end

local function resize_dock(server)
  local win = server.win
  if server.wide then
    vim.api.nvim_win_set_config(win, {
      relative = "editor", row = 0, col = 0,
      width = vim.o.columns, height = math.max(1, vim.o.lines - vim.o.cmdheight),
      zindex = 40,
    })
    return
  end
  if vim.api.nvim_win_get_config(win).relative ~= "" then
    local anchor, side = split_anchor(server, vim.api.nvim_win_get_tabpage(win))
    vim.api.nvim_win_set_config(win, { split = side, win = anchor, width = dock_width() })
  end
  local width = dock_width()
  if vim.api.nvim_win_get_width(win) ~= width then vim.api.nvim_win_set_width(win, width) end
  if vim.t.review_first_pass_owner == server.owner then
    server.handle({ op = "balance_scroll" })
  else
    if server.balance then server.balance() end
  end
end

local function move_dock(owner, target, scroll_before)
  local server = running[owner]
  if not server then return false end
  if scroll_before then server.scroll_before = scroll_before end
  local win = server.win
  if not win or not vim.api.nvim_win_is_valid(win) or vim.api.nvim_win_get_tabpage(win) == target then return false end
  local anchor, side = split_anchor(server, target)
  vim.api.nvim_win_set_config(win, { split = side, win = anchor, width = dock_width() })
  resize_dock(server)
  return true
end

local function dock(server, tab, route)
  if not vim.api.nvim_tabpage_is_valid(tab) then
    return false, "The pinned review is closed"
  end
  vim.api.nvim_set_current_tabpage(tab)
  if route.mode == "read_thread" or route.mode == "done_thread" then
    local state, err = server.handle({ op = route.mode == "read_thread" and "read" or "done", id = route.id })
    if not state then return nil, err end
  end
  if route.mode or not server.route then
    server.route = { mode = route.mode, id = route.id, serial = (server.route and server.route.serial or 0) + 1 }
  end
  if server.win and vim.api.nvim_win_is_valid(server.win) then
    move_dock(server.owner, tab)
    if route.stay_in_code then return true end
    vim.api.nvim_set_current_win(server.win)
    vim.schedule(function()
      if vim.api.nvim_get_current_win() == server.win then vim.cmd.startinsert() end
    end)
    return true
  end
  local buf = vim.api.nvim_create_buf(false, true)
  local width = dock_width()
  local anchor, side = split_anchor(server, tab)
  local win = vim.api.nvim_open_win(buf, not route.stay_in_code, {
    split = side, win = anchor, width = width,
  })
  server.win = win
  vim.w[win].review_dock = true
  vim.api.nvim_create_autocmd("WinClosed", {
    pattern = tostring(win), once = true,
    callback = function()
      vim.schedule(function()
        if server.balance and vim.api.nvim_get_current_tabpage() == tab then
          server.balance()
        end
      end)
    end,
  })
  vim.wo[win].winfixwidth = true
  if server.balance then server.balance() end
  vim.wo[win].number, vim.wo[win].relativenumber = false, false
  vim.w[win].diffview_review_dock = true
  vim.wo[win].winbar = require("utils.diffview_review_format").focus_label(win, "") .. " Review "
  vim.bo[buf].bufhidden = "wipe"
  local job = vim.api.nvim_win_call(win, function()
    return vim.fn.jobstart({ server.exe, server.path }, {
      term = true,
      on_exit = function()
        vim.schedule(function()
          if vim.api.nvim_win_is_valid(win) and vim.api.nvim_win_get_buf(win) == buf then
            vim.api.nvim_win_close(win, true)
          end
        end)
      end,
    })
  end)
  if job <= 0 then
    vim.api.nvim_win_close(win, true)
    return false, "Could not start the docked review"
  end
  -- Guide owns its scroll position. Do not keep old terminal frames as history.
  vim.bo[buf].scrollback = 1
  for key, byte in pairs({ ["<C-h>"] = "\8", ["<C-j>"] = "\10", ["<C-k>"] = "\11", ["<C-l>"] = "\12", ["<Esc>"] = "\27" }) do
    vim.keymap.set("t", key, function() vim.api.nvim_chan_send(job, byte) end, { buffer = buf })
  end
  vim.keymap.set("n", "<CR>", "<cmd>startinsert<cr>", { buffer = buf, desc = "Focus the review controls" })
  vim.api.nvim_create_autocmd("BufEnter", {
    buffer = buf,
    callback = function() vim.cmd.startinsert() end,
  })
  if not route.stay_in_code then vim.cmd.startinsert() end
  return true
end

function M.reopen(tab, route)
  local server = running[tab]
  if not server then
    return nil, "Open the review TUI from its Diffview tab first"
  end
  route = route or {}
  local current = vim.api.nvim_get_current_tabpage()
  local target = vim.t.review_first_pass_owner == tab and current or tab
  return dock(server, target, route)
end

function M.open(tab, handler, dispose, route, balance)
  if running[tab] then
    return M.reopen(tab, route)
  end
  local exe = vim.fn.exepath("review-tui")
  if exe == "" then
    return nil, "Install review-tui with cargo install --path review-tui"
  end
  local server, err
  server, err = M.listen(function(request)
    if request.op == "zoom" then
      if vim.api.nvim_get_current_win() ~= server.win then
        return nil, "Focus the review dock first"
      end
      server.wide = not server.wide
      resize_dock(server)
      request.op = "snapshot"
    end
    if request.op == "focus_down" then
      if vim.api.nvim_get_current_win() ~= server.win then return nil, "Focus the review dock first" end
      if vim.env.TMUX_PANE and vim.env.TMUX then
        vim.system({ "tmux", "select-pane", "-D", "-t", vim.env.TMUX_PANE }, { text = true }, function() end)
      end
      request.op = "snapshot"
    end
    if request.op == "focus_left" or request.op == "focus_right" then
      if vim.api.nvim_get_current_win() ~= server.win or vim.api.nvim_get_mode().mode ~= "t" then
        return nil, "Focus the review dock first"
      end
      if server.wide then
        server.wide = false
        resize_dock(server)
      end
      local direction = request.op == "focus_left" and "h" or "l"
      vim.api.nvim_input(([[<C-\><C-n><Cmd>wincmd %s<CR>]]):format(direction))
      request.op = "snapshot"
    end
    local data, reason = handler(request)
    if data and server.wide and (request.op == "jump" or request.op == "continuous" or request.op == "thread_actions") then
      server.wide = false
      resize_dock(server)
    end
    if type(data) == "table" then
      data.dock_wide, data.dock_route = server.wide == true, server.route
      data.dock_focused = vim.api.nvim_get_current_win() == server.win
      data.dock_resize_generation = server.resize_generation
    end
    return data, reason
  end)
  if not server then
    return nil, err
  end
  server.exe, server.balance, server.owner = exe, balance, tab
  server.handle = handler
  server.resize_generation = 0
  running[tab] = server
  local group = vim.api.nvim_create_augroup("DiffviewReviewTui" .. tab, { clear = true })
  local function stop()
    if running[tab] ~= server then
      return
    end
    server.close()
    running[tab] = nil
    vim.api.nvim_del_augroup_by_id(group)
    dispose()
  end
  vim.api.nvim_create_autocmd("TabClosed", {
    group = group,
    callback = function()
      if not vim.api.nvim_tabpage_is_valid(tab) then
        vim.schedule(stop)
      end
    end,
  })
  vim.api.nvim_create_autocmd("VimResized", {
    group = group,
    callback = function()
      local current = vim.api.nvim_get_current_tabpage()
      if server.win and vim.api.nvim_win_is_valid(server.win) and vim.api.nvim_win_get_tabpage(server.win) == current then
        server.resize_generation = server.resize_generation + 1
        resize_dock(server)
      end
    end,
  })
  vim.api.nvim_create_autocmd("FocusGained", {
    group = group,
    callback = function()
      local win = server.win
      if not win or not vim.api.nvim_win_is_valid(win) or vim.api.nvim_win_get_tabpage(win) ~= vim.api.nvim_get_current_tabpage() then
        return
      end
      local last = vim.api.nvim_buf_line_count(vim.api.nvim_win_get_buf(win))
      -- Closing a tmux popup also restores focus. Leave an intact frame alone.
      if vim.fn.line("w$", win) < last then
        vim.api.nvim_win_set_cursor(win, { last, 0 })
      end
    end,
  })
  vim.api.nvim_create_autocmd("VimLeavePre", { group = group, callback = server.close })
  return M.reopen(tab, route)
end

function M.session(ctx, actions)
  local first = require("utils.diffview_review_first_pass")
  local chunks = require("utils.diffview_review_chunks")
  local threads = require("utils.diffview_review_threads")
  local format = require("utils.diffview_review_format")
  local key = ctx.base_oid .. ".." .. ctx.head_oid
  local tab = ctx.view.tabpage
  local commits, patch, range_patch, workspace, selection
  local range_views = {}
  local targets, conversations, scroll_folds = {}, {}, {}
  local pending_preview
  local handle
  local function review_action(op)
    local ok, err = handle({ op = op })
    if not ok and err then vim.notify(err, vim.log.levels.WARN) end
  end

  local function comments(state)
    return state.first_pass_comments and state.first_pass_comments[key] or {}
  end

  local function patch_comments(state)
    return vim.list_extend(vim.list_extend({}, state.comments), comments(state))
  end

  local function load_patch_marks()
    local state = actions.load()
    return patch_comments(state), state.read_hunks
  end

  local function note(ws, side, item, last, original)
    local shared = ws.patch.commit.key == "range"
    local function list(state)
      return shared and state.comments or comments(state)
    end
    local target = {
      commit = not shared and ws.patch.commit.id or nil,
      parent = not shared and ws.patch.commit.base or nil,
      side = side,
      file = item.path,
      file_level = not item.line or nil,
      line = item.line,
      end_line = last,
    }
    actions.edit({ file = item.path }, item.line, last, original and original.body or "", function(body)
      body = vim.trim(body)
      if body == "" then
        return
      end
      local state = actions.load()
      local notes = list(state)
      if original then
        local existing = vim.iter(notes):find(function(comment)
          return threads.identity(comment) == threads.identity(original)
        end)
        if not existing then return end
        existing.body = body
      else
        target.local_id = require("utils.diffview_review_agent").new_id("local")
        target.body = body
        target.created_at = os.date("!%Y-%m-%dT%H:%M:%SZ")
        if shared then
          actions.anchor(target)
        end
        table.insert(notes, target)
      end
      if not shared then
        state.first_pass_comments = state.first_pass_comments or {}
        state.first_pass_comments[key] = notes
      end
      if actions.save(state) then
        first.mark(ws, patch_comments(state), state.read_hunks)
      end
    end, target.file_level and "Private file note" or (shared and "Private note" or "Private commit note"))
  end

  local function markdown_group(detail, title, lines, code)
    if #lines == 0 then
      return
    end
    vim.list_extend(detail, { "", "### " .. title, "" })
    if code then
      local fence = "~~~"
      for _, line in ipairs(lines) do
        for run in line:gmatch("~+") do
          if #run >= #fence then
            fence = string.rep("~", #run + 1)
          end
        end
      end
      table.insert(detail, fence)
      vim.list_extend(detail, lines)
      table.insert(detail, fence)
    else
      vim.list_extend(detail, lines)
    end
  end

  local function explain(detail, note)
    if not note then return end
    if note.motivation then
      markdown_group(detail, "Why", { note.motivation })
    end
    markdown_group(detail, "Core code change", note.code, true)
    markdown_group(detail, "Example", note.example, true)
    local lines = {}
    for _, item in ipairs(note.lines) do
      local label = item.label and ("**" .. item.label .. "** — ") or ""
      lines[#lines + 1] = "- " .. label .. item.text
    end
    markdown_group(detail, "Walkthrough", lines)
  end

  local function snapshot(state, guide)
    local data = {
      label = actions.label,
      boundary = ctx.base_oid:sub(1, 8) .. ".." .. ctx.head_oid:sub(1, 8),
      guide = {},
      threads = {},
      first_pass = {},
      scope = ctx.view.review_scope and ctx.view.review_scope.enabled and "Phoenix" or "All",
    }
    local update = require("utils.diffview_review_agent").guide_status(ctx.state_path)
    local matching_update = update and update.base_oid == ctx.base_oid and update.head_oid == ctx.head_oid
    data.guide_status = guide and "idle" or "missing"
    if matching_update then
      data.guide_status = update.error == "Guide update was cancelled" and "cancelled" or update.status
    end
    targets, conversations = {}, {}
    local function add(view, id, label, detail, indent, target, viewed)
      local row =
        { id = id, label = label, detail = detail, indent = indent, viewed = viewed, jumpable = target ~= nil }
      table.insert(data[view], row)
      targets[id] = target
    end
    local overview = guide
        and {
          guide.summary,
          "",
          "**Before:** " .. guide.behavior_change.before,
          "",
          "**After:** " .. guide.behavior_change.after,
          "",
        }
      or { "Generate the guide in Neovim to see review sections." }
    add("guide", "overview", "Overview", overview)
    data.guide[1].section_pos = 0
    if matching_update and update.error then
      vim.list_extend(overview, { "", update.error })
    end
    if guide then
      markdown_group(overview, "Review flow", guide.diagram, true)
    end
    local semantic = ctx.view.review_chunks
    local active_hunk
    local commit_open = workspace and vim.api.nvim_get_current_tabpage() == workspace.tab and workspace.patch.commit
    if commit_open then
      data.current = commit_open.key == "range" and "All changes"
        or ("Commit " .. commit_open.id:sub(1, 8) .. " · " .. commit_open.label)
      local side = workspace.side or "RIGHT"
      local win = workspace.wins[side]
      if vim.api.nvim_win_is_valid(win) then
        local line = vim.api.nvim_win_get_cursor(win)[1]
        local rows = workspace.patch.sides
        local row = rows[side][line]
        if commit_open.key == "range" then
          local function changed(item) return (item.kind == "+" or item.kind == "-") and item.hunk end
          active_hunk = changed(row) or changed(rows[side == "LEFT" and "RIGHT" or "LEFT"][line])
        end
        if row.path and row.line then
          data.current = data.current .. " › " .. row.path .. ":" .. row.line
        end
      end
    elseif vim.api.nvim_get_current_tabpage() == tab then
      local entry = ctx.view.cur_entry
      data.current = entry and entry.path or nil
      active_hunk = semantic and actions.current_hunk()
    end
    if commit_open then
      local win = workspace.wins[workspace.side or "RIGHT"]
      if vim.api.nvim_win_is_valid(win) then
        local buf = vim.api.nvim_win_get_buf(win)
        local row = vim.api.nvim_win_get_cursor(win)[1]
        local id = (vim.b[buf].review_note_rows or {})[tostring(row)]
        data.thread_cursor = id and ("thread:" .. id) or nil
      end
    elseif actions.current_thread then
      local id = actions.current_thread(state)
      data.thread_cursor = id and ("thread:" .. id) or nil
    end
    local active_section = semantic
      and semantic.plan
      and ((active_hunk and semantic.plan.owner[active_hunk])
        or (vim.api.nvim_get_current_tabpage() == tab and semantic.active))
    if semantic and semantic.error then
      vim.list_extend(overview, { "", "**Sections:** " .. semantic.error })
    end
    data.section_rail = {}
    for _, chunk in ipairs(semantic and semantic.plan and semantic.plan.chunks or {}) do
      local hunks = semantic.visible(chunk)
      local read, total = chunks.read_count(chunk.hunks, state)
      local weight = 0
      for _, hunk in ipairs(chunk.hunks) do
        local lines = semantic.catalog.changed_lines[hunk.id]
        if lines then weight = weight + #lines.LEFT + #lines.RIGHT end
      end
      table.insert(data.section_rail, { done = read, total = total, weight = weight })
      local detail = { "## " .. chunk.title }
      markdown_group(detail, "Review flow", chunk.diagram, true)
      vim.list_extend(detail, { "", chunk.summary })
      if chunk.relationship ~= "" then
        vim.list_extend(detail, { "", chunk.relationship })
      end
      markdown_group(detail, "Review checks", chunk.checks)
      vim.list_extend(detail, { "", ("%d of %d viewed"):format(read, total) })
      if #hunks == 0 then
        vim.list_extend(detail, { "", "Outside current ownership scope. `Enter` opens this section in Scrollview." })
      elseif #hunks ~= total then
        vim.list_extend(detail, { "", "Switch to All scope (`f`) to mark the entire section." })
      end
      local section_id = "section:"
        .. chunk.id
        .. ":"
        .. vim.fn.sha256(vim.json.encode(vim.tbl_map(function(hunk)
          return hunk.id
        end, chunk.hunks)))
      add(
        "guide",
        section_id,
        chunk.number .. ". " .. chunk.title,
        detail,
        0,
        { chunk_id = chunk.id, section = true },
        read == total
      )
      local section = data.guide[#data.guide]
      section.fold_key = chunk.id
      section.section_pos = chunk.number
      section.scroll_jump = #hunks == 0
      if active_section == chunk.id then
        if not commit_open then
          data.current = ("Section %d · %s"):format(chunk.number, chunk.title)
            .. (data.current and (" › " .. data.current) or "")
        end
        section.current, data.guide_cursor = true, section_id
        data.section_cursor = section_id
      end
      local groups, by_key, related = {}, {}, {}
      for index, group in ipairs(chunk.related or {}) do
        for _, id in ipairs(group.hunks) do
          related[id] = index
        end
      end
      for _, hunk in ipairs(hunks) do
        local key = related[hunk.id] or hunk.path
        local group = by_key[key]
        if not group then
          group = { hunks = {}, related = type(key) == "number" and chunk.related[key] or nil }
          groups[#groups + 1], by_key[key] = group, group
        end
        group.hunks[#group.hunks + 1] = hunk
      end
      local i = 0
      for _, group in ipairs(groups) do
        local first_hunk = group.hunks[1]
        local heading = section
        local summary = group.related and group.related.title or chunk.file_summaries[first_hunk.path]
        if summary and (group.related or #group.hunks > 1) then
          local detail = { "## " .. summary }
          explain(detail, group.related)
          if #detail == 1 then
            vim.list_extend(detail, { "", "Expand this group for individual hunk details." })
          end
          local key = group.related and group.related.hunks[1] or first_hunk.id
          add("guide", "related:" .. key, summary, detail, 1,
            { chunk_id = chunk.id, hunk_id = first_hunk.id })
          heading = data.guide[#data.guide]
          heading.parent, heading.fold_key = section_id, chunk.id .. ":group:" .. key
          heading.section_pos = chunk.number
        end
        for index, hunk in ipairs(group.hunks) do
          i = i + 1
          local source = chunks.jump_source(hunk, semantic.catalog)
          local location = source.path .. (source.line and (":" .. source.line) or "")
          local viewed_hunk = state.read_hunks[hunk.id] == true
          local hunk_detail = {
            ("**Hunk %d of %d · %s**"):format(i, #hunks, viewed_hunk and "Viewed" or "Not viewed"),
            "",
            "`" .. location .. "` · " .. (source.side == "LEFT" and "Before" or "After"),
          }
          local note = chunk.hunk_notes[hunk.id]
          local title = note and note.title
          if not title then
            local fallback = hunk.kind == "file" and "File change"
              or (#group.hunks == 1 and "Code change" or ("Change %d"):format(index))
            title = chunks.hunk_symbol(hunk) or fallback
          end
          if note and note.title then table.insert(hunk_detail, 1, "## " .. note.title) end
          explain(hunk_detail, note)
          if group.related then
            vim.list_extend(hunk_detail, { "", "Shared explanation: " .. group.related.title })
          elseif not note then
            vim.list_extend(hunk_detail, { "", "No explanation yet. `r` updates the guide; `Enter` opens the hunk." })
          end
          add(
            "guide",
            "hunk:" .. hunk.id,
            title,
            hunk_detail,
            heading == section and 1 or 2,
            { chunk_id = chunk.id, hunk_id = hunk.id },
            viewed_hunk
          )
          local row = data.guide[#data.guide]
          row.parent, row.current = heading.id, active_hunk == hunk.id
          row.section_pos = chunk.number
          if row.current then
            section.current = false
            data.guide_cursor = row.id
            if not commit_open then
              data.current = ("Section %d · %s › Hunk %d · %s"):format(
                chunk.number,
                chunk.title,
                i,
                vim.fs.basename(location)
              )
            end
          end
        end
      end
    end
    if commit_open then
      data.scrollview = true
      data.section_cursor, data.guide_cursor = "overview", "overview"
      for _, row in ipairs(data.guide) do row.current = row.id == "overview" end
      local function files(dir, depth)
        for _, item in ipairs(dir.children) do
          if item.children then
            local closed = scroll_folds[item.path]
            add("guide", "folder:" .. item.path, (closed and "› " or "⌄ ") .. item.name .. "/",
              {}, depth, { folder = item.path })
            if not closed then files(item, depth + 2) end
          else
            local viewed = commit_open.key == "range" and vim.iter(item.hunks):all(function(id)
              return state.read_hunks[id] == true
            end)
            local note = workspace.notes_by_id[workspace.file_notes[item.path]]
            local preview = note and format.thread_preview(note)
            add("guide", "file:" .. item.path, item.status .. " " .. (preview and preview.icon .. " " or "") .. item.name,
              { item.path }, depth, { file_row = item.row, file = item }, viewed)
            data.guide[#data.guide].current = workspace.active_file and workspace.active_file.path == item.path or false
          end
        end
      end
      files(workspace.patch.tree, 1)
    end
    local all = patch_comments(state)
    local thread_order = {}
    for index, comment in ipairs(all) do
      local badge, _, icon, level = format.thread_badge(comment)
      local status = format.comment_status_text(comment)
      local detail = status ~= "" and { status } or {}
      local target = {
        path = comment.file,
        file = comment.file,
        side = comment.side or "RIGHT",
        line = comment.start_line or comment.line,
        end_line = comment.end_line or comment.line,
        file_level = comment.file_level,
        commit = comment.comparison and "range" or comment.commit,
        parent = comment.parent,
        anchor_status = comment.anchor_status,
      }
      if not target.commit then
        target.revision = comment.anchor and comment.anchor.commit_sha or nil
      end
      local label = (
        comment.comparison and "All changes · " or (target.commit and (target.commit:sub(1, 8) .. " ") or "")
      )
        .. (target.path or "Comment")
        .. (target.file_level and " · file note" or (target.line and (":" .. target.line .. " " .. target.side) or ""))
      local id = "thread:" .. tostring(threads.identity(comment))
      add("threads", id, label, detail, 0, target)
      local row = data.threads[#data.threads]
      row.messages = threads.messages(comment)
      row.preview = format.thread_summary(comment, 120)
      row.kind = format.thread_kind(comment)
      row.icon, row.severity, row.badge = icon, level, badge
      row.path = comment.file
      row.line = target.line
      row.side = target.side
      row.state = format.thread_state(comment)
      row.attention = row.state == "Unread" or row.state == "Needs input"
      row.replyable = not comment.commit
      conversations[id], thread_order[id] = comment, index
    end
    local ranks = { Done = 1, Unread = 2, ["Needs input"] = 3, Replying = 4, Queued = 5, Pending = 6 }
    table.sort(data.threads, function(a, b)
      local left, right = ranks[a.state] or 8, ranks[b.state] or 8
      if left ~= right then
        return left < right
      end
      return thread_order[a.id] < thread_order[b.id]
    end)
    local tree, dirs = {}, {}
    for _, row in ipairs(data.threads) do
      local path, parent = "", nil
      local parts = vim.split(row.path or "Unknown file", "/", { plain = true })
      for index, name in ipairs(parts) do
        local folder = index < #parts
        path = path .. name .. (folder and "/" or "")
        if not dirs[path] then
          local item = { id = "thread-tree:" .. path, label = name .. (folder and "/" or ""),
            detail = {}, jumpable = false, children = {} }
          dirs[path] = item
          table.insert(parent and parent.children or tree, item)
        end
        parent = dirs[path]
      end
      table.insert(parent.children, row)
    end
    data.thread_tree = {}
    local function flatten(nodes, depth)
      table.sort(nodes, function(a, b)
        if not a.children and not b.children then
          if (a.line or 0) ~= (b.line or 0) then return (a.line or 0) < (b.line or 0) end
          return thread_order[a.id] < thread_order[b.id]
        end
        local a_dir, b_dir = vim.endswith(a.label, "/"), vim.endswith(b.label, "/")
        if a_dir ~= b_dir then return a_dir end
        if a.label:lower() == b.label:lower() then return a.label < b.label end
        return a.label:lower() < b.label:lower()
      end)
      for _, node in ipairs(nodes) do
        local children = node.children
        while vim.endswith(node.label, "/") and children and #children == 1
          and children[1].children and vim.endswith(children[1].label, "/") do
          node.label = node.label .. children[1].label
          children = children[1].children
        end
        node.children, node.indent = nil, depth
        table.insert(data.thread_tree, node)
        if children then flatten(children, depth + 1) end
      end
    end
    flatten(tree, 0)
    local function counts(item)
      return string.format("  +%d −%d", item.added, item.removed)
    end
    for i, commit in ipairs(commits or {}) do
      local range = commit.key == "range"
      local label = range and commit.label or ((i - 1) .. ". " .. commit.id:sub(1, 8) .. " " .. commit.label)
      local stats = commit.files > 0 and (commit.files .. (commit.files == 1 and " file" or " files") .. counts(commit))
        or "No changes"
      local detail = {
        label,
        stats,
        "",
        range and "Scroll the full review side by side in Neovim. No file or commit switches."
          or ("Compared with first parent " .. commit.base:sub(1, 8)),
        "",
        "Enter  Open the continuous patch",
        "Space  Show file and symbol counts",
      }
      local commit_id = "commit:" .. commit.key
      add("first_pass", commit_id, label .. " · " .. stats, detail, 0, { commit = commit.key, row = 1 })
      data.first_pass[#data.first_pass].current = commit_open == commit
      if patch and patch.commit == commit then
        for _, file in ipairs(patch.files) do
          local id = commit.key .. ":" .. file.path
          add(
            "first_pass",
            "file:" .. id,
            file.label .. counts(file),
            { file.label .. counts(file) },
            1,
            { commit = commit.key, row = file.row }
          )
          data.first_pass[#data.first_pass].parent = commit_id
          for i_sym, symbol in ipairs(file.symbols) do
            add(
              "first_pass",
              "symbol:" .. id .. ":" .. i_sym,
              symbol.label .. counts(symbol),
              { file.label, symbol.label .. counts(symbol) .. " (approximate attribution)" },
              2,
              { commit = commit.key, row = symbol.row, side = symbol.side }
            )
            data.first_pass[#data.first_pass].parent = "file:" .. id
          end
        end
      end
    end
    data.selection = selection
    return data
  end

  local function load_commits()
    if commits then
      return true
    end
    local err
    commits, err = first.commits(ctx)
    return commits ~= nil, err
  end

  local function save_range_view()
    if not workspace or workspace.patch ~= range_patch or not vim.api.nvim_tabpage_is_valid(workspace.tab) then
      return
    end
    local views = { side = workspace.side }
    for side, win in pairs(workspace.wins) do
      views[side] = vim.api.nvim_win_call(win, vim.fn.winsaveview)
    end
    range_views[workspace.range_section or "overview"] = views
  end

  local function open_range(section)
    if not range_patch then
      local err
      range_patch, err = first.build(ctx, { key = "range", id = ctx.head_oid, base = ctx.base_oid })
      if not range_patch then return nil, err end
    end
    local row = not section and 1 or range_patch.hunk_landing[section.hunks[1].id]
    if not row then return nil, "This section is not in the pinned patch" end
    save_range_view()
    local key = section and section.id or "overview"
    local saved = range_views[key]
    workspace = first.open(ctx.view, workspace, range_patch, row, saved and saved.side, note, load_patch_marks, actions.github_review)
    workspace.range_section = key
    if saved then
      for side, win in pairs(workspace.wins) do
        if saved[side] then
          vim.api.nvim_win_call(win, function()
            vim.fn.winrestview(saved[side])
          end)
        end
      end
    end
    workspace.review_action = review_action
    workspace.before_close = function()
      save_range_view()
      if vim.api.nvim_tabpage_is_valid(tab) then
        move_dock(tab, tab)
        vim.schedule(function()
          local server = running[tab]
          if server and server.balance and vim.api.nvim_get_current_tabpage() == tab then server.balance() end
        end)
      end
    end
    move_dock(tab, workspace.tab, workspace.wins.LEFT)
    first.balance(workspace)
    return true
  end

  local function open_section(semantic, section, state, on_open)
    if #semantic.visible(section) == 0 then
      local ok, err = open_range(section)
      if ok and on_open then
        on_open()
      end
      return ok, err
    end
    if vim.api.nvim_get_current_tabpage() ~= tab then
      save_range_view()
      vim.api.nvim_set_current_tabpage(tab)
      move_dock(tab, tab)
    end
    return actions.jump({ chunk_id = section.id }, state, nil, on_open)
  end

  local function step_section(direction, count)
    count = count or vim.v.count1
    local state = actions.load()
    local semantic = ctx.view.review_chunks
    local plan = semantic and semantic.plan
    if not plan or #plan.chunks == 0 then
      vim.notify("No review sections in this diff")
      return
    end
    local in_scroll = workspace and vim.api.nvim_get_current_tabpage() == workspace.tab
    local current = in_scroll and workspace.range_section or semantic.active
    local sections, index = {}, 0
    for _, section in ipairs(plan.chunks) do
      if #semantic.visible(section) > 0 then
        sections[#sections + 1] = section
        if section.id == current then index = #sections end
      end
    end
    if #sections == 0 and in_scroll then
      vim.notify("No sections in the current ownership scope. Switch to All to cycle sections.")
      return
    end
    local target = (index + direction * count) % (#sections + 1)
    local function focus_guide()
      local data = snapshot(actions.load())
      M.reopen(tab, { mode = "guide", id = target == 0 and "overview" or data.section_cursor })
    end
    local ok, err
    if target == 0 then
      ok, err = open_range()
      if ok then
        focus_guide()
      end
    else
      ok, err = open_section(semantic, sections[target], state, focus_guide)
    end
    if not ok then vim.notify(err or "Could not open this section", vim.log.levels.WARN) end
  end

  handle = function(request)
    if
      not vim.api.nvim_tabpage_is_valid(tab)
      or ctx.view.left.commit ~= ctx.base_oid
      or ctx.view.right.commit ~= ctx.head_oid
      or (ctx.view.closing and ctx.view.closing:check())
    then
      return nil, "This pinned Diffview review is no longer open"
    end
    ctx.view.review_step_section = step_section
    if request.op == "preview" then
      local ticket, caller = {}, vim.api.nvim_get_current_win()
      pending_preview = ticket
      -- A more recent selection must also cancel jumps whose buffers are still loading.
      ctx.view._review_source_jump = (ctx.view._review_source_jump or 0) + 1
      vim.defer_fn(function()
        if pending_preview ~= ticket or vim.api.nvim_get_current_win() ~= caller then return end
        local target = targets[request.id]
        if not target then return end
        local current_tab = vim.api.nvim_get_current_tabpage()
        if target.file_row and workspace and current_tab == workspace.tab then
          first.focus(workspace, workspace.side or "RIGHT", target.file_row, true)
        elseif target.chunk_id and current_tab == tab then
          local state = actions.load()
          actions.jump(target, state, true)
        end
      end, 40)
      return true
    elseif request.op ~= "snapshot" then
      pending_preview = nil
    end
    if request.op == "first_pass" then
      local ok, err = load_commits()
      if not ok then
        return nil, err
      end
    end
    if request.op == "balance_scroll" or request.op == "after_only" then
      if workspace then
        if request.op == "after_only" then
          ctx.view.review_after_only = not ctx.view.review_after_only
        end
        first.balance(workspace)
      end
      return true
    end
    local state, guide = actions.load()
    if request.op == "step_section" then
      step_section(request.id == "previous" and -1 or 1, 1)
      return snapshot(actions.load())
    end
    if request.op == "viewed" then
      local side = workspace.side or "RIGHT"
      local row = vim.api.nvim_win_get_cursor(workspace.wins[side])[1]
      local item = workspace.patch.sides[side][row]
      local semantic = ctx.view.review_chunks
      local id = item and item.hunk
      local section = workspace.patch.commit.key == "range" and semantic and semantic.plan and semantic.plan.owner[id]
      if not section then return nil, "Move to a guided hunk before marking it viewed" end
      if not actions.viewed({ chunk_id = section, hunk_id = id }, not state.read_hunks[id]) then
        return nil, "Could not change viewed state"
      end
      state = actions.load()
      first.mark(workspace, patch_comments(state), state.read_hunks)
      return true
    end
    if request.op == "snapshot" or request.op == "first_pass" then
      return snapshot(state, guide)
    elseif request.op == "continuous" then
      local ok, err = open_range()
      if not ok then return nil, err end
      return snapshot(state, guide)
    end
    if request.op == "generate" or request.op == "refine" or request.op == "all" or request.op == "scope" then
      if request.op ~= "scope" then vim.api.nvim_set_current_tabpage(tab) end
      local ok, err = actions[request.op]()
      if ok == false then
        return nil, err or "Review action unavailable; check Diffview"
      end
      return snapshot(actions.load())
    end

    -- Refresh the IDs before acting; a guide update may have replaced the selection.
    local data = snapshot(state, guide)
    local target = type(request.id) == "string" and targets[request.id] or nil
    if not target then
      return nil, "This review item is no longer available"
    end
    if target.folder and request.op == "jump" then
      scroll_folds[target.folder] = not scroll_folds[target.folder] or nil
      return snapshot(state, guide)
    elseif target.file_row then
      if request.op == "jump" then
        first.focus(workspace, workspace.side or "RIGHT", target.file_row)
      elseif request.op == "file_note" then
        vim.schedule(function() note(workspace, "RIGHT", target.file) end)
      end
      return snapshot(state, guide)
    end
    local comment = conversations[request.id]
    local function refresh_marks()
      if workspace and vim.api.nvim_tabpage_is_valid(workspace.tab) then
        first.mark(workspace, patch_comments(state), state.read_hunks)
      end
      if actions.refresh then actions.refresh() end
      return snapshot(state, guide)
    end
    if comment and request.op == "cycle_thread" then
      if
        comment.agent_status == "running"
        or comment.agent_status == "pending"
        or comment.agent_status == "blocked"
      then
        return nil, "Pi is working on this thread or waiting for input"
      end
      local current = format.thread_state(comment)
      comment.review_status = ({ Pending = "Done", Unread = "Pending", Done = "Unread" })[current] or "Pending"
      comment.agent_unread = nil
      if not actions.save(state) then
        return nil, "Could not save thread state"
      end
      return refresh_marks()
    end
    if comment and (request.op == "read" or request.op == "done") then
      if request.op == "done" then
        comment.review_status, comment.agent_unread = "Done", nil
      elseif not format.mark_thread_read(comment) then
        return data
      end
      if not actions.save(state) then return nil, "Could not save thread state" end
      return refresh_marks()
    end
    if comment and not comment.commit and request.op == "submit_reply" then
      local body = type(request.body) == "string" and vim.trim(request.body) or ""
      if body == "" then return nil, "Reply is empty" end
      if not actions.submit_reply(comment, body) then return nil, "Could not save reply" end
      state, guide = actions.load()
      return refresh_marks()
    end
    if comment and comment.agent_input and request.op == "answer" then
      vim.schedule(function()
        local current = threads.find(actions.load(), threads.identity(comment))
        if current and current.agent_input and current.agent_input.id == comment.agent_input.id then
          threads.respond(ctx.state_path, current)
        end
      end)
      return data
    end
    if comment and not comment.commit and request.op == "thread_actions" then
      vim.schedule(function() actions.thread_actions(comment) end)
      return snapshot(state, guide)
    end
    if request.op == "jump" and workspace and vim.api.nvim_get_current_tabpage() == workspace.tab
      and comment and not comment.commit and workspace.patch.commit.key == "range"
      and target.anchor_status ~= "stale" and target.anchor_status ~= "ambiguous"
    then
      local row = first.locate(workspace.patch, target)
      if row then
        first.focus(workspace, target.side or "RIGHT", row)
        selection = request.id
        return snapshot(state, guide)
      end
    end
    if (request.op == "jump" or request.op == "expand") and target.commit then
      local ok, err = load_commits()
      if not ok then
        return nil, err
      end
      local commit = vim.iter(commits):find(function(item)
        return item.key == target.commit
      end)
      if not commit or (target.parent and target.parent ~= commit.base) then
        return nil, "Commit is outside this pinned review"
      end
      local next_patch = patch
      if not patch or patch.commit ~= commit then
        next_patch, err = first.build(ctx, commit)
        if not next_patch then
          return nil, err
        end
      end
      if request.op == "expand" then
        patch = next_patch
        selection = request.id
        return snapshot(state, guide)
      end
      local row = target.row or first.locate(next_patch, target)
      if not row then
        return nil, "The line is not in the commit patch"
      end
      vim.api.nvim_set_current_tabpage(tab)
      workspace = first.open(ctx.view, workspace, next_patch, row, target.side, note, load_patch_marks, actions.github_review)
      workspace.review_action = review_action
      if not move_dock(tab, workspace.tab, workspace.wins.LEFT) then first.balance(workspace) end
      patch = next_patch
      selection = request.id
      return snapshot(state, guide)
    elseif request.op == "jump" then
      local opened, err
      local semantic = ctx.view.review_chunks
      if target.section then
        opened, err = open_section(semantic, semantic.plan.by_id[target.chunk_id], state)
      else
        vim.api.nvim_set_current_tabpage(tab)
        move_dock(tab, tab)
        opened, err = actions.jump(target, state)
      end
      if not opened then
        return nil, err or "Diffview could not open this target"
      end
      selection = request.id
      return snapshot(state, guide)
    elseif request.op == "set_viewed" and target.chunk_id and type(request.viewed) == "boolean" then
      local ok = actions.viewed(target, request.viewed)
      if not ok then
        return nil, "Diffview did not change viewed state"
      end
      state, guide = actions.load()
      return refresh_marks()
    end
    return nil, "Unsupported review action"
  end

  return handle, function()
    pending_preview = nil
    if ctx.view.review_step_section == step_section then
      ctx.view.review_step_section = nil
    end
    first.close(workspace)
  end
end

return M
