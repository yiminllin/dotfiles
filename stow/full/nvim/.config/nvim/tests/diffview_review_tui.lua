local api = vim.api
vim.opt.runtimepath:append(vim.fn.getcwd() .. "/stow/full/nvim/.config/nvim")
vim.opt.runtimepath:append(vim.env.DIFFVIEW_PLUGIN or (vim.fn.stdpath("data") .. "/site/pack/core/opt/diffview.nvim"))
local root = vim.fn.tempname()
vim.fn.mkdir(root, "p")
local function git(...)
  local result = vim.system({ "git", "-C", root, ... }, { text = true }):wait()
  assert(result.code == 0, result.stderr)
  return vim.trim(result.stdout)
end
local function commit(label)
  git("add", ".")
  git(
    "-c",
    "user.name=Fixture",
    "-c",
    "user.email=fixture@example.invalid",
    "-c",
    "commit.gpgsign=false",
    "-c",
    "core.hooksPath=/dev/null",
    "commit",
    "-qm",
    label
  )
  return git("rev-parse", "HEAD")
end
local function source(path, label)
  local lines = { "local function work()", "  return '" .. label .. "'", "end" }
  for _ = 1, 12 do
    lines[#lines + 1] = "local keep = 1"
  end
  vim.fn.writefile(lines, root .. "/" .. path)
end

git("init", "-q")
vim.fn.writefile({ "* @example/other-team" }, root .. "/CODEOWNERS")
source("a.lua", "base")
source("old.lua", "base")
local base = commit("base")
source("a.lua", "one")
git("mv", "old.lua", "new.lua")
source("new.lua", "rename")
local one = commit("first")
source("a.lua", "two")
local two = commit("second")

vim.cmd.cd(root)
vim.cmd.runtime("plugin/diffview.lua")
local review = require("utils.diffview_review")
local chunks = require("utils.diffview_review_chunks")
local bridge = require("utils.diffview_review_tui")
local lib = require("diffview.lib")
require("diffview").setup({ use_icons = false, keymaps = review.diffview_keymaps() })
review.setup()

local servers, route = {}, nil
bridge.reopen = function(tab, selected)
  assert(servers[tab])
  route = selected
  return true
end
bridge.open = function(tab, handler, dispose, selected)
  if not servers[tab] then
    local server = assert(bridge.listen(handler))
    server.dispose = dispose
    servers[tab] = server
  end
  return bridge.reopen(tab, selected)
end
local function open(left, right, label, one_section, assistant_name, context_kind)
  local dir = vim.fn.tempname()
  vim.fn.mkdir(dir, "p")
  local path = dir .. "/guide.json"
  local catalog = assert(chunks.inventory(root, left, right))
  local primary = catalog.hunks[1].id
  local sections = {
    {
      id = "behavior",
      title = "Behavior",
      summary = "**Why:** Update the fixture value.",
      relationship = "**What:** Return the new value.",
      diagram = { "=== Behavior ===" },
      hunks = { primary },
      checks = { "- **Preserve** the source anchor" },
      hunk_notes = {
        [primary] = {
          title = "Return the new\n fixture value",
          motivation = "Return the updated fixture value.",
          code = { "- return 'base'", "+ return 'two'" },
          example = { "work() -> 'two'" },
          lines = {
            { side = "RIGHT", line = 2, text = "Callers see the new value." },
            { side = "RIGHT", line = 3, text = "Do not show this unchanged line." },
          },
        },
      },
    },
  }
  if one_section then
    sections[1].hunks[2] = assert(catalog.hunks[2]).id
    if one_section == "related" then
      sections[1].related = {
        {
          title = "One behavior across two files",
          hunks = sections[1].hunks,
          motivation = "Keep both callers aligned.",
          code = { "- return 'base'", "+ return 'two'" },
          lines = {
            { hunk = primary, side = "RIGHT", line = 2, label = "`return 'two'`", text = "The caller gets the new value." },
            { hunk = primary, side = "RIGHT", line = 3, text = "Invalid context annotation." },
            { hunk = "missing", side = "RIGHT", line = 2, text = "Invalid hunk annotation." },
          },
        },
      }
    end
  elseif catalog.hunks[2] then
    sections[2] = {
      id = "rename",
      title = "Rename",
      summary = "Rename and update the second file.",
      hunks = vim.tbl_map(function(hunk)
        return hunk.id
      end, vim.list_slice(catalog.hunks, 2)),
    }
  end
  vim.fn.writefile({
    vim.json.encode({
      context = { base_oid = left, head_oid = right },
      summary = label,
      diagram = { "  Old → New" },
      chunks = sections,
    }),
  }, path)
  review.set_active_guide_context({
    repo = root,
    path = path,
    base_oid = left,
    head_oid = right,
    diffview_rev_arg = left .. ".." .. right,
    review_label = label,
    assistant_name = assistant_name,
    context_kind = context_kind,
  })
  vim.cmd("DiffviewOpen --imply-local=false " .. left .. ".." .. right)
  assert(vim.wait(4000, function()
    local view = lib.get_current_view()
    return view and view.cur_entry and view.review_tui_guide and view.review_chunks and view.review_chunks.plan
  end, 20))
  local tab = api.nvim_get_current_tabpage()
  vim.cmd.DiffviewReviewTui()
  return tab, assert(servers[tab]), dir .. "/diffview-review.json"
end

local function request(server, op, id, viewed, body)
  local pipe = vim.uv.new_pipe(false)
  local response, input = nil, ""
  pipe:connect(server.path, function(err)
    assert(not err, err)
    pipe:write(vim.json.encode({ op = op, id = id, viewed = viewed, body = body }) .. "\n")
    pipe:read_start(function(read_err, data)
      assert(not read_err, read_err)
      if data then
        input = input .. data
        if input:find("\n", 1, true) then
          response = input
        end
      end
    end)
  end)
  assert(
    vim.wait(4000, function()
      return response ~= nil
    end, 10),
    "No response for " .. op
  )
  pipe:close()
  return vim.json.decode(response)
end
local function result(server, op, id, viewed)
  local reply = request(server, op, id, viewed)
  return assert(reply.result, reply.error)
end
local function press(key)
  api.nvim_feedkeys(api.nvim_replace_termcodes(key, true, false, true), "mx", false)
end
local function comment(body, selection)
  local source_win = api.nvim_get_current_win()
  local source_width, source_height = api.nvim_win_get_width(source_win), api.nvim_win_get_height(source_win)
  press((selection or "") .. (vim.g.mapleader or "\\") .. "gda")
  assert(vim.bo.buftype == "acwrite", "gda did not open the Pi conversation editor")
  local config = api.nvim_win_get_config(0)
  assert(config.relative == "editor" and config.border and not config.footer, "The draft is a rounded float without hints")
  assert(not vim.wo.diff and not vim.wo.cursorbind and not vim.wo.scrollbind, "The draft cannot move the code panes")
  assert(api.nvim_win_get_width(source_win) == source_width and api.nvim_win_get_height(source_win) == source_height)
  api.nvim_buf_set_lines(0, 0, -1, false, { body })
  vim.cmd.stopinsert()
  vim.cmd.wq()
end

local tab, server, state_path = open(base, two, "Full review")
local first_pass = vim.tbl_filter(function(row)
  return vim.startswith(row.id, "commit:")
end, result(server, "first_pass").first_pass)
assert(#first_pass == 3 and first_pass[1].id == "commit:range")
assert(first_pass[2].id == "commit:" .. one and first_pass[3].id == "commit:" .. two)
assert(first_pass[1].label:find("2 files  +2 −2", 1, true))
assert(first_pass[2].label:find("2 files  +2 −2", 1, true))
assert(first_pass[3].label:find("1 file  +1 −1", 1, true))
local guide = result(server, "snapshot").guide
assert(guide[1].detail[1] == "Full review" and guide[2].viewed == false)
assert(table.concat(guide[1].detail, "\n"):find("~~~\n  Old → New\n~~~", 1, true))
local section = table.concat(guide[2].detail, "\n")
assert(section:find("Review flow", 1, true) and section:find("=== Behavior ===", 1, true))
assert(section:find("**Why:**", 1, true) and section:find("**What:**", 1, true))
assert(vim.tbl_contains(guide[2].detail, "- **Preserve** the source anchor"))
assert(guide[3].label == "Return the new fixture value")
assert(not guide[5].label:find("line ", 1, true) and not guide[5].label:match("^Hunk %d"))
local story = table.concat(guide[3].detail, "\n")
assert(story:find("Why", 1, true) and story:find("Core code change", 1, true))
assert(story:find("Example", 1, true) and story:find("work() -> 'two'", 1, true))
assert(story:find("Callers see the new value.", 1, true) and not story:find("unchanged line", 1, true))
assert(not story:find("Preserve", 1, true), "Section checks must not repeat on hunks")
assert(
  table.concat(guide[5].detail, "\n"):find("No explanation yet", 1, true),
  "Older guides do not duplicate the diff"
)
local hunk_viewed = result(server, "set_viewed", guide[3].id, true)
assert(hunk_viewed.guide[2].viewed and hunk_viewed.guide[3].viewed)
assert(hunk_viewed.section_rail[1].done == 1 and hunk_viewed.section_rail[1].total == 1)
assert(hunk_viewed.section_rail[2].done == 0 and hunk_viewed.section_rail[2].total == 1)
assert(hunk_viewed.section_rail[1].weight == 2, "Section width counts additions and removals")
local done = result(server, "set_viewed", guide[4].id, true)
assert(done.guide[5].viewed and done.section_rail[2].done == 1)
assert(guide[1].section_pos == 0 and guide[3].section_pos == 1 and guide[5].section_pos == 2)
assert(not result(server, "set_viewed", guide[2].id, false).guide[2].viewed)
assert(result(server, "set_viewed", guide[4].id, false))
local panel = lib.get_current_view().panel
local ordered = panel.ordered_file_list
panel.ordered_file_list = function()
  return {}
end
local jump = request(server, "jump", guide[4].id)
panel.ordered_file_list = ordered
assert(jump.result, jump.error)
assert(
  vim.wait(2000, function()
    return vim.wo.diff and api.nvim_get_current_line():find("return 'rename'", 1, true)
  end, 20),
  "Section opens the actual diff in a different file"
)
assert(result(server, "all"))
assert(lib.get_current_view().review_chunks.active == nil)
assert(result(server, "snapshot").guide_cursor == guide[5].id, "All-changes cursor maps back to the owning hunk")
assert(result(server, "jump", guide[3].id))
assert(
  vim.wait(2000, function()
    return vim.wo.diff and api.nvim_get_current_line():find("return 'two'", 1, true)
  end, 20),
  "Hunk opens its actual changed line"
)
assert(result(server, "set_viewed", guide[3].id, true))
for _, key in ipairs({ "]c", "[c" }) do
  press(key)
  assert(result(server, "snapshot").guide_cursor == guide[3].id, "Unviewed hunk navigation stays in the active section")
end
assert(result(server, "set_viewed", guide[3].id, false))
api.nvim_win_set_cursor(0, { 3, 0 })
press("]c")
assert(vim.wait(2000, function() return api.nvim_get_current_line():find("return 'two'", 1, true) end))
local focused = result(server, "snapshot")
assert(focused.current:find("Section 1 · Behavior › Hunk 1", 1, true))
assert(focused.guide_cursor == guide[3].id and not focused.guide[2].current and focused.guide[3].current)
api.nvim_win_set_cursor(0, { 3, 0 })
assert(result(server, "snapshot").guide_cursor == guide[2].id, "unchanged context selects only the section")
assert(result(server, "jump", guide[5].id))
assert(vim.wait(2000, function() return api.nvim_get_current_line():find("return 'rename'", 1, true) end))
assert(result(server, "jump", guide[3].id))
assert(vim.wait(2000, function() return api.nvim_get_current_line():find("return 'two'", 1, true) end))
comment("Whole-review note")
local whole = result(server, "snapshot").threads[1]
assert(whole and whole.replyable and whole.state == "Open" and whole.unread == 1 and whole.kind == "ask")
for _, key in ipairs({ "]t", "[t" }) do
  api.nvim_win_set_cursor(0, { 3, 0 })
  press(key)
  assert(vim.wait(2000, function()
    return api.nvim_win_get_cursor(0)[1] == 2 and api.nvim_get_current_line():find("return 'two'", 1, true)
  end, 20), key .. " returns to the review thread in native Diffview")
  assert(route.mode == "threads" and route.id == whole.id and route.stay_in_code)
end
local acknowledged = result(server, "read", whole.id).threads[1]
assert(acknowledged.state == "Open" and acknowledged.unread == 0)
api.nvim_win_set_cursor(0, { 3, 0 })
press("]u")
assert(api.nvim_win_get_cursor(0)[1] == 3, "Unread jumps skip acknowledged threads")
press("]t")
assert(vim.wait(2000, function() return api.nvim_win_get_cursor(0)[1] == 2 end))
assert(result(server, "toggle_done", whole.id).threads[1].state == "Done")
assert(result(server, "read", whole.id).threads[1].state == "Done")
local reopened = result(server, "toggle_done", whole.id).threads[1]
assert(reopened.state == "Open" and reopened.unread == 0)
vim.cmd.DiffviewReviewTui("threads")
assert(route.mode == "threads" and route.id == whole.id, "Threads route selects the note under the cursor")
vim.cmd.DiffviewReviewTui("guide")
assert(route.mode == "guide" and not route.id)
local empty_reply = request(server, "submit_reply", whole.id, nil, "  ")
assert(empty_reply.error == "Reply is empty")
local select = vim.ui.select

local range = result(server, "continuous")
assert(range.current == "All changes")
local function explorer()
  return vim.iter(api.nvim_tabpage_list_wins(0)):find(function(win)
    return vim.wo[win].winbar:find("▤ Files", 1, true)
  end)
end
local function code_panes()
  local panes = vim.tbl_filter(function(win)
    return vim.wo[win].scrollbind
  end, api.nvim_tabpage_list_wins(0))
  assert(#panes == 2)
  table.sort(panes, function(a, b)
    return api.nvim_win_get_position(a)[2] < api.nvim_win_get_position(b)[2]
  end)
  return panes
end
local function assert_focused_header(win, focused)
  local bar = api.nvim_eval_statusline(vim.wo[win].winbar, {
    winid = win, use_winbar = true, highlights = true, maxwidth = api.nvim_win_get_width(win),
  })
  local marked = vim.iter(bar.highlights):any(function(span)
    return vim.tbl_contains(span.groups or { span.group }, "DiffviewReviewFocusedWinbar")
  end)
  assert(marked == focused, "Only the focused code header uses the focus color")
  if focused then assert(bar.width == api.nvim_win_get_width(win), "Focus color fills the header") end
end
local function assert_balanced()
  local panes = code_panes()
  assert(math.abs(api.nvim_win_get_width(panes[1]) - api.nvim_win_get_width(panes[2])) <= 1)
end
local function assert_banner(text)
  local panes = code_panes()
  local row = api.nvim_win_get_cursor(0)[1]
  local function line(win)
    return api.nvim_buf_get_lines(api.nvim_win_get_buf(win), row - 1, row, false)[1]
  end
  local item = require("utils.diffview_review_first_pass").rows[api.nvim_win_get_buf(panes[1])][row]
  assert(item.file and (item.file.status .. "   " .. item.file.name):find(text, 1, true))
  assert(line(panes[1]) == "" and line(panes[2]) == "", "File labels stay out of the code")
end
assert(not explorer(), "Scrollview has no separate Files split")
assert_balanced()
assert_banner("a.lua")
local bar =
  api.nvim_eval_statusline(vim.wo.winbar, { winid = api.nvim_get_current_win(), use_winbar = true, maxwidth = 60 }).str
assert(bar:find("1/2", 1, true))
local narrow =
  api.nvim_eval_statusline(vim.wo.winbar, { winid = api.nvim_get_current_win(), use_winbar = true, maxwidth = 22 }).str
assert(narrow:find("1/2", 1, true))
local before, after = unpack(code_panes())
local function highlighted_word(win, group)
  local buf = api.nvim_win_get_buf(win)
  local marks = api.nvim_buf_get_extmarks(buf, api.nvim_get_namespaces().DiffviewReviewFirstPass, 0, -1, { details = true })
  for _, mark in ipairs(marks) do
    if mark[4].hl_group == group then
      return api.nvim_buf_get_text(buf, mark[2], mark[3], mark[2], mark[4].end_col, {})[1]
    end
  end
end
assert(highlighted_word(before, "DiffviewLeftDiffText") == "base")
assert(highlighted_word(after, "DiffviewRightDiffText") == "two")

-- Use a split in place of the terminal so this test also runs without the Rust binary.
do
  local group = api.nvim_create_augroup("TestReviewIndicators", {})
  local dock = api.nvim_open_win(api.nvim_create_buf(false, true), false, { split = "left", win = after, width = 42 })
  vim.wo[dock].winbar = " Review "
  local host = { win = dock }
  local indicators = require("utils.diffview_review_indicators")
  host.progress = indicators.progress({ hunks = { { id = "a" }, { id = "b" } } },
    { read_hunks = { a = true } }, {
      section_rail = {
        { title = "Behavior", active = true, total = 1, done = 1, weight = 2 },
        { title = "Tests", total = 1, done = 0, weight = 1 },
      },
      threads = { { state = "Open", unread = 1 }, { state = "Done", unread = 0 } },
    })
  host.progress.position = { 9, 15 }
  indicators.attach(host, group)
  for _, win in ipairs({ before, after }) do
    vim.b[api.nvim_win_get_buf(win)].review_indicators = { { line = 2, last = 2, count = 1 } }
  end
  host.refresh_indicators()
  local function overlay()
    return vim.iter(api.nvim_tabpage_list_wins(0)):find(function(win)
      return api.nvim_win_get_config(win).win == dock
    end)
  end
  assert(vim.wait(1000, overlay))
  local function pane_label(win)
    return vim.trim(api.nvim_eval_statusline(vim.wo[win].winbar, { winid = win, use_winbar = true }).str)
  end
  assert(pane_label(before) == "Before" and pane_label(after) == "AFTER")
  host.progress.updating = true
  host.refresh_indicators(true)
  local busy = pane_label(dock)
  assert(busy:find("UPDATING"))
  host.progress.updating = false
  host.refresh_indicators(true)
  assert(pane_label(dock):find("UPDATED"))
  local function highlighted(win)
    return vim.wo[win].winhighlight:find("WinSeparator:DiffviewReviewFocusBorder", 1, true)
      and vim.wo[win].fillchars:find("vert:┃", 1, true)
  end
  assert(not highlighted(before) and highlighted(dock))
  local ns = api.nvim_get_namespaces().DiffviewReviewIndicators
  local function overlay_text()
    local rows, colors = {}, {}
    local marks = api.nvim_buf_get_extmarks(api.nvim_win_get_buf(overlay()), ns, 0, -1, { details = true })
    for _, mark in ipairs(marks) do
      local span = mark[4].virt_text[1]
      rows[span[1]], colors[span[1]] = mark[2], span[2]
    end
    return rows, colors, marks
  end
  local icon = require("utils.paper_icons")
  local dot = icon("progress", "position")
  local header, colors, marks = overlay_text()
  assert(header.Behavior == 0 and header[dot] == 1 and header[" 1"] == 3 and not header["50%"])
  local deletions = vim.w[after].review_deletions
  vim.w[after].review_deletions = { 1, 2 }
  host.refresh_indicators(true)
  local pinned, _, pinned_marks = overlay_text()
  assert(pinned.Behavior == 0 and pinned[dot] == 1 and pinned[" 1"] == 3)
  local file_row = assert(pinned["a.lua"])
  assert(file_row > pinned[" 1"], "Keep the current file below progress")
  local counts = {}
  for _, mark in ipairs(pinned_marks) do
    if mark[2] == file_row + 1 then
      local span = mark[4].virt_text[1]
      counts[span[1]] = span[2]
    end
  end
  assert(counts[icon("review", "after") .. "1"] == "Added")
  assert(counts[icon("review", "before") .. "1"] == "Removed")
  assert(pinned["− Removed lines"] >= 6, "Deletion labels must not displace the header")
  vim.w[after].review_deletions = deletions
  local bar = vim.w[after].diffview_review_code_bar
  vim.w[after].diffview_review_code_bar = vim.tbl_extend("force", bar, { file = "nested/directory/long_filename.lua" })
  host.refresh_indicators(true)
  local wrapped = overlay_text()
  assert(wrapped["nested/directory/"] == 4 and wrapped["long_filename.lua"] == 5, "Wrap the pinned path at a slash")
  vim.w[after].diffview_review_code_bar = bar
  host.refresh_indicators(true)
  local function bounds(row)
    local first, last = math.huge, 0
    for _, mark in ipairs(marks) do
      local text = mark[4].virt_text[1][1]
      if mark[2] == row and (text == dot or text:find("─") or text:find("━")) then
        local col = mark[4].virt_text_win_col
        first, last = math.min(first, col), math.max(last, col + vim.fn.strdisplaywidth(text))
      end
    end
    return { first, last }
  end
  assert(vim.deep_equal(bounds(header[dot]), bounds(header[dot] + 1)), "Both tracks share their endpoints")
  assert(header["   9/15"] == 1, "Reserve counter width for the last position")
  assert(vim.iter(marks):any(function(mark)
    return mark[2] == 1 and mark[4].virt_text[1][1]:find("━")
  end), "Fill the track before the cursor")
  assert(colors["● 1"] == "DiffviewReviewUnreadCount" and colors[" 1"] == "DiffviewReviewOpenCount")
  assert(colors[" 1"] == "DiffviewReviewDoneCount")
  assert(vim.iter(marks):any(function(mark)
    return mark[4].virt_text[1][1] == "+ 2"
      and api.nvim_buf_get_lines(api.nvim_win_get_buf(after), mark[2], mark[2] + 1, false)[1] == "  return 'two'"
  end), "The middle change marker aligns with the unprefixed source line")
  for win, label in pairs({ [before] = "┤  1", [after] = " 1 ├" }) do
    assert(header[label], label)
    vim.b[api.nvim_win_get_buf(win)].review_indicators = nil
  end
  local cursor, selected = api.nvim_win_get_cursor(after), nil
  local inline = require("utils.diffview_review_inline")
  inline.pick(host, { { label = "First", comment = 1 }, { label = "Second", comment = 2 } },
    function(item) selected = item end, function() error("Unexpected new note") end)
  assert(vim.wait(1000, function()
    return overlay_text()["[2] Second"]
  end), "Numbered choices appear in the middle pane")
  press("2")
  assert(selected == 2 and not host.inline and api.nvim_get_current_win() == after)
  assert(vim.deep_equal(api.nvim_win_get_cursor(after), cursor), "Picking a thread preserves the code cursor")
  inline.open(host, {
    id = "example", unread = 0,
    messages = require("utils.diffview_review_threads").messages({
      author = "vscode", body = "First line\nSecond line", replies = { { author = "Pi", body = "Reply" } },
    }),
  })
  assert(vim.wait(1000, function()
    local _, styles = overlay_text()
    return not styles["+ 2"] and not styles[dot]
      and styles["╭ "] and styles["├ "] and styles.Reply and styles["󰀄"] and styles["󰚩"] and styles["󰀄"] ~= styles["󰚩"]
  end), "The inline conversation includes replies")
  function host.handle(request)
    assert(request.op == "jump_change" and request.index == 1)
    selected = request.id
    return {}
  end
  inline.update(host, { threads = { { id = "example", messages = host.inline.messages, changes = { { path = "a.lua" } } } } })
  press("<CR>")
  assert(selected == "example" and not host.inline)
  local messages = require("utils.diffview_review_threads").messages({
    body = "Question?", replies = { { body = "Older" }, { body = "Middle" }, { body = "Recent" }, { body = "Latest" } },
  })
  messages[2].unread, messages[5].unread = true, true
  local seen = {}
  function host.handle(request)
    assert(request.op == "read")
    for _, i in ipairs(request.visible) do
      seen[i], messages[i].unread = true, false
    end
    return {}
  end
  inline.open(host, { id = "long", messages = messages, unread = 2 })
  assert(vim.wait(1000, function() return seen[5] end))
  local compact = overlay_text()
  assert(compact["Question?"] and compact.Recent and compact.Latest and not compact.Older and not compact.Middle)
  assert(not seen[2] and compact.Latest - compact.Recent >= 3, "Hidden replies stay unread and messages have space")
  press("]m")
  assert(vim.wait(1000, function() return seen[2] and overlay_text().Older end))
  press("za")
  assert(vim.wait(1000, function() return not overlay_text().Older end))
  assert(api.nvim_get_current_win() == after, "Inline comments leave focus on code")
  api.nvim_set_current_win(dock)
  assert(vim.wait(1000, function() return not overlay() and vim.wo[dock].winbar:find("DiffviewReviewPaneActive", 1, true) end))
  assert(highlighted(before) and highlighted(dock))
  api.nvim_set_current_win(before)
  assert(vim.wait(1000, function() return highlighted(before) and not highlighted(dock) end))
  api.nvim_set_current_win(after)
  assert(vim.wait(1000, function() return not highlighted(before) and highlighted(dock) end))
  assert(not vim.wo[before].winhighlight:find("DiffviewReviewBeforeWord", 1, true))

  api.nvim_set_current_win(dock)
  local dock_buf = api.nvim_win_get_buf(dock)
  api.nvim_buf_set_lines(dock_buf, 0, -1, false, { "Guide", "Selected item", "Another item" })
  api.nvim_win_set_cursor(dock, { 2, 0 })
  local editor = require("utils.diffview_review_editor")
  host.guide_draft = editor.open("Guide draft", "", function() end, true)
  host.refresh_indicators(true)
  assert(not overlay(), "A draft opened from Guide must not cover the Guide with code indicators")
  vim.cmd.stopinsert()
  vim.cmd("q!")
  local restored = false
  vim.schedule(function() restored = true end)
  assert(vim.wait(1000, function() return restored and api.nvim_get_current_win() == dock end))

  local lines = {}
  for i = 1, 45 do lines[i] = "Guide line " .. i end
  local guide_threads = {
    { id = "guide-thread", guide_row = "item", preview = "Guide question", unread = 0, replyable = true,
      messages = { { role = "user", author = "Reviewer", body = table.concat(lines, "\n") } } },
    { id = "other-thread", guide_row = "other", preview = "Other item", unread = 0, messages = messages },
  }
  local reply
  function host.handle(request)
    assert(request.op == "submit_reply" and request.id == "guide-thread")
    reply = request.body
    return {}
  end
  assert(inline.open_guide(host, guide_threads, "item"))
  local floating = host.inline.win
  assert(vim.wait(1000, function() return overlay_text()["Guide line 1"] end))
  assert(overlay() == floating and api.nvim_get_current_win() == floating)
  assert(api.nvim_win_get_height(floating) < api.nvim_win_get_height(dock))
  assert(api.nvim_buf_get_lines(dock_buf, 1, 2, false)[1] == "Selected item")
  press("3j")
  assert(vim.wait(1000, function() return not overlay_text()["Guide line 1"] end))
  press("gg")
  assert(vim.wait(1000, function() return overlay_text()["Guide line 1"] end))
  local reader_height = api.nvim_win_get_height(floating)
  press("r")
  assert(vim.bo.buftype == "acwrite")
  local reply_win = api.nvim_get_current_win()
  assert(vim.wait(1000, function() return api.nvim_win_get_height(floating) < reader_height end))
  local reader, editor = api.nvim_win_get_config(floating), api.nvim_win_get_config(reply_win)
  assert(reader.win == dock and editor.win == dock and editor.col == reader.col)
  assert(editor.row == reader.row + reader.height, "Guide replies must sit below the conversation")
  api.nvim_buf_set_lines(0, 0, -1, false, { "Follow up from Guide" })
  vim.cmd.stopinsert()
  vim.cmd.wq()
  assert(vim.wait(1000, function() return reply and api.nvim_get_current_win() == floating end))
  assert(reply == "Follow up from Guide")
  assert(vim.wait(1000, function() return api.nvim_win_get_height(floating) == reader_height end))
  press("C")
  assert(not host.inline and api.nvim_get_current_win() == dock)
  assert(vim.deep_equal(api.nvim_win_get_cursor(dock), { 2, 0 }))

  local read_badge = indicators.thread_badge({ count = 1, unread = 0 })
  local unread_badge = indicators.thread_badge({ count = 2, unread = 1 })
  guide_threads[1].badge = read_badge
  table.insert(guide_threads, {
    id = "unread-guide-thread", guide_row = "item", preview = "New reply", badge = unread_badge, unread = 1,
  })
  assert(inline.open_guide(host, guide_threads, "item"))
  assert(vim.wait(1000, function()
    local shown = overlay_text()
    return shown["[1] " .. unread_badge .. "  New reply"] and shown["[2] " .. read_badge .. "  Guide question"]
  end), "Picker shows badges and puts unread threads first")
  press("<Esc>")
  assert(not host.inline and api.nvim_get_current_win() == dock and guide_threads[3].unread == 1)
  api.nvim_win_close(dock, true)
  assert(vim.wait(1000, function() return not vim.w[after].review_indicators end))
  api.nvim_del_augroup_by_id(group)
  api.nvim_set_current_win(after)
end
assert_focused_header(after, true)
assert_focused_header(before, false)
api.nvim_set_current_win(before)
assert_focused_header(before, true)
assert_focused_header(after, false)
assert(vim.wo[before].winhighlight:find("DiffviewReviewBeforeWord", 1, true))
api.nvim_set_current_win(after)
assert(not vim.wo[before].winhighlight:find("DiffviewReviewBeforeWord", 1, true))
local after_only_key = (vim.g.mapleader or "\\") .. "gdo"
press(after_only_key)
assert(api.nvim_win_get_config(before).hide and api.nvim_get_current_win() == after)
press(after_only_key)
assert(not api.nvim_win_get_config(before).hide)
assert_balanced()
local function assert_native_section(id, text)
  assert(vim.wait(3000, function()
    local view = lib.get_current_view()
    local winbar = vim.w.diffview_review_code_bar
    return view and view.review_chunks.active == id and api.nvim_get_current_line():find(text, 1, true)
      and winbar and winbar.buf == api.nvim_get_current_buf()
  end, 20), "Expected native section " .. id)
  assert_focused_header(api.nvim_get_current_win(), true)
end
assert(result(server, "jump", "file:new.lua"))
assert_banner("new.lua")
press("[r")
assert(api.nvim_get_current_line():find("return 'two'", 1, true))
press("]r")
assert(api.nvim_get_current_line():find("return 'rename'", 1, true))
api.nvim_win_set_cursor(0, { api.nvim_win_get_cursor(0)[1], 5 })
press("<leader><Tab>")
assert_native_section("rename", "return 'rename'")
assert(api.nvim_win_get_cursor(0)[2] == 5)
press("]r")
assert_native_section("behavior", "return 'two'")
assert(route.mode == "guide" and route.id:match("^section:behavior:") and route.stay_in_code)
local native_before = lib.get_current_view().cur_layout.a.id
press(after_only_key)
assert(api.nvim_win_get_config(native_before).hide)
press(after_only_key)
assert(not api.nvim_win_get_config(native_before).hide)
press("[r")
assert_native_section("rename", "return 'rename'")
assert(vim.deep_equal(result(server, "snapshot").position, { 2, 2 }), "Native progress counts only the current file")
api.nvim_set_current_win(lib.get_current_view().cur_layout.a.id)
api.nvim_win_set_cursor(0, { 2, 4 })
press("<leader><Tab>")
assert(api.nvim_get_current_line():find("return 'base'", 1, true) and api.nvim_win_get_cursor(0)[2] == 4)
press("<leader><Tab>")
assert_native_section("rename", "return 'base'")
assert(api.nvim_get_current_win() == lib.get_current_view().cur_layout.a.id)
api.nvim_set_current_win(lib.get_current_view().cur_layout.b.id)
press("<leader><Tab>")
assert(api.nvim_get_current_line():find("return 'rename'", 1, true))
local overview_tab, overview_win = api.nvim_get_current_tabpage(), api.nvim_get_current_win()
assert(result(server, "continuous"))
assert(api.nvim_get_current_tabpage() == overview_tab and api.nvim_get_current_win() == overview_win,
  "Reopening the pinned patch reuses the existing tab and code window")
press("gg]c")
local first_change = api.nvim_win_get_cursor(0)[1]
assert(api.nvim_get_current_line():find("  return 'two'", 1, true))
local scroll_guide = result(server, "snapshot")
assert(scroll_guide.guide_cursor == guide[3].id and scroll_guide.guide[3].distance == 0, "Guide follows the Scrollview hunk")
press("<Tab>")
assert(api.nvim_get_current_line():find("  return 'rename'", 1, true))
assert(vim.deep_equal(result(server, "snapshot").position, { 2, 2 }), "Scrollview progress counts only the current file")
assert(vim.w.diffview_review_code_bar.text:find("2/2", 1, true))
for _, win in ipairs(code_panes()) do
  assert(api.nvim_win_get_cursor(win)[1] == api.nvim_win_get_cursor(0)[1], "hunk jump aligns both panes")
end
press("<S-Tab>")
assert(api.nvim_win_get_cursor(0)[1] == first_change)
local tab_enters = 0
local count_enters = api.nvim_create_autocmd("TabEnter", {
  callback = function() tab_enters = tab_enters + 1 end,
})
press("<leader>.")
api.nvim_del_autocmd(count_enters)
assert(tab_enters == 0, "Marking a hunk in Scrollview never switches tabs")
local rail = result(server, "snapshot").section_rail
assert(rail[1].done + rail[2].done == 1, "Scrollview updates Guide progress")
press("<leader><Tab>")
assert_native_section("behavior", "return 'two'")
assert(result(server, "snapshot").guide[3].viewed)
press("<leader>>")
assert(not result(server, "snapshot").guide[3].viewed, "The section shortcut clears viewed marks")
press("<leader>>")
assert(result(server, "snapshot").guide[3].viewed, "The section shortcut marks the active section")
press("<leader><Tab>")
assert(vim.w.diffview_review_code_bar.text:find("", 1, true), "The viewed file is marked in the header")
press("<leader>.")
assert(result(server, "jump", "file:a.lua"))
assert_banner("a.lua")
local namespace = api.nvim_get_namespaces().DiffviewReviewFirstPassSyntax
local marks = api.nvim_buf_get_extmarks(0, namespace, 0, -1, { details = true })
assert(
  vim.iter(marks):any(function(mark)
    return mark[4].hl_group:sub(1, 1) == "@"
  end),
  "First Pass retains source syntax over the diff"
)
press("q")
assert(api.nvim_get_current_tabpage() == overview_tab, "q must not close Scrollview")
press("<leader><Tab>")
local pass = result(server, "expand", first_pass[2].id).first_pass
assert(api.nvim_get_current_tabpage() == tab, "Expanding counts must not leave Diffview")
local opened = result(server, "jump", first_pass[2].id)
assert(opened.selection == first_pass[2].id and opened.first_pass[2].current)
assert(opened.current:find("Commit " .. one:sub(1, 8), 1, true))
assert(
  result(server, "expand", first_pass[3].id).current == opened.current,
  "Previewing another commit must not change the reported diff position"
)
assert(vim.iter(pass):any(function(row)
  return row.label:find("old.lua → new.lua", 1, true)
end))
assert(vim.iter(pass):any(function(row)
  return row.label == "work  +1 −1"
end))
local pass_tab = api.nvim_get_current_tabpage()
assert(pass_tab ~= tab and #api.nvim_tabpage_list_wins(pass_tab) == 2)
local right = api.nvim_get_current_win()
local left = vim.iter(api.nvim_tabpage_list_wins(pass_tab)):find(function(win)
  return win ~= right
end)
assert(vim.wo[left].scrollbind and vim.wo[right].scrollbind and not vim.bo.modifiable)
press("j" .. (vim.g.mapleader or "\\") .. "gda")
assert(vim.bo.buftype ~= "acwrite", "Hunk metadata cannot accept notes")
local rows = api.nvim_buf_get_lines(0, 0, -1, false)
local change, rename
for i, text in ipairs(rows) do
  change = change or (text:find("  return 'one'", 1, true) and i)
  rename = rename or (text:find("  return 'rename'", 1, true) and i)
end
assert(change and rename and rename > change)
vim.o.lines = 12
api.nvim_win_set_cursor(right, { change, 0 })
vim.cmd("normal! " .. (rename - change) .. "j")
assert(api.nvim_get_current_tabpage() == pass_tab and api.nvim_win_get_cursor(right)[1] == rename)
local function topline(win)
  return api.nvim_win_call(win, function()
    return vim.fn.winsaveview().topline
  end)
end
press("5<C-e>")
assert(
  topline(right) > 1 and topline(left) == topline(right),
  ("Both panes must scroll together: %d / %d"):format(topline(left), topline(right))
)
api.nvim_win_set_cursor(right, { change, 0 })
press((vim.g.mapleader or "\\") .. "gda")
assert(vim.bo.buftype ~= "acwrite", "Commit-only positions cannot start a full-patch conversation")
local legacy_state = vim.json.decode(vim.fn.readfile(state_path)[1])
legacy_state.first_pass_comments = { [base .. ".." .. two] = {
  { local_id = "legacy-one", commit = one, parent = base, file = "a.lua", side = "RIGHT",
    line = 2, end_line = 3, body = "First commit, after" },
  { local_id = "legacy-two", commit = one, parent = base, file = "old.lua", side = "LEFT",
    line = 2, body = "Old path, before" },
} }
vim.fn.writefile({ vim.json.encode(legacy_state) }, state_path)
result(server, "snapshot")
local note_marks =
  api.nvim_buf_get_extmarks(0, api.nvim_get_namespaces().DiffviewReviewFirstPassComments, 0, -1, { details = true })
assert(#note_marks == 2 and note_marks[1][2] == change - 1)
assert(vim.deep_equal(vim.b.review_indicators, { { line = change, last = change + 1, count = 1, unread = 1, attention = false, done = false, busy = false } }),
  "A multi-line comment retains both ends of its range")
assert(vim.trim(note_marks[1][4].sign_text) == "╭󰌾" and vim.trim(note_marks[2][4].sign_text) == "╰")
assert(note_marks[1][4].sign_hl_group == "DiffviewReviewPatchNote" and not note_marks[1][4].virt_lines)
api.nvim_set_current_win(left)
api.nvim_win_set_cursor(left, { rename, 0 })
local notes = result(server, "snapshot").threads
local thread = assert(vim.iter(notes):find(function(row)
  return row.preview == "Old path, before"
end))
assert(#notes == 3 and not thread.replyable and thread.kind == "note" and thread.state == "Open" and thread.unread == 1)
press("C")
assert(route.mode == "read_thread" and route.id == thread.id and route.stay_in_code, "First Pass routes to the commit note under the cursor")
local function count_rename_markers()
  return #api.nvim_buf_get_extmarks(0, api.nvim_get_namespaces().DiffviewReviewFirstPassComments,
    { rename - 1, 0 }, { rename - 1, -1 }, {})
end
assert(result(server, "read", thread.id))
assert(count_rename_markers() == 1, "Read comments stay open and keep their gutter marker")
assert(result(server, "toggle_done", thread.id))
assert(count_rename_markers() == 0, "Done comments have no gutter marker")
assert(result(server, "jump", "commit:" .. two))
local last_error = vim.v.errmsg
press("[r]r")
assert(vim.v.errmsg == last_error, "With no sections in the patch, the keys do not fall through to spell checking")
assert(result(server, "jump", thread.id))
assert(vim.w.diffview_review_code_bar.text:find("Before", 1, true))
assert(api.nvim_get_current_line():find("  return 'base'", 1, true))
local state = vim.json.decode(table.concat(vim.fn.readfile(state_path), "\n"))
local saved = state.first_pass_comments[base .. ".." .. two]
assert(#state.comments == 1 and #saved == 2)
assert(saved[1].commit == one and saved[1].side == "RIGHT" and saved[1].end_line == 3)
assert(saved[2].file == "old.lua" and saved[2].side == "LEFT")

assert(result(server, "jump", "commit:range"))
press("3j")
comment("All changes note")
local range_snapshot = result(server, "snapshot")
assert(range_snapshot.guide[1].section_pos == 0 and #range_snapshot.section_rail == 2)
local range_note = vim.iter(range_snapshot.threads):find(function(row) return row.preview == "Offline · All changes note" end)
assert(range_note and range_note.replyable, "Continuous diff notes must use native thread controls")
local shared = vim.json.decode(table.concat(vim.fn.readfile(state_path), "\n")).comments[2]
assert(shared.body == "All changes note" and shared.anchor.original.commit_sha == two)
assert(result(server, "jump", range_note.id).current:find("All changes", 1, true))
assert(vim.iter(range_snapshot.thread_tree):any(function(row) return row.id:match("^thread%-tree:") end))
local patch_note_ids = {}
for _, win in ipairs(api.nvim_tabpage_list_wins(0)) do
  for _, id in pairs(vim.b[api.nvim_win_get_buf(win)].review_note_rows or {}) do
    patch_note_ids["thread:" .. id] = true
  end
end
assert(patch_note_ids[whole.id], "Continuous diff must show the native Diffview note")
local continuous_tab = api.nvim_get_current_tabpage()
local scroll_win = api.nvim_get_current_win()
assert(result(server, "snapshot").scrollview)
assert(api.nvim_get_current_tabpage() == continuous_tab and api.nvim_get_current_win() == scroll_win)
assert(result(server, "jump", whole.id) and api.nvim_get_current_tabpage() == continuous_tab)
local source = api.nvim_get_current_win()
local cursor = api.nvim_win_get_cursor(source)
local submitted = request(server, "submit_reply", whole.id, nil, "Reply from Continuous diff")
assert(submitted.result, submitted.error)
assert(api.nvim_get_current_tabpage() == continuous_tab and api.nvim_get_current_win() == source)
assert(vim.deep_equal(cursor, api.nvim_win_get_cursor(source)))
local native = vim.json.decode(table.concat(vim.fn.readfile(state_path), "\n")).comments[1]
assert(#native.replies == 1 and native.replies[1].body == "Reply from Continuous diff")
assert(result(server, "jump", guide[3].id) and api.nvim_get_current_tabpage() == continuous_tab)
press("<leader><Tab>")
assert(result(server, "jump", range_note.id) and api.nvim_get_current_tabpage() == tab)

local other_tab, other = open(one, two, "Second review")
assert(other_tab ~= tab and server.path ~= other.path)
assert(#result(other, "first_pass").first_pass == 2)
assert(result(other, "snapshot").guide[1].detail[1] == "Second review")
assert(#result(other, "snapshot").threads == 0)
assert(#result(server, "snapshot").threads == 4 and result(server, "snapshot").guide[1].detail[1] == "Full review")
assert(request(other, "jump", thread.id).error)
assert(api.nvim_get_current_tabpage() == other_tab, "Snapshots must not change the active tab")
local _, grouped = open(base, two, "One section", true)
local rows = result(grouped, "snapshot").guide
local partial = result(grouped, "set_viewed", rows[3].id, true).guide
assert(partial[3].viewed and not partial[2].viewed and not partial[4].viewed)
assert(result(grouped, "jump", rows[3].id))
assert(vim.wait(2000, function() return api.nvim_get_current_line():find("return 'two'", 1, true) end))
press("]c")
assert(vim.wait(2000, function() return api.nvim_get_current_line():find("return 'rename'", 1, true) end))
press("[c")
assert(
  vim.wait(2000, function()
    return result(grouped, "snapshot").guide_cursor == rows[3].id
  end, 20),
  "Viewed hunks remain in the route"
)
assert(result(grouped, "snapshot").guide[3].viewed, "Navigation preserves viewed status")
local cleared = result(grouped, "set_viewed", rows[3].id, false).guide
assert(not cleared[3].viewed and not cleared[4].viewed)
assert(result(grouped, "jump", rows[4].id))
assert(vim.wait(2000, function() return api.nvim_get_current_line():find("return 'rename'", 1, true) end))
comment("Preview across files")
local cross_file = result(grouped, "snapshot").threads[1]
assert(result(grouped, "jump", rows[3].id))
assert(vim.wait(2000, function() return api.nvim_get_current_line():find("return 'two'", 1, true) end))
api.nvim_win_set_cursor(0, { 3, 1 })
local preview_view = lib.get_current_view()
local guide_focus = api.nvim_open_win(api.nvim_create_buf(false, true), true, {
  relative = "editor", row = 1, col = 1, width = 15, height = 2,
})
local function preview(id)
  assert(result(grouped, "preview", id) == true)
end
local function preview_marks(win)
  return api.nvim_buf_get_extmarks(api.nvim_win_get_buf(win), api.nvim_get_namespaces().DiffviewReviewPreview, 0, -1, { details = true })
end
preview(cross_file.id)
assert(vim.wait(2000, function()
  return preview_view.cur_entry.path == "new.lua" and #preview_marks(preview_view.cur_layout.b.id) > 0
end, 20), "Thread preview loads and highlights the other file")
assert(api.nvim_get_current_win() == guide_focus)
local preview_state = result(grouped, "snapshot")
assert(preview_state.threads[1].unread == 1 and not preview_state.guide[4].viewed)
assert(result(grouped, "return_code"))
assert(vim.wait(2000, function()
  local win = preview_view.cur_layout.b.id
  return preview_view.cur_entry.path == "a.lua" and vim.deep_equal(api.nvim_win_get_cursor(win), { 3, 1 })
    and #preview_marks(win) == 0
end, 20), "Cancel restores the original file and cursor")
preview(rows[4].id)
assert(vim.wait(2000, function()
  return preview_view.cur_entry.path == "new.lua" and #preview_marks(preview_view.cur_layout.b.id) > 0
end, 20), "Guide previews highlight the selected hunk")
assert(api.nvim_get_current_win() == guide_focus, "Preview must not focus pinned code")
preview(rows[3].id)
preview("overview")
vim.wait(100, function() return preview_view.cur_entry.path == "a.lua" end, 10)
assert(preview_view.cur_entry.path == "new.lua", "Overview cancels a pending code preview")
assert(#preview_marks(preview_view.cur_layout.b.id) == 0 and #preview_marks(preview_view.cur_layout.a.id) == 0)
preview(rows[3].id)
assert(vim.wait(2000, function()
  return result(grouped, "snapshot").guide_cursor == rows[3].id
end, 20), "Preview follows the Guide to the exact hunk")
assert(api.nvim_get_current_win() == guide_focus)
api.nvim_win_close(guide_focus, true)
grouped.dispose()
grouped.close()
local _, related = open(base, two, "Grouped change", "related")
local grouped_rows = result(related, "snapshot").guide
assert(#grouped_rows == 5 and grouped_rows[3].label == "One behavior across two files")
assert(grouped_rows[4].id == guide[3].id and grouped_rows[5].id == guide[5].id)
local group_story = table.concat(grouped_rows[3].detail, "\n")
local motivation = assert(group_story:find("Why", 1, true))
local code = assert(group_story:find("Core code change", 1, true))
local explanation = assert(group_story:find("Walkthrough", 1, true))
assert(motivation < code and code < explanation)
assert(group_story:find("`return 'two'`** — The caller gets the new value.", 1, true))
assert(not group_story:find("Invalid", 1, true) and not group_story:find(".lua:", 1, true)
  and not group_story:find("After L2", 1, true))
assert(result(related, "jump", grouped_rows[3].id))
assert(result(related, "set_viewed", grouped_rows[4].id, true).guide[4].viewed)
related.dispose()
related.close()

vim.fn.mkdir(root .. "/src/shared/c", "p")
vim.fn.mkdir(root .. "/src/shared/d", "p")
vim.fn.writefile({ "return 1" }, root .. "/src/shared/d/B.lua")
vim.fn.writefile({ "return 2" }, root .. "/src/shared/c/a.lua")
vim.fn.writefile({ "return 3" }, root .. "/Z.lua")
local tree_head = commit("tree")
vim.o.lines = 30
local _, tree, tree_state = open(two, tree_head, "Tree")
assert(result(tree, "continuous"))
assert(not explorer())
assert_banner("A   a.lua")
local function file_row(id)
  return vim.iter(result(tree, "snapshot").guide):find(function(row) return row.id == id end)
end
local folder_id, file_id = "folder:src/shared/", "file:src/shared/c/a.lua"
local parent = assert(file_row("folder:src/shared/c/"))
local child = assert(file_row(file_id), "Nested files start visible")
assert(file_row(folder_id).indent == 1 and parent.indent == 3 and child.indent == 5)
assert(child.viewed == false)
assert(result(tree, "jump", folder_id))
assert(not file_row(file_id), "Folding a folder hides its files")
press("<leader><Tab>")
assert(result(tree, "continuous"))
assert(not file_row(file_id), "Folder folds survive reopening Scrollview")
assert(result(tree, "jump", folder_id))
assert(result(tree, "jump", file_id))
assert_banner("A   a.lua")
comment("Inspect this whole file")
local _, _, ask_icon = require("utils.diffview_review_format").thread_badge({ agent_status = "unavailable" })
assert(file_row(file_id).label:find(ask_icon .. " a.lua", 1, true))
local file_note_namespace = api.nvim_get_namespaces().DiffviewReviewFirstPassComments
for _, win in ipairs(api.nvim_tabpage_list_wins(0)) do
  if vim.wo[win].scrollbind then
    local signs = api.nvim_buf_get_extmarks(api.nvim_win_get_buf(win), file_note_namespace, 0, -1, { details = true })
    assert(#signs == 1 and vim.trim(signs[1][4].sign_text) == "│▤", vim.inspect(signs))
  end
end
local snapshot = result(tree, "snapshot")
local file_note = snapshot.threads[1]
assert(file_note.label:find("src/shared/c/a.lua · file note", 1, true))
assert(snapshot.thread_tree[1].label == "src/shared/c/a.lua")
assert(snapshot.thread_tree[2].id == file_note.id and snapshot.thread_tree[2].message_count == 1)
assert(not snapshot.thread_tree[2].messages, "The index only needs summaries")
press("C")
assert(route.mode == "read_thread" and route.id == file_note.id and route.stay_in_code)
assert_banner("A   a.lua")
assert(result(tree, "jump", "file:src/shared/d/B.lua"))
assert_banner("A   B.lua")
local review_lsp = require("utils.diffview_review_lsp")
local lsp_request = review_lsp.request
local calls = {}
review_lsp.request = function(target, method, query)
  calls[#calls + 1] = { target = target, method = method, query = query }
end
press("K")
assert(#calls == 0, "File headers are not LSP source")
press("<Tab><Tab>")
assert(api.nvim_get_current_line():find("return 3", 1, true), "Tab cycles hunks, not file headers")
assert(vim.deep_equal(result(tree, "snapshot").position, { 1, 1 }), "One added line shows 1/1")
local row = api.nvim_win_get_cursor(0)[1]
api.nvim_win_set_cursor(0, { row, api.nvim_get_current_line():find("3", 1, true) - 1 })
local input = vim.ui.input
vim.ui.input = function(_, callback) callback("fixture") end
local leader = vim.g.mapleader or "\\"
for index, mapping in ipairs({
  { "K", "textDocument/hover" },
  { "gd", "textDocument/definition" },
  { "gD", "textDocument/declaration" },
  { "gr", "textDocument/references" },
  { "gI", "textDocument/implementation" },
  { "gt", "textDocument/typeDefinition" },
  { "gai", "callHierarchy/incomingCalls" },
  { "gao", "callHierarchy/outgoingCalls" },
  { leader .. "ss", "textDocument/documentSymbol" },
  { leader .. "sS", "workspace/symbol", "fixture" },
}) do
  press(mapping[1])
  assert(calls[index].method == mapping[2] and calls[index].query == mapping[3], mapping[1])
  assert(vim.deep_equal(calls[index].target, {
    root = root, revision = tree_head, path = "Z.lua", line = 1, col = 7, text = "return 3",
  }), "Scrollview must route the pinned revision and column without the patch prefix")
end
vim.ui.input = input
review_lsp.request = lsp_request

local scroll_tab = api.nvim_get_current_tabpage()
local scroll_win = api.nvim_get_current_win()
-- A tab on the right would normally receive focus instead of Scrollview.
vim.cmd("$tabnew")
local unrelated_tab = api.nvim_get_current_tabpage()
api.nvim_set_current_tabpage(scroll_tab)
for _, close in ipairs({ "tabclose", "close" }) do
  review_lsp.open_source_tab(root .. "/Z.lua")
  assert(api.nvim_get_current_tabpage() ~= scroll_tab)
  vim.cmd(close)
  assert(api.nvim_get_current_tabpage() == scroll_tab and api.nvim_get_current_win() == scroll_win,
    "Closing a source tab must restore the exact review workspace and code pane")
end
api.nvim_set_current_tabpage(unrelated_tab)
vim.cmd.tabclose()
api.nvim_set_current_tabpage(scroll_tab)
press("<S-Tab>")
assert(api.nvim_get_current_line():find("return 1", 1, true))
press("]c]c")
assert(api.nvim_get_current_line():find("return 2", 1, true), "Hunk cycling wraps to the first file")
press("]t")
assert_banner("A   a.lua")
vim.api.nvim_exec_autocmds("CursorHold", {})
local preview = vim.iter(api.nvim_tabpage_list_wins(0)):find(function(win)
  local config = api.nvim_win_get_config(win)
  return config.relative ~= "" and not config.focusable
end)
assert(not preview, "inline comment previews stay disabled")
assert(result(tree, "jump", file_note.id))
assert_banner("A   a.lua")
press((vim.g.mapleader or "\\") .. "gda")
assert(vim.api.nvim_get_current_line() == "", "The file banner opens a new conversation")
vim.cmd("q!")
local saved_file_note =
  vim.json.decode(table.concat(vim.fn.readfile(tree_state), "\n")).comments[1]
assert(saved_file_note.file_level and saved_file_note.line == nil and saved_file_note.file == "src/shared/c/a.lua")
local owner = vim.t.review_first_pass_owner
local all = result(tree, "snapshot")
local before_scope = api.nvim_get_current_tabpage()
press((vim.g.mapleader or "\\") .. "gdf")
local scoped = result(tree, "snapshot")
assert(api.nvim_get_current_tabpage() == before_scope and scoped.scope == "Phoenix",
  "Changing scope in Scrollview does not visit native Diffview")
assert(scoped.guide[2].jumpable and scoped.guide[2].scroll_jump)
assert(scoped.guide[2].viewed == all.guide[2].viewed)
assert(vim.tbl_contains(scoped.guide[2].detail, "0 of 1 viewed"))
assert(result(tree, "jump", scoped.guide[2].id))
assert(api.nvim_get_current_line():find("return 3", 1, true), "An excluded section opens in the full patch")
local scroll_tab, scroll_row = api.nvim_get_current_tabpage(), api.nvim_win_get_cursor(0)[1]
press("<leader><Tab>]r[r")
assert(api.nvim_get_current_tabpage() == scroll_tab and api.nvim_win_get_cursor(0)[1] == scroll_row,
  "When scope is empty, section keys do not jump within Scrollview")
api.nvim_set_current_tabpage(owner)
api.nvim_set_current_win(lib.get_current_view().cur_layout:get_main_win().id)
assert(vim.wait(3000, function()
  return lib.get_current_view().files:len() == 0 and api.nvim_buf_get_name(0) == "diffview://null"
end, 20), "Native Diffview applies the pending scope on return")
route = nil
vim.cmd("DiffviewReviewTui guide")
assert(route and route.mode == "guide", "Guide must reopen from empty native Diffview")
press((vim.g.mapleader or "\\") .. "gdf")
assert(vim.wait(3000, function()
  local view = lib.get_current_view()
  local main = view and view.cur_layout:get_main_win()
  if not (main and api.nvim_win_is_valid(main.id) and not view.review_scope.enabled and view.files:len() == 3) then
    return false
  end
  local buf = api.nvim_win_get_buf(main.id)
  return api.nvim_buf_get_lines(buf, 0, 1, false)[1] == "return 2"
end, 20), "Switching back to All restores the native diff")
local overlap = vim.deepcopy(saved_file_note)
overlap.agent_request_id, overlap.agent_requests, overlap.agent_status = nil, nil, nil
overlap.local_id, overlap.body, overlap.review_status = "overlap-unread", "Unread overlap", "Unread"
local overlap_state = vim.json.decode(table.concat(vim.fn.readfile(tree_state), "\n"))
overlap_state.comments[1].review_status = "Done"
table.insert(overlap_state.comments, overlap)
vim.fn.writefile({ vim.json.encode(overlap_state) }, tree_state)
review.refresh_visible()
local native_win = lib.get_current_view().cur_layout:get_main_win().id
api.nvim_set_current_win(native_win)
api.nvim_win_set_cursor(native_win, { 1, 0 })
local pick_overlap = false
vim.ui.select = function(items, opts, done)
  assert(opts.prompt == "Review threads at cursor" and #items == 3 and items[3].new_comment)
  assert(items[1].local_id == overlap.local_id, "Unread matches come first")
  pick_overlap = true
  done(nil)
end
press("C")
assert(pick_overlap and api.nvim_get_current_win() == native_win, "Cancel keeps native focus")
assert(result(tree, "continuous"))
assert(result(tree, "jump", file_note.id))
vim.ui.select = function(items, opts, done)
  if opts.prompt == "Review thread" then return done("Open conversation") end
  assert(opts.prompt == "Review threads at cursor" and #items == 3 and items[3].new_comment)
  assert(items[1].local_id == overlap.local_id, "Cancel did not acknowledge the unread match")
  done(items[2])
end
press("C")
assert(route.id == file_note.id, "Scrollview C can select the Done match")
vim.ui.select = function(items, opts, done)
  if opts.prompt == "Review thread" then return done("Edit private note") end
  done(items[1])
end
press("C")
assert(api.nvim_get_current_line() == "Unread overlap", "Edit targets the chosen note, not the first saved note")
vim.cmd("q!")
vim.ui.select = function(items, _, done) done(items[#items]) end
press("C")
assert(api.nvim_get_current_line() == "", "New comment opens an empty draft even when notes overlap")
vim.cmd("q!")
local legacy_id = "thread:" .. overlap.local_id
assert(request(tree, "submit_reply", legacy_id, nil, "Do not send this").error == "This thread does not accept replies")
local blocked = overlap_state.comments[2]
blocked.agent_status, blocked.agent_request_id = "blocked", "waiting-fixture"
blocked.agent_input = { method = "select", id = "prompt-1", title = "Which file?", options = { "A.lua", "B.lua" } }
vim.fn.writefile({ vim.json.encode(overlap_state) }, tree_state)
local blocked_id = "thread:" .. blocked.local_id
local blocked_thread = assert(vim.iter(result(tree, "snapshot").threads):find(function(row) return row.id == blocked_id end))
assert(blocked_thread.state == "Needs input")
assert(blocked_thread.messages[#blocked_thread.messages].body:find("- B.lua", 1, true))
vim.ui.select = function(items, opts, done)
  assert(opts.prompt == "Which file?")
  done(items[2])
end
assert(result(tree, "answer", blocked_id))
local control_path = vim.fs.dirname(tree_state) .. "/agent-controls/waiting-fixture.json"
assert(vim.wait(1000, function() return vim.fn.filereadable(control_path) == 1 end))
assert(vim.json.decode(vim.fn.readfile(control_path)[1]).value == "B.lua")
vim.ui.select = select
press("<leader><Tab>")
tree.dispose()
tree.close()
vim.cmd.DiffviewClose()
server.dispose()
server.close()
other.dispose()
other.close()
assert(api.nvim_tabpage_is_valid(tab) and api.nvim_tabpage_is_valid(other_tab))

local before_deletion = git("rev-parse", "HEAD")
local content = vim.fn.readfile(root .. "/a.lua")
vim.fn.writefile(vim.list_slice(content, 1, #content - 1), root .. "/a.lua")
local deletion = commit("Remove one line")
local _, removal, removal_state = open(before_deletion, deletion, "Deletion-only")
local removal_guide = result(removal, "snapshot").guide
local guide_section = removal_guide[2]
assert(removal_guide[1].noteable and guide_section.noteable)
assert(request(removal, "guide_note", guide_section.id).error)
local legacy_guide = vim.fn.filereadable(removal_state) == 1
  and vim.json.decode(vim.fn.readfile(removal_state)[1]) or { comments = {}, read_hunks = {} }
legacy_guide.guide_notes = { {
  local_id = "legacy-guide-note", guide_row = guide_section.id, guide_title = guide_section.label,
  body = "Explain the removed line.\nKeep the example short.",
} }
vim.fn.writefile({ vim.json.encode(legacy_guide) }, removal_state)
local guide_snapshot = result(removal, "snapshot")
assert(guide_snapshot.guide[2].note_count == 1 and guide_snapshot.guide[1].note_count == nil)
assert(vim.tbl_contains(guide_snapshot.guide[2].detail, "Keep the example short."))
local guide_note = assert(guide_snapshot.threads[1])
assert(guide_note.guide_note and not guide_note.jumpable and not guide_note.replyable)
assert(guide_snapshot.thread_tree[1].label == "Guide")
local saved = vim.json.decode(vim.fn.readfile(removal_state)[1])
assert(#saved.comments == 0 and #saved.guide_notes == 1 and next(saved.read_hunks) == nil)
assert(saved.guide_notes[1].guide_row == guide_section.id)
assert(result(removal, "toggle_done", guide_note.id).threads[1].state == "Done")
assert(result(removal, "snapshot").threads[1].state == "Done")
local deletion_hunk = removal_guide[3].id
assert(result(removal, "jump", deletion_hunk))
assert(vim.wait(2000, function()
  local view = lib.get_current_view()
  return view.cur_layout.a.id == api.nvim_get_current_win()
end, 20), "The normal deletion hunk opens on Before")
press(after_only_key)
press("]c")
local deletion_view = lib.get_current_view()
assert(vim.wait(2000, function() return deletion_view.cur_layout.b.id == api.nvim_get_current_win() end, 20))
local marks = api.nvim_buf_get_extmarks(0, api.nvim_create_namespace("DiffviewReviewAfterLabels"), 0, -1, { details = true })
assert(vim.iter(marks):any(function(mark)
  return mark[4].virt_text and mark[4].virt_text[1][1]:find("Removed lines", 1, true)
end), "A deletion-only hunk is visible as a marker on After")
press("<leader>.")
assert(result(removal, "snapshot").guide[3].viewed, "The deletion marker is a navigable hunk")
assert(result(removal, "continuous"))
local scroll_tab = api.nvim_get_current_tabpage()
press((vim.g.mapleader or "\\") .. "gdx")
assert(not api.nvim_tabpage_is_valid(scroll_tab) and not api.nvim_tabpage_is_valid(deletion_view.tabpage),
  "Close both Scrollview and the owning Diffview")
assert(api.nvim_tabpage_is_valid(tab) and api.nvim_tabpage_is_valid(other_tab))
removal.dispose()
removal.close()

local _, discussion, discussion_state = open(before_deletion, deletion, "Guide conversation", nil, "fixture-pi")
local discussion_dir = vim.fs.dirname(discussion_state)
local discussion_guide = discussion_dir .. "/guide.json"
local original_guide = vim.fn.readfile(discussion_guide)[1]
vim.fn.writefile({ vim.json.encode({ cwd = root, updated_at = vim.fn.localtime() * 1000 }) },
  discussion_dir .. "/review-service.json")
local selected = result(discussion, "snapshot").guide[2]
assert(result(discussion, "continuous"))
local function write_draft(text)
  local draft
  assert(vim.wait(1000, function()
    draft = vim.iter(api.nvim_tabpage_list_wins(0)):find(function(win)
      return vim.bo[api.nvim_win_get_buf(win)].buftype == "acwrite"
    end)
    return draft ~= nil
  end))
  api.nvim_set_current_win(draft)
  api.nvim_buf_set_lines(0, 0, -1, false, { text })
  vim.cmd.stopinsert()
  vim.cmd.wq()
  local restored = false
  vim.schedule(function() restored = true end)
  assert(vim.wait(1000, function() return restored end))
end
assert(result(discussion, "guide_ask", selected.id))
write_draft("Why does this work without the last line?")
local discussion_snapshot = result(discussion, "snapshot")
local thread = discussion_snapshot.threads[1]
assert(thread.guide_note and thread.guide_row == selected.id and thread.replyable and not thread.jumpable)
do
  local icon = require("utils.paper_icons")
  local guide_row = discussion_snapshot.guide[2]
  local badge = table.concat({ icon("progress", "unread"), icon("activity", "running"), icon("links", "conversation"), "1" }, " ")
  assert(guide_row.note_count == 1 and guide_row.note_badge == badge)
  assert(guide_row.unread == nil, "Guide rows should not draw a second unread dot")
end
assert(result(discussion, "guide_inline", selected.id).threads[1].id == thread.id)
local function queued_discussion()
  local document = vim.json.decode(vim.fn.readfile(discussion_state)[1])
  local note = document.guide_notes[1]
  assert(#document.comments == 0 and note.guide_row == selected.id)
  local queued = vim.json.decode(vim.fn.readfile(discussion_dir .. "/agent-requests/" .. note.agent_request_id .. ".json")[1])
  assert(queued.guide_thread and queued.base_oid == before_deletion and queued.head_oid == deletion)
  assert(queued.prompt:find(selected.id, 1, true) and not queued.prompt:find("Diff side:", 1, true))
  return queued
end
local function complete(queued, text)
  assert(require("utils.diffview_review_agent").enqueue(discussion_state, {
    request_id = queued.request_id, comment_id = queued.comment_id, status = "completed", body = text,
  }, "agent-replies"))
  review.process_agent_reply_artifacts()
end
complete(queued_discussion(), "The last line was unused.")
local answered = result(discussion, "snapshot").threads[1]
assert(answered.messages[2] and answered.messages[2].body == "The last line was unused.",
  "The reply is available while Scrollview is open")
assert(request(discussion, "submit_reply", thread.id, nil, "Explain how to check that.").result)
complete(queued_discussion(), "Check the return statement above it.")
assert(vim.fn.readfile(discussion_guide)[1] == original_guide)
assert(#vim.fn.glob(discussion_dir .. "/guide-requests/*.json", false, true) == 0)
local instruction = "Update the guide with that explanation."
assert(request(discussion, "submit_reply", thread.id, nil, instruction).result)
local queued = queued_discussion()
assert(queued.guide_instruction == instruction and queued.prompt:find(instruction, 1, true))
assert(#vim.fn.glob(discussion_dir .. "/guide-requests/*.json", false, true) == 0, "The main Pi service decides whether to queue a revision")
complete(queued, "Guide update queued in the main Pi session.")
assert(vim.fn.readfile(discussion_guide)[1] == original_guide, "Only the main Pi session writes the guide")
local updated = vim.json.decode(original_guide)
updated.chunks[1].summary = "The last line was unused. Check the return statement above it."
vim.fn.writefile({ vim.json.encode(updated) }, discussion_guide)
assert(vim.tbl_contains(result(discussion, "snapshot").guide[2].detail, updated.chunks[1].summary))
assert(result(discussion, "snapshot").threads[1].id == thread.id)
assert(result(discussion, "guide_ask", "overview"))
local overview_instruction = "Update the whole guide to explain the unchanged return value."
write_draft(overview_instruction)
local overview = vim.json.decode(vim.fn.readfile(discussion_state)[1]).guide_notes[2]
assert(overview.guide_row == "overview" and overview.guide_section == nil)
local overview_request = vim.json.decode(vim.fn.readfile(discussion_dir .. "/agent-requests/" .. overview.agent_request_id .. ".json")[1])
assert(overview_request.guide_thread and overview_request.guide_instruction == overview_instruction)
complete(overview_request, "Guide update queued in the main Pi session.")
local service_file = discussion_dir .. "/review-service.json"
vim.fn.writefile({ vim.json.encode({ cwd = root, updated_at = 0 }) }, service_file)
local discussion_hunk = result(discussion, "snapshot").guide[3]
assert(result(discussion, "jump", discussion_hunk.id))
comment("Does the removed line matter?")
local code_thread = assert(vim.iter(result(discussion, "snapshot").threads):find(function(row)
  return not row.guide_note
end))
local function code_request_path()
  local saved_code = vim.json.decode(vim.fn.readfile(discussion_state)[1]).comments[1]
  return discussion_dir .. "/agent-requests/" .. saved_code.agent_request_id .. ".json"
end
assert(vim.fn.filereadable(code_request_path()) == 0, "Offline conversations are not queued")
assert(code_thread.preview:find("Offline", 1, true))
vim.fn.writefile({ vim.json.encode({ cwd = root, updated_at = vim.fn.localtime() * 1000 }) }, service_file)
local follow_up = "Please check the effect of removing this line."
assert(request(discussion, "submit_reply", code_thread.id, nil, follow_up).result)
local code_request = vim.json.decode(vim.fn.readfile(code_request_path())[1])
assert(not code_request.guide_thread and code_request.prompt:find(follow_up, 1, true))
vim.fn.writefile({ vim.json.encode({
  comment_id = code_request.comment_id, request_id = code_request.request_id, status = "completed",
  body = "Fixed.", changes = { { path = "a.lua", line = 2, added = 2, removed = 1 } },
}) }, discussion_dir .. "/agent-replies/" .. code_request.comment_id .. "--" .. code_request.request_id .. ".json")
review.process_agent_reply_artifacts()
local answered = vim.iter(result(discussion, "snapshot").threads):find(function(row) return row.id == code_thread.id end)
assert(answered.preview:find("Answered") and answered.messages[#answered.messages].body:find("a.lua  +2  −1", 1, true))
assert(result(discussion, "jump_change", code_thread.id))
discussion.dispose()
discussion.close()

local branch_tab, branch_server = open(before_deletion, deletion, git("branch", "--show-current"), nil, nil, "branch")
assert(result(branch_server, "continuous"))
local scroll_tab = api.nvim_get_current_tabpage()
press("<leader>gdR")
assert(api.nvim_get_current_tabpage() == scroll_tab, "A no-op refresh must stay in Scrollview")
vim.fn.writefile({ "return 'Working-copy edit'" }, root .. "/a.lua")
press("<leader>gdR")
assert(vim.wait(4000, function()
  local owner = vim.t.review_first_pass_owner
  return owner and owner ~= branch_tab and servers[owner]
end, 20), "A working-copy refresh must reopen Scrollview")
local refreshed = servers[vim.t.review_first_pass_owner]
local snapshot = result(refreshed, "snapshot")
assert(snapshot.updating ~= false, "A stale Guide must not appear updated")
assert(snapshot.recent_count == 1 and vim.iter(snapshot.guide):any(function(row)
  return row.id:match("^hunk:") and row.recent
end), "Show the recent hunk while the Guide is stale")
branch_server.dispose()
branch_server.close()
refreshed.dispose()
refreshed.close()
print("diffview_review_tui: socket isolation, native guide actions, commit patch and comment round trip passed")
