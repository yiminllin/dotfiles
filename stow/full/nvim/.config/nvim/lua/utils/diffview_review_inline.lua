-- Code cards borrow buffer keys. Guide cards use the same reader in a floating window.
local api = vim.api
local M = {}

function M.close(server)
  local card = server and server.inline
  if not card then
    return false
  end
  server.inline = nil
  if card.expanded then card.position.offset = nil end
  if api.nvim_buf_is_valid(card.buf) then
    api.nvim_buf_call(card.buf, function()
      for key, saved in pairs(card.maps) do
        local current = vim.fn.maparg(key, "n", false, true)
        if current.callback == saved.callback then
          vim.keymap.del("n", key, { buffer = card.buf })
          if saved.previous.buffer == 1 then
            vim.fn.mapset("n", false, saved.previous)
          end
        end
      end
    end)
  end
  if card.guide and api.nvim_win_is_valid(card.win) then
    local restore = api.nvim_get_current_win() == card.win and api.nvim_win_is_valid(card.guide)
    api.nvim_win_close(card.win, true)
    if restore then api.nvim_set_current_win(card.guide) end
  end
  server.refresh_indicators()
  return true
end

function M.over_guide(server, win)
  local card = server.inline
  return server.guide_draft == win or (card and card.guide and (card.win == win or card.editor == win))
end

function M.guide_geometry(dock, box)
  local width, height = api.nvim_win_get_width(dock), api.nvim_win_get_height(dock)
  if type(box) == "table" and #box == 4 and vim.iter(box):all(function(value)
    return type(value) == "number" and value >= 0
  end) and box[3] > 0 and box[4] > 0 then
    -- TUI rows start below the winbar. Keep the separator and footer outside the card.
    local col = math.floor(width * (box[1] - 1) / (box[1] + box[3])) + 1
    local row = box[2] + (vim.wo[dock].winbar == "" and 0 or 1)
    if width - col >= 14 and height - row - 1 >= 6 then
      return { relative = "win", win = dock, row = row, col = col, width = width - col, height = height - row - 1 }, true
    end
  end
  local inner_width = math.max(1, math.min(68, width - 4))
  local inner_height = math.max(1, math.floor(height * 2 / 3))
  return {
    relative = "win", win = dock, col = math.floor((width - inner_width) / 2),
    row = math.floor((height - inner_height) / 2), width = inner_width, height = inner_height,
  }
end

function M.guide_draft_geometry(dock, box)
  local geometry, in_pane = M.guide_geometry(dock, box)
  if not in_pane then return end
  geometry.width = geometry.width - 2
  geometry.height = geometry.height - 2
  return geometry
end

function M.guide_layout(card, replying)
  local reader, in_pane = M.guide_geometry(card.guide, card.guide_box)
  if not replying or reader.height < 6 or reader.width < 8 then return reader end
  local editor_height = in_pane and math.max(3, math.floor(reader.height / 3)) or math.min(7, reader.height - 3)
  reader.height = reader.height - editor_height
  local editor = vim.tbl_extend("force", reader, {
    row = reader.row + reader.height, width = reader.width - 2, height = editor_height - 2,
  })
  return reader, editor
end

function M.find(data, id)
  return vim.iter(data.threads):find(function(thread) return thread.id == id end)
end

local function first_unread(messages)
  for index, message in ipairs(messages) do
    if message.unread then return index end
  end
end

local function guide_choice(thread)
  return (thread.badge and thread.badge .. "  " or "") .. thread.preview
end

function M.update(server, data)
  local card = server.inline
  if not card then return end
  if card.items then
    if card.guide then
      for _, item in ipairs(card.items) do
        local thread = M.find(data, item.comment.id)
        if thread then item.comment, item.label = thread, guide_choice(thread) end
      end
    end
    return
  end
  local thread = M.find(data, card.id)
  if not thread then return M.close(server) end
  card.divider = card.divider or first_unread(thread.messages)
  card.unread, card.messages = thread.unread, thread.messages
  card.bind_changes(thread.changes)
end

local function start(server, card, over_guide)
  M.close(server)
  if over_guide then
    card.guide = server.win
    local buf = api.nvim_create_buf(false, true)
    vim.bo[buf].bufhidden = "wipe"
    card.guide_box = server.guide_box
    card.geometry = M.guide_geometry(card.guide, card.guide_box)
    api.nvim_open_win(buf, true, vim.tbl_extend("force", card.geometry, {
      style = "minimal", border = "none", zindex = 40,
    }))
    vim.cmd.stopinsert()
    local opts = vim.wo
    opts.diff, opts.scrollbind, opts.cursorbind, opts.wrap = false, false, false, false
    opts.winhl = "Normal:DiffviewReviewEditor,NormalFloat:DiffviewReviewEditor,Cursor:DiffviewReviewEditor"
  end
  card.win = api.nvim_get_current_win()
  card.buf = api.nvim_get_current_buf()
  card.line = api.nvim_win_get_cursor(0)[1]
  card.maps = {}
  server.inline = card
  local function map(key, callback)
    card.maps[key] = { previous = vim.fn.maparg(key, "n", false, true), callback = callback }
    vim.keymap.set("n", key, callback, { buffer = card.buf, nowait = true, silent = true })
  end
  map("<Esc>", function()
    M.close(server)
  end)
  return map
end

function M.pick(server, items, open, new, edit, over_guide)
  local card = { items = items, page = 1, size = math.min(9, #items), new = new ~= nil }
  local map = start(server, card, over_guide)
  for i = 1, card.size do
    map(tostring(i), function()
      local item = items[(card.page - 1) * card.size + i]
      if i > card.size or not item or (card.editing and not item.editable) then
        return
      end
      M.close(server)
      if card.editing then
        edit(item.comment)
      else
        open(item.comment)
      end
    end)
  end
  if new then
    map("n", function()
      M.close(server)
      new()
    end)
  end
  card.can_edit = vim.iter(items):any(function(item)
    return item.editable
  end)
  if card.can_edit then
    map("e", function()
      card.editing = not card.editing
      server.refresh_indicators()
    end)
  end
  for key, direction in pairs({ ["<C-d>"] = 1, ["<C-u>"] = -1 }) do
    map(key, function()
      card.page = math.max(1, math.min(math.ceil(#items / card.size), card.page + direction))
      server.refresh_indicators()
    end)
  end
  server.refresh_indicators()
end

function M.open(server, thread, reply, over_guide)
  server.positions = server.positions or {}
  local position = server.positions[thread.id] or {}
  server.positions[thread.id] = position
  local card = { id = thread.id, messages = thread.messages, position = position, unread = thread.unread }
  local map = start(server, card, over_guide)
  card.divider = first_unread(thread.messages)
  if card.divider and position.unread ~= card.divider then position.offset = nil end
  position.unread = card.divider
  local function request(op, args)
    local data, err = server.handle(vim.tbl_extend("force", { op = op, id = card.id }, args or {}))
    if not data then
      vim.notify(err, vim.log.levels.WARN)
    end
    return data
  end
  function card.seen(indices)
    vim.schedule(function()
      if server.inline == card and (not card.guide or api.nvim_get_current_win() == card.win) then
        request("read", { visible = indices })
      end
    end)
  end
  function card.bind_changes(changes)
    card.changes = changes
    if not changes or card.maps["<CR>"] then return end
    map("<CR>", function()
      local changes = card.changes
      if not changes then return end
      local function jump(_, index)
        if index and request("jump_change", { index = index }) then M.close(server) end
      end
      if #changes == 1 then return jump(nil, 1) end
      vim.ui.select(changes, {
        prompt = "Jump to thread edit", format_item = function(change) return change.path end,
      }, jump)
    end)
  end
  card.bind_changes(thread.changes)
  local function scroll(delta)
    position.offset = (position.offset or 0) + delta * vim.v.count1
    server.refresh_indicators()
  end
  map("<C-d>", function() scroll(card.page or 1) end)
  map("<C-u>", function() scroll(-(card.page or 1)) end)
  if over_guide then
    for key, delta in pairs({ j = 1, k = -1, ["<Down>"] = 1, ["<Up>"] = -1,
      ["<ScrollWheelDown>"] = 3, ["<ScrollWheelUp>"] = -3 }) do
      map(key, function() scroll(delta) end)
    end
    map("gg", function() position.offset = 0; server.refresh_indicators() end)
    map("G", function() position.offset = math.huge; server.refresh_indicators() end)
    map("C", function() M.close(server) end)
  end
  map("za", function()
    if #card.messages <= 3 then return end
    card.expanded = not card.expanded
    position.offset, position.message = 0, 1
    server.refresh_indicators()
  end)
  for key, direction in pairs({ ["]m"] = 1, ["[m"] = -1 }) do
    map(key, function()
      position.message = math.max(1, math.min(#card.messages, (position.message or 1) + direction * vim.v.count1))
      if position.message > 1 and position.message < #card.messages - 1 then card.expanded = true end
      card.jump = true
      server.refresh_indicators()
    end)
  end
  map("d", function()
    if request("toggle_done") then
      M.close(server)
    end
  end)
  if thread.replyable then
    local function start_reply()
      local placement
      if card.guide then
        local _, below = M.guide_layout(card, true)
        placement = below
        if card.at_end then position.offset = math.huge end
      end
      card.editor = require("utils.diffview_review_editor").open("Reply", "", function(body)
        if request("submit_reply", { body = body }) then
          position.offset = math.huge
        end
      end, true, placement)
      card.reply_geometry = placement
      server.refresh_indicators()
    end
    map("r", start_reply)
    if reply then
      start_reply()
      -- Terminal mode exits after this callback, cancelling :startinsert.
      vim.api.nvim_feedkeys(vim.keycode([[<C-\><C-n>i]]), "n", false)
    end
  end
  if thread.state == "Needs input" then
    map("a", function() request("answer") end)
  end
  server.refresh_indicators()
end

function M.open_guide(server, threads, item)
  local unread, read = {}, {}
  for _, thread in ipairs(threads) do
    if thread.guide_row == item then
      local group = thread.unread > 0 and unread or read
      table.insert(group, { comment = thread, label = guide_choice(thread) })
    end
  end
  local items = vim.list_extend(unread, read)
  local function open(thread) M.open(server, thread, false, true) end
  if #items == 0 then return false end
  if #items == 1 then open(items[1].comment) else M.pick(server, items, open, nil, nil, true) end
  return true
end

return M
