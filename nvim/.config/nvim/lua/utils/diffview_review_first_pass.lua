local M = {}
local chunks = require("utils.diffview_review_chunks")
local sync_file
local format = require("utils.diffview_review_format")
local threads = require("utils.diffview_review_threads")
local ns = vim.api.nvim_create_namespace("DiffviewReviewFirstPass")
local signs = vim.api.nvim_create_namespace("DiffviewReviewFirstPassComments")
local hunk_signs = vim.api.nvim_create_namespace("DiffviewReviewFirstPassHunks")
local syntax = vim.api.nvim_create_namespace("DiffviewReviewFirstPassSyntax")
local landing = vim.api.nvim_create_namespace("DiffviewReviewFileLanding")
local after_labels = vim.api.nvim_create_namespace("DiffviewReviewAfterLabels")
local status_highlight = {
  A = "DiagnosticOk", D = "DiagnosticError", M = "DiagnosticWarn", R = "DiagnosticInfo", C = "DiagnosticInfo",
}

local function git(root, ...)
  local result = vim.system({ "git", "-C", root, ... }):wait()
  return result.code == 0 and result.stdout or nil, vim.trim(result.stderr or "")
end

local function collect_stats(item, line)
  local added, removed = line:match("^([%d-]+)\t([%d-]+)\t")
  if added then
    item.files = item.files + 1
    item.added = item.added + (tonumber(added) or 0)
    item.removed = item.removed + (tonumber(removed) or 0)
  end
end

function M.commits(ctx)
  local paths = ctx.view.path_args or {}
  local range = {
    key = "range",
    id = ctx.head_oid,
    base = ctx.base_oid,
    label = "All changes",
    files = 0,
    added = 0,
    removed = 0,
  }
  local stats, err = git(
    ctx.root,
    "diff",
    "--no-ext-diff",
    "--no-textconv",
    "--find-renames",
    "--numstat",
    ctx.base_oid,
    ctx.head_oid,
    "--",
    unpack(paths)
  )
  if not stats then
    return nil, err
  end
  for line in stats:gmatch("[^\n]+") do
    collect_stats(range, line)
  end
  local output
  output, err = git(
    ctx.root,
    "log",
    "--topo-order",
    "--reverse",
    "--full-history",
    "--diff-merges=first-parent",
    "--no-ext-diff",
    "--no-textconv",
    "--find-renames",
    "--numstat",
    "--format=@@%H%x09%P%x09%s",
    ctx.base_oid .. ".." .. ctx.head_oid,
    "--",
    unpack(paths)
  )
  if not output then
    return nil, err
  end
  local commits, commit = { range }, nil
  for line in output:gmatch("[^\n]+") do
    local head, parents, label = line:match("^@@(%x+)\t([^\t]*)\t(.*)$")
    if head then
      local base = parents:match("^%x+")
      commit = base and { key = head, id = head, base = base, label = label, files = 0, added = 0, removed = 0 }
      if commit then
        commits[#commits + 1] = commit
      end
    elseif commit then
      collect_stats(commit, line)
    end
  end
  return vim.tbl_filter(function(item)
    return item.key == "range" or item.files > 0
  end, commits)
end

local symbol_types = {
  function_item = true,
  function_definition = true,
  function_declaration = true,
  local_function = true,
  method_declaration = true,
  method_definition = true,
  class_definition = true,
  class_declaration = true,
  struct_item = true,
  enum_item = true,
  trait_item = true,
  type_item = true,
  type_alias_declaration = true,
  interface_declaration = true,
}

local function parse_blob(root, rev, path)
  local ft = vim.filetype.match({ filename = path })
  local lang = ft and vim.treesitter.language.get_lang(ft)
  if not lang or not pcall(vim.treesitter.language.add, lang) then
    return
  end
  local source = git(root, "show", rev .. ":" .. path)
  if not source then
    return
  end
  local ok, tree = pcall(function()
    return vim.treesitter.get_string_parser(source, lang):parse()[1]
  end)
  if ok and tree then
    return source, tree:root(), lang
  end
end

local function symbol_ranges(root, rev, path)
  local source, node = parse_blob(root, rev, path)
  if not source then
    return {}
  end
  local ok, ranges = pcall(function()
    local result = {}
    local function walk(node, parent)
      if node:type() == "impl_item" then
        local kind, trait = node:field("type")[1], node:field("trait")[1]
        if kind then
          local name = vim.treesitter.get_node_text(kind, source)
          parent = trait and (name .. " as " .. vim.treesitter.get_node_text(trait, source)) or name
        end
      elseif symbol_types[node:type()] then
        local name = node:field("name")[1]
        if name then
          local text = vim.treesitter.get_node_text(name, source)
          parent = parent and parent .. "::" .. text or text
          local first, _, last, col = node:range()
          result[#result + 1] = { label = parent, first = first + 1, last = last + (col > 0 and 1 or 0) }
        end
      end
      for child in node:iter_children() do
        if child:named() then
          walk(child, parent)
        end
      end
    end
    walk(node)
    return result
  end)
  return ok and ranges or {}
end

local function highlight(buf, patch, side, prefix)
  local files = {}
  for i, item in ipairs(patch.sides[side]) do
    if item.path then
      local row = item.line - 1
      local file = files[item.path]
      if not file then
        file = { first = row, last = row, rows = {} }
        files[item.path] = file
      end
      file.last = row
      file.rows[row] = { display = i - 1, bytes = #item.text - 1 }
    end
  end
  local revision = side == "LEFT" and patch.commit.base or patch.commit.id
  for path, file in pairs(files) do
    local source, node, lang = parse_blob(patch.root, revision, path)
    if source then
      -- Highlights are optional if a parser or its installed queries do not match.
      pcall(function()
        local query = vim.treesitter.query.get(lang, "highlights")
        if not query then
          return
        end
        for id, capture, metadata in query:iter_captures(node, source, file.first, file.last + 1) do
          local name = query.captures[id]
          if name:sub(1, 1) ~= "_" then
            local range = vim.treesitter.get_range(capture, source, metadata[id])
            for row = math.max(file.first, range[1]), math.min(file.last, range[4]) do
              local item = file.rows[row]
              if item then
                local first = row == range[1] and range[2] or 0
                local last = row == range[4] and math.min(range[5], item.bytes) or item.bytes
                if last > first then
                  vim.api.nvim_buf_set_extmark(buf, syntax, item.display, prefix + first, {
                    end_col = prefix + last,
                    hl_group = "@" .. name .. "." .. lang,
                    priority = tonumber(metadata[id] and metadata[id].priority or metadata.priority) or 100,
                    hl_mode = "combine",
                  })
                end
              end
            end
          end
        end
      end)
    end
  end
end

local function file_tree(hunks)
  local root, by_path, ordered = { children = {} }, {}, {}
  for _, hunk in ipairs(hunks) do
    local file = by_path[hunk.path]
    if not file then
      local node = root
      local names = vim.split(hunk.path, "/", { plain = true })
      for i, name in ipairs(names) do
        local directory = i < #names
        local key = directory and (name .. "/") or name
        local child = node.children[key]
        if not child then
          child = { name = name, parent = node }
          if directory then
            child.children = {}
          end
          node.children[key] = child
        end
        node = child
      end
      file = node
      file.path, file.status, file.hunks = hunk.path, hunk.status:sub(1, 1), {}
      by_path[hunk.path] = file
    end
    table.insert(file.hunks, hunk)
  end
  local function order(dir, prefix)
    dir.children = vim.tbl_values(dir.children)
    table.sort(dir.children, function(a, b)
      if (a.children ~= nil) ~= (b.children ~= nil) then
        return a.children ~= nil
      end
      local left, right = a.name:lower(), b.name:lower()
      return left == right and a.name < b.name or left < right
    end)
    for _, child in ipairs(dir.children) do
      if child.children then
        while true do
          local key, only = next(child.children)
          if not only or not only.children or next(child.children, key) then break end
          child.name = child.name .. "/" .. only.name
          child.children = only.children
        end
        for _, entry in pairs(child.children) do entry.parent = child end
        child.path = prefix .. child.name .. "/"
        order(child, child.path)
      else
        vim.list_extend(ordered, child.hunks)
        child.hunks = nil
      end
    end
  end
  order(root, "")
  return root, by_path, ordered
end

function M.build(ctx, commit)
  local catalog, err = chunks.inventory(ctx.root, commit.base, commit.id, ctx.view.path_args, true)
  if not catalog then
    return nil, err
  end
  local tree, by_path, ordered = file_tree(catalog.hunks)
  local patch = {
    root = ctx.root,
    commit = commit,
    sides = { LEFT = {}, RIGHT = {} },
    files = {},
    hunk_rows = {},
    hunk_landing = {},
    tree = tree,
    by_path = by_path,
  }
  local total_files = vim.tbl_count(by_path)
  local function row(label, left, right, kind)
    for side, item in pairs({ LEFT = left or false, RIGHT = right or false }) do
      local opposite = side == "LEFT" and right or left
      patch.sides[side][#patch.sides[side] + 1] = item
        or { text = label or "", kind = kind, hunk = opposite and opposite.hunk }
    end
  end
  local file, ranges, symbols
  for _, hunk in ipairs(ordered) do
    if not file or file.path ~= hunk.path then
      file = by_path[hunk.path]
      file.oldpath = hunk.oldpath
      file.label = hunk.oldpath and (hunk.oldpath .. " → " .. hunk.path) or hunk.path
      file.added, file.removed, file.symbols, file.hunks = 0, 0, {}, {}
      patch.files[#patch.files + 1] = file
      if #patch.files > 1 then
        row("", nil, nil, "file_divider")
      end
      file.row, file.index = #patch.sides.LEFT + 1, #patch.files
      local directory = vim.fs.dirname(file.path)
      local title = hunk.oldpath and (file.name .. " ← " .. hunk.oldpath) or file.name
      if directory and directory ~= "." then
        title = title .. "  ·  " .. directory .. "/"
      end
      local prefix = (" ▰ %d/%d  "):format(file.index, total_files)
      row(nil, {
        text = prefix .. file.status .. "  │  " .. title .. " ",
        kind = "file",
        status_col = #prefix,
        status = file.status,
      }, nil, "file")
      ranges, symbols = {}, {}
    end
    table.insert(file.hunks, hunk.id)
    row(hunk.header, nil, nil, "header")
    local header = #patch.sides.LEFT
    for _, rows in pairs(patch.sides) do
      rows[header].hunk = hunk.id
    end
    patch.hunk_landing[hunk.id] = header
    if hunk.kind == "hunk" then
      local first_change
      local oldpath = hunk.oldpath or hunk.path
      local line = { LEFT = hunk.left_start, RIGHT = hunk.right_start }
      local pending = { LEFT = {}, RIGHT = {} }
      local function flush()
        local count = math.max(#pending.LEFT, #pending.RIGHT)
        if count > 0 and not first_change then
          first_change = #patch.sides.LEFT + 1
        end
        for i = 1, count do
          row(nil, pending.LEFT[i], pending.RIGHT[i])
          for _, side in ipairs({ "LEFT", "RIGHT" }) do
            local item = pending[side][i]
            if item then
              local count = side == "LEFT" and "removed" or "added"
              file[count] = file[count] + 1
              if not ranges[side] then
                ranges[side] = side == "LEFT" and symbol_ranges(ctx.root, commit.base, oldpath)
                  or symbol_ranges(ctx.root, commit.id, hunk.path)
              end
              local label = "Unattributed"
              for j = #ranges[side], 1, -1 do
                local range = ranges[side][j]
                if item.line >= range.first and item.line <= range.last then
                  label = range.label
                  break
                end
              end
              if not symbols[label] then
                symbols[label] = { label = label, row = #patch.sides[side], side = side, added = 0, removed = 0 }
                file.symbols[#file.symbols + 1] = symbols[label]
              end
              symbols[label][count] = symbols[label][count] + 1
            end
          end
        end
        pending = { LEFT = {}, RIGHT = {} }
      end
      local function source(side, text, kind)
        local item = {
          text = text,
          line = line[side],
          path = side == "LEFT" and oldpath or hunk.path,
          hunk = hunk.id,
          kind = kind,
        }
        line[side] = line[side] + 1
        return item
      end
      for i = 2, #hunk.patch do
        local text = hunk.patch[i]
        local marker = text:sub(1, 1)
        if marker == " " then
          flush()
          row(nil, source("LEFT", text), source("RIGHT", text))
        elseif marker == "-" or marker == "+" then
          local side = marker == "-" and "LEFT" or "RIGHT"
          table.insert(pending[side], source(side, text, marker))
        end
      end
      flush()
      if first_change then
        patch.hunk_rows[#patch.hunk_rows + 1] = first_change
        patch.hunk_landing[hunk.id] = first_change
      end
    end
  end
  if #patch.files == 0 then
    row("No changes")
  end
  return patch
end

function M.locate(patch, target)
  if target.file_level then
    local file = patch.by_path[target.file] or vim.iter(patch.files):find(function(item)
      return item.oldpath == target.file
    end)
    return file and file.row
  end
  local side = target.side or "RIGHT"
  local file = patch.by_path[target.file]
  local path = side == "LEFT" and file and file.oldpath or target.file
  for row, item in ipairs(patch.sides[side] or {}) do
    if item.path == path and item.line == target.line then
      return row
    end
  end
end

local function update_hunk_group(workspace, row)
  local patch = workspace.patch
  local hunk = patch.sides.LEFT[row].hunk or patch.sides.RIGHT[row].hunk
  local group = workspace.hunk_groups and workspace.hunk_groups[hunk] or hunk
  if workspace.active_group == group then return end
  for side, win in pairs(workspace.wins) do
    if workspace.rails[side] and vim.api.nvim_win_is_valid(win) then
      local buf = vim.api.nvim_win_get_buf(win)
      format.color_hunk_group(buf, hunk_signs, workspace.rails[side], workspace.active_group, group)
    end
  end
  workspace.active_group = group
end

function M.mark(workspace, comments, read_hunks)
  local commit = workspace.patch.commit
  workspace.read_hunks = read_hunks
  local matching = vim.tbl_filter(function(comment)
    if commit.key == "range" and not comment.commit then
      return not (comment.resolved or comment.local_resolved or comment.sync_status == "github-resolved-hidden"
        or comment.anchor_status == "stale" or comment.anchor_status == "ambiguous")
        and (not comment.github_head_oid or comment.github_head_oid == commit.id)
    end
    return comment.commit == commit.id and comment.parent == commit.base
      and (comment.comparison == true) == (commit.key == "range")
  end, comments)
  local semantic = workspace.view.review_chunks
  local plan = commit.key == "range" and semantic and semantic.plan
  local groups = plan and plan.hunk_group
  local last = workspace.last_marks
  if last and groups == workspace.hunk_groups
    and vim.deep_equal(last.comments, matching)
    and vim.deep_equal(last.read_hunks, read_hunks)
  then
    return
  end
  workspace.last_marks = vim.deepcopy({ comments = matching, read_hunks = read_hunks })
  workspace.notes_by_id, workspace.note_anchors, workspace.file_notes = {}, {}, {}
  workspace.hunk_groups = groups
  workspace.rails, workspace.active_group = {}, nil
  for _, comment in ipairs(matching) do
    if comment.file_level then
      local file = workspace.patch.by_path[comment.file] or vim.iter(workspace.patch.files):find(function(item)
        return item.oldpath == comment.file
      end)
      if file then workspace.file_notes[file.path] = threads.identity(comment) end
    end
  end
  for side, win in pairs(workspace.wins) do
    if vim.api.nvim_win_is_valid(win) then
      local buf = vim.api.nvim_win_get_buf(win)
      vim.api.nvim_buf_clear_namespace(buf, signs, 0, -1)
      vim.api.nvim_buf_clear_namespace(buf, hunk_signs, 0, -1)
      local rails, hunk_rows = {}, {}
      workspace.rails[side] = rails
      for row, item in ipairs(workspace.patch.sides[side]) do
        if item.kind == "+" or item.kind == "-" then
          local viewed = commit.key == "range" and read_hunks and read_hunks[item.hunk]
          local text, hl = format.hunk_sign(viewed)
          local opts = { sign_text = text, sign_hl_group = hl, priority = 60 }
          opts.id = vim.api.nvim_buf_set_extmark(buf, hunk_signs, row - 1, 0, opts)
          hunk_rows[#hunk_rows + 1] = row
          local group = workspace.hunk_groups and workspace.hunk_groups[item.hunk] or item.hunk
          rails[group] = rails[group] or {}
          table.insert(rails[group], { row = row - 1, opts = opts })
        end
      end
      local note_rows, previews, anchors, signed = vim.empty_dict(), {}, {}, {}
      for _, comment in ipairs(matching) do
        if comment.file_level or (comment.side or "RIGHT") == side then
          local row = M.locate(workspace.patch, comment)
          if row then
            local last = M.locate(workspace.patch, { side = side, file = comment.file, line = comment.end_line }) or row
            local preview = format.thread_preview(comment)
            local icon = comment.file_level and "▤" or preview.icon
            local id = threads.identity(comment)
            workspace.notes_by_id[id] = comment
            anchors[#anchors + 1] = { row = row, last = last, side = side, id = id, file_level = comment.file_level }
            local show_sign = format.thread_state(comment) ~= "Done"
            for i = row, last do
              local key = tostring(i)
              if not previews[key] then note_rows[key], previews[key] = id, preview end
              if show_sign and not signed[key] then
                note_rows[key], previews[key], signed[key] = id, preview, true
                vim.api.nvim_buf_set_extmark(buf, signs, i - 1, 0, {
                  sign_text = format.comment_sign(i, row, last, icon),
                  sign_hl_group = preview.hl == "DiffviewReviewCommentSign" and "DiffviewReviewPatchNote" or preview.hl,
                  priority = 100,
                })
              end
            end
          end
        end
      end
      for _, row in ipairs(hunk_rows) do
        if not signed[tostring(row)] then
          format.pad_comment_lane(buf, hunk_signs, row - 1)
        end
      end
      vim.b[buf].review_note_rows = note_rows
      vim.b[buf].diffview_review_previews = next(previews) and previews or nil
      for _, anchor in ipairs(anchors) do
        table.insert(workspace.note_anchors, anchor)
      end
    end
  end
  table.sort(workspace.note_anchors, function(a, b)
    if a.row ~= b.row then return a.row < b.row end
    if a.side ~= b.side then return a.side < b.side end
    return a.id < b.id
  end)
  if commit.key == "range" and workspace.active_file then
    sync_file(workspace, workspace.active_file.row, true)
  end
  local win = workspace.wins[workspace.side or "RIGHT"]
  if vim.api.nvim_win_is_valid(win) then
    update_hunk_group(workspace, vim.api.nvim_win_get_cursor(win)[1])
  end
end

function M.close(workspace)
  if workspace and vim.api.nvim_tabpage_is_valid(workspace.tab) then
    local was_current = vim.api.nvim_get_current_tabpage() == workspace.tab
    if workspace.before_close then workspace.before_close() end
    vim.cmd("tabclose " .. vim.api.nvim_tabpage_get_number(workspace.tab))
    if was_current and vim.api.nvim_tabpage_is_valid(workspace.owner) then
      vim.api.nvim_set_current_tabpage(workspace.owner)
    end
  end
end

local function quit(workspace)
  local owner = workspace.owner
  if vim.api.nvim_tabpage_is_valid(owner) then
    local layout = workspace.view.cur_layout
    local main = layout and layout:get_main_win()
    local win = main and main.id
    if win and vim.api.nvim_win_is_valid(win) and vim.api.nvim_win_get_tabpage(win) == owner then
      -- Pick the code window before returning, so the dock cannot enter terminal mode.
      vim.api.nvim_tabpage_set_win(owner, win)
    end
  end
  M.close(workspace)
  local view = workspace.view
  if vim.api.nvim_get_current_tabpage() == owner and view.review_scope and view.review_scope.enabled
    and view.files:len() == 0 then
    vim.notify("No files in Phoenix scope. Use <leader>gdf to show all changed files.")
  end
end

local function active_file(workspace, row)
  for i = #workspace.patch.files, 1, -1 do
    local file = workspace.patch.files[i]
    if file.row <= row then
      return file
    end
  end
end


local function code_winbar(win, side, file, total, overview)
  local text
  if side == "LEFT" then
    local name = file and ("  " .. file.name:gsub("%%", "%%%%")) or ""
    local prefix = "%#DiffviewReviewExplorerActive# ‹ Before"
    if overview then
      text = prefix .. " %*  " .. overview .. "%<" .. name
    else
      text = prefix .. name .. " %*"
    end
  elseif file then
    local cells = 24
    local filled = math.max(1, math.floor(cells * file.index / total))
    text = "%#DiffviewReviewExplorerActive# › After %*  %<%#DiffviewReviewPatchProgress#"
      .. string.rep("█", filled)
      .. "%#DiffviewReviewStatusMuted#"
      .. string.rep("░", cells - filled)
      .. ("  %d/%d "):format(file.index, total)
  else
    text = "%#DiffviewReviewExplorerActive# › After %*"
  end
  format.set_code_winbar(win, side, text)
end

sync_file = function(workspace, row, force)
  local file = active_file(workspace, row)
  if force or file ~= workspace.active_file then
    workspace.active_file = file
    local overview
    if workspace.patch.commit.key == "range" then
      local semantic = workspace.view.review_chunks
      local width = vim.api.nvim_win_get_width(workspace.wins.LEFT)
      local cells = width >= 62 and 5 or (width >= 43 and 3 or 0)
      if semantic and semantic.catalog and cells > 0 then
        local state = { read_hunks = workspace.read_hunks or {} }
        local done, total = chunks.read_count(semantic.catalog.hunks, state)
        overview = "Hunks " .. chunks.progress_bar(done, total, cells, nil, 0, true)
        if semantic.plan then
          local complete, sections = chunks.section_count(semantic.plan, state)
          overview = (width >= 55 and "Sections " or "Sec ")
            .. chunks.progress_bar(complete, sections, cells, nil, 0, true) .. " · " .. overview
        end
      end
    end
    for side, win in pairs(workspace.wins) do
      if vim.api.nvim_win_is_valid(win) then
        code_winbar(win, side, file, #workspace.patch.files, overview)
      end
    end
  end
end

local function next_item(items, direction, compare)
  if #items == 0 then return end
  local start = direction > 0 and 1 or #items
  for step = 0, #items - 1 do
    local index = start + direction * step
    if direction * compare(items[index]) > 0 then
      start = index
      break
    end
  end
  return items[(start - 1 + direction * (vim.v.count1 - 1)) % #items + 1]
end

local function focus(workspace, side, row, keep_focus)
  if workspace.view.review_after_only then
    side = "RIGHT"
  end
  workspace.side = side
  if not keep_focus then vim.api.nvim_set_current_win(workspace.wins[side]) end
  for _, win in pairs(workspace.wins) do
    if vim.api.nvim_win_is_valid(win) then
      vim.api.nvim_win_set_cursor(win, { row, 0 })
      if not keep_focus then
        vim.api.nvim_win_call(win, function()
          vim.cmd("normal! zz")
        end)
      end
    end
  end
  vim.api.nvim_win_call(workspace.wins[side], vim.cmd.syncbind)
  sync_file(workspace, row)
  update_hunk_group(workspace, row)
end


local function balance_code_panes(workspace)
  local left, right = workspace.wins.LEFT, workspace.wins.RIGHT
  if vim.api.nvim_win_is_valid(left) and vim.api.nvim_win_is_valid(right) then
    local tui = require("utils.diffview_review_tui")
    local enabled = workspace.view.review_after_only == true
    tui.after_only(left, right, enabled)
    if enabled then
      workspace.side = "RIGHT"
    end
    if workspace.after_labels ~= enabled then
      workspace.after_labels = enabled
      local buf = vim.api.nvim_win_get_buf(right)
      vim.api.nvim_buf_clear_namespace(buf, after_labels, 0, -1)
      if enabled then
        local function label(row, text)
          vim.api.nvim_buf_set_extmark(buf, after_labels, row - 1, 0, {
            virt_text = { { text, "DiffviewReviewStatusMuted" } },
          })
        end
        for _, file in ipairs(workspace.patch.files) do
          label(file.row, file.label)
        end
        local sides = workspace.patch.sides
        local additions = {}
        for _, item in ipairs(sides.RIGHT) do
          if item.kind == "+" then
            additions[item.hunk] = true
          end
        end
        for _, row in ipairs(workspace.patch.hunk_rows) do
          if sides.LEFT[row].kind == "-" and not additions[sides.LEFT[row].hunk] then
            label(row, "− Removed lines · show Before to inspect")
          end
        end
      end
    end
    tui.balance_horizontal(left, right)
    sync_file(workspace, vim.api.nvim_win_get_cursor(right)[1], true)
  end
end

M.balance = balance_code_panes

local function map_sections(workspace, buf)
  vim.keymap.set("n", "<C-h>", "<cmd>wincmd h<cr>", { buffer = buf, desc = "Focus pane to the left" })
  vim.keymap.set("n", "<C-l>", "<cmd>wincmd l<cr>", { buffer = buf, desc = "Focus pane to the right" })
  for key, direction in pairs({ ["]r"] = 1, ["[r"] = -1 }) do
    vim.keymap.set("n", key, function()
      local step = workspace.view.review_step_section
      if workspace.patch.commit.key == "range" and step then
        step(direction)
      else
        vim.notify("No review sections in this diff")
      end
    end, { buffer = buf, desc = "Cycle Overview and review sections" })
  end
end


M.focus = focus

function M.open(view, workspace, patch, row, side, add_comment, load_marks, github_review)
  local owner = view.tabpage
  if
    workspace
    and vim.api.nvim_tabpage_is_valid(workspace.tab)
    and workspace.patch == patch
    and vim.api.nvim_win_is_valid(workspace.wins.LEFT)
    and vim.api.nvim_win_is_valid(workspace.wins.RIGHT)
  then
    -- TabEnter refreshes a reused workspace only if the data changed.
    if vim.api.nvim_get_current_tabpage() ~= workspace.tab then
      vim.api.nvim_set_current_tabpage(workspace.tab)
    else
      M.mark(workspace, load_marks())
    end
  else
    M.close(workspace)
    vim.cmd.tabnew()
    local tab = vim.api.nvim_get_current_tabpage()
    vim.t.review_first_pass_owner = owner
    local wins = { LEFT = vim.api.nvim_get_current_win() }
    vim.cmd("rightbelow vsplit")
    wins.RIGHT = vim.api.nvim_get_current_win()
    workspace = {
      tab = tab, owner = owner, view = view, wins = wins, patch = patch,
      add_comment = add_comment,
    }
    local max_line = 1
    for _, rows in pairs(patch.sides) do
      for _, item in ipairs(rows) do
        max_line = math.max(max_line, item.line or 1)
      end
    end
    local width = #tostring(max_line)
    for _, half in ipairs({ "LEFT", "RIGHT" }) do
      local win = wins[half]
      local buf = vim.api.nvim_create_buf(false, true)
      local rows = patch.sides[half]
      vim.api.nvim_buf_set_lines(
        buf,
        0,
        -1,
        false,
        vim.tbl_map(function(item)
          return item.line and (string.format("%" .. width .. "d  ", item.line) .. item.text) or item.text
        end, rows)
      )
      vim.api.nvim_win_set_buf(win, buf)
      vim.bo[buf].bufhidden = "wipe"
      vim.bo[buf].modifiable = false
      vim.wo[win].wrap = false
      vim.wo[win].diff = false
      vim.wo[win].foldenable = false
      vim.wo[win].number = false
      vim.wo[win].relativenumber = false
      vim.wo[win].scrollbind = true
      vim.wo[win].cursorbind = true
      vim.wo[win].signcolumn = "yes:2"
      code_winbar(win, half)
      local groups = {
        ["-"] = "DiffDelete",
        ["+"] = "DiffAdd",
        file = "DiffviewReviewFileBanner",
        file_divider = "DiffviewReviewFileDivider",
        header = "Comment",
      }
      local divider = string.rep("━", vim.o.columns)
      for i, item in ipairs(rows) do
        local hl = groups[item.kind]
        if hl then
          local opts = { line_hl_group = hl }
          if item.kind == "file_divider" then
            opts.virt_text = { { divider, hl } }
            opts.virt_text_pos = "overlay"
          end
          vim.api.nvim_buf_set_extmark(buf, ns, i - 1, 0, opts)
          if item.status_col and status_highlight[item.status] then
            vim.api.nvim_buf_set_extmark(buf, ns, i - 1, item.status_col, {
              end_col = item.status_col + 1,
              hl_group = status_highlight[item.status],
              priority = 130,
            })
          end
        end
      end
      highlight(buf, patch, half, width + 3)
      vim.api.nvim_create_autocmd({ "CursorMoved", "WinEnter" }, {
        buffer = buf,
        callback = function()
          if vim.api.nvim_get_current_win() == win then
            workspace.side = half
            local row = vim.api.nvim_win_get_cursor(win)[1]
            sync_file(workspace, row)
            if workspace.rails then update_hunk_group(workspace, row) end
            vim.api.nvim_buf_clear_namespace(buf, landing, 0, -1)
            if rows[row].kind == "file" then
              vim.api.nvim_buf_set_extmark(buf, landing, row - 1, 0, {
                line_hl_group = "DiffviewReviewFileLanding",
                priority = 120,
              })
              vim.api.nvim_buf_set_extmark(buf, landing, row - 1, 0, {
                sign_text = "→",
                sign_hl_group = "DiffviewReviewPatchProgress",
                priority = 20,
              })
            end
          end
        end,
      })
      vim.api.nvim_create_autocmd("WinLeave", {
        buffer = buf,
        callback = function() vim.api.nvim_buf_clear_namespace(buf, landing, 0, -1) end,
      })
      map_sections(workspace, buf)
      for _, direction in ipairs({ 1, -1 }) do
        local prefix = direction > 0 and "]" or "["
        local tab_key = direction > 0 and "<Tab>" or "<S-Tab>"
        local function jump_hunk()
          local current = vim.api.nvim_win_get_cursor(win)[1]
          local target = next_item(patch.hunk_rows, direction, function(row) return row - current end)
          if target then focus(workspace, half, target) end
        end
        for _, key in ipairs({ tab_key, prefix .. "c" }) do
          vim.keymap.set("n", key, jump_hunk, { buffer = buf, desc = "Cycle hunks across all files" })
        end
        vim.keymap.set("n", prefix .. "t", function()
          local current = vim.api.nvim_win_get_cursor(win)[1]
          local anchors = vim.tbl_filter(function(item)
            return not item.file_level or item.side == "RIGHT"
          end, workspace.note_anchors)
          local index
          for i, item in ipairs(anchors) do
            if item.row == current and item.side == half and item.id == workspace.selected_note then
              index = i
              break
            end
          end
          local target = index and anchors[(index - 1 + direction * vim.v.count1) % #anchors + 1]
            or next_item(anchors, direction, function(item)
            local side = item.side == half and 0 or (item.side < half and -1 or 1)
            return 2 * (item.row - current) + side
          end)
          if target then
            focus(workspace, target.side, target.row)
            workspace.selected_note = target.id
            require("utils.diffview_review").open_review_tui("threads", target.id, true)
          end
        end, { buffer = buf, desc = "Cycle review comments on either side" })
      end
      for key, action in pairs({ gdf = "scope", gdv = "viewed", gdo = "after_only" }) do
        vim.keymap.set("n", "<leader>" .. key, function()
          workspace.review_action(action)
        end, { buffer = buf, desc = "Change review " .. action })
      end
      vim.keymap.set("n", "<leader>gde", "<Nop>", { buffer = buf })
      vim.keymap.set("n", "C", function()
        local row = vim.api.nvim_win_get_cursor(win)[1]
        local comments = vim
          .iter(workspace.note_anchors)
          :filter(function(item)
            return item.side == half and item.row <= row and row <= item.last
          end)
          :map(function(item)
            return workspace.notes_by_id[item.id]
          end)
          :totable()
        if #comments == 0 then
          return format.change_to_line_end()
        end
        local function open(comment)
          require("utils.diffview_review").open_review_tui("read_thread", threads.identity(comment))
        end
        if #comments == 1 then return open(comments[1]) end
        threads.pick(comments, open, nil, function()
          local item = rows[row]
          if item.line then
            add_comment(workspace, half, item, item.line)
          elseif item.kind == "file" then
            add_comment(workspace, "RIGHT", active_file(workspace, row))
          end
        end, function(comment, check)
          if check then return not format.is_guide_comment(comment) and not format.is_imported_github_comment(comment) end
          add_comment(workspace, half, { path = comment.file, line = comment.line }, comment.end_line, comment)
        end)
      end, { buffer = buf, desc = "Focus review conversation or change to end of line" })
      vim.keymap.set({ "n", "x" }, "q", function()
        quit(workspace)
      end, { buffer = buf, desc = "Return to native Diffview" })
      local function selection()
        local current = vim.api.nvim_win_get_cursor(win)[1]
        local other = vim.fn.mode() == "V" or vim.fn.mode() == "v" or vim.fn.mode() == "\22"
        other = other and vim.fn.line("v") or current
        if vim.fn.mode() ~= "n" then
          vim.cmd.normal({ args = { "\27" }, bang = true })
        end
        return math.min(current, other), math.max(current, other)
      end
      if github_review then
        vim.keymap.set({ "n", "x" }, "<leader>gds", function()
          local first, last = selection()
          local item = rows[first]
          local anchored = patch.commit.key == "range" and item.hunk and item.hunk == rows[last].hunk and rows[last].line
          if not anchored then return github_review() end
          github_review(item, half, rows[last].line)
        end, { buffer = buf, desc = "GitHub Review & Submit" })
      end
      vim.keymap.set({ "n", "x" }, "<leader>gda", function()
        local first, last = selection()
        local item = rows[first]
        if first == last and item.kind == "file" then
          add_comment(workspace, "RIGHT", active_file(workspace, first))
          return
        end
        for i = first, last do
          if not item.line or not rows[i].line or rows[i].hunk ~= item.hunk then
            vim.notify("Select source lines on one side of one hunk", vim.log.levels.WARN)
            return
          end
        end
        add_comment(workspace, half, item, rows[last].line)
      end, { buffer = buf, desc = "Add a private file or line note" })
    end
    M.mark(workspace, load_marks())
    local resize = vim.api.nvim_create_autocmd("VimResized", {
      callback = function()
        if vim.api.nvim_get_current_tabpage() == tab then
          balance_code_panes(workspace)
          if workspace.active_file then sync_file(workspace, workspace.active_file.row, true) end
        end
      end,
    })
    local refresh = vim.api.nvim_create_autocmd("TabEnter", {
      callback = function()
        if vim.api.nvim_get_current_tabpage() == tab then
          M.mark(workspace, load_marks())
        end
      end,
    })
    vim.api.nvim_create_autocmd("BufWipeout", {
      buffer = vim.api.nvim_win_get_buf(wins.RIGHT), once = true,
      callback = function()
        vim.api.nvim_del_autocmd(resize)
        vim.api.nvim_del_autocmd(refresh)
      end,
    })
  end
  focus(workspace, side or "RIGHT", row)
  return workspace
end

return M
