-- Inline conversations borrow the code buffer's keys only while the card is open.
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
  server.refresh_indicators()
  return true
end

function M.find(data, id)
  return vim.iter(data.threads):find(function(thread) return thread.id == id end)
end

local function first_unread(messages)
  for index, message in ipairs(messages) do
    if message.unread then return index end
  end
end

function M.update(server, data)
  local card = server.inline
  if not card or card.items then return end
  local thread = M.find(data, card.id)
  if not thread then return M.close(server) end
  card.divider = card.divider or first_unread(thread.messages)
  card.unread, card.messages = thread.unread, thread.messages
end

local function start(server, card)
  M.close(server)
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

function M.pick(server, items, open, new, edit)
  local card = { items = items, page = 1, size = math.min(9, #items) }
  local map = start(server, card)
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
  map("n", function()
    M.close(server)
    new()
  end)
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

function M.open(server, thread, reply)
  server.positions = server.positions or {}
  local position = server.positions[thread.id] or {}
  server.positions[thread.id] = position
  local card = { id = thread.id, messages = thread.messages, position = position, unread = thread.unread }
  local map = start(server, card)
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
      if server.inline == card then
        request("read", { visible = indices })
      end
    end)
  end
  for key, direction in pairs({ ["<C-d>"] = 1, ["<C-u>"] = -1 }) do
    map(key, function()
      position.offset = (position.offset or 0) + direction * (card.page or 1) * vim.v.count1
      server.refresh_indicators()
    end)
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
      card.editor = require("utils.diffview_review_editor").open("Reply", "", function(body)
        if request("submit_reply", { body = body }) then
          position.offset = math.huge
        end
      end, true)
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

return M
