-- Local navigation and review boundaries belong to the checkout, not the shared Guide.
local M = {}
local api = vim.api

function M.load(root, label, base)
  local dir = vim.fs.joinpath(vim.fn.stdpath("state"), "td-review")
  local path = vim.fs.joinpath(dir, vim.fn.sha256(root .. "\n" .. label) .. ".json")
  local ok, saved = pcall(
    function() return vim.json.decode(vim.fn.readfile(path)[1], { luanil = { object = true } }) end
  )
  if not ok or type(saved) ~= "table" or saved.base ~= base then saved = { base = base } end
  saved.path = path
  return saved
end

function M.save(session)
  local dir = vim.fs.dirname(session.path)
  vim.fn.mkdir(dir, "p", 448)
  local tmp = session.path .. ".tmp"
  if vim.fn.writefile({ vim.json.encode(session) }, tmp) == 0 then vim.uv.fs_rename(tmp, session.path) end
end

-- Only the first main-agent edit after a visit replaces the batch. A thread never consumes a visit.
function M.advance(session, commit, head, pulse)
  local next = vim.tbl_extend("force", session, { commit = commit, head = head })
  if head ~= session.head then next.display = nil end
  if not session.head then
    next.baseline = head
  elseif head == commit then
    next.baseline = commit
  elseif session.visited and session.head ~= head and pulse and pulse.edited and pulse.at ~= session.last then
    next.baseline, next.visited = session.head, nil
  end
  if pulse then next.last = pulse.at end
  return next
end

function M.capture(view)
  local tui = require("utils.diffview_review_tui")
  local server = tui.server(view)
  local win = server and server.source or view.review_source_win
  if vim.w.diffview_review_code_bar then win = api.nvim_get_current_win() end
  if not win or not api.nvim_win_is_valid(win) then return end
  local bar = vim.w[win].diffview_review_code_bar
  if not bar or not bar.file then return end
  local pos = api.nvim_win_call(win, vim.fn.winsaveview)
  local rows = require("utils.diffview_review_first_pass").rows[api.nvim_win_get_buf(win)]
  local row = rows and rows[pos.lnum]
  local card = server and server.inline
  return {
    path = bar.file,
    side = bar.side,
    line = row and row.line or (not rows and pos.lnum or nil),
    col = pos.col,
    offset = pos.lnum - pos.topline,
    scroll = rows ~= nil,
    thread = card and card.id,
    position = card and card.position,
    selection = server and server.selection,
    dock = server and api.nvim_get_current_win() == server.win,
  }
end

function M.remember(view)
  local session = view and view.review_session
  if not session then return end
  session.location = M.capture(view) or session.location
  session.visited = true
  M.save(session)
end

-- Track the same source line through insertions and deletions above the cursor.
function M.relocate(source, delta)
  if not source or not source.line or source.side == "LEFT" then return end
  local line = source.line
  for _, hunk in ipairs(delta.hunks) do
    if (hunk.oldpath or hunk.path) == source.path then
      if hunk.oldpath then source.path = hunk.path end
      local changes = delta.changed_lines[hunk.id]
      if changes and hunk.left_start <= line then
        for _, removed in ipairs(changes.LEFT) do
          if removed < line then source.line = source.line - 1 end
        end
        for _, added in ipairs(changes.RIGHT) do
          if added <= source.line then source.line = source.line + 1 end
        end
      end
    end
  end
end

function M.restore(view, location, mode)
  local source = location or {}
  local layout = view.cur_layout
  local pane = layout and layout[source.side == "LEFT" and "a" or "b"]
  local same = view.cur_entry and view.cur_entry.path == source.path
  if pane and pane.id and api.nvim_win_is_valid(pane.id) then
    api.nvim_set_current_win(pane.id)
    if same then
      local line = math.max(1, math.min(source.line or 1, api.nvim_buf_line_count(0)))
      vim.fn.winrestview({ lnum = line, col = source.col, topline = math.max(1, line - source.offset) })
    end
  end
  if not mode and not source.scroll then return end
  local review = require("utils.diffview_review")
  if location and view.cur_entry then mode = source.scroll and "scrollview" or "guide" end
  review.open_review_tui(mode, nil, same or mode == "guide")
  if same and vim.t.review_first_pass_owner then
    vim.fn.winrestview({ topline = math.max(1, vim.fn.line(".") - source.offset) })
  end
  if location then require("utils.diffview_review_tui").restore(view, location) end
end

return M
