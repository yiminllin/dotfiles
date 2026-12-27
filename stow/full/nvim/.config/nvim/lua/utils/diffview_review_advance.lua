local M = {}
local chunks = require("utils.diffview_review_chunks")
local anchor = require("utils.diffview_review_anchor")

local function unique_hunks(catalog, at_base_line)
  local by_patch = {}
  for _, hunk in ipairs(catalog.hunks) do
    local patch = table.concat(hunk.patch, "\n", hunk.kind == "hunk" and 2 or 1)
    local key = vim.json.encode({
      hunk.path,
      hunk.oldpath or "",
      hunk.status,
      hunk.file_change or "",
      patch,
      at_base_line and hunk.left_start or false,
    })
    if by_patch[key] == nil then
      by_patch[key] = hunk.id
    else
      by_patch[key] = false
    end
  end
  return by_patch
end

function M.prepare(root, base, previous, head, paths, state, is_manual)
  local old, err = chunks.inventory(root, base, previous, paths, true)
  if not old then
    return nil, err
  end
  local new
  new, err = chunks.inventory(root, base, head, paths, true)
  if not new then
    return nil, err
  end
  local delta
  delta, err = chunks.inventory(root, previous, head, paths)
  if not delta then
    return nil, err
  end

  local next_state = vim.deepcopy(state)
  next_state.read_hunks = {}
  local function keep_reads(at_base_line)
    local old_hunks, new_hunks = unique_hunks(old, at_base_line), unique_hunks(new, at_base_line)
    for key, old_id in pairs(old_hunks) do
      local new_id = new_hunks[key]
      if old_id and new_id and state.read_hunks[old_id] then
        next_state.read_hunks[new_id] = true
      end
    end
  end
  keep_reads(true)
  keep_reads(false)

  local affected, renames, files = {}, {}, {}
  for _, hunk in ipairs(delta.hunks) do
    affected[hunk.path] = true
    if hunk.oldpath then
      affected[hunk.oldpath] = true
      if hunk.status:match("^R") then
        renames[hunk.oldpath] = hunk.path
      end
    end
  end
  for path in pairs(affected) do
    next_state.viewed[path] = nil
  end

  for _, comment in ipairs(next_state.comments or {}) do
    if is_manual(comment) and affected[comment.file] and (comment.side or "RIGHT") == "RIGHT" then
      local path = renames[comment.file] or comment.file
      if files[path] == nil then
        local source = vim.system({ "git", "show", head .. ":" .. path }, { cwd = root, text = true }):wait()
        files[path] = source.code == 0 and vim.split(source.stdout:gsub("\n$", ""), "\n", { plain = true }) or false
      end
      if not files[path] then
        comment.anchor_status = "stale"
      elseif comment.anchor then
        local resolution = anchor.resolve(comment.anchor, files[path], true)
        if path ~= comment.file and resolution.line then
          comment.anchor_history = comment.anchor_history or {}
          table.insert(comment.anchor_history, vim.deepcopy(comment.anchor))
          comment.file, comment.anchor.path = path, path
        end
        anchor.apply_resolution(comment, resolution)
      elseif comment.line then
        comment.anchor_status = "stale"
      else
        comment.file = path
      end
    end
  end
  local changed = vim.tbl_keys(affected)
  table.sort(changed)
  return { state = next_state, carried = vim.tbl_count(next_state.read_hunks), changed = changed, total = #new.hunks }
end

return M
