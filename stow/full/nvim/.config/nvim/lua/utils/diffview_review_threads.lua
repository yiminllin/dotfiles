-- Render saved conversations and route replies/input without changing source identities.
local paper_icon = require("utils.paper_icons")
local M = {}
local format = require("utils.diffview_review_format")

function M.identity(comment)
  return comment.local_id
    or comment.github_id
    or comment.guide_id
    or vim.json.encode({
      comment.source or "",
      comment.file or "",
      comment.side or "RIGHT",
      comment.line or vim.NIL,
      comment.end_line or vim.NIL,
      comment.created_at or "",
      comment.body or "",
    })
end

function M.find(state, id)
  if id == nil then
    return
  end
  for _, comments in ipairs({ state.comments or {}, state.guide_notes or {} }) do
    for _, comment in ipairs(comments) do
      if M.identity(comment) == id then
        return comment
      end
    end
  end
end

local function is_agent(author)
  return type(author) == "string" and author:lower() == "pi"
end

function M.pick(comments, open, prompt, new, edit)
  if #comments == 1 and not new then
    return open(comments[1])
  end
  local ordered = {}
  local icons = {
    Unread = paper_icon("progress", "unread"),
    ["Needs input"] = paper_icon("status", "needs_input"),
    Done = paper_icon("progress", "done"),
    Replying = paper_icon("activity", "running"),
    Queued = paper_icon("activity", "queued"),
  }
  local colors = { Unread = "DiagnosticError", ["Needs input"] = "DiagnosticWarn", Done = "DiagnosticOk" }
  local function badge_state(comment)
    local state = format.thread_state(comment)
    return state == "Open" and format.thread_unread(comment) and "Unread" or state
  end
  for rank = 1, 3 do
    for _, comment in ipairs(comments) do
      local state = badge_state(comment)
      local priority = state == "Unread" and 1 or (state == "Needs input" and 2 or 3)
      if priority == rank then ordered[#ordered + 1] = comment end
    end
  end
  local function label(comment, compact)
    if comment.new_comment then return "+  New comment here" end
    local range = comment.file_level and "file" or tostring(comment.line or "?")
    if comment.end_line and comment.end_line ~= comment.line then range = range .. "–" .. comment.end_line end
    local state = format.thread_state(comment)
    local icon = icons[badge_state(comment)] or paper_icon("progress", "pending")
    if compact then
      return ("%s %s · %s"):format(icon, range, format.thread_summary(comment, 80))
    end
    return ("%s  %s · %s · %s"):format(icon, state, range, format.thread_summary(comment, 80))
  end
  if new then
    local items = vim.tbl_map(function(comment)
      return { comment = comment, label = label(comment, true), editable = edit and edit(comment, true) }
    end, ordered)
    if require("utils.diffview_review_tui").pick_inline(items, open, new, edit) then return end
    ordered[#ordered + 1] = { new_comment = true }
  end
  local function choose(comment)
    if not comment then return end
    if comment.new_comment then return new() end
    if not edit or not edit(comment, true) then return open(comment) end
    vim.ui.select({ "Open conversation", "Edit private note" }, { prompt = "Review thread" }, function(action)
      if action == "Open conversation" then open(comment) end
      if action == "Edit private note" then edit(comment) end
    end)
  end
  if new and _G.Snacks and pcall(function()
    local items = vim.tbl_map(function(comment) return { text = label(comment), comment = comment } end, ordered)
    Snacks.picker.pick({
      title = prompt or "Review threads at cursor",
      items = items,
      layout = { preset = "select" },
      format = function(item)
        local state = not item.comment.new_comment and badge_state(item.comment)
        return { { item.text, colors[state] or "Normal" } }
      end,
      confirm = function(picker, item)
        picker:close()
        if item then vim.schedule(function() choose(item.comment) end) end
      end,
    })
  end) then return end
  vim.ui.select(ordered, {
    prompt = prompt or "Review threads at cursor",
    snacks = { focus = "list", win = { list = { keys = { ["<esc>"] = "cancel" } } } },
    format_item = function(comment) return label(comment) end,
  }, choose)
end

function M.messages(comment)
  local guide = format.is_guide_comment(comment)
  local github = format.is_imported_github_comment(comment)
  local messages = { {
    author = "",
    body = format.comment_body(comment),
    role = (guide or is_agent(comment.author)) and "agent" or github and "github" or "user",
  } }
  for _, reply in ipairs(comment.replies or {}) do
    local body = { reply.body or "" }
    if reply.changes then
      table.insert(body, "")
      for _, change in ipairs(reply.changes) do
        table.insert(body, ("%s  %s%d  %s%d"):format(change.path, paper_icon("review", "after"), change.added,
          paper_icon("review", "before"), change.removed))
      end
      if reply == comment.replies[#comment.replies] then table.insert(body, "Enter: jump to changes") end
    end
    table.insert(messages, {
      author = "",
      body = table.concat(body, "\n"),
      role = (is_agent(reply.author) or reply.request_id) and "agent" or "user",
    })
  end
  if comment.agent_status == "unavailable" then
    messages[#messages].author = "Offline · saved locally"
  end
  if comment.agent_partial and comment.agent_partial ~= "" then
    table.insert(messages, { author = "investigating", body = comment.agent_partial, role = "agent" })
  end
  if comment.agent_input then
    local input = comment.agent_input
    local body = { input.title or input.message or "Input requested" }
    for _, option in ipairs(input.options or (input.method == "confirm" and { "Deny", "Allow" } or {})) do
      body[#body + 1] = "- " .. option
    end
    body[#body + 1] = ""
    body[#body + 1] = "Press **a** to answer."
    table.insert(messages, { author = "needs input", body = table.concat(body, "\n"), role = "agent" })
  end
  return messages
end

function M.respond(state_path, comment)
  local input = comment and comment.agent_input
  if not input then
    return
  end
  local request_id = comment.agent_request_id
  local function answer(value)
    local response = { id = input.id }
    if value == nil then
      response.cancelled = true
    elseif input.method == "confirm" then
      response.confirmed = value == "Allow"
    else
      response.value = value
    end
    require("utils.diffview_review_agent").control(state_path, request_id, response)
  end
  if input.method == "select" or input.method == "confirm" then
    vim.ui.select(
      input.options or { "Deny", "Allow" },
      { prompt = input.title or input.message or "Review input" },
      answer
    )
  elseif input.method == "editor" then
    require("utils.diffview_review_editor").open("Agent input", input.prefill, answer, true)
  else
    vim.ui.input({ prompt = vim.split(input.title or "Review input", "\n")[1] .. ": " }, answer)
  end
end

return M
