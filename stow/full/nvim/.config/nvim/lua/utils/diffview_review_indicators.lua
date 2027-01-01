-- Cover the idle terminal without changing its size, selection or scroll position.
local paper_icon = require("utils.paper_icons")
local M = {}
local api = vim.api
local ns = api.nvim_create_namespace("DiffviewReviewIndicators")

function M.progress(catalog, state, data)
  local progress = { sections = data.section_rail or {} }
  if catalog and #catalog.hunks > 0 then
    local done, total = require("utils.diffview_review_chunks").read_count(catalog.hunks, state)
    progress.fraction = done / total
  end
  local open, unread, done, activity = 0, 0, 0, nil
  for _, thread in ipairs(data.threads) do
    if thread.state == "Done" then
      done = done + 1
    else
      open = open + 1
    end
    if thread.unread > 0 then
      unread = unread + 1
    end
    if thread.state == "Queued" or thread.state == "Replying" then
      activity = thread.state:lower()
    end
  end
  progress.updating = data.updating
  local recent = data.recent_count or 0
  if open + done + recent > 0 or activity then
    progress.summary = { open = open, unread = unread, done = done, activity = activity, recent = recent }
  end
  for i, section in ipairs(progress.sections) do
    if section.active then
      progress.active = i
      progress.title = section.title
    end
  end
  return progress
end

local scroll = require("utils.diffview_review_first_pass")
local padding = api.nvim_create_namespace("DiffviewReviewFoldSpace")
local muted, strong = "DiffviewReviewStatusMuted", "DiffviewReviewAttention"

local function header(focused, file, width, mode, server, compact_progress)
  local color = mode == "Scrollview" and "DiffviewReviewScrollMode" or "DiffviewReviewDiffMode"
  local badge = "%#" .. color .. "#" .. (mode == "Scrollview" and " Scrollview " or "  Diffview  ")
  local group = focused and "DiffviewReviewPaneActive" or "DiffviewReviewPaneIdle"
  local progress = server.progress or {}
  if compact_progress and progress.fraction then
    local value = progress.position and ("%d/%d"):format(unpack(progress.position))
      or ("%d%%%%"):format(math.floor(progress.fraction * 100))
    local text = " " .. paper_icon("progress", "position") .. " " .. value .. " "
    badge = badge .. "%#DiffviewReviewOpenCount#" .. text
    width = width - vim.fn.strdisplaywidth(text)
  end
  if not focused and (server.refreshing or progress.updating ~= nil) then
    local updating = server.refreshing or progress.updating
    local status = updating and "%#DiffviewReviewDiffMode# " .. paper_icon("activity", "running") .. " UPDATING "
      or "%#DiffviewReviewScrollMode# " .. paper_icon("progress", "done") .. " UPDATED  "
    badge = badge .. "%#" .. group .. "# " .. status
    width = width - 13
  end
  local overflow = file and vim.fn.strdisplaywidth(file) + 14 > width
  local name = overflow and vim.fs.basename(file) or file or ""
  return badge .. "%#" .. group .. "# %=%<" .. name:gsub("%%", "%%%%") .. " "
end

-- Neovim suppresses virtual lines inside folds. Put the space on the adjacent source lines.
local function space_folds(buf, first, last)
  local count = api.nvim_buf_line_count(buf)
  local gaps = {}
  for _, mark in ipairs(api.nvim_buf_get_extmarks(buf, padding, 0, -1, { details = true })) do
    local line, above = mark[2] + 1, mark[4].virt_lines_above
    local adjacent = above and line - 1 or line + 1
    if adjacent < 1 or adjacent > count or vim.fn.foldclosed(adjacent) == -1 then
      api.nvim_buf_del_extmark(buf, padding, mark[1])
    else
      gaps[above and -line or line] = true
    end
  end
  local function gap(line, above)
    if line < 1 or line > count or gaps[above and -line or line] then
      return
    end
    api.nvim_buf_set_extmark(buf, padding, line - 1, 0, {
      virt_lines = { { { " ", "Normal" } } },
      virt_lines_above = above,
    })
  end
  local line = first
  while line <= last do
    local finish = vim.fn.foldclosedend(line)
    if finish >= 0 then
      gap(line - 1, false)
      gap(finish + 1, true)
    end
    line = math.max(line, finish) + 1
  end
end

function M.thread_badge(marker)
  local badge = marker.done and paper_icon("progress", "done")
    or paper_icon("links", "conversation") .. " " .. marker.count
  if marker.busy then badge = paper_icon("activity", "running") .. " " .. badge end
  if (marker.unread or 0) > 0 then
    local dot = paper_icon("progress", "unread")
    badge = (marker.count > 1 and dot .. marker.unread or dot) .. " " .. badge
  end
  return badge
end

local function collect(pane, side, top, height, rows, active)
  local buf = api.nvim_win_get_buf(pane)
  local patch = scroll.rows[buf]
  local cursor = active and api.nvim_win_get_cursor(pane)[1]
  local function screen(line)
    local index = vim.fn.screenpos(pane, line, 1).row - top
    if index < 0 or index >= height then
      return
    end
    rows[index] = rows[index] or {}
    return rows[index]
  end
  local first, last = vim.fn.line("w0"), vim.fn.line("w$")
  if api.nvim_buf_get_name(buf) == "diffview://null" then
    last = 0
  end
  if not patch and last > 0 then
    space_folds(buf, first, last)
  end
  local line = first
  while line <= last do
    local row = screen(line)
    local finish = vim.fn.foldclosedend(line)
    if row then
      local item = patch and patch[line]
      local count = finish >= 0 and finish - line + 1 or item and item.skipped
      if count then
        row[side] = { label = paper_icon("review", "omitted_lines"), group = strong }
        row.divider = true
        if cursor == line then
          local kind = (patch or vim.wo.foldmethod == "diff") and "unchanged" or "folded"
          row.label = ("%d %s line%s"):format(count, kind, count == 1 and "" or "s")
        end
      elseif item and item.file then
        row.file = item.file
      elseif item and item.deletion then
        row.label = paper_icon("review", "before") .. " Removed lines"
      elseif item and item.kind == "header" and item.text ~= "" then
        row.label = item.text
      elseif not patch or (item and item.line) then
        local changed = patch and (item.kind == "+" or item.kind == "-") or not patch and vim.fn.diff_hlID(line, 1) ~= 0
        local number = tostring(patch and item.line or line)
        row[side] = {
          label = changed and (side == "LEFT" and (number .. " " .. paper_icon("review", "before")) or (paper_icon("review", "after") .. " " .. number)) or number,
          group = changed and (side == "LEFT" and "Removed" or "Added") or cursor == line and muted or "NonText",
        }
      end
    end
    line = math.max(line, finish) + 1
  end
  for _, source_line in ipairs(vim.w[pane].review_deletions or {}) do
    local row = screen(source_line)
    if row then
      row.label = paper_icon("review", "before") .. " Removed lines"
    end
  end
  for _, marker in ipairs(vim.b[buf].review_indicators or {}) do
    local start, finish = screen(marker.line), screen(marker.last)
    local line, offset, edges = math.max(first, marker.line), 0, {}
    while line <= math.min(last, marker.last) do
      local row = screen(line)
      if row then
        local edge = row[side] or { label = "" }
        row[side] = edge
        offset = math.max(offset, edge.used or 0)
        edges[row] = edge
      end
      line = math.max(line, vim.fn.foldclosedend(line)) + 1
    end
    local badge = M.thread_badge(marker)
    local unread = (marker.unread or 0) > 0
    local group = marker.done and "NonText" or (unread or marker.attention) and strong or muted
    local left = side == "LEFT"
    for row, edge in pairs(edges) do
      local text = row == start and row == finish and (left and "┤" or "├")
        or row == start and (left and "╮" or "╭")
        or row == finish and (left and "╯" or "╰")
        or "│"
      if row == start then
        text = left and (text .. " " .. badge) or (badge .. " " .. text)
      end
      edge.marks = edge.marks or {}
      table.insert(edge.marks, { text = text, offset = offset, group = group })
      edge.used = offset + vim.fn.strdisplaywidth(text) + 1
    end
  end
end

local function fit(text, width, ellipsis)
  if ellipsis and vim.fn.strdisplaywidth(text) <= width then return text end
  local limit = ellipsis and width - 1 or width
  local part = vim.fn.strcharpart(text, 0, limit)
  while vim.fn.strdisplaywidth(part) > limit do
    part = vim.fn.strcharpart(part, 0, vim.fn.strchars(part) - 1)
  end
  return ellipsis and part .. paper_icon("navigation", "ellipsis") or part
end

-- Prefer a directory boundary, but split a long component by display width.
local function path_line(path, width)
  local prefix = fit(path, width)
  if prefix == path then return path end
  local part = prefix:match("^.*/") or prefix
  return part, path:sub(#part + 1)
end

local function spans(text, group)
  if group ~= "Normal" then
    return { { text, group } }
  end
  local chunks = {}
  local pos = 1
  while pos <= #text do
    local code, code_end = text:find("`[^`]+`", pos)
    local start, finish = text:find("%*%*.-%*%*", pos)
    if code and (not start or code < start) then
      start, finish = code, code_end
    end
    if not start then
      chunks[#chunks + 1] = { text:sub(pos), group }
      break
    end
    if start > pos then
      chunks[#chunks + 1] = { text:sub(pos, start - 1), group }
    end
    chunks[#chunks + 1] = { text:sub(start, finish), start == code and "Special" or strong }
    pos = finish + 1
  end
  return chunks
end

local function choices(card, put, top, height, left, right)
  local width = right - left
  card.size = math.max(1, math.min(9, #card.items, height - 3))
  local pages = math.ceil(#card.items / card.size)
  card.page = math.min(card.page, pages)
  local offset = (card.page - 1) * card.size
  local count = math.min(card.size, #card.items - offset)
  local anchor = card.guide and 1 or vim.fn.screenpos(card.win, card.line, 1).row - top
  local row = math.max(0, math.min(anchor - 1, height - count - 3))
  local function line(text, group)
    if row >= height or width < 4 then
      return
    end
    put(row, left, fit(text, width, true), group)
    row = row + 1
  end
  local title = card.editing and "Edit note" or "Open thread"
  if pages > 1 then
    title = title .. ("  %d/%d"):format(card.page, pages)
  end
  if height > count then
    line(title, strong)
  end
  for i = 1, count do
    local item = card.items[offset + i]
    local enabled = not card.editing or item.editable
    line((enabled and ("[" .. i .. "] ") or "    ") .. item.label, enabled and "Normal" or "NonText")
  end
  local toggle = card.can_edit and (card.editing and "  e open" or "  e edit") or ""
  line("Esc cancel" .. (card.new and "  n new" or "") .. toggle, muted)
  if pages > 1 then
    line("Ctrl-d/u page", muted)
  end
end

local function conversation(inline, put, top, height, left, right)
  local framed = right - left >= 14 and height >= 4
  local limit = right - left - (framed and 4 or 1)
  if limit < 4 then
    return
  end
  if framed then
    height = height - 1
  end
  local border = "DiffviewReviewCommentBorder"
  local roles = {
    agent = { paper_icon("roles", "agent"), "DiffviewReviewExplorerNote" },
    github = { paper_icon("roles", "github"), "DiffviewReviewPanelUnviewed" },
    user = { paper_icon("roles", "user"), "DiffviewFilePanelTitle" },
  }
  local lines = {}
  local function append(text, group)
    repeat
      local part = fit(text, limit)
      if #part < #text then
        part = part:match("^.+%s") or part
      end
      lines[#lines + 1] = { text = part, group = group }
      text = text:sub(#part + 1)
    until text == ""
  end
  local total = #inline.messages
  local folded = total > 3 and not inline.expanded
  local visible = folded and { 1, total - 1, total } or vim.fn.range(1, total)
  local starts, ends = {}, {}
  for _, index in ipairs(visible) do
    local message = inline.messages[index]
    if index > 1 then append("", muted) end
    if folded and index == total - 1 then
      local hidden = total - 3
      local label = hidden == 1 and "1 earlier reply" or ("%d earlier replies"):format(hidden)
      local unread = 0
      for i = 2, total - 2 do
        if inline.messages[i].unread then unread = unread + 1 end
      end
      if unread > 0 then label = label .. (" · %d unread"):format(unread) end
      append(fit(paper_icon("review", "folded_content") .. " " .. label, limit, true), muted)
      append("", muted)
    end
    if index == inline.divider and index > 1 then
      lines[#lines + 1] = {
        text = fit(inline.unread > 0 and ("%d unread"):format(inline.unread) or "New messages", limit),
        group = "DiffviewReviewPanelUnviewed",
        divider = true,
      }
    end
    starts[index] = #lines + 1
    local role = roles[message.role] or roles.user
    lines[#lines + 1] = {
      text = fit(vim.trim(role[1] .. " " .. message.author), limit),
      group = role[2],
      author = index,
    }
    local code = false
    for line in vim.gsplit(message.body, "\n", { plain = true }) do
      local fence = line:match("^%s*```")
      local group = fence and muted
        or code and "String"
        or line:match("^>") and muted
        or line:match("^#+%s") and strong
        or "Normal"
      append(line:gsub("\t", "  "), group)
      if fence then
        code = not code
      end
    end
    ends[index] = #lines
  end
  local position = inline.position
  local maximum = math.max(0, #lines - height)
  inline.page = math.max(1, math.floor(height / 2))
  if inline.jump then
    position.offset = (starts[position.message] or 1) - 1
  elseif not position.offset then
    position.offset = not folded and inline.divider and starts[inline.divider] - math.min(4, height) or 0
  end
  local offset = math.max(0, math.min(maximum, position.offset))
  position.offset = offset
  inline.at_end = offset == maximum
  local seen = {}
  for _, index in ipairs(visible) do
    local finish = ends[index]
    if not inline.jump and starts[index] <= offset + 1 then
      position.message = index
    end
    if finish > offset and finish <= offset + height and inline.messages[index].unread then
      seen[#seen + 1] = index
    end
  end
  inline.jump = nil
  if #seen > 0 then inline.seen(seen) end
  local thumb = math.max(1, math.floor(height * height / #lines))
  local track = maximum > 0 and math.floor(offset * (height - thumb) / maximum) or 0
  local anchor = inline.guide and 0 or vim.fn.screenpos(inline.win, inline.line, 1).row - top
  local first = math.max(0, math.min(anchor, height - #lines))
  for i = 1, math.min(height, #lines) do
    local row, line = first + i - 1, lines[offset + i]
    local col = framed and left + 2 or left
    if framed then
      if line.author or line.divider then
        local tail = col + vim.fn.strdisplaywidth(line.text) + 1
        put(row, left, i == 1 and "╭ " or "├ ", border)
        local number = line.author and ("%d/%d"):format(line.author, total)
        if number and total > 1 and right - tail > #number + 3 then
          put(row, tail, string.rep("─", right - tail - #number - 3), border)
          put(row, right - #number - 2, number, muted)
        else
          put(row, tail, string.rep("─", right - tail - 1), border)
        end
        put(row, right - 1, i == 1 and "╮" or "┤", border)
      else
        put(row, left, i == 1 and "╭" or "│", border)
        local active = maximum > 0 and i > track and i <= track + thumb
        put(row, right - 1, i == 1 and "╮" or active and "┃" or "│", active and muted or border)
      end
    end
    if line.text ~= "" then
      put(row, col, line.text, line.group)
    end
  end
  if framed then
    put(first + math.min(height, #lines), left, "╰" .. string.rep("─", right - left - 2) .. "╯", border)
  end
end

local function draw_guide_card(card, geometry)
  if not vim.deep_equal(geometry, card.geometry) then
    api.nvim_win_set_config(card.win, geometry)
    card.geometry = geometry
  end
  local buf, width, height = card.buf, geometry.width, geometry.height
  if api.nvim_buf_line_count(buf) ~= height then
    vim.bo[buf].modifiable = true
    api.nvim_buf_set_lines(buf, 0, -1, false, vim.split(string.rep("\n", height - 1), "\n"))
  end
  vim.bo[buf].modifiable = false
  api.nvim_buf_clear_namespace(buf, ns, 0, -1)
  local function put(row, col, text, group)
    if row >= 0 and row < height and col >= 0 and col < width and text ~= "" then
      api.nvim_buf_set_extmark(buf, ns, row, 0, { virt_text = spans(text, group), virt_text_win_col = col })
    end
  end
  local render = card.items and choices or conversation
  render(card, put, 0, height, 0, width)
end

local function draw_title(put, width, space, progress, file)
  local row = 0
  local index = ("%d/%d"):format(progress.active, #progress.sections)
  if progress.title == file or #index + 4 > space then
    put(row, math.floor((width - #index) / 2), index, "DiffviewReviewPanelUnviewed")
    return
  end
  local title = fit(progress.title, space - #index - 2, true)
  local col = math.floor((width - #index - 2 - vim.fn.strdisplaywidth(title)) / 2)
  put(row, col, index, "DiffviewReviewPanelUnviewed")
  put(row, col + #index + 2, title, strong)
end

local function draw_summary(put, row, width, space, summary)
  local parts, length = {}, 0
  local function add(text, group)
    local start = length == 0 and 0 or length + 3
    local finish = start + vim.fn.strdisplaywidth(text)
    if finish <= space then
      table.insert(parts, { text = text, group = group, offset = start })
      length = finish
    end
  end
  if (summary.recent or 0) > 0 then
    add(paper_icon("progress", "recent") .. " " .. summary.recent, "DiffviewReviewPanelUnviewed")
  end
  if summary.activity then
    add(paper_icon("roles", "agent") .. " " .. summary.activity, "DiffviewReviewPatchProgress")
  end
  if summary.unread > 0 then add(paper_icon("progress", "unread") .. " " .. summary.unread, "DiffviewReviewUnreadCount") end
  if summary.open > 0 then add(paper_icon("links", "conversation") .. " " .. summary.open, "DiffviewReviewOpenCount") end
  if summary.done > 0 then add(paper_icon("progress", "done") .. " " .. summary.done, "DiffviewReviewDoneCount") end
  local col = math.floor((width - length) / 2)
  for _, part in ipairs(parts) do
    put(row, col + part.offset, part.text, part.group)
  end
end

local function draw_progress(put, row, width, space, progress)
  local label = ""
  if progress.position then
    local current, count = unpack(progress.position)
    label = ("  %" .. #tostring(count) .. "d/%d"):format(current, count)
  end
  if space - #label < 8 then label = "" end
  local cells = math.min(32, space - #label)
  if cells < 4 then return end
  local sections = progress.sections
  local leading, trailing = false, false
  if #sections * 2 - 1 > cells and cells >= 8 then
    local count = math.floor((cells - 1) / 2)
    local start = math.max(1, math.min((progress.active or 1) - math.floor(count / 2), #sections - count + 1))
    leading, trailing = start > 1, start + count <= #sections
    sections = vim.list_slice(sections, start, start + count - 1)
  elseif #sections == 0 or #sections * 2 - 1 > cells then
    sections = { { done = progress.fraction, total = 1, weight = 1 } }
  end
  local start = math.floor((width - cells - #label) / 2)
  local col = start
  local track_row = row
  if progress.position then row = row + 1 end
  local function emit(text, group)
    if text == "" then
      return
    end
    put(row, col, text, group)
    col = col + vim.fn.strdisplaywidth(text)
  end
  local total, weight, used = 0, 0, 0
  for _, section in ipairs(sections) do
    total = total + math.max(1, section.weight)
  end
  if leading then
    emit(paper_icon("navigation", "ellipsis"), muted)
  end
  local extra = cells - (2 * #sections - 1) - (leading and 1 or 0) - (trailing and 1 or 0)
  for i, section in ipairs(sections) do
    if i > 1 then col = col + 1 end
    weight = weight + math.max(1, section.weight)
    local share = math.floor(extra * weight / total)
    local size = 1 + share - used
    used = share
    local filled = math.floor(size * section.done / math.max(1, section.total))
    if section.done > 0 then
      filled = math.max(1, filled)
    end
    local active = section.active and "DiffviewReviewPanelUnviewed"
    emit(string.rep("━", filled), active or "Added")
    emit(string.rep("─", size - filled), active or muted)
  end
  if trailing then
    emit(paper_icon("navigation", "ellipsis"), muted)
  end
  if progress.position then
    if label ~= "" then put(track_row, start + cells, label, "DiffviewReviewOpenCount") end
    local current, count = unpack(progress.position)
    local dot = start + math.floor(current * (cells - 1) / math.max(1, count) + 0.5)
    put(track_row, start, string.rep("━", dot - start), "DiffviewReviewOpenCount")
    put(track_row, dot, paper_icon("progress", "position"), "DiffviewReviewOpenCount")
    put(track_row, dot + 1, string.rep("─", start + cells - dot - 1), "DiffviewReviewCommentBorder")
  end
  return true
end

local function draw_counts(put, row, width, space, added, removed)
  local plus = paper_icon("review", "after") .. added
  local minus = paper_icon("review", "before") .. removed
  local plus_width = vim.fn.strdisplaywidth(plus)
  local length = plus_width + 2 + vim.fn.strdisplaywidth(minus)
  if length > space then return end
  local col = math.floor((width - length) / 2)
  put(row, col, plus, "Added")
  put(row, col + plus_width + 2, minus, "Removed")
end

local function draw(put, dock, panes, progress, counts, file, inline)
  local top = vim.fn.win_screenpos(dock)[1] + 1 -- below the shared header
  local width, height = api.nvim_win_get_width(dock), api.nvim_win_get_height(dock)
  if inline then
    local render = inline.items and choices or conversation
    return render(inline, put, top, height, 1, width - 1)
  end

  local rows = {}
  for pane, side in pairs(panes) do
    local active = pane == api.nvim_get_current_win()
    api.nvim_win_call(pane, function()
      collect(pane, side, top, height, rows, active)
    end)
  end
  local gutter = { LEFT = 0, RIGHT = 0 }
  for _, row in pairs(rows) do
    -- Keep the bracket straight across changes and different line-number widths.
    for side, size in pairs(gutter) do
      if row[side] then
        gutter[side] = math.max(size, vim.fn.strdisplaywidth(row[side].label))
      end
    end
  end

  local active_file = file
  for _, row in pairs(rows) do
    if row.file and row.file.path == active_file then
      file, counts = nil, nil
      break
    end
  end

  local function file_at(row)
    return rows[row] and rows[row].file
  end
  local title = progress and progress.active
  local bar = title and 1 or 0
  local progress_height = progress and progress.fraction and (progress.position and 2 or 1) or 0
  local summary = bar + progress_height
  local file_row = summary + (progress and progress.summary and 1 or 0)
  -- Reserve both gutters so scrolling past wider line numbers cannot rewrap the path.
  local path_width = math.max(8, width - 20)
  local parts, rest = {}, file
  while rest and #parts < height - file_row do
    parts[#parts + 1], rest = path_line(rest, path_width)
  end
  local pin_in_winbar = rest ~= nil
  for i = file_row, file_row + #parts - 1 do
    if rows[i] and rows[i].file then pin_in_winbar = true end
  end
  if pin_in_winbar then parts, counts = {}, nil end
  local counts_row = file_row + #parts
  local pinned = counts_row + (counts and 1 or 0)
  local spaces = {}
  for i = 0, height - 1 do
    local row = rows[i] or {}
    local margin = 1
    for _, side in ipairs({ "LEFT", "RIGHT" }) do
      local edge = row[side]
      if edge then
        local left = side == "LEFT"
        local size = vim.fn.strdisplaywidth(edge.label)
        if size > 0 then
          put(i, left and 1 or width - size - 1, edge.label, edge.group)
        end
        for _, mark in ipairs(edge.marks or {}) do
          local length = vim.fn.strdisplaywidth(mark.text)
          local distance = gutter[side] + 2 + mark.offset
          local part = parts[i - file_row + 1]
          local limit = part and (width - vim.fn.strdisplaywidth(part)) / 2 - 2 or width / 2 - (i < pinned and 4 or 3)
          if distance + length > limit then
            if distance < limit then
              put(i, left and distance or width - distance - 1, paper_icon("navigation", "ellipsis"), muted)
              size = distance
            end
            break
          end
          put(i, left and distance or width - distance - length, mark.text, mark.group)
          size = distance + length - 1
        end
        margin = math.max(margin, size + 2)
      end
    end
    spaces[i] = width - 2 * margin
  end
  -- Keep fixed labels off the inline file headers.
  local function chrome(row, col, text, group)
    if not file_at(row) then put(row, col, text, group) end
  end
  local progress_drawn = progress_height > 0 and summary <= height
    and draw_progress(put, bar, width, math.min(spaces[bar], spaces[summary - 1]), progress)
  if title then draw_title(progress_drawn and put or chrome, width, spaces[0], progress, active_file) end
  if summary < file_row and summary < height then
    draw_summary(chrome, summary, width, spaces[summary], progress.summary)
  end
  -- Reserve a separator and totals row around each relocated filename.
  if progress_drawn then
    local function free(i)
      local row = rows[i]
      return spaces[i] > 2 and not (row and (row.file or row.label or row.divider))
    end
    local start = pinned
    for i = 0, summary - 1 do
      local heading = file_at(i)
      if heading then
        rows[i].file = nil
        while start + 2 < height and not (free(start) and free(start + 1) and free(start + 2)
          and not file_at(start - 1) and not file_at(start + 3)) do
          start = start + 1
        end
        if start + 2 < height then
          rows[start + 1] = rows[start + 1] or {}
          rows[start + 1].file = heading
          start = start + 3
        elseif heading.path == active_file then
          pin_in_winbar = true
        end
      end
    end
  end
  local deferred = {}
  for i = 0, height - 1 do
    local row = rows[i] or {}
    local space = spaces[i]
    local label, bold = row.label, false
    if row.file then
      label, bold = row.file.label, row.file.path == active_file
    elseif i < pinned then
      if label and label ~= deferred[#deferred] then table.insert(deferred, label) end
      label = parts[i - file_row + 1]
      bold = i >= file_row and i < counts_row
      if i == counts_row then
        draw_counts(put, i, width, space, counts.additions, counts.deletions)
      end
    elseif not label and not row.divider and space > 2 then
      local previous = file_at(i - 1)
      if previous then
        draw_counts(put, i, width, space, previous.added, previous.removed)
      elseif file_at(i + 1) then
        label = string.rep("─", math.min(space, math.floor(width * 0.7)))
      elseif #deferred > 0 then
        label = table.remove(deferred, 1)
      end
    end
    if label and space > 2 then
      if row.divider and vim.fn.strdisplaywidth(label) > space then
        label = label:gsub(" lines?$", "")
      end
      if vim.fn.strdisplaywidth(label) > space then
        label = vim.fn.strcharpart(label, math.max(0, vim.fn.strchars(label) - space + 1))
        while vim.fn.strdisplaywidth(label) >= space do
          label = vim.fn.strcharpart(label, 1)
        end
        label = paper_icon("navigation", "ellipsis") .. label
      end
      put(
        i,
        math.floor((width - vim.fn.strdisplaywidth(label)) / 2),
        label,
        (bold or row.divider) and strong or muted
      )
    end
  end
  return pin_in_winbar, progress_drawn
end

local format = require("utils.diffview_review_format")

local preview_ns = api.nvim_create_namespace("DiffviewReviewPreview")

-- Native diff filler has no buffer line. Pair only source rows that share a screen row.
local function peer_range(source, peer, first, last)
  local top = vim.fn.screenpos(source, first, 1).row
  local bottom = vim.fn.screenpos(source, last, 1).row
  return api.nvim_win_call(peer, function()
    local start, finish
    local line, limit = vim.fn.line("w0"), vim.fn.line("w$")
    while line <= limit do
      local row = vim.fn.screenpos(peer, line, 1).row
      if row > 0 and row >= top and (bottom == 0 or row <= bottom) then
        start, finish = start or line, line
      end
      line = math.max(line, vim.fn.foldclosedend(line)) + 1
    end
    return start and { start, finish }
  end)
end

function M.preview(wins, side, first, last, scroll)
  local source = wins[side]
  last = math.min(last, api.nvim_buf_line_count(api.nvim_win_get_buf(source)))
  if first > last then return end
  api.nvim_win_call(source, function()
    api.nvim_win_set_cursor(source, { math.floor((first + last) / 2), 0 })
    vim.cmd("normal! zvzz")
    vim.cmd.syncbind()
  end)
  local marked = {}
  for half, win in pairs(wins) do
    local primary = half == side
    local range = (primary or scroll) and { first, last } or peer_range(source, win, first, last)
    if range then
      local buf = api.nvim_win_get_buf(win)
      marked[win] = { buf = buf, column = vim.wo[win].statuscolumn }
      local group = primary and "DiffviewReviewPreview" or "DiffviewReviewPreviewPeer"
      local marker = primary and "DiffviewReviewFocusBorder" or "DiffviewReviewPreviewMuted"
      api.nvim_buf_set_extmark(buf, preview_ns, range[1] - 1, 0, {
        end_row = range[2], hl_group = group, hl_eol = true, priority = 20,
      })
      if half == "LEFT" then
        for line = math.max(range[1], vim.fn.line("w0", win)), math.min(range[2], vim.fn.line("w$", win)) do
          api.nvim_buf_set_extmark(buf, preview_ns, line - 1, 0, {
            virt_text = { { "┃ ", marker } }, virt_text_pos = "eol_right_align",
          })
        end
      else
        local column = ("%%#%s# %%{v:lnum >= %d && v:lnum <= %d ? '┃' : ' '}"):format(marker, range[1], range[2])
        vim.w[win].review_preview_column = column
        vim.wo[win].statuscolumn = column
      end
    end
  end
  return function()
    for win, old in pairs(marked) do
      if api.nvim_buf_is_valid(old.buf) then api.nvim_buf_clear_namespace(old.buf, preview_ns, 0, -1) end
      if api.nvim_win_is_valid(win) and vim.w[win].review_preview_column then
        vim.w[win].review_preview_column = nil
        vim.wo[win].statuscolumn = old.column
      end
    end
  end
end

local function border(win, active)
  format.focus_border(win, active)
  local previous = vim.w[win].review_fillchars
  if active and not previous then
    vim.w[win].review_fillchars = vim.wo[win][0].fillchars
    api.nvim_win_call(win, function() vim.opt_local.fillchars:append({ vert = "┃" }) end)
  elseif not active and previous then
    vim.wo[win][0].fillchars = previous
    vim.w[win].review_fillchars = nil
  end
end

function M.attach(server, group)
  local cover, pending
  local saved, marks = {}, {}
  local tabline
  local function refresh()
    pending = false
    local dock = server.win
    local valid = dock and api.nvim_win_is_valid(dock)
    local tab = valid and api.nvim_win_get_tabpage(dock)
    if tab == api.nvim_get_current_tabpage() then
      if not tabline then
        -- Keep the terminal height stable as the dock moves between review tabs.
        tabline = vim.o.tabline
        vim.o.tabline = "%#Normal#%="
      end
    elseif tabline then
      vim.o.tabline, tabline = tabline, nil
    end
    local inline = server.inline
    local current = api.nvim_get_current_win()
    local reader = require("utils.diffview_review_inline")
    local guide_focused = current == dock or reader.over_guide(server, current)
    local source = inline and not inline.guide and inline.editor == current and inline.win or current
    local panes = {}
    local mode = tab and vim.t[tab].review_first_pass_owner and "Scrollview" or "Diffview"
    local file, stats
    if tab then
      for _, win in ipairs(api.nvim_tabpage_list_wins(tab)) do
        local bar = vim.w[win].diffview_review_code_bar
        if bar and bar.buf == api.nvim_win_get_buf(win) and not api.nvim_win_get_config(win).hide then
          panes[win] = bar.side
          if bar.side == "LEFT" then border(win, source == win or guide_focused) end
          if source == win then
            server.source = win
          end
          if bar.side == "RIGHT" or not file then
            file, stats = bar.file, bar.stats
          end
          local opts = vim.wo[win]
          if not saved[win] or saved[win].buf ~= bar.buf then
            local old = saved[win]
            if old and api.nvim_buf_is_valid(old.buf) then
              api.nvim_buf_clear_namespace(old.buf, padding, 0, -1)
            end
            saved[win] = old or { signs = opts.signcolumn, number = opts.number, gutter = opts.statuscolumn }
            saved[win].buf = bar.buf
            vim.w[win].review_indicators = true
            if scroll.rows[bar.buf] then
              scroll.labels(win)
            end
          end
          if opts.signcolumn ~= "no" then
            opts.signcolumn = "no"
          end
          if opts.number then
            opts.number = false
          end
          local column = vim.w[win].review_preview_column or "  "
          if opts.statuscolumn ~= column then
            opts.statuscolumn = column
          end
        end
      end
    end
    for win, old in pairs(saved) do
      if not panes[win] then
        if api.nvim_win_is_valid(win) then
          border(win, false)
          vim.w[win].review_indicators = nil
          vim.wo[win].signcolumn = old.signs
          vim.wo[win].number = old.number
          vim.wo[win].statuscolumn = old.gutter
          if scroll.rows[old.buf] then
            scroll.labels(win)
          end
        end
        if api.nvim_buf_is_valid(old.buf) then
          api.nvim_buf_clear_namespace(old.buf, padding, 0, -1)
        end
        saved[win] = nil
      end
    end
    local show = tab == api.nvim_get_current_tabpage() and not server.wide and not guide_focused
    if valid and server.guide_draft and api.nvim_win_is_valid(server.guide_draft) and server.guide_draft_box then
      local geometry = reader.guide_draft_geometry(dock, server.guide_draft_box)
      if geometry and not vim.deep_equal(geometry, server.guide_draft_geometry) then
        api.nvim_win_set_config(server.guide_draft, geometry)
        server.guide_draft_geometry = geometry
      end
    end
    if inline and inline.guide then
      if not valid or tab ~= api.nvim_get_current_tabpage() or not api.nvim_win_is_valid(inline.win)
        or not reader.over_guide(server, current) then
        reader.close(server)
      else
        local replying = inline.editor and api.nvim_win_is_valid(inline.editor)
        local geometry, editor = reader.guide_layout(inline, replying)
        if editor and not vim.deep_equal(editor, inline.reply_geometry) then
          api.nvim_win_set_config(inline.editor, editor)
          inline.reply_geometry = editor
        end
        draw_guide_card(inline, geometry)
      end
    elseif
      inline
      and (
        not show
        or not panes[inline.win]
        or inline.win ~= source
        or inline.buf ~= api.nvim_win_get_buf(source)
        or inline.line ~= api.nvim_win_get_cursor(source)[1]
      )
    then
      reader.close(server)
    end
    if cover and api.nvim_win_is_valid(cover) and (not show or api.nvim_win_get_tabpage(cover) ~= tab) then
      api.nvim_win_close(cover, true)
      cover = nil
    end
    if not valid then
      return
    end
    border(dock, guide_focused or panes[source] == "RIGHT")
    local function update_header(pin_in_winbar, progress_drawn)
      local location = server.inline and server.inline.location
        or ((mode ~= "Scrollview" or guide_focused or pin_in_winbar) and file or nil)
      local bar = header(guide_focused, location, api.nvim_win_get_width(dock), mode, server,
        mode == "Scrollview" and not progress_drawn)
      if vim.wo[dock].winbar ~= bar then vim.wo[dock].winbar = bar end
    end
    if not show then
      update_header()
      return
    end
    local width, height = api.nvim_win_get_width(dock), api.nvim_win_get_height(dock)
    if not cover or not api.nvim_win_is_valid(cover) then
      local buf = api.nvim_create_buf(false, true)
      vim.bo[buf].bufhidden = "wipe"
      marks = {}
      cover = api.nvim_open_win(buf, false, {
        relative = "win",
        win = dock,
        row = 0,
        col = 0,
        width = width,
        height = height,
        style = "minimal",
        border = "none",
        focusable = false,
        mouse = false,
        noautocmd = true,
        zindex = 2,
      })
      local opts = vim.wo[cover]
      opts.diff, opts.scrollbind, opts.cursorbind, opts.wrap = false, false, false, false
      opts.winhl = "Normal:Normal,NormalNC:Normal,NormalFloat:Normal,EndOfBuffer:Normal"
    elseif api.nvim_win_get_width(cover) ~= width or api.nvim_win_get_height(cover) ~= height then
      api.nvim_win_set_config(cover, { width = width, height = height })
    end
    local counts = stats and stats.additions and stats.deletions and stats
    -- Keep unchanged cells in place across cursor events and background snapshots.
    local buf = api.nvim_win_get_buf(cover)
    if api.nvim_buf_line_count(buf) ~= height then
      api.nvim_buf_clear_namespace(buf, ns, 0, -1)
      api.nvim_buf_set_lines(buf, 0, -1, false, vim.split(string.rep("\n", height - 1), "\n"))
      marks = {}
    end
    local next_marks = {}
    local function put(row, col, text, group)
      if row < 0 or row >= height or col < 0 or col >= width or text == "" then return end
      local key = row .. ":" .. col
      local old = next_marks[key] or marks[key]
      if not old or old.text ~= text or old.group ~= group then
        local id = api.nvim_buf_set_extmark(buf, ns, row, 0, {
          id = old and old.id, virt_text = spans(text, group), virt_text_win_col = col,
        })
        old = { id = id, text = text, group = group }
      end
      next_marks[key] = old
    end
    if panes[source] and not server.inline and server.follow_cursor then server.follow_cursor(source) end
    update_header(draw(put, dock, panes, server.progress, counts, file, server.inline))
    for key, old in pairs(marks) do
      if not next_marks[key] then api.nvim_buf_del_extmark(buf, ns, old.id) end
    end
    marks = next_marks
  end
  function server.refresh_indicators(immediate)
    if immediate == true then
      return refresh()
    end
    if pending then
      return
    end
    if
      not tabline
      and not cover
      and server.win
      and api.nvim_win_is_valid(server.win)
      and api.nvim_win_get_tabpage(server.win) ~= api.nvim_get_current_tabpage()
    then
      return
    end
    pending = true
    vim.schedule(function()
      if pending then refresh() end
    end)
  end
  api.nvim_create_autocmd("TabLeave", {
    group = group,
    callback = function()
      if tabline then
        vim.o.tabline, tabline = tabline, nil
      end
    end,
  })
  api.nvim_create_autocmd(
    { "CursorMoved", "WinEnter", "WinClosed", "WinScrolled", "WinResized", "TabEnter", "BufWinEnter" },
    {
      group = group,
      callback = server.refresh_indicators,
    }
  )
end

return M
