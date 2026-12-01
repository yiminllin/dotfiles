-- Render saved conversations and route replies/input without changing source identities.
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
  for _, comment in ipairs(state.comments or {}) do
    if M.identity(comment) == id then
      return comment
    end
  end
end

local function author_name(author, fallback)
  if type(author) ~= "string" or author == "" then
    return fallback
  end
  return author:lower() == "pi" and "Pi" or author
end

function M.pick(comments, open, prompt)
  if #comments == 1 then
    return open(comments[1])
  end
  local ordered = {}
  for _, unread in ipairs({ true, false }) do
    for _, comment in ipairs(comments) do
      if format.thread_unread(comment) == unread then
        ordered[#ordered + 1] = comment
      end
    end
  end
  vim.ui.select(ordered, {
    prompt = prompt or "Review threads at cursor",
    snacks = { focus = "list", win = { list = { keys = { ["<esc>"] = "cancel" } } } },
    format_item = function(comment)
      local range = comment.file_level and "file" or tostring(comment.line or "?")
      if comment.end_line and comment.end_line ~= comment.line then
        range = range .. "–" .. comment.end_line
      end
      return ("%s · %s · %s"):format(format.thread_state(comment), range, format.thread_summary(comment, 80))
    end,
  }, function(comment)
    if comment then
      open(comment)
    end
  end)
end

function M.messages(comment)
  local username = vim.env.USER or vim.env.LOGNAME or "You"
  local guide = format.is_guide_comment(comment)
  local github = format.is_imported_github_comment(comment)
  local author = author_name(comment.author, guide and "Guide" or github and "GitHub" or username)
  local messages = { {
    author = author,
    body = format.comment_body(comment),
    role = (guide or author == "Pi") and "agent" or github and "github" or "user",
  } }
  for _, reply in ipairs(comment.replies or {}) do
    local name = author_name(reply.author, reply.request_id and "Pi" or username)
    table.insert(messages, {
      author = name,
      body = reply.body or "",
      role = (name == "Pi" or reply.request_id) and "agent" or "user",
    })
  end
  if comment.agent_partial and comment.agent_partial ~= "" then
    table.insert(messages, { author = "Pi · investigating", body = comment.agent_partial, role = "agent" })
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
