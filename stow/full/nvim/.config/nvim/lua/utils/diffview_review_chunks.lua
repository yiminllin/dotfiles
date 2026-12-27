-- Inventory pinned Git hunks and validate their complete, exclusive section ownership.
local M = {}
local guide_view = require("utils.diffview_review_guide")

-- Name-status and patch output use the same Git ordering, including rename pairs.
function M.parse(names, patch, base, head, keep_patches)
  local fields = vim.split(names, "\0", { plain = true, trimempty = true })
  local files, index = {}, 1
  while index <= #fields do
    local status, path, oldpath = fields[index], fields[index + 1]
    index = index + 2
    if status:match("^[RC]") then
      oldpath, path = path, fields[index]
      index = index + 1
    end
    if not path then
      return nil, "Incomplete Git file inventory"
    end
    table.insert(files, { path = path, oldpath = oldpath, status = status })
  end
  local sections = {}
  for _, line in ipairs(vim.split(patch, "\n", { plain = true })) do
    if line:match("^diff %-%-git ") then
      table.insert(sections, {})
    end
    if #sections > 0 then
      table.insert(sections[#sections], line)
    end
  end
  if #sections ~= #files then
    return nil, "Git file and patch inventories disagree"
  end
  local catalog =
    { context = { base_oid = base, head_oid = head }, hunks = {}, by_id = {}, change_starts = {}, changed_lines = {} }
  catalog.positions, catalog.rows, catalog.line_counts = {}, 0, {}
  for file_index, lines in ipairs(sections) do
    local file, hunks, current = files[file_index], {}, nil
    local attributes, submodule = {}, false
    for _, line in ipairs(lines) do
      if
        line:match("^old mode ")
        or line:match("^new mode ")
        or line:match("^new file mode ")
        or line:match("^deleted file mode ")
        or line:match("^rename ")
        or line:match("^copy ")
        or line:match("^Binary files ")
      then
        table.insert(attributes, line)
      end
      if line:match("^index .+ 160000$") then
        submodule = true
      end
      local left, left_count, right, right_count = line:match("^@@ %-(%d+)(,?%d*) %+(%d+)(,?%d*) @@")
      if left then
        current = vim.tbl_extend("force", file, {
          kind = "hunk",
          header = line,
          left_start = tonumber(left),
          left_count = tonumber(left_count:sub(2)) or 1,
          right_start = tonumber(right),
          right_count = tonumber(right_count:sub(2)) or 1,
          patch = {},
        })
        table.insert(hunks, current)
      end
      if current and line ~= "" then
        table.insert(current.patch, line)
      end
    end
    if #hunks == 0 or submodule then
      local label = submodule and "Submodule commit change" or table.concat(attributes, " · ")
      hunks = {
        vim.tbl_extend("force", file, {
          kind = "file",
          header = label ~= "" and label or "File-level change",
          patch = lines,
        }),
      }
    elseif #attributes > 0 then
      hunks[1].file_change = table.concat(attributes, " · ")
    end
    local positions = { LEFT = {}, RIGHT = {}, start = catalog.rows + 1 }
    catalog.positions[file.path] = positions
    for _, hunk in ipairs(hunks) do
      hunk.id = "h-"
        .. vim.fn
          .sha256(vim.json.encode({ base, head, file.path, file.oldpath or "", table.concat(hunk.patch, "\n") }))
          :sub(1, 24)
      if hunk.kind == "hunk" then
        local left, right = hunk.left_start, hunk.right_start
        local starts, changed = {}, { LEFT = {}, RIGHT = {} }
        local before, after = catalog.rows, catalog.rows
        for index = 2, #hunk.patch do
          local marker = hunk.patch[index]:sub(1, 1)
          -- Align each replacement block as one side-by-side run.
          if marker == " " then
            before, after = math.max(before, after), math.max(before, after)
          end
          if marker == "-" then
            starts.LEFT = starts.LEFT or left
            table.insert(changed.LEFT, left)
          elseif marker == "+" then
            starts.RIGHT = starts.RIGHT or right
            table.insert(changed.RIGHT, right)
          end
          if marker == " " or marker == "-" then
            before = before + 1
            positions.LEFT[left] = before
            if marker == "-" then catalog.line_counts[before] = 1 end
            left = left + 1
          end
          if marker == " " or marker == "+" then
            after = after + 1
            positions.RIGHT[right] = after
            if marker == "+" then catalog.line_counts[after] = (catalog.line_counts[after] or 0) + 1 end
            right = right + 1
          end
        end
        catalog.change_starts[hunk.id] = starts
        catalog.changed_lines[hunk.id] = changed
        catalog.rows = math.max(before, after)
      else
        catalog.rows = catalog.rows + 1
      end
      -- Unlike the anchor ID, the fingerprint survives commits and unrelated edits.
      hunk.fingerprint = vim.fn.sha256(vim.json.encode({ file.path, file.oldpath or "", file.status, hunk.file_change or "", hunk.patch }))
      if not keep_patches then
        hunk.patch = nil
      end
      if catalog.by_id[hunk.id] then
        return nil, "Duplicate hunk identity"
      end
      positions[#positions + 1] = { last = catalog.rows, id = hunk.id }
      catalog.by_id[hunk.id] = hunk
      table.insert(catalog.hunks, hunk)
    end
  end
  -- Count both sides of a replacement, but not context or file headers.
  local total = 0
  for row = 1, catalog.rows do
    total = total + (catalog.line_counts[row] or 0)
    catalog.line_counts[row] = total
  end
  return catalog
end

function M.inventory(root, base, head, paths, keep_patches, runner)
  local command = {
    "git",
    "--no-pager",
    "-C",
    root,
    "-c",
    "diff.suppressBlankEmpty=false",
    "-c",
    "core.quotePath=false",
    "diff",
    "--no-ext-diff",
    "--no-textconv",
    "--no-color",
    "--no-relative",
    "--find-renames",
    "--src-prefix=a/",
    "--dst-prefix=b/",
    "--output-indicator-new=+",
    "--output-indicator-old=-",
    "--output-indicator-context= ",
    "--unified=3",
  }
  local function run(flags)
    local args = vim.list_extend(vim.deepcopy(command), flags)
    vim.list_extend(args, { base, head, "--" })
    vim.list_extend(args, paths or {})
    local result = runner and runner(args, { text = false }) or vim.system(args, { text = false }):wait()
    if result.code ~= 0 then
      return nil, result.stderr
    end
    return result.stdout or ""
  end
  local names, err = run({ "--name-status", "-z" })
  if not names then
    return nil, err
  end
  local patch
  patch, err = run({ "--patch" })
  if not patch then
    return nil, err
  end
  return M.parse(names, patch, base, head, keep_patches)
end

local function is_nonempty_string(value)
  return type(value) == "string" and value ~= ""
end

local function explanation(catalog, note, member)
  local lines = {}
  for _, item in ipairs(type(note.lines) == "table" and note.lines or {}) do
    if type(item) == "table" and is_nonempty_string(item.text) then
      local id = member(item)
      local changed = id and catalog.changed_lines[id]
      if changed and changed[item.side] and vim.tbl_contains(changed[item.side], item.line) then
        lines[#lines + 1] = {
          hunk = id, side = item.side, line = item.line, text = item.text,
          label = is_nonempty_string(item.label) and vim.trim(item.label:gsub("%s+", " ")) or nil,
        }
      end
    end
  end
  return {
    title = is_nonempty_string(note.title) and vim.trim(note.title:gsub("%s+", " ")) or nil,
    motivation = is_nonempty_string(note.motivation) and note.motivation or nil,
    code = guide_view.diagram(note.code),
    example = guide_view.diagram(note.example),
    lines = lines,
  }
end

function M.plan(catalog, guide)
  local context = guide and guide.context or {}
  if context.base_oid ~= catalog.context.base_oid or context.head_oid ~= catalog.context.head_oid then
    return nil, "Section plan does not match the pinned comparison"
  end
  if type(guide.chunks) ~= "table" or (#guide.chunks == 0 and #catalog.hunks > 0) then
    return nil, "No section plan yet; generate/update the guide"
  end
  local plan = { chunks = {}, by_id = {}, owner = {} }
  for _, raw in ipairs(guide.chunks) do
    if
      type(raw) ~= "table"
      or not is_nonempty_string(raw.id)
      or not is_nonempty_string(raw.title)
      or not is_nonempty_string(raw.summary)
      or type(raw.hunks) ~= "table"
    then
      return nil, "Each section needs a stable id, title, summary, and hunk IDs"
    end
    if plan.by_id[raw.id] then
      return nil, "Duplicate section ID: " .. raw.id
    end
    for _, dependency in ipairs(type(raw.depends_on) == "table" and raw.depends_on or {}) do
      if not plan.by_id[dependency] then
        return nil, "Section dependencies must precede their consumers: " .. tostring(dependency)
      end
    end
    local title = raw.title:gsub("[\r\n]", " ")
    local chunk = {
      id = raw.id,
      title = title:match("^%s*%d+%.%s+(%S.*)$") or title,
      summary = raw.summary,
      number = #plan.chunks + 1,
      relationship = type(raw.relationship) == "string" and raw.relationship or "",
      depends_on = type(raw.depends_on) == "table" and raw.depends_on or {},
      diagram = guide_view.diagram(raw.diagram),
      checks = guide_view.diagram(raw.checks),
      depth = raw.depth,
      hunks = {},
      hunk_notes = {},
      file_summaries = {},
    }
    for path, summary in pairs(type(raw.file_summaries) == "table" and raw.file_summaries or {}) do
      if type(path) == "string" and is_nonempty_string(summary) then
        chunk.file_summaries[path] = vim.trim(summary:gsub("%s+", " "))
      end
    end
    local notes = type(raw.hunk_notes) == "table" and raw.hunk_notes or {}
    for _, id in ipairs(raw.hunks) do
      if type(id) ~= "string" or not catalog.by_id[id] then
        return nil, "Unknown hunk ID: " .. tostring(id)
      end
      if plan.owner[id] then
        return nil, "Hunk assigned more than once: " .. id
      end
      plan.owner[id] = chunk.id
      local hunk = catalog.by_id[id]
      table.insert(chunk.hunks, hunk)
      local note = notes[id]
      if type(note) == "table" then
        chunk.hunk_notes[id] = explanation(catalog, note, function() return id end)
      end
    end
    if #chunk.hunks == 0 then
      return nil, "Empty review section: " .. chunk.title
    end
    chunk.related = {}
    local grouped = {}
    for _, group in ipairs(type(raw.related) == "table" and raw.related or {}) do
      if type(group) ~= "table" or not is_nonempty_string(group.title) or type(group.hunks) ~= "table" or #group.hunks < 2 then
        return nil, "A related change needs a title and at least two hunks: " .. chunk.title
      end
      local members = {}
      for _, id in ipairs(group.hunks) do
        if type(id) ~= "string" or plan.owner[id] ~= chunk.id or grouped[id] then
          return nil, "Related changes must use distinct hunks from their section: " .. chunk.title
        end
        grouped[id], members[id] = true, true
      end
      local story = explanation(catalog, group, function(item)
        return members[item.hunk] and item.hunk or nil
      end)
      story.hunks = group.hunks
      chunk.related[#chunk.related + 1] = story
    end
    plan.by_id[chunk.id] = chunk
    table.insert(plan.chunks, chunk)
  end
  local missing = {}
  for _, hunk in ipairs(catalog.hunks) do
    if not plan.owner[hunk.id] then
      table.insert(missing, hunk.id)
    end
  end
  if #missing > 0 then
    return nil, "Unassigned changed regions: " .. table.concat(missing, ", ")
  end
  return plan
end

function M.read_count(hunks, state)
  local count = 0
  for _, hunk in ipairs(hunks) do
    if (state.read_hunks or {})[hunk.id] then
      count = count + 1
    end
  end
  return count, #hunks
end

function M.source(hunk, side)
  side = side or ((hunk.right_count == 0 or hunk.status:sub(1, 1) == "D") and "LEFT" or "RIGHT")
  local first = side == "LEFT" and hunk.left_start or hunk.right_start
  local count = side == "LEFT" and hunk.left_count or hunk.right_count
  return {
    path = side == "LEFT" and (hunk.oldpath or hunk.path) or hunk.path,
    side = side,
    line = hunk.kind == "hunk" and count > 0 and first or nil,
  }
end

function M.jump_source(hunk, catalog)
  local starts = catalog.change_starts[hunk.id]
  if not starts then
    return M.source(hunk)
  end
  local side = starts.RIGHT and "RIGHT" or "LEFT"
  local target = M.source(hunk, side)
  target.line = starts[side] or target.line
  return target
end

function M.deletion_line(hunk, catalog, line_count)
  local starts = catalog.change_starts[hunk.id]
  local offset = starts and starts.LEFT and starts.LEFT - hunk.left_start or 0
  return math.min(line_count, math.max(1, (hunk.right_start or 1) + offset))
end

local function comment_matches(hunk, comment)
  local file = comment.file or comment.path
  local side = comment.side == "LEFT" and "LEFT" or "RIGHT"
  local file_level = not tonumber(comment.line)
    or require("utils.diffview_review_format").is_file_level_comment(comment)
  if file_level then
    return file ~= nil and (file == hunk.path or file == hunk.oldpath)
  end
  local target = M.source(hunk, side)
  if file ~= target.path then
    return false
  end
  if hunk.kind == "file" then
    return true
  end
  local first = side == "LEFT" and hunk.left_start or hunk.right_start
  local count = side == "LEFT" and hunk.left_count or hunk.right_count
  local start_line = tonumber(comment.start_line) or tonumber(comment.line)
  local end_line = tonumber(comment.end_line) or tonumber(comment.line)
  return count > 0 and math.min(start_line, end_line) < first + count and math.max(start_line, end_line) >= first
end

local function section_matches(section, comment)
  for _, hunk in ipairs(section.hunks) do
    if comment_matches(hunk, comment) then
      return true
    end
  end
  return false
end

function M.comment_hunks(plan, comment)
  local matches = {}
  for _, section in ipairs(plan.chunks) do
    for index, hunk in ipairs(section.hunks) do
      if comment_matches(hunk, comment) then
        table.insert(matches, { section = section, hunk = hunk, index = index })
      end
    end
  end
  return matches
end

function M.hunk_symbol(hunk)
  local context = hunk.header:match("^@@ .- @@%s+(%S.*)$")
  if not context then return end
  return context:match("^class%s+([%w_]+)")
    or context:match("^def%s+([%w_]+)")
    or context:match("^async%s+def%s+([%w_]+)")
    or context:match("^impl%s+([%w_:]+)")
    or context:match("%f[%w]fn%s+([%w_]+)")
    or context:match("^([%w_]+)%s*[:=]")
end

-- Keep actual snapshot line numbers: fold the complement, never manufacture commits or excerpt buffers.
function M.hidden_ranges(hunks, path, side, count)
  local visible = {}
  for _, hunk in ipairs(hunks) do
    if hunk.path == path then
      if hunk.kind == "file" then
        return {}
      end
      local first = side == "LEFT" and hunk.left_start or hunk.right_start
      local size = side == "LEFT" and hunk.left_count or hunk.right_count
      if size == 0 then
        first, size = math.max(1, first), 1
      end
      if first < 1 or first + size - 1 > count then
        return nil, "Hunk range exceeds the loaded revision buffer"
      end
      table.insert(visible, { first, first + size - 1 })
    end
  end
  table.sort(visible, function(a, b)
    return a[1] < b[1]
  end)
  local hidden, first = {}, 1
  for _, range in ipairs(visible) do
    if range[1] > first then
      table.insert(hidden, { first, range[1] - 1 })
    end
    first = math.max(first, range[2] + 1)
  end
  if first <= count then
    table.insert(hidden, { first, count })
  end
  return hidden
end

return M
