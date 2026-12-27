local M = {}
local format = require("utils.diffview_review_format")

function M.diagram(value)
  if type(value) == "string" then
    return vim.split(value, "\n", { plain = true })
  end
  local lines = {}
  for _, line in ipairs(type(value) == "table" and value or {}) do
    if type(line) == "string" then
      for _, part in ipairs(vim.split(line, "\n", { plain = true })) do
        table.insert(lines, part)
      end
    end
  end
  return lines
end

function M.progress(entries, current, phoenix, width)
  local position
  for index, item in ipairs(entries) do
    if item.path == current then
      position = index
      break
    end
  end
  local scope = phoenix and "Phoenix" or "All"
  if #entries == 0 then
    return scope .. " · no matching files"
  end
  local count = tostring(position or "-") .. "/" .. #entries
  local text = scope .. " · position " .. count
  return width and vim.fn.strdisplaywidth(text) > width and (scope .. " " .. count) or text
end

local function notify(message, level)
  vim.notify(message, level or vim.log.levels.INFO, { title = "Diffview Review" })
end

local function positive_line(value)
  if type(value) ~= "number" and type(value) ~= "string" then
    return nil
  end

  local number = tonumber(value)
  if number and number >= 1 then
    return math.floor(number)
  end
end

local function string_id(value)
  if type(value) == "string" and value ~= "" then
    return value
  end
  if type(value) == "number" then
    return tostring(value)
  end
end

local function normalize_file(path)
  if not path or path == "" then
    return nil
  end

  return path:gsub("\\", "/"):gsub("^%./", "")
end

function M.normalize(decoded)
  if type(decoded) ~= "table" then
    return nil
  end

  local behavior = type(decoded.behavior_change) == "table" and decoded.behavior_change or {}
  local guide = {
    context = type(decoded.context) == "table" and decoded.context or {},
    pr_number = type(decoded.pr) == "table" and decoded.pr.number
      or (type(decoded.context) == "table" and decoded.context.pr_number or nil),
    summary = type(decoded.summary) == "string" and decoded.summary or "",
    diagram = M.diagram(decoded.diagram),
    behavior_change = {
      before = type(behavior.before) == "string" and behavior.before or "",
      after = type(behavior.after) == "string" and behavior.after or "",
    },
    chunks = type(decoded.chunks) == "table" and decoded.chunks or {},
    files = {},
    files_by_path = {},
  }

  for _, file in ipairs(type(decoded.files) == "table" and decoded.files or {}) do
    local path = type(file) == "table" and normalize_file(file.path) or nil
    if path and not guide.files_by_path[path] then
      local guide_file = {
        id = string_id(file.guide_id) or string_id(file.id),
        path = path,
        suggestions = {},
      }
      for _, suggestion in ipairs(type(file.suggestions) == "table" and file.suggestions or {}) do
        local body = type(suggestion) == "table" and type(suggestion.body) == "string" and vim.trim(suggestion.body)
          or ""
        if body ~= "" then
          local start_line = positive_line(suggestion.line)
          local end_line = positive_line(suggestion.end_line) or start_line
          local category = format.suggestion_category(suggestion.category)
          local severity = type(suggestion.severity) == "string" and suggestion.severity or nil
          table.insert(guide_file.suggestions, {
            body = body,
            category = category,
            end_line = end_line,
            id = string_id(suggestion.guide_id) or string_id(suggestion.id),
            line = start_line,
            side = tostring(suggestion.side or "RIGHT"):upper() == "LEFT" and "LEFT" or "RIGHT",
            severity = severity or (not category and "Medium" or nil),
            why = type(suggestion.why) == "string" and suggestion.why or nil,
          })
        end
      end

      table.insert(guide.files, guide_file)
      guide.files_by_path[path] = guide_file
    end
  end

  return guide
end

function M.load(path, context)
  if not path then
    return nil
  end

  local stat = (vim.uv or vim.loop).fs_stat(path)
  local mtime = stat and (tostring(stat.mtime.sec) .. ":" .. tostring(stat.mtime.nsec) .. ":" .. stat.size) or -1
  if mtime == -1 then
    M.cache = { path = path, mtime = mtime, guide = nil }
    return nil
  end
  if M.cache and M.cache.path == path and M.cache.mtime == mtime then
    return M.cache.guide
  end

  local read_ok, lines = pcall(vim.fn.readfile, path)
  if not read_ok then
    notify("Could not read guide JSON: " .. path, vim.log.levels.WARN)
    M.cache = { path = path, mtime = mtime, guide = nil }
    return nil
  end

  local decode_ok, decoded = pcall(vim.fn.json_decode, table.concat(lines, "\n"))
  local guide = decode_ok and M.normalize(decoded) or nil
  local previous
  if not guide then
    notify("Ignoring invalid guide JSON: " .. path, vim.log.levels.WARN)
  elseif
    context
    and context.head_oid
    and (guide.context.head_oid ~= context.head_oid or guide.context.base_oid ~= context.base_oid)
  then
    if context.auto_guide then
      previous = guide
    else
      notify("Guide is stale for this revision; ask Pi to refresh it", vim.log.levels.WARN)
    end
    guide = nil
  else
    guide.source_path = path
    if context then
      local paths = {}
      for _, file in ipairs(guide.files) do
        table.insert(paths, file.path)
      end
      local order = table.concat(paths, "\n")
      if context.review_order and context.review_order ~= order then
        notify("Guide review order updated; current file and progress were preserved")
      end
      context.review_order = order
    end
    guide.context_pr_number = context and context.pr_number or nil
    guide.repo_key = context and context.repo_key or nil
  end
  M.cache = { path = path, mtime = mtime, guide = guide, previous = previous }
  return guide
end

return M
