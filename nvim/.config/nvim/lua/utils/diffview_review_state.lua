local M = {}

local STATE_VERSION = 2

-- Legacy file flags stay separate from progress on immutable hunk IDs.
local function ensure_state(state, ctx)
  state = type(state) == "table" and state or {}
  return {
    version = STATE_VERSION,
    repo = ctx.root,
    updated_at = state.updated_at,
    viewed = type(state.viewed) == "table" and state.viewed or {},
    read_hunks = type(state.read_hunks) == "table" and state.read_hunks or {},
    comments = type(state.comments) == "table" and state.comments or {},
    guide_notes = type(state.guide_notes) == "table" and state.guide_notes or nil,
    -- Preserve drafts from the removed GitHub submission flow.
    github_review_drafts = type(state.github_review_drafts) == "table" and state.github_review_drafts or nil,
    first_pass_comments = type(state.first_pass_comments) == "table" and state.first_pass_comments or nil,
    dismissed_guide_comments = type(state.dismissed_guide_comments) == "table" and state.dismissed_guide_comments or {},
    dismissed_github_comments = type(state.dismissed_github_comments) == "table" and state.dismissed_github_comments
      or {},
  }
end

local function merge_nested_reviews(document, ctx)
  local state = ensure_state(nil, ctx)
  if type(document) ~= "table" or type(document.reviews) ~= "table" then
    return state
  end

  for _, review in pairs(document.reviews) do
    if type(review) == "table" then
      for file, viewed in pairs(review.viewed or {}) do
        if viewed then
          state.viewed[file] = true
        end
      end
      for _, comment in ipairs(review.comments or {}) do
        table.insert(state.comments, comment)
      end
    end
  end
  return state
end

function M.load(ctx, notify)
  local path = ctx.state_path
  if vim.fn.filereadable(path) ~= 1 then
    path = ctx.legacy_state_path
    if not path or vim.fn.filereadable(path) ~= 1 then
      return ensure_state(nil, ctx)
    end
  end

  local read_ok, lines = pcall(vim.fn.readfile, path)
  if not read_ok then
    notify("Could not read review state: " .. ctx.state_path, vim.log.levels.WARN)
    return ensure_state(nil, ctx)
  end

  local decode_ok, decoded = pcall(vim.fn.json_decode, table.concat(lines, "\n"))
  if not decode_ok or type(decoded) ~= "table" then
    notify("Ignoring invalid review state: " .. ctx.state_path, vim.log.levels.WARN)
    return ensure_state(nil, ctx)
  end

  if path ~= ctx.state_path then
    vim.fn.mkdir(vim.fs.dirname(ctx.state_path), "p", 448)
    local copied, err = vim.uv.fs_copyfile(path, ctx.state_path, { excl = true })
    if copied then
      local removed, remove_err = vim.uv.fs_unlink(path)
      if not removed then notify("Migrated review state but kept the old copy: " .. remove_err, vim.log.levels.WARN) end
    else
      notify("Could not migrate review state: " .. err, vim.log.levels.WARN)
    end
  end
  if type(decoded.reviews) == "table" then
    return merge_nested_reviews(decoded, ctx)
  end
  return ensure_state(decoded, ctx)
end

function M.save(ctx, state, notify)
  local document = ensure_state(state, ctx)
  document.updated_at = os.date("!%Y-%m-%dT%H:%M:%SZ")

  local encode_ok, encoded = pcall(vim.fn.json_encode, document)
  if not encode_ok then
    notify("Could not encode review state", vim.log.levels.ERROR)
    return false
  end

  vim.fn.mkdir(vim.fn.fnamemodify(ctx.state_path, ":h"), "p", 448)
  local write_ok, result = pcall(vim.fn.writefile, { encoded }, ctx.state_path)
  if not write_ok or result ~= 0 then
    notify("Could not write review state: " .. ctx.state_path, vim.log.levels.ERROR)
    return false
  end

  require("utils.diffview_review_history").save(ctx.state_path, document.comments, notify)
  return true
end

return M
