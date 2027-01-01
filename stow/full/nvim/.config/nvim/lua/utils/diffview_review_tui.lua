local paper_icon = require("utils.paper_icons")
local M = {}
local running = {}
local indicators = require("utils.diffview_review_indicators")

function M.focus_down()
  if vim.fn.winnr("j") ~= vim.fn.winnr() then
    vim.cmd("wincmd j")
  elseif vim.env.TMUX and vim.env.TMUX_PANE then
    vim.system({ "sh", vim.fn.expand("~/.tmux/review-focus"), "down", vim.env.TMUX_PANE })
  end
end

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
  return math.max(25, math.min(61, math.floor(vim.o.columns * 0.378)))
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

-- Reuse the TUI's focus-report handler to request a fresh snapshot between polls.
local function sync_cursor(server)
  local win = server and server.win
  if win and server.job and vim.api.nvim_win_is_valid(win)
    and vim.api.nvim_win_get_tabpage(win) == vim.api.nvim_get_current_tabpage() then
    pcall(vim.api.nvim_chan_send, server.job, "\27[I")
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
  server.resize_generation = server.resize_generation + 1
  server.refresh_indicators(true)
  return true
end

local inline = require("utils.diffview_review_inline")

local function current_server()
  return running[vim.t.review_first_pass_owner or vim.api.nvim_get_current_tabpage()]
end

function M.refresh_header(view)
  local server = running[view.tabpage]
  if server and server.win and vim.api.nvim_win_is_valid(server.win) then
    -- The terminal cannot poll while Git runs. Paint its Neovim header directly.
    server.refreshing = view.review_refreshing or view.review_outdated
    server.refresh_indicators(true)
    vim.cmd.redraw()
  end
end

function M.close_inline()
  return inline.close(current_server())
end

function M.pick_inline(items, open, new, edit)
  local server = current_server()
  if not server or not vim.w.review_indicators then return false end
  inline.pick(server, items, open, new, edit)
  return true
end

local function dock(server, tab, route)
  if not vim.api.nvim_tabpage_is_valid(tab) then
    return false, "The pinned review is closed"
  end
  vim.api.nvim_set_current_tabpage(tab)
  if route.mode == "read_thread" or route.mode == "reply" then
    route.stay_in_code = true
    local state, err = server.handle({ op = "snapshot" })
    if not state then return nil, err end
    local thread = inline.find(state, route.id)
    if not thread then return nil, "This thread is no longer available" end
    inline.open(server, thread, route.mode == "reply")
  elseif route.mode == "done_thread" then
    local state, err = server.handle({ op = "done", id = route.id })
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
  vim.wo[win].winhl = "WinBarNC:WinBar"
  vim.wo[win].winbar = " Review "
  server.refresh_indicators()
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
  server.job = job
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
  vim.api.nvim_create_autocmd("WinLeave", {
    buffer = buf,
    callback = vim.schedule_wrap(function()
      if running[server.owner] == server and vim.api.nvim_get_current_win() ~= win then
        server.handle({ op = "clear_preview" })
      end
    end),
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

function M.server(view)
  return running[view.tabpage]
end

function M.restore(view, location)
  local server = running[view.tabpage]
  if not server then return end
  if location.thread then
    server.positions = { [location.thread] = location.position }
    M.reopen(view.tabpage, { mode = "read_thread", id = location.thread })
  elseif location.selection then
    local mode = location.selection:match("^thread:") and "threads" or "guide"
    M.reopen(view.tabpage, { mode = mode, id = location.selection, stay_in_code = not location.dock })
  end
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
      M.focus_down()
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
    local return_code = request.op == "return_code" or request.op == "inline" or request.op == "inline_reply"
    if return_code then
      local source = server.source
      if not source or not vim.api.nvim_win_is_valid(source) or not vim.w[source].review_indicators then
        return nil, "No code pane available"
      end
      if server.wide then
        server.wide = false
        resize_dock(server)
      end
      if request.op == "return_code" then vim.api.nvim_set_current_win(source) end
    end
    if request.op == "guide_inline" and vim.api.nvim_get_current_win() ~= server.win then
      return nil, "Focus the Guide first"
    end
    if request.op == "snapshot" and type(request.id) == "string" then server.selection = request.id end
    local data, reason = handler(request)
    if data and request.op == "guide_inline" then
      server.guide_box = request.guide_box
      if not inline.open_guide(server, data.threads, request.id) then return nil, "No conversation on this Guide item" end
    elseif data and (request.op == "inline" or request.op == "inline_reply") then
      local thread = inline.find(data, request.id)
      if not thread then return nil, "Thread no longer available" end
      vim.api.nvim_set_current_win(server.source)
      inline.open(server, thread, request.op == "inline_reply")
      server.inline.location = thread.label
    end
    if data and server.wide and (request.op == "jump" or request.op == "continuous") then
      server.wide = false
      resize_dock(server)
    end
    if type(data) == "table" then
      data.threads = nil -- Only the inline reader needs full messages.
      data.dock_wide, data.dock_route = server.wide == true, server.route
      local current = vim.api.nvim_get_current_win()
      data.dock_focused = current == server.win or inline.over_guide(server, current) or false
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
  indicators.attach(server, group)
  local pending
  vim.api.nvim_create_autocmd({ "CursorMoved", "WinEnter" }, {
    group = group,
    callback = function(event)
      if vim.api.nvim_get_current_win() == server.win then
        if event.event == "WinEnter" then sync_cursor(server) end
      elseif vim.w.diffview_review_code_bar and (tab == vim.api.nvim_get_current_tabpage() or vim.t.review_first_pass_owner == tab) then
        -- Coalesce repeated motion before rebuilding the snapshot.
        local ticket = {}
        pending = ticket
        vim.defer_fn(function()
          if pending == ticket and running[tab] == server and vim.w.diffview_review_code_bar then sync_cursor(server) end
        end, 40)
      end
    end,
  })
  local function stop()
    if running[tab] ~= server then
      return
    end
    inline.close(server)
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
  local commits, patch, workspace, selection
  local range_patch = ctx.view.review_range
  ctx.view.review_range = nil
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
    if not shared and not original then
      vim.notify("Open the full patch to ask Pi about this change", vim.log.levels.WARN)
      return
    end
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
      if original then
        if not actions.save(state) then return end
      else
        actions.ask(state, target)
        state = actions.load()
      end
      first.mark(ws, patch_comments(state), state.read_hunks)
    end, original and "Edit private note" or "Ask Pi")
  end

  local function start_guide_conversation(row, body)
    local state = actions.load()
    state.guide_notes = state.guide_notes or {}
    local note = {
      local_id = require("utils.diffview_review_agent").new_id("local"),
      guide_row = row.id,
      guide_title = row.label,
      guide_section = row.guide_section,
      guide_base_oid = ctx.base_oid,
      guide_head_oid = ctx.head_oid,
      body = body,
      created_at = os.date("!%Y-%m-%dT%H:%M:%SZ"),
    }
    table.insert(state.guide_notes, note)
    return actions.ask(state, note)
  end

  local function run_draft(open)
    local before = vim.api.nvim_get_current_buf()
    local from_dock = vim.api.nvim_get_mode().mode == "t"
    local ok, err = open()
    if from_dock and vim.api.nvim_get_current_buf() ~= before and vim.bo.buftype == "acwrite" then
      -- Leaving terminal mode cancels the editor's :startinsert.
      vim.api.nvim_feedkeys(vim.keycode([[<C-\><C-n>i]]), "n", false)
    end
    return ok, err
  end

  local function open_guide_conversation(row, box)
    local title = "Ask Pi · " .. row.label
    local server = running[tab]
    local in_guide = server and vim.api.nvim_get_current_win() == server.win
    local placement = in_guide and inline.guide_draft_geometry(server.win, box) or nil
    local draft = require("utils.diffview_review_editor").open(title, "", function(input)
      local body = vim.trim(input or "")
      if body ~= "" then start_guide_conversation(row, body) end
    end, true, placement)
    if in_guide then
      server.guide_draft = draft
      server.guide_draft_box = placement and box or nil
      server.guide_draft_geometry = placement
      server.refresh_indicators()
    end
  end

  local function guide_discussion(comment)
    return comment.guide_row and comment.guide_base_oid == ctx.base_oid and comment.guide_head_oid == ctx.head_oid
  end

  local function can_reply(comment)
    if comment.commit then return false end
    if comment.guide_row then return guide_discussion(comment) end
    return actions.can_reply(comment)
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

  local function section_key(chunk)
    local ids = vim.tbl_map(function(hunk) return hunk.id end, chunk.hunks)
    return "section:" .. chunk.id .. ":" .. vim.fn.sha256(vim.json.encode(ids))
  end

  local function cursor_position(catalog, win, scroll_line)
    if scroll_line then
      local patch = workspace.patch
      local rows = patch.sides.RIGHT
      local line = scroll_line
      -- File headers and spacers belong to the next visible hunk.
      while rows[line] and not rows[line].hunk do line = line + 1 end
      local file = first.active_file(workspace, scroll_line)
      if file then
        return patch.positions[scroll_line] - patch.positions[file.row], file.added + file.removed,
          rows[line] and rows[line].hunk
      end
    end
    local entry = ctx.view.cur_entry
    local file = catalog and catalog.positions and entry and catalog.positions[entry.path]
    if not file or not win or not vim.api.nvim_win_is_valid(win) then return end
    local bar = vim.w[win].diffview_review_code_bar
    if not bar then return end
    local line = vim.api.nvim_win_get_cursor(win)[1]
    local positions = file[bar.side]
    local row = positions[line]
    if not row then
      -- Lines outside the patch stay at the preceding diff row.
      row = file.start - 1
      for source, position in pairs(positions) do
        if source < line then row = math.max(row, position) end
      end
    end
    local counts = catalog.line_counts
    local offset = counts[file.start - 1] or 0
    local total = counts[file[#file].last] - offset
    for _, hunk in ipairs(file) do
      if row <= hunk.last then return (counts[row] or 0) - offset, total, hunk.id end
    end
  end

  local function activate(progress, section)
    if not section or not progress.sections[section.number] then return end
    if progress.active then progress.sections[progress.active].active = false end
    progress.active, progress.title = section.number, section.title
    progress.sections[section.number].active = true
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
    local update = require("utils.diffview_review_agent").guide_status(ctx.state_path, ctx.view.review_guide_request)
    local matching_update = update and update.base_oid == ctx.base_oid and update.head_oid == ctx.head_oid
    local guide_path = ctx.tui_guide and ctx.tui_guide.path
    local status = matching_update and update.status
    if ctx.view.review_refreshing or ctx.view.review_outdated or ctx.view.review_guide_waiting
      or status == "queued" or status == "running" then
      data.updating = true
    elseif not ctx.view.review_guide_unavailable and status ~= "failed" and status ~= "cancelled" then
      if guide or not guide_path then
        data.updating = false
      elseif ctx.tui_guide.auto_guide then
        data.updating = true
      end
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
      or { "Press u to generate the Guide." }
    -- Old anchors are unsafe. Keep only the previous prose in the Overview.
    local cache = require("utils.diffview_review_guide").cache
    local old = not guide and cache and cache.path == guide_path and cache.previous
    if old then
      overview = { "**Out of date** · Previous Guide at " .. tostring(old.context.head_oid):sub(1, 8), "", old.summary }
      markdown_group(overview, "Previous review flow", old.diagram, true)
      for _, section in ipairs(old.chunks) do
        if type(section) == "table" and type(section.title) == "string" and type(section.summary) == "string" then
          vim.list_extend(overview, { "", "## " .. section.title, section.summary })
        end
      end
    end
    if ctx.tui_guide and ctx.tui_guide.auto_guide then
      local usage = require("utils.diffview_review_agent").guide_usage(ctx.state_path)
      if usage then
        local cost = usage.cost > 0 and (" · ~$%.4f"):format(usage.cost) or ""
        vim.list_extend(overview, { "", ("Guide usage · %d requests · %d tokens%s"):format(usage.requests, usage.tokens, cost) })
      end
    end
    add("guide", "overview", "Overview", overview)
    data.guide[1].section_pos = 0
    if matching_update and update.error then
      vim.list_extend(overview, { "", update.error })
    end
    if guide then
      markdown_group(overview, "Review flow", guide.diagram, true)
    end
    local semantic = ctx.view.review_chunks
    local active_hunk, scroll_line, active_file
    local commit_open = workspace and vim.api.nvim_get_current_tabpage() == workspace.tab and workspace.patch.commit
    if commit_open then
      data.current = commit_open.key == "range" and "All changes"
        or ("Commit " .. commit_open.id:sub(1, 8) .. " · " .. commit_open.label)
      local side = workspace.side or "RIGHT"
      local win = workspace.wins[side]
      if vim.api.nvim_win_is_valid(win) then
        local line = vim.api.nvim_win_get_cursor(win)[1]
        scroll_line = line
        active_file = first.active_file(workspace, line)
        local rows = workspace.patch.sides
        local row = rows[side][line]
        if commit_open.key == "range" then
          active_hunk = row.hunk
        end
        if row.path and row.line then
          data.current = data.current .. " " .. paper_icon("navigation", "breadcrumb") .. " " .. row.path .. ":" .. row.line
        end
      end
    elseif vim.api.nvim_get_current_tabpage() == tab then
      active_file = ctx.view.cur_entry
      data.current = active_file and active_file.path or nil
      active_hunk = semantic and actions.current_hunk()
    end
    local range = commit_open and commit_open.key == "range" and workspace.patch
    local recent = ctx.view.review_recent or {}
    local inventory = range and range.hunk_landing
      or (not commit_open and semantic and semantic.catalog and semantic.catalog.by_id)
    data.recent_count = 0
    for id in pairs(recent) do
      if inventory and inventory[id] then data.recent_count = data.recent_count + 1 end
    end
    local function scroll_hunk(row, id, section)
      local start = range.hunk_landing[id]
      if not start then return end
      local last = range.hunk_end[id] or start
      row.distance = math.max(start - scroll_line, scroll_line - last, 0)
      local side = range.sides.RIGHT[start].kind == "+" and "RIGHT" or "LEFT"
      local lines = range.sides[side]
      row.side, row.line = side, lines[start].line
      while last > start and not lines[last].line do last = last - 1 end
      row.end_line = lines[last].line
      local target = targets[row.id]
      target.file_row, target.side = start, side
      if section and not targets[section.id].file_row then
        local group = targets[section.id]
        group.file_row, group.side, group.preview_hunk = start, side, id
      end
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
      table.insert(data.section_rail, {
        done = read, total = total, weight = weight, active = active_section == chunk.id, title = chunk.title,
      })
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
      local section_id = section_key(chunk)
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
      section.section_pos = chunk.number
      section.scroll_jump = #hunks == 0
      if active_section == chunk.id then
        if not commit_open then
          data.current = ("Section %d · %s"):format(chunk.number, chunk.title)
            .. (data.current and (" " .. paper_icon("navigation", "breadcrumb") .. " " .. data.current) or "")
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
          if #detail == 1 and not range then
            vim.list_extend(detail, { "", "Expand this group for individual hunk details." })
          end
          local key = group.related and group.related.hunks[1] or first_hunk.id
          add("guide", "related:" .. key, summary, detail, 1,
            { chunk_id = chunk.id, hunk_id = first_hunk.id })
          heading = data.guide[#data.guide]
          heading.parent = section_id
          heading.section_pos = chunk.number
        end
        for index, hunk in ipairs(group.hunks) do
          i = i + 1
          local source = chunks.jump_source(hunk, semantic.catalog)
          local location = source.path .. (source.line and (":" .. source.line) or "")
          local viewed_hunk = state.read_hunks[hunk.id] == true
          local hunk_detail = range and {} or {
            "`" .. location .. "` · " .. (source.side == "LEFT" and "Before" or "After"),
          }
          local note = chunk.hunk_notes[hunk.id]
          local title = note and note.title
          if not title then
            local fallback = hunk.kind == "file" and "File change"
              or (#group.hunks == 1 and "Code change" or ("Change %d"):format(index))
            title = chunks.hunk_symbol(hunk) or fallback
          end
          if not range and note and note.title then table.insert(hunk_detail, 1, "## " .. note.title) end
          explain(hunk_detail, note)
          if group.related and not range then
            vim.list_extend(hunk_detail, { "", "Shared explanation: " .. group.related.title })
          elseif not note and not group.related then
            vim.list_extend(hunk_detail, { "", "No explanation yet." })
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
          if recent[hunk.id] then row.recent, heading.recent, section.recent = true, true, true end
          row.section_pos = chunk.number
          if range and scroll_line then
            row.path = source.path
            scroll_hunk(row, hunk.id, section)
            if #heading.detail > 1 and heading ~= section then
              vim.list_extend(hunk_detail, heading.detail, heading.label == title and 2 or 1)
            end
          end
          if row.current then
            section.current = commit_open and commit_open.key == "range" or false
            data.guide_cursor = row.id
            if not commit_open then
              data.current = ("Section %d · %s %s Hunk %d · %s"):format(
                chunk.number,
                chunk.title,
                paper_icon("navigation", "breadcrumb"),
                i,
                vim.fs.basename(location)
              )
            end
          end
        end
      end
    end
    if not commit_open and semantic and semantic.catalog and not semantic.plan then
      for _, hunk in ipairs(semantic.visible(semantic.catalog)) do
        if recent[hunk.id] then
          local source = chunks.jump_source(hunk, semantic.catalog)
          local label = source.path .. (source.line and (":" .. source.line) or "")
          add("guide", "hunk:" .. hunk.id, label, { label, hunk.header }, 0, source, false)
          data.guide[#data.guide].recent = true
        end
      end
    end
    if commit_open then
      data.scrollview = true
      if range and scroll_line and #data.section_rail == 0 then
        for _, file in ipairs(range.files) do
          add("guide", "file-group:" .. file.path, file.path, { file.path }, 0, { file_row = file.row, file = file })
          data.guide[#data.guide].current = file == active_file
          for _, id in ipairs(file.hunks) do
            local hunk = semantic and semantic.catalog and semantic.catalog.by_id[id]
            local start = range.hunk_landing[id]
            local change = range.sides.RIGHT[start].line and range.sides.RIGHT[start] or range.sides.LEFT[start]
            local title = hunk and chunks.hunk_symbol(hunk) or vim.trim(change.line and change.text:sub(2) or change.text or "")
            if title == "" then title = "File change" end
            add("guide", "hunk:" .. id, title, {}, 1, { hunk_id = id }, state.read_hunks[id] == true)
            local row = data.guide[#data.guide]
            row.path = file.path
            row.recent = recent[id]
            scroll_hunk(row, id)
            row.current = active_hunk == id
            if row.current then data.guide_cursor = row.id end
          end
        end
      end
      data.section_cursor = data.section_cursor or "overview"
      data.guide_cursor = data.guide_cursor or "overview"
      local function files(dir, depth)
        for _, item in ipairs(dir.children) do
          if item.children then
            local closed = scroll_folds[item.path]
            add("guide", "folder:" .. item.path, (closed and paper_icon("navigation", "folded") or paper_icon("navigation", "expanded")) .. " " .. item.name .. "/",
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
            local row = data.guide[#data.guide]
            row.recent = range and vim.iter(item.hunks):any(function(id) return recent[id] end)
            row.current = active_file and active_file.path == item.path or false
            if row.current then row.distance = 0 end
          end
        end
      end
      files(workspace.patch.tree, 1)
    end
    local guide_notes = {}
    for _, note in ipairs(state.guide_notes or {}) do
      local notes = guide_notes[note.guide_row] or {}
      table.insert(notes, note)
      guide_notes[note.guide_row] = notes
    end
    for _, row in ipairs(data.guide) do
      row.guide_section = (targets[row.id] or {}).chunk_id
      row.noteable = guide ~= nil and (row.id == "overview" or row.guide_section ~= nil)
      local notes = row.noteable and guide_notes[row.id]
      if notes then
        row.note_count = #notes
        local badge = { count = 0, unread = 0, done = true }
        for _, note in ipairs(notes) do
          local marker = format.thread_marker(note)
          badge.count = badge.count + marker.count
          badge.unread = badge.unread + marker.unread
          badge.done = badge.done and marker.done
          badge.busy = badge.busy or marker.busy
          if not note.guide_base_oid then
            table.insert(row.detail, "")
            vim.list_extend(row.detail, vim.split(note.body, "\n", { plain = true }))
          end
        end
        row.note_badge = indicators.thread_badge(badge)
      end
    end
    local all = vim.list_extend(patch_comments(state), state.guide_notes or {})
    if commit_open then first.mark(workspace, all, state.read_hunks) end
    local distance = {}
    local function score(id, line, start, last, same_side)
      local gap = math.max(start - line, line - (last or start), 0)
      -- A range on either side beats a nearby range. Prefer the focused side on ties.
      distance[id] = math.min(distance[id] or math.huge, gap * 2 + (same_side and 0 or 1))
    end
    if commit_open and active_file then
      for _, anchor in ipairs(workspace.note_anchors) do
        local note = workspace.notes_by_id[anchor.id]
        if note.file == active_file.path or note.file == active_file.oldpath then
          score("thread:" .. anchor.id, scroll_line, anchor.row, anchor.last, anchor.side == workspace.side)
        end
      end
    end
    local thread_order = {}
    local service = #all > 0 and require("utils.diffview_review_agent").service(ctx.state_path)
    for index, comment in ipairs(all) do
      local guide_note = comment.guide_row ~= nil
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
      local label = guide_note and ("Guide · " .. comment.guide_title) or (
        comment.comparison and "All changes · " or (target.commit and (target.commit:sub(1, 8) .. " ") or "")
      )
        .. (target.path or "Comment")
        .. (target.file_level and " · file note" or (target.line and (":" .. target.line .. " " .. target.side) or ""))
      local id = "thread:" .. tostring(threads.identity(comment))
      if not guide_note and not commit_open and not target.commit and ctx.view.cur_entry and ctx.view.cur_layout
        and (target.path == ctx.view.cur_entry.path or target.path == ctx.view.cur_entry.oldpath)
        and target.anchor_status ~= "stale" and target.anchor_status ~= "ambiguous" then
        local pane = ctx.view.cur_layout[target.side == "LEFT" and "a" or "b"]
        if pane and pane.id and vim.api.nvim_win_is_valid(pane.id) then
          local source = running[tab] and running[tab].source or ctx.view.review_source_win
          score(id, vim.api.nvim_win_get_cursor(pane.id)[1], target.line or 1, target.end_line, source == pane.id)
        end
      end
      add("threads", id, label, detail, 0, target)
      local row = data.threads[#data.threads]
      local offline = (comment.agent_status == "pending" or comment.agent_status == "running")
        and (not service or service.threads == false)
      local display = offline and vim.tbl_extend("force", comment, { agent_status = "unavailable" }) or comment
      row.messages = threads.messages(display)
      row.unread = format.unread_count(comment)
      row.message_count = 1 + #(comment.replies or {})
      for i = 1, row.message_count do
        row.messages[i].unread = format.message_unread(comment, i)
      end
      row.preview = format.thread_summary(comment, 120)
      local last = comment.replies and comment.replies[#comment.replies]
      row.changes = last and last.changes
      if comment.review_status ~= "Done" then
        if comment.agent_status == "completed" then row.preview = "Answered · " .. row.preview end
        if display.agent_status == "unavailable" then row.preview = "Offline · " .. row.preview end
      end
      row.kind = format.thread_kind(comment)
      row.path = guide_note and "Guide" or comment.file
      row.line, row.end_line = target.line, target.end_line
      row.side = target.side
      row.state = format.thread_state(display)
      row.replyable = can_reply(comment) or false
      row.guide_note = guide_note
      row.guide_row = comment.guide_row
      if guide_note then
        row.badge = indicators.thread_badge(format.thread_marker(comment))
        row.jumpable = false
      end
      conversations[id], thread_order[id] = comment, index
    end
    table.sort(data.threads, function(a, b)
      if a.path ~= b.path then return a.path < b.path end
      if a.line ~= b.line then return (a.line or 0) < (b.line or 0) end
      return thread_order[a.id] < thread_order[b.id]
    end)
    data.thread_tree = {}
    local file
    for _, row in ipairs(data.threads) do
      if file ~= row.path then
        file = row.path
        table.insert(data.thread_tree, {
          id = "thread-tree:" .. file, label = file, detail = {}, jumpable = false,
          current = not row.guide_note and active_file and (file == active_file.path or file == active_file.oldpath) or false,
        })
      end
      table.insert(data.thread_tree, {
        id = row.id, label = row.label, detail = {}, jumpable = row.jumpable, replyable = row.replyable,
        guide_note = row.guide_note, line = row.line, end_line = row.end_line, side = row.side, preview = row.preview,
        message_count = row.message_count, unread = row.unread, state = row.state, distance = distance[row.id],
      })
    end
    local function counts(item)
      return string.format("  %s%d %s%d", paper_icon("review", "after"), item.added, paper_icon("review", "before"), item.removed)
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
    local server = running[tab]
    local catalog = semantic and semantic.catalog
    local source = vim.w.diffview_review_code_bar and vim.api.nvim_get_current_win()
      or server and server.source or ctx.view.review_source_win
    local function position_at(win, line)
      local position, total, hunk = cursor_position(catalog, win, line)
      return total and total > 0 and { position, total } or nil, hunk
    end
    local position, hunk = position_at(source, scroll_line)
    data.position = position
    if server then
      inline.update(server, data)
      server.progress = indicators.progress(catalog, state, data)
      local progress = server.progress
      local function follow_cursor(next_position, id, in_scroll)
        local plan = semantic and semantic.plan
        local section = plan and plan.by_id[plan.owner[id] or semantic.active]
        if id and section and (not in_scroll or workspace.patch == range_patch) then activate(progress, section) end
        progress.position = next_position
      end
      follow_cursor(position, hunk, scroll_line ~= nil)
      server.follow_cursor = function(win)
        local scroll = workspace and vim.api.nvim_get_current_tabpage() == workspace.tab
        local next_position, id = position_at(win, scroll and vim.api.nvim_win_get_cursor(win)[1] or nil)
        follow_cursor(next_position, id, scroll)
      end
      data.thread_counts = server.progress.summary
      data.percent = server.progress.fraction and math.floor(server.progress.fraction * 100)
      server.refresh_indicators()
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

  local function open_range(section, source)
    if not range_patch then
      local err
      range_patch, err = first.build(ctx, { key = "range", id = ctx.head_oid, base = ctx.base_oid })
      if not range_patch then return nil, err end
    end
    local row = not section and 1 or range_patch.hunk_landing[section.hunks[1].id]
    local exact
    if source then
      local file = range_patch.by_path[source.file]
      if not file then return nil, "This file is not in the pinned patch" end
      local nearest
      exact, nearest = first.locate(range_patch, source, true)
      row = exact or range_patch.hunk_landing[actions.current_hunk()] or nearest or file.row
    end
    if not row then return nil, "This section is not in the pinned patch" end
    save_range_view()
    local key = section and section.id or "overview"
    local saved = not source and range_views[key]
    local side = source and source.side or saved and saved.side
    workspace = first.open(ctx.view, workspace, range_patch, row, side, note, load_patch_marks)
    if exact then vim.api.nvim_win_set_cursor(0, { row, source.col }) end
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
    if not move_dock(tab, workspace.tab, workspace.wins.LEFT) then first.balance(workspace) end
    return true
  end

  local function return_to_native()
    if vim.api.nvim_get_current_tabpage() ~= tab then
      save_range_view()
      vim.api.nvim_set_current_tabpage(tab)
      move_dock(tab, tab)
    end
  end

  local function scroll_source()
    local side = workspace.side
    local row, col = unpack(vim.api.nvim_win_get_cursor(workspace.wins[side]))
    local rows = workspace.patch.sides
    local item = rows[side][row]
    local other = side == "LEFT" and "RIGHT" or "LEFT"
    if not item.line and rows[other][row].line and not ctx.view.review_after_only then
      side, item, col = other, rows[other][row], 0
    end
    local file = first.active_file(workspace, row)
    local id = item.hunk or rows[other][row].hunk or file.hunks[1]
    return { path = file.path, side = side, line = item.line, col = col }, id
  end

  local function toggle_view(state)
    if vim.api.nvim_get_current_tabpage() == tab then
      local entry, layout = ctx.view.cur_entry, ctx.view.cur_layout
      if not entry then return nil, "No file selected" end
      local line, col = unpack(vim.api.nvim_win_get_cursor(0))
      local side = vim.api.nvim_get_current_win() == layout.a.id and "LEFT" or "RIGHT"
      return open_range(nil, { file = entry.path, side = side, line = line, col = col })
    end
    local source, id = scroll_source()
    local semantic = ctx.view.review_chunks
    local section = semantic and semantic.plan and semantic.plan.owner[id]
    if not require("utils.diffview_review_scope").includes(ctx.view.review_scope, source.path) then
      return nil, "File outside review scope. Switch to All first."
    end
    local target = source
    if section then
      target = { chunk_id = section, hunk_id = id, source = source.line and source or nil }
    end
    local view = ctx.view
    local pane = view.cur_layout[source.side == "LEFT" and "a" or "b"]
    if pane and pane.id and vim.api.nvim_win_is_valid(pane.id) then
      vim.api.nvim_tabpage_set_win(tab, pane.id)
    end
    -- Diffview refreshes the layout on TabEnter and can reset both cursors.
    local ticket = {}
    pending_preview = ticket
    ctx.view.emitter:once("files_updated", vim.schedule_wrap(function()
      if pending_preview ~= ticket or vim.api.nvim_get_current_tabpage() ~= tab then return end
      pending_preview = nil
      local ok, err = actions.jump(target, state)
      if not ok and err then vim.notify(err, vim.log.levels.WARN) end
    end))
    return_to_native()
    -- Avoid showing the previous cursor while the file list refreshes.
    if source.line and view.cur_entry and view.cur_entry.path == source.path
      and pane and pane.id == vim.api.nvim_get_current_win()
      and source.line <= vim.api.nvim_buf_line_count(0) then
      vim.api.nvim_win_set_cursor(0, { source.line, source.col })
    end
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
    return_to_native()
    return actions.jump({ chunk_id = section.id }, state, nil, on_open)
  end

  local function step_recent(direction)
    local state = actions.load()
    local semantic = ctx.view.review_chunks
    local scroll = workspace and vim.api.nvim_get_current_tabpage() == workspace.tab
    if scroll and workspace.patch.commit.key ~= "range" then
      return vim.notify("Switch to All changes to navigate recent edits")
    end
    local current = scroll and select(2, scroll_source()) or actions.current_hunk()
    local hunks = semantic and semantic.catalog and semantic.visible(semantic.catalog) or {}
    local start = direction > 0 and 0 or 1
    for i, hunk in ipairs(hunks) do
      if hunk.id == current then start = i end
    end
    for n = 1, #hunks do
      local hunk = hunks[(start - 1 + n * direction) % #hunks + 1]
      if (ctx.view.review_recent or {})[hunk.id] then
        local target = chunks.jump_source(hunk, semantic.catalog)
        if scroll then
          first.focus(workspace, target.side, workspace.patch.hunk_landing[hunk.id])
        elseif semantic.plan then
          actions.jump({ chunk_id = semantic.plan.owner[hunk.id], hunk_id = hunk.id }, state)
        else
          actions.jump(target, state)
        end
        return
      end
    end
    vim.notify("No recent hunks in this review scope")
  end

  local function step_section(direction, count, state)
    pending_preview = nil
    count = count or vim.v.count1
    state = state or actions.load()
    local semantic = ctx.view.review_chunks
    local plan = semantic and semantic.plan
    if not plan or #plan.chunks == 0 then
      vim.notify("No review sections in this diff")
      return
    end
    local server = running[tab]
    local stay = not server or server.win ~= vim.api.nvim_get_current_win()
    local in_scroll = workspace and vim.api.nvim_get_current_tabpage() == workspace.tab
    local current = semantic.active
    if in_scroll and workspace.patch ~= range_patch then
      vim.notify("Switch to All changes to cycle review sections")
      return
    end
    if in_scroll then
      local _, id = scroll_source()
      current = plan.owner[id]
    end
    local sections, index = {}, 0
    for _, section in ipairs(plan.chunks) do
      if #semantic.visible(section) > 0 then
        sections[#sections + 1] = section
        if section.id == current then index = #sections end
      end
    end
    if #sections == 0 then
      vim.notify("No sections in the current ownership scope. Switch to All to cycle sections.")
      return
    end
    if index == 0 and direction < 0 then index = 1 end
    local section = sections[(index - 1 + direction * count) % #sections + 1]
    -- Move the title and progress bar with the code, not on the next terminal poll.
    local function landed()
      local progress = server and server.progress
      if not progress then return end
      activate(progress, section)
      server.refresh_indicators()
    end
    if in_scroll then
      local hunk = semantic.visible(section)[1]
      first.focus(workspace, workspace.side, range_patch.hunk_landing[hunk.id], not stay)
      landed()
      return
    end
    local ok, err = open_section(semantic, section, state, function()
      landed()
      M.reopen(tab, { mode = "guide", id = section_key(section), stay_in_code = stay })
    end)
    if not ok then vim.notify(err or "Could not open this section", vim.log.levels.WARN) end
  end

  local origin, remove_preview
  local function clear_highlight()
    if remove_preview then
      remove_preview()
      remove_preview = nil
    end
  end

  local function preview_windows(scroll)
    if scroll then return workspace.wins end
    local layout = ctx.view.cur_layout
    return { LEFT = layout.a.id, RIGHT = layout.b.id }
  end

  local function save_origin(scroll)
    local view = ctx.view
    local wins = preview_windows(scroll)
    if not origin then
      local semantic = view.review_chunks
      local source = running[tab] and running[tab].source or view.review_source_win
      origin = {
        scroll = scroll, views = {},
        side = scroll and workspace.side or (source == wins.LEFT and "LEFT" or "RIGHT"),
        path = view.cur_entry and view.cur_entry.path,
        section = semantic and semantic.active, hunk = semantic and semantic.hunk,
        source = source,
      }
      for half, win in pairs(wins) do
        origin.views[half] = vim.api.nvim_win_call(win, vim.fn.winsaveview)
      end
    end
  end

  local function preview_thread(id, target, scroll, ticket)
    if target.anchor_status == "stale" or target.anchor_status == "ambiguous" then return end
    local view, side = ctx.view, target.side
    local row, last
    if scroll then
      local anchor = vim.iter(workspace.note_anchors):find(function(item)
        return "thread:" .. item.id == id and item.side == side
      end)
      if not anchor then return end
      row, last = anchor.row, math.max(anchor.row, anchor.last)
    elseif target.commit or not view.cur_entry
      or not require("utils.diffview_review_scope").includes(view.review_scope, target.path) then
      return
    end
    save_origin(scroll)
    if scroll then
      first.focus(workspace, side, math.floor((row + last) / 2), true)
      remove_preview = indicators.preview(workspace.wins, workspace.side, row, last, true)
    else
      actions.jump(target, actions.load(), true, function(win)
        if pending_preview ~= ticket then return end
        local panes = preview_windows(false)
        local half = win == panes.LEFT and "LEFT" or "RIGHT"
        remove_preview = indicators.preview(panes, half, target.line or 1, target.end_line or target.line or 1)
      end)
    end
  end

  local function finish_preview(restore)
    clear_highlight()
    if not origin then return end
    local saved = origin
    origin = nil
    local view = ctx.view
    view._review_source_jump = (view._review_source_jump or 0) + 1
    if not restore then return end
    local function restore_views()
      local wins = preview_windows(saved.scroll)
      for half, position in pairs(saved.views) do
        vim.api.nvim_win_call(wins[half], function() vim.fn.winrestview(position) end)
      end
      view.review_source_win = saved.source
    end
    if saved.scroll then
      workspace.side = saved.side
      restore_views()
    elseif saved.path then
      local target = { path = saved.path, side = saved.side, line = saved.views[saved.side].lnum }
      if saved.section then
        target = { chunk_id = saved.section, hunk_id = saved.hunk, source = target }
      end
      actions.jump(target, actions.load(), true, restore_views)
    end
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
    ctx.view.review_step_recent = step_recent
    ctx.view.review_step_section = step_section
    ctx.view.review_action = review_action
    if request.op == "clear_preview" then
      if pending_preview and pending_preview.dock then pending_preview = nil end
      finish_preview(false)
      return true
    end
    if request.op == "preview" then
      clear_highlight()
      local ticket, caller = { dock = true }, vim.api.nvim_get_current_win()
      pending_preview = ticket
      -- A more recent selection must also cancel jumps whose buffers are still loading.
      ctx.view._review_source_jump = (ctx.view._review_source_jump or 0) + 1
      vim.defer_fn(function()
        if pending_preview ~= ticket or vim.api.nvim_get_current_win() ~= caller then return end
        local target = targets[request.id]
        if not target then return end
        local current_tab = vim.api.nvim_get_current_tabpage()
        if conversations[request.id] and not conversations[request.id].guide_row then
          preview_thread(request.id, target, workspace and current_tab == workspace.tab, ticket)
        elseif target.file_row and workspace and current_tab == workspace.tab then
          save_origin(true)
          local id = target.hunk_id or target.preview_hunk or target.file.hunks[1]
          local row = workspace.patch.hunk_landing[id] or target.file_row
          local last = workspace.patch.hunk_end[id] or row
          local side = workspace.patch.sides.RIGHT[row].kind == "+" and "RIGHT" or "LEFT"
          first.focus(workspace, side, row, true)
          remove_preview = indicators.preview(workspace.wins, workspace.side, row, last, true)
          sync_cursor(running[tab])
        elseif target.path and request.id:match("^hunk:") and current_tab == tab then
          actions.jump(target, actions.load(), true)
        elseif target.chunk_id and current_tab == tab then
          actions.jump(target, actions.load(), true, function(win)
            if pending_preview ~= ticket then return end
            local semantic = ctx.view.review_chunks
            local changed = semantic.catalog.changed_lines[semantic.hunk]
            local wins = preview_windows(false)
            local side = win == wins.LEFT and "LEFT" or "RIGHT"
            local lines = changed and changed[side]
            if lines and #lines > 0 then
              remove_preview = indicators.preview(wins, side, lines[1], lines[#lines])
            end
            sync_cursor(running[tab])
          end)
        end
      end, 40)
      return true
    elseif request.op ~= "snapshot" then
      pending_preview = nil
    end
    if request.op == "return_code" or request.op == "end_preview" or request.op == "inline" or request.op == "inline_reply" then
      finish_preview(request.op == "return_code")
      return snapshot(actions.load())
    end
    if request.op == "jump" or request.op == "step_section" then finish_preview(false) end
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
    if request.op == "toggle_view" then return toggle_view(state) end
    if request.op == "retry_guide" then
      if not actions.retry_guide() then return nil, "Guide unavailable or already updating" end
      ctx.view.review_guide_waiting = nil
      return snapshot(state, guide)
    end
    if request.op == "step_section" then
      step_section(request.id == "previous" and -1 or 1, 1, state)
      return snapshot(state, guide)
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
    if request.op == "all" or request.op == "scope" then
      if request.op ~= "scope" then vim.api.nvim_set_current_tabpage(tab) end
      local ok, err = run_draft(actions[request.op])
      if ok == false then
        return nil, err or "Review action unavailable; check Diffview"
      end
      return snapshot(actions.load())
    end

    -- Refresh the IDs before acting; a guide update may have replaced the selection.
    local data = snapshot(state, guide)
    if request.op == "guide_ask" or request.op == "guide_inline" then
      local row = vim.iter(data.guide):find(function(item) return item.id == request.id and item.noteable end)
      if not row then return nil, "Select a Guide item" end
      if request.op == "guide_ask" then
        vim.schedule(function() run_draft(function() open_guide_conversation(row, request.guide_box) end) end)
      elseif not row.note_count then
        return nil, "No conversation on this Guide item"
      end
      return data
    end
    local target = type(request.id) == "string" and targets[request.id] or nil
    if not target then
      return nil, "This review item is no longer available"
    end
    if target.folder and request.op == "jump" then
      scroll_folds[target.folder] = not scroll_folds[target.folder] or nil
      return snapshot(state, guide)
    elseif target.file_row and request.op ~= "set_viewed" then
      if request.op == "jump" then
        first.focus(workspace, target.side or workspace.side or "RIGHT", target.file_row)
      end
      return snapshot(state, guide)
    end
    local comment = conversations[request.id]
    local function refresh_marks()
      if actions.refresh then actions.refresh() end
      return snapshot(state, guide)
    end
    local status = comment and comment.agent_status
    local busy = status == "running" or status == "pending" or status == "blocked"
    if comment and request.op == "jump_change" then
      local reply = comment.replies and comment.replies[#comment.replies]
      local change = reply and reply.changes and reply.changes[request.index or 1]
      if not change then return nil, "This reply has no changes" end
      local source = { file = change.path, path = change.path, side = "RIGHT", line = change.line }
      if workspace and vim.api.nvim_get_current_tabpage() == workspace.tab then
        local exact, nearest = first.locate(workspace.patch, source, true)
        if not exact and not nearest then return nil, "Change not in this patch. Refresh the full diff." end
        first.focus(workspace, "RIGHT", exact or nearest)
      else
        local ok, err = actions.jump(source, state)
        if not ok then return nil, err or "Change not in this diff" end
      end
      return data
    end
    if comment and request.op == "toggle_done" then
      if busy then return nil, "Pi is working on this thread or waiting for input" end
      format.set_thread_state(comment, format.thread_state(comment) == "Done" and "Open" or "Done")
      if not actions.save(state) then
        return nil, "Could not save thread state"
      end
      return refresh_marks()
    end
    if comment and (request.op == "read" or request.op == "done") then
      if request.op == "done" then
        format.set_thread_state(comment, "Done")
      elseif not format.mark_thread_read(comment, request.visible) then
        return data
      end
      if not actions.save(state) then return nil, "Could not save thread state" end
      return refresh_marks()
    end
    if comment and request.op == "submit_reply" then
      if not can_reply(comment) then return nil, "This thread does not accept replies" end
      local body = type(request.body) == "string" and vim.trim(request.body) or ""
      if body == "" then return nil, "Reply is empty" end
      if not actions.submit_reply(comment, body) then return nil, "Could not save reply" end
      state, guide = actions.load()
      return refresh_marks()
    end
    if comment and comment.agent_input and (not comment.guide_row or guide_discussion(comment))
      and request.op == "answer" then
      vim.schedule(function()
        local current = threads.find(actions.load(), threads.identity(comment))
        if current and current.agent_input and current.agent_input.id == comment.agent_input.id then
          threads.respond(ctx.state_path, current)
        end
      end)
      return data
    end
    if comment and comment.guide_row then return nil, "This comment is on the Guide, not the diff" end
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
      workspace = first.open(ctx.view, workspace, next_patch, row, target.side, note, load_patch_marks)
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
    finish_preview(false)
    pending_preview = nil
    if ctx.view.review_step_section == step_section then
      ctx.view.review_step_section = nil
      ctx.view.review_step_recent = nil
      ctx.view.review_action = nil
    end
    first.close(workspace)
  end
end

return M
