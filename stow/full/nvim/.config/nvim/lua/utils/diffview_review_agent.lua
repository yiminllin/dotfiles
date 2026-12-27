-- Exchange service requests and replies; Neovim owns changes to comment state.
local M = {}

local id_counter = 0

local function string_id(value)
  if type(value) == "string" and value ~= "" then
    return value
  end
  if type(value) == "number" then
    return tostring(value)
  end
end

local function read_json(path)
  local read_ok, lines = pcall(vim.fn.readfile, path)
  if not read_ok then
    return nil
  end

  local decode_ok, decoded = pcall(vim.fn.json_decode, table.concat(lines, "\n"))
  if not decode_ok or type(decoded) ~= "table" then
    return nil
  end
  return decoded
end

local function reply_exists(comment, request_id)
  for _, reply in ipairs(type(comment.replies) == "table" and comment.replies or {}) do
    if string_id(reply.request_id) == request_id then
      return true
    end
  end
  return false
end

local function append_reply(comment, artifact, request_id)
  comment.replies = type(comment.replies) == "table" and comment.replies or {}
  if comment.review_status == "Done" then
    comment.read_through, comment.read_ahead = 1 + #comment.replies, nil
  elseif comment.read_through == nil then
    comment.read_through = 1 + #comment.replies - require("utils.diffview_review_format").unread_count(comment)
  end
  comment.review_status = "Open"
  table.insert(comment.replies, {
    author = type(artifact.author) == "string" and vim.trim(artifact.author) ~= "" and artifact.author or "pi",
    body = vim.trim(artifact.body),
    changes = artifact.changes,
    created_at = type(artifact.created_at) == "string" and artifact.created_at or os.date("!%Y-%m-%dT%H:%M:%SZ"),
    request_id = request_id,
  })
  comment.agent_unread = true
end

function M.new_id(prefix)
  id_counter = id_counter + 1
  local timestamp = os.date("!%Y%m%dT%H%M%SZ")
  local pid = vim.fn.getpid and vim.fn.getpid() or 0
  return ("%s-%s-%s-%08d"):format(prefix, timestamp, tostring(pid), id_counter)
end

function M.reply_dir(state_path)
  return vim.fs.joinpath(vim.fn.fnamemodify(state_path, ":p:h"), "agent-replies")
end

function M.service(path)
  local service = read_json(vim.fs.joinpath(vim.fs.dirname(path), "review-service.json"))
  if service and vim.fn.localtime() * 1000 - (tonumber(service.updated_at) or 0) <= 10000 then return service end
end

function M.enqueue(state_path, request, directory_name)
  local directory = vim.fn.fnamemodify(state_path, ":p:h")
  local service = M.service(state_path)
  if not service then
    return false,
      "Review service is not running; reopen the task with `c` in TD or run /review-service " .. directory .. " in the main Pi session"
  end
  if not directory_name and service.threads == false then
    return false, "Thread workers are offline. Your comment is saved locally."
  end
  if request.root and service.cwd ~= request.root then
    return false, "This review service belongs to another checkout; reopen review with the matching main Pi session"
  end
  local path = vim.fs.joinpath(directory, directory_name or "agent-requests", request.request_id .. ".json")
  vim.fn.mkdir(vim.fn.fnamemodify(path, ":h"), "p")
  local ok, error_message = pcall(function()
    assert(vim.fn.writefile({ vim.json.encode(request) }, path .. ".tmp") == 0, "Could not write review request")
    assert(vim.fn.rename(path .. ".tmp", path) == 0, "Could not publish review request")
  end)
  if ok and directory_name == "guide-requests" then
    require("utils.diffview_review_history").save(state_path)
  end
  return ok, error_message
end

function M.guide_usage(state_path)
  local directory = vim.fn.fnamemodify(state_path, ":p:h")
  local task = vim.env.TD_REVIEW_TASK
  local file = task and ("guide-usage-" .. task .. ".json") or "guide-usage.json"
  local usage = read_json(vim.fs.joinpath(directory, file))
  if usage and type(usage.cost) == "number" and type(usage.tokens) == "number" and type(usage.requests) == "number" then
    return usage
  end
end

function M.guide_status(state_path, request_id)
  local directory = vim.fn.fnamemodify(state_path, ":p:h")
  if request_id then
    local result = read_json(vim.fs.joinpath(directory, "guide-replies", request_id .. ".json"))
    if result then return result end
    local request = read_json(vim.fs.joinpath(directory, "guide-requests", request_id .. ".json"))
    if request then
      if M.service(state_path) then
        request.status = "queued"
      else
        request.status, request.error = "failed", "Review service stopped before accepting the Guide request"
      end
      return request
    end
  end
  return read_json(vim.fs.joinpath(directory, "guide-status.json"))
end

function M.control(state_path, request_id, action)
  local directory = vim.fs.joinpath(vim.fn.fnamemodify(state_path, ":p:h"), "agent-controls")
  vim.fn.mkdir(directory, "p")
  local path = vim.fs.joinpath(directory, request_id .. ".json")
  vim.fn.writefile({ vim.json.encode(action) }, path .. ".tmp")
  local saved = vim.fn.rename(path .. ".tmp", path) == 0
  if saved and action.value ~= nil then
    require("utils.diffview_review_history").save(state_path)
  end
  return saved
end

function M.guide_target(item)
  local section = item.guide_section and ("; section ID: " .. item.guide_section) or ""
  return ("Guide item: %s (item ID: %s%s)"):format(item.guide_title, item.guide_row, section)
end

function M.build_prompt(opts)
  local target
  if opts.guide_item then
    target = M.guide_target(opts.guide_item) .. "\nDiscuss this Guide item and check claims against pinned source. The worker cannot edit files. Only the main session can revise the guide."
  else
    local line_label = tostring(opts.line or "file-level")
    if opts.end_line and opts.end_line ~= opts.line then
      line_label = line_label .. "-" .. tostring(opts.end_line)
    end
    target = "Diff side: " .. tostring(opts.side or "RIGHT") .. "\nTarget: " .. opts.file .. ":" .. line_label
  end
  local body = tostring(opts.body or "")

  return table.concat({
    "Handle the newest Diffview review request. Inherited conversation is background context, not your task.",
    "Pinned base: " .. tostring(opts.base_oid or "unknown") .. "; pinned head: " .. tostring(
      opts.head_oid or "unknown"
    ),
    "Shared guide (read-only): " .. vim.fs.joinpath(vim.fn.fnamemodify(opts.state_path, ":h"), "guide.json"),
    "Comment ID: " .. opts.comment_id,
    "Request ID: " .. opts.request_id,
    target,
    "Comment: " .. body,
    "State (read-only): " .. opts.state_path,
    "The host persists and streams your answer; answer normally, without writing artifacts.",
    "You may read the current worktree and shared guide, including under ~/notes/. Use review_source for the pinned comparison and read/grep/find for current files. Use the supplied thread excerpts and your thread session; do not read the entire shared state. Inspect relevant code and give a source-backed answer.",
    "Answer first in plain English. When helpful, show one small example checked against pinned source. Say when the answer applies and who writes or reads unfamiliar data if relevant. Label untested behavior and link to source.",
    opts.guide_item and "This conversation cannot write files or change Git or GitHub."
      or "Edit files in the reviewed checkout only if the reviewer asks. Do not edit review artifacts or mutate Git or GitHub.",
    "Only the main review agent owns guide updates. Report any changed understanding in your answer.",
  }, "\n")
end

function M.conversations(state)
  return vim.list_extend(vim.list_extend({}, state.comments or {}), state.guide_notes or {})
end

function M.ingest(state, state_path)
  local comments_by_id = {}
  for _, comment in ipairs(M.conversations(state)) do
    local comment_id = string_id(comment.local_id)
    if comment_id then
      comments_by_id[comment_id] = comment
    end
  end

  local stats = { completed = 0, failed = 0, invalid = 0, stale = 0 }
  local changed = false
  local reply_dir = M.reply_dir(state_path)
  if vim.fn.isdirectory(reply_dir) ~= 1 then
    return false, stats
  end

  local paths = vim.fn.globpath(reply_dir, "*.json", false, true)
  table.sort(paths)
  for _, path in ipairs(paths) do
    local artifact = read_json(path)
    local comment_id = artifact and string_id(artifact.comment_id) or nil
    local request_id = artifact and string_id(artifact.request_id) or nil
    local comment = comment_id and comments_by_id[comment_id] or nil

    if not artifact or not comment_id or not request_id then
      stats.invalid = stats.invalid + 1
    elseif
      comment
      and string_id(comment.agent_request_id) ~= request_id
      and vim.tbl_contains(comment.agent_requests or {}, request_id)
    then
      if
        artifact.status == "completed"
        and type(artifact.body) == "string"
        and vim.trim(artifact.body) ~= ""
        and not reply_exists(comment, request_id)
      then
        append_reply(comment, artifact, request_id)
        changed = true
        stats.completed = stats.completed + 1
      end
    elseif not comment or string_id(comment.agent_request_id) ~= request_id then
      stats.stale = stats.stale + 1
    else
      local body = type(artifact.body) == "string" and vim.trim(artifact.body) or ""
      local error_message = type(artifact.error) == "string" and vim.trim(artifact.error) or ""
      local artifact_status = type(artifact.status) == "string" and artifact.status:lower() or ""
      if artifact_status == "running" or artifact_status == "pending" or artifact_status == "blocked" then
        local input = type(artifact.input) == "table" and artifact.input or nil
        local activity = tostring(artifact.activity or "")
        if
          comment.agent_status ~= artifact_status
          or comment.agent_partial ~= body
          or comment.agent_activity ~= activity
          or not vim.deep_equal(comment.agent_input, input)
        then
          comment.agent_status = artifact_status
          comment.agent_partial = body
          comment.agent_activity = activity
          comment.agent_input = input
          comment.agent_updated_at = os.date("!%Y-%m-%dT%H:%M:%SZ")
          changed = true
        end
      elseif artifact_status == "cancelled" then
        if comment.agent_status ~= "cancelled" then
          comment.agent_status = "cancelled"
          comment.agent_partial = nil
          comment.agent_input = nil
          changed = true
        end
      elseif artifact_status == "failed" or (body == "" and error_message ~= "") then
        local failure = error_message ~= "" and error_message or "Persistent Pi review failed"
        if comment.agent_status ~= "failed" or comment.agent_error ~= failure then
          comment.agent_status = "failed"
          comment.agent_input = nil
          comment.agent_error = failure
          comment.agent_updated_at = os.date("!%Y-%m-%dT%H:%M:%SZ")
          changed = true
          stats.failed = stats.failed + 1
        end
      elseif artifact_status == "completed" and body == "" then
        -- A completion marker without a reply still needs to clear the spinner.
        if comment.agent_status ~= "completed" then
          comment.agent_status = "completed"
          comment.agent_error = nil
          comment.agent_updated_at = os.date("!%Y-%m-%dT%H:%M:%SZ")
          changed = true
          stats.completed = stats.completed + 1
        end
      elseif body == "" then
        stats.invalid = stats.invalid + 1
      elseif not reply_exists(comment, request_id) then
        comment.agent_partial = nil
        comment.agent_input = nil
        append_reply(comment, artifact, request_id)
        comment.agent_status = "completed"
        comment.agent_error = nil
        comment.agent_updated_at = os.date("!%Y-%m-%dT%H:%M:%SZ")
        changed = true
        stats.completed = stats.completed + 1
      elseif comment.agent_status ~= "completed" then
        comment.agent_status = "completed"
        comment.agent_error = nil
        comment.agent_updated_at = os.date("!%Y-%m-%dT%H:%M:%SZ")
        changed = true
      end
    end
  end

  return changed, stats
end

return M
