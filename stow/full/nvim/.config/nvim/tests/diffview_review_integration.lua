-- Requires an installed Diffview. Run with -u NONE -i NONE and a local TMPDIR.
-- These checks exercise the native panel even when run from inside tmux.
vim.env.TMUX_PANE = nil
local repo = vim.fn.getcwd()
local plugin = vim.env.DIFFVIEW_PLUGIN or (vim.fn.stdpath("data") .. "/site/pack/core/opt/diffview.nvim")
assert(vim.fn.isdirectory(plugin) == 1, "Set DIFFVIEW_PLUGIN to the installed Diffview directory")
local root = vim.fn.tempname()
vim.fn.mkdir(root, "p")
vim.env.XDG_CACHE_HOME = root .. "/cache"
vim.opt.runtimepath:append(repo .. "/stow/full/nvim/.config/nvim")
vim.opt.runtimepath:append(plugin)
local function git(...)
  local args = { "git", "-C", root }
  vim.list_extend(args, { ... })
  local result = vim.fn.systemlist(args)
  assert(vim.v.shell_error == 0, table.concat(result, "\n"))
  return result[1]
end
local function commit(message)
  git("add", "-u")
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
    message
  )
  return git("rev-parse", "HEAD")
end
git("init", "-q")
git("config", "diff.suppressBlankEmpty", "true")
vim.fn.mkdir(root .. "/.github", "p")
vim.fn.writefile({
  "*.lua @ZiplineTeam/phoenix-reviewers",
  "/c.lua @ZiplineTeam/phoenix-physics-reviewers",
  "/b.lua @ZiplineTeam/phoenix-reviewers @other/team",
}, root .. "/.github/CODEOWNERS")
for _, path in ipairs({ "a.lua", "b.lua", "c.lua", "old.lua" }) do
  vim.fn.writefile({ "", "old", "tail" }, root .. "/" .. path)
end
vim.fn.writefile({ "fn pinned() -> bool {", "    true", "}" }, root .. "/context.rs")
git("add", ".")
local base = commit("base")
for _, path in ipairs({ "a.lua", "b.lua", "c.lua" }) do
  vim.fn.writefile({ "", "new", "tail" }, root .. "/" .. path)
end
git("mv", "old.lua", "renamed.lua")
local head = commit("head")
local path = root .. "/guide.json"
local diagram =
  { "    +------------------+", "    | PR flow fixture  |", "    +------------------+", "", "    Context: c.lua" }
local document = {
  context = { base_oid = base, head_oid = head },
  summary = "A concise takeaway.",
  behavior_change = { before = "Old marker.", after = "New marker." },
  diagram = diagram,
  core_code = {
    { label = "Source excerpt", title = "Before", code = { "old" }, sources = { "a.lua:2 at " .. base } },
    {
      label = "Source excerpt",
      title = "After",
      code = { "new" },
      sources = {
        "a.lua:2 at " .. head,
        { path = ".github/CODEOWNERS", side = "LEFT", revision = base, line = 1, end_line = 2 },
        { path = "context.rs", side = "LEFT", revision = base, line = 1, end_line = 2 },
        { path = "old.lua", side = "LEFT", revision = base, line = 2, end_line = 3 },
      },
    },
  },
  validation = { review_scope = "Fixture only.", gaps = { "Provider not exercised." } },
  files = {
    { path = "b.lua", reason = "inspect shared entry" },
    {
      path = "a.lua",
      reason = "inspect behavior",
      suggestions = {
        { id = "left", side = "LEFT", line = 2, body = "left question", category = "verification_gap", severity = "High" },
        { id = "file", line = vim.NIL, body = "file question" },
      },
    },
    { path = "renamed.lua", reason = "check rename" },
    { path = "c.lua", reason = "inspect downstream context" },
  },
}
local function write_guide()
  vim.fn.writefile({ vim.json.encode(document) }, path)
end
write_guide()
vim.cmd.cd(root)
vim.cmd.runtime("plugin/diffview.lua")
local review = require("utils.diffview_review")
require("diffview").setup({ use_icons = false, keymaps = review.diffview_keymaps() })
review.setup()
local legacy_path = root .. "/diffview-review.json"
vim.fn.writefile({ '{"comments":[{"file":"a.lua","line":2,"side":"RIGHT","body":"Migrated note"}]}' }, legacy_path)
vim.cmd("DiffviewOpen " .. base .. ".." .. head)
local migrated_path = vim.fs.joinpath(vim.fn.stdpath("state"), "diffview-review",
  vim.fn.sha256(vim.uv.fs_realpath(root)), "diffview-review.json")
assert(vim.wait(5000, function()
  review.refresh_visible()
  return vim.fn.filereadable(migrated_path) == 1
end, 20), "Opening a review without a guide migrates worktree state")
assert(vim.fn.filereadable(legacy_path) == 0)
assert(vim.json.decode(vim.fn.readfile(migrated_path)[1]).comments[1].body == "Migrated note")
vim.cmd.DiffviewClose()
local function open(head_oid, label)
  review.set_active_guide_context({
    repo = root,
    path = path,
    context_kind = "branch",
    base_oid = base,
    head_oid = head_oid,
    diffview_rev_arg = base .. ".." .. head_oid,
    assistant_name = "offline-fixture",
    review_label = label or "offline-fixture",
  })
  vim.cmd("DiffviewOpen " .. base .. ".." .. head_oid)
end
open(head)
local lib = require("diffview.lib")
assert(vim.wait(5000, function()
  local view = lib.get_current_view()
  return view and view.cur_entry and view.files:len() == 4 and view.cur_entry.layout:get_main_win()
end, 20))
local view = lib.get_current_view()
local function settle()
  vim.wait(200, function()
    return false
  end, 20)
end
local function await_file(path)
  assert(
    vim.wait(5000, function()
      if not view.cur_entry or view.cur_entry.path ~= path then
        return false
      end
      local count = 0
      for _, file in ipairs(view.cur_entry.layout:files()) do
        if file.bufnr and vim.api.nvim_buf_is_valid(file.bufnr) then
          local lines = vim.api.nvim_buf_get_lines(file.bufnr, 0, -1, false)
          local expected = file.symbol == "a" or path == "renamed.lua"
          if lines[2] == (expected and "old" or "new") then
            count = count + 1
          end
        end
      end
      return count == 2
    end, 20),
    "both revision buffers must load for " .. path
  )
  settle()
end
local function tab(previous)
  vim.api.nvim_set_current_win(view.panel.winid)
  local mapping = vim.fn.maparg(previous and "<S-Tab>" or "<Tab>", "n", false, true)
  assert(type(mapping.callback) == "function", "native Tab binding must be available")
  local key = vim.api.nvim_replace_termcodes(previous and "<S-Tab>" or "<Tab>", true, false, true)
  vim.api.nvim_feedkeys(key, "mx", false)
end
local function assert_order(expected)
  local paths, rendered = {}, {}
  for _, entry in ipairs(view.panel:ordered_file_list()) do
    table.insert(paths, entry.path)
  end
  for _, component in ipairs(view.panel.components.working.files) do
    table.insert(rendered, component.comp.context.path)
    local row = vim.api.nvim_buf_get_lines(view.panel.bufid, component.comp.lstart, component.comp.lstart + 1, false)[1]
    assert(row:find(component.comp.context.basename, 1, true), "panel row must render its ordered entry")
  end
  assert(vim.deep_equal(paths, expected), vim.inspect(paths))
  assert(vim.deep_equal(rendered, expected), "rendered rows must use the same order as Tab")
end
await_file("b.lua")
assert_order({ "b.lua", "a.lua", "renamed.lua", "c.lua" })
for _, file in ipairs(view.cur_entry.layout:files()) do
  vim.api.nvim_buf_call(file.bufnr, function()
    assert(vim.fn.maparg("<Tab>", "n", false, true).desc == "Next review hunk"
      and vim.fn.maparg("<S-Tab>", "n", false, true).desc == "Previous review hunk", "native code uses Tab for hunks")
  end)
end
tab()
await_file("a.lua")
tab(true)
await_file("b.lua")
tab()
await_file("a.lua")
local function focus(side)
  for _, win in ipairs(vim.api.nvim_tabpage_list_wins(0)) do
    for _, file in ipairs(view.cur_entry.layout:files()) do
      if file.symbol == side and file.bufnr == vim.api.nvim_win_get_buf(win) then
        vim.api.nvim_set_current_win(win)
        vim.api.nvim_win_set_cursor(win, { 2, 0 })
        return win
      end
    end
  end
  error("side is not visible")
end
local state_path = root .. "/diffview-review.json" -- Explicit guide in the fixture root.
local function state()
  return vim.json.decode(table.concat(vim.fn.readfile(state_path), "\n"))
end
local review_tab = vim.api.nvim_get_current_tabpage()
local refresh_review = review.refresh_review
local review_refreshed = false
review.refresh_review = function()
  review_refreshed = true
end
vim.api.nvim_feedkeys((vim.g.mapleader or "\\") .. "gdr", "mx", false)
review.refresh_review = refresh_review
assert(review_refreshed, "gdr reloads the review in a pinned review view")
local pinned_win = focus("b")
local pinned_buffer = vim.api.nvim_win_get_buf(pinned_win)
local pinned_lines = vim.api.nvim_buf_get_lines(pinned_buffer, 0, -1, false)
local pinned_path = view.cur_entry.path
local working_path = root .. "/" .. pinned_path
local working_lines = vim.fn.readfile(working_path)
vim.fn.writefile({ "local edit, not part of the pinned diff" }, working_path)
vim.cmd.edit()
assert(
  vim.deep_equal(vim.api.nvim_buf_get_lines(pinned_buffer, 0, -1, false), pinned_lines),
  ":edit keeps the pinned source"
)
assert(not vim.bo[pinned_buffer].modifiable)
vim.fn.writefile(working_lines, working_path)
local navigation = require("utils.diffview_review_navigation")
local snapshot = { root = root, view = view, base = base, head = head, entries = {} }
for _, entry in ipairs(view.panel:ordered_file_list()) do
  table.insert(snapshot.entries, { path = entry.path, entry = entry })
end
local function jump(path, side, last)
  return navigation.open(snapshot, { path = path, side = side, line = 2, end_line = last or 2 })
end
for _, side in ipairs({ "LEFT", "RIGHT" }) do
  assert(jump("a.lua", side))
  assert(vim.wait(3000, function()
    return vim.api.nvim_get_current_line() == (side == "LEFT" and "old" or "new")
      and vim.api.nvim_win_get_cursor(0)[1] == 2
  end, 20), "source jumps select the correct pinned side")
end
local before_invalid = vim.api.nvim_get_current_win()
jump("a.lua", "RIGHT", 999)
settle()
assert(vim.api.nvim_get_current_win() == before_invalid, "invalid ranges do not steal focus")
assert(jump("old.lua", "LEFT"))
assert(vim.wait(3000, function()
  return view.cur_entry.path == "renamed.lua" and vim.api.nvim_get_current_line() == "old"
end, 20), "base references follow the old path of a renamed file")
local target_namespace = vim.api.nvim_create_namespace("diffview_review_target")
assert(
  #vim.api.nvim_buf_get_extmarks(0, target_namespace, 0, -1, {}) == 0,
  "native diff source links do not add a second gutter marker"
)
view.right.commit = base
local before_stale = view.cur_entry
assert(not jump("a.lua", "RIGHT"))
assert(view.cur_entry == before_stale)
view.right.commit = head
jump(".github/CODEOWNERS", "LEFT")
local continued_reviewing = focus("b")
settle()
assert(
  vim.api.nvim_get_current_tabpage() == review_tab and vim.api.nvim_get_current_win() == continued_reviewing,
  "late source reads cannot take focus after the reviewer moves on"
)
assert(navigation.open(snapshot, { path = "context.rs", side = "LEFT", line = 1, end_line = 2 }))
assert(vim.wait(3000, function()
  return vim.api.nvim_buf_get_name(0):match("^review%-source://") ~= nil
end, 20))
assert(vim.api.nvim_get_current_tabpage() == review_tab)
assert(vim.api.nvim_get_current_line() == "fn pinned() -> bool {")
assert(not vim.bo.modifiable and vim.bo.filetype == "rust" and vim.bo.buftype == "nofile")
assert(
  vim.treesitter.highlighter.active[vim.api.nvim_get_current_buf()] or vim.fn.synID(1, 1, 1) ~= 0,
  "pinned Rust snapshots use Tree-sitter or built-in Rust syntax"
)
assert(vim.wo.number and not vim.wo.wrap)
local marks = vim.api.nvim_buf_get_extmarks(0, target_namespace, 0, -1, { details = true })
assert(
  vim.iter(marks):any(function(mark)
    return vim.trim(mark[4].sign_text or "") == "▎"
  end),
  "standalone snapshots retain the target gutter marker"
)
assert(
  vim.iter(marks):any(function(mark)
    return mark[4].hl_group == "DiffviewReviewSourceRange"
  end),
  "standalone snapshots retain the range highlight"
)
vim.api.nvim_feedkeys("q", "mx", false)
assert(vim.api.nvim_get_current_tabpage() == review_tab)
assert(jump("a.lua", "RIGHT"))
assert(vim.wait(3000, function()
  return view.cur_entry.path == "a.lua" and vim.api.nvim_get_current_line() == "new"
end, 20))
local original_state = state()
local suggestion = assert(vim.iter(original_state.comments):find(function(comment)
  return comment.guide_id == "guide:suggestion:a.lua:left"
end))
local badge, hl = require("utils.diffview_review_format").thread_badge(suggestion)
assert(suggestion.category == "verification_gap" and badge == "… Needs a check · High" and hl == "DiffviewReviewGuideHigh")
local with_attention = vim.deepcopy(original_state)
vim.list_extend(with_attention.comments, {
  {
    local_id = "ui-unread",
    file = "a.lua",
    side = "RIGHT",
    line = 2,
    body = "Explain new marker\nwith more context",
    agent_request_id = "offline-unread",
    agent_status = "completed",
    agent_unread = true,
    replies = { { author = "pi", body = "Offline answer", request_id = "offline-unread" } },
  },
  {
    local_id = "ui-input",
    file = "a.lua",
    side = "LEFT",
    line = 2,
    end_line = 3,
    body = "Explain old marker",
    agent_request_id = "offline-input",
    agent_status = "blocked",
    agent_input = { id = "offline-question", method = "confirm", title = "Inspect more?" },
  },
  {
    source = "github",
    github_id = "ui-github",
    file = "a.lua",
    file_level = true,
    author = "alice",
    body = "Full imported question\nwith its second line",
    github_url = "https://example.invalid/comment/1",
    replies = { { author = "bob", body = "A GitHub reply" } },
  },
  {
    file = "a.lua",
    side = "RIGHT",
    line = 2,
    end_line = 2,
    body = "Legacy question\nwith full local context",
    created_at = "2026-01-01T00:00:00Z",
  },
})
vim.fn.writefile(
  { vim.json.encode({ cwd = root, updated_at = vim.fn.localtime() * 1000 }) },
  root .. "/review-service.json"
)
vim.fn.writefile({ vim.json.encode(with_attention) }, state_path)
review.refresh_visible()
for _, file in ipairs(view.cur_entry.layout:files()) do
  for _, mark in ipairs(vim.api.nvim_buf_get_extmarks(
    file.bufnr, vim.api.nvim_create_namespace("diffview_review"), 0, -1, { details = true }
  )) do
    assert(not mark[4].virt_lines and not mark[4].virt_text, "Comments must not render inside the diff")
  end
end
local tail_rows = {}
for _, win in ipairs(vim.api.nvim_tabpage_list_wins(0)) do
  if vim.wo[win].diff then
    tail_rows[#tail_rows + 1] = vim.fn.screenpos(win, 3, 1).row
  end
end
assert(#tail_rows == 2 and tail_rows[1] > 0 and tail_rows[1] == tail_rows[2], "source below the comment stays aligned")
local previous_win = vim.api.nvim_get_current_win()
local right = assert(vim.iter(vim.api.nvim_tabpage_list_wins(0)):find(function(win)
  return vim.wo[win].diff
    and vim.b[vim.api.nvim_win_get_buf(win)].diffview_review_previews ~= nil
    and vim.fn.getbufline(vim.api.nvim_win_get_buf(win), 2)[1] == "new"
end))
vim.api.nvim_set_current_win(right)
vim.api.nvim_win_set_cursor(right, { 2, 0 })
vim.api.nvim_exec_autocmds("CursorHold", {})
local bubble = vim.iter(vim.api.nvim_tabpage_list_wins(0)):find(function(win)
  local config = vim.api.nvim_win_get_config(win)
  return config.relative ~= "" and not config.focusable
end)
assert(not bubble, "inline comment previews stay disabled")
vim.api.nvim_set_current_win(previous_win)
local format = require("utils.diffview_review_format")
assert(format.thread_preview({ body = "Note" }).icon == "󰌾")
assert(format.thread_preview({ source = "github", body = "Question: Is this safe?" }).icon == "")
for i, level in ipairs({ "critical", "medium", "low", "info" }) do
  local title, hl, icon = format.thread_badge({ body = "Verification gap: add coverage", severity = level })
  local expected = ({ "High", "Medium", "Low", "Info" })[i]
  assert(title == "… Needs a check · " .. expected and icon == "…" and hl == "DiffviewReviewGuide" .. expected)
end
assert(format.comment_preview({ body = "界界界" }, 5) == "界界…", "truncation preserves wide characters")
vim.fn.writefile({ vim.json.encode(original_state) }, state_path)
review.refresh_visible()
review.open_review_source()
assert(vim.api.nvim_get_current_tabpage() ~= review_tab, "matching source opens outside the pinned diff")
assert(vim.api.nvim_buf_get_name(0) == root .. "/a.lua", "LSP uses the real checked-out source path")
assert(vim.api.nvim_win_get_cursor(0)[1] == 2, "source navigation preserves the selected line")
vim.cmd.tabclose()
assert(vim.api.nvim_get_current_tabpage() == review_tab)
focus("a")
review.open_review_source()
assert(vim.api.nvim_get_current_tabpage() == review_tab, "historical navigation must not silently use HEAD")
focus("b")
vim.fn.writefile({ "", "dirty", "tail" }, root .. "/a.lua")
review.open_review_source()
assert(vim.api.nvim_get_current_tabpage() == review_tab, "dirty source cannot claim to match the pinned revision")
vim.fn.writefile({ "", "new", "tail" }, root .. "/a.lua")
focus("a")
vim.ui.select = function(items, _, callback)
  for _, item in ipairs(items) do
    if item.comment.body == "left question" then
      callback(item)
      return
    end
  end
  error("left guide question not found")
end
review.resolve_comment({ line = 2 })
assert(state().comments[1].resolved)
local right = focus("b")
review.delete_comment({ line = 3 })
assert(#state().comments == 1)
review.add_comment({ line = 2, end_line = 3 })
review.refresh_visible()
assert(vim.wo.winbar == "", "A review refresh must not add a winbar to the comment editor")
vim.api.nvim_buf_set_lines(0, 0, -1, false, { "saved draft" })
vim.cmd("write")
local draft
for _, comment in ipairs(state().comments) do
  if comment.body == "saved draft" then
    draft = comment
  end
end
assert(draft and draft.anchor_status == "anchored" and draft.agent_request_id)
local _, _, draft_icon = format.thread_badge(draft)
assert(draft.anchor.original.line == 2 and draft.anchor.original.end_line == 3)
local draft_signs = vim.api.nvim_buf_get_extmarks(
  vim.api.nvim_win_get_buf(right), vim.api.nvim_create_namespace("diffview_review"), 0, -1, { details = true }
)
assert(vim.iter(draft_signs):any(function(mark)
  return mark[2] == 1 and vim.trim(mark[4].sign_text or "") == "╭" .. draft_icon
end), "native Diffview starts the rounded comment range")
assert(vim.iter(draft_signs):any(function(mark)
  return mark[2] == 2 and vim.trim(mark[4].sign_text or "") == "╰"
end), "native Diffview closes the rounded comment range")
assert(
  vim.deep_equal(draft.anchor.original.text, { "new", "tail" }),
  "the draft anchors to pinned source, not its editor"
)
-- Saved data from the retired file-progress controls remains readable.
local legacy = state()
legacy.viewed["a.lua"] = true
vim.fn.writefile({ vim.json.encode(legacy) }, state_path)
review.refresh_visible()
-- Working-tree ownership must not affect the immutable review.
vim.fn.writefile({ "* @nobody" }, root .. "/.github/CODEOWNERS")
review.toggle_ownership_filter()
assert(vim.wait(5000, function()
  return view.files:len() == 3
end, 20))
await_file("a.lua")
for _, entry in ipairs(view.panel:ordered_file_list()) do
  assert(entry.path ~= "c.lua")
  if entry.path == "renamed.lua" then
    assert(entry.oldpath == "old.lua", "filter must preserve rename pairs")
  end
end
assert(view.review_scope.enabled and state().viewed["a.lua"])
assert_order({ "b.lua", "a.lua", "renamed.lua" })
assert(vim.w[right].diffview_review_code_bar.text:find("After", 1, true))
local cursor = vim.api.nvim_win_get_cursor(right)
local notifications, original_notify = {}, vim.notify
vim.notify = function(message, ...)
  table.insert(notifications, message)
  original_notify(message, ...)
end
vim.fn.writefile(
  { vim.json.encode({ cwd = root, updated_at = vim.fn.localtime() * 1000 }) },
  root .. "/review-service.json"
)
view.right.commit = base
assert(not review.request_guide("generate"), "a changed Diffview comparison cannot generate a guide for stale context")
view.right.commit = head
assert(review.request_guide("refine", "Explain the changed marker\nand keep the code comparison."))
local request_path = vim.fn.glob(root .. "/guide-requests/*.json", false, true)[1]
local request = vim.json.decode(table.concat(vim.fn.readfile(request_path), "\n"))
assert(
  request.root == root and request.base_oid == base and request.head_oid == head,
  "guide requests preserve the visible immutable boundary"
)
assert(
  request.action == "refine" and request.body:find("\nand keep", 1, true),
  "the main guide request preserves focused multiline feedback"
)
-- Simulate Pi atomically updating the guide during conversation.
document.summary = "Updated understanding."
document.core_code[2].code = { "new", "tail" }
document.files = { document.files[2], document.files[3], document.files[1], document.files[4] }
local temp = path .. ".tmp"
vim.fn.writefile({ vim.json.encode(document) }, temp)
assert((vim.uv or vim.loop).fs_rename(temp, path))
assert(vim.wait(2500, function()
  return view.panel:ordered_file_list()[1].path == "a.lua"
end, 20), "guide order reloads through agent polling")
assert(view.cur_entry.path == "a.lua" and vim.deep_equal(vim.api.nvim_win_get_cursor(right), cursor))
assert_order({ "a.lua", "renamed.lua", "b.lua" })
assert(state().viewed["a.lua"] and view.review_scope.enabled and #state().comments == 2)
assert(table.concat(notifications, "\n"):find("review order updated", 1, true))
vim.notify = original_notify
review.toggle_ownership_filter()
assert(vim.wait(5000, function()
  return view.files:len() == 4
end, 20))
await_file("a.lua")
assert(state().viewed["a.lua"] and state().comments[2].body == "saved draft")
assert_order({ "a.lua", "renamed.lua", "b.lua", "c.lua" })
focus("b")
tab()
await_file("renamed.lua")
tab()
await_file("b.lua")
tab()
await_file("c.lua")
tab()
await_file("a.lua")
tab(true)
await_file("c.lua")
-- Toggling while the current file is excluded must leave a valid diff layout.
review.toggle_ownership_filter()
assert(vim.wait(5000, function()
  return view.files:len() == 3 and view.cur_entry.path ~= "c.lua"
end, 20))
settle()
review.clear_active_guide_context()
vim.cmd.DiffviewClose()
settle()
-- Start without guidance: native order first, then adopt the late guide without moving the diff.
vim.fn.delete(path)
open(head)
view = lib.get_current_view()
await_file("a.lua")
assert_order({ "a.lua", "b.lua", "c.lua", "renamed.lua" })
tab()
await_file("b.lua")
tab(true)
await_file("a.lua")
right = focus("b")
cursor = vim.api.nvim_win_get_cursor(right)
write_guide()
assert(vim.wait(2500, function()
  return view.panel.listing_style == "list"
end, 20))
assert_order({ "a.lua", "renamed.lua", "b.lua", "c.lua" })
assert(view.cur_entry.path == "a.lua" and vim.deep_equal(vim.api.nvim_win_get_cursor(right), cursor))
assert(state().viewed["a.lua"] and #state().comments == 2)
tab()
await_file("renamed.lua")
-- A native refresh must retain guide order and the same current entry.
local updated = false
view:update_files(function(err)
  assert(not err, "native refresh must succeed")
  updated = true
end)
assert(vim.wait(5000, function()
  return updated
end, 20))
await_file("renamed.lua")
assert_order({ "a.lua", "renamed.lua", "b.lua", "c.lua" })
review.clear_active_guide_context()
vim.cmd.DiffviewClose()
settle()
-- Ignore a legacy saved Phoenix scope, including at a head with no Phoenix files.
local saved = state()
saved.ownership_filter = "phoenix"
vim.fn.writefile({ vim.json.encode(saved) }, state_path)
local empty_head = commit("ownership changes")
document.context.head_oid = empty_head
write_guide()
open(empty_head)
view = lib.get_current_view()
assert(vim.wait(5000, function()
  return view.review_scope and not view.review_scope.enabled and view.files:len() == 5
end, 20), "A new review starts in All scope")
await_file("a.lua")
assert(review.toggle_ownership_filter())
assert(vim.wait(5000, function()
  return view.review_scope.enabled and view.files:len() == 0
end, 20))
settle()
assert(state().viewed["a.lua"] and #state().comments == 2)
review.clear_active_guide_context()
vim.cmd.DiffviewClose()
settle()
-- Missing rules must fall back to the full diff, not silently hide every file.
vim.fn.delete(root .. "/.github/CODEOWNERS")
local missing_head = commit("remove ownership rules")
document.context.head_oid = missing_head
write_guide()
open(missing_head)
view = lib.get_current_view()
assert(vim.wait(5000, function()
  return view.review_scope and not view.review_scope.enabled and view.files:len() == 5
end, 20))
await_file("a.lua")
assert(not review.toggle_ownership_filter() and not view.review_scope.enabled)
assert(state().viewed["a.lua"] and #state().comments == 2)
review.clear_active_guide_context()
vim.cmd.DiffviewClose()
settle()
-- Advance from the existing review after amending its local branch.
local branch = git("branch", "--show-current")
open(missing_head, branch)
view = lib.get_current_view()
assert(vim.wait(5000, function()
  return view.initialized
end, 20))
settle()
local pinned_tab = view.tabpage
vim.fn.writefile({ "", "agent edit", "tail" }, root .. "/a.lua")
local chunks = require("utils.diffview_review_chunks")
local before = assert(chunks.inventory(root, base, missing_head))
local saved = state()
saved.read_hunks = {}
for _, hunk in ipairs(before.hunks) do
  saved.read_hunks[hunk.id] = true
end
local anchors = require("utils.diffview_review_anchor")
saved.comments = {
  {
    local_id = "amended-thread",
    file = "a.lua",
    side = "RIGHT",
    line = 2,
    body = "Old comment",
    replies = { { body = "Keep this reply" } },
    anchor = anchors.capture(
      { "", "new", "tail" },
      { path = "a.lua", side = "RIGHT", line = 2, commit_sha = missing_head }
    ),
  },
}
vim.fn.writefile({ vim.json.encode(saved) }, root .. "/diffview-review.json")
git("add", "a.lua")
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
  "--amend",
  "--no-edit",
  "-q"
)
local amended = git("rev-parse", "HEAD")
vim.fn.maparg("<leader>gdR", "n", false, true).callback()
assert(not vim.api.nvim_tabpage_is_valid(pinned_tab))
local advanced = lib.get_current_view()
assert(advanced.left.commit == base and advanced.right.commit == amended)
assert(vim.wait(5000, function()
  return advanced.initialized
end, 20))
local new_state = state()
assert(new_state.comments[1].anchor_status == "stale" and new_state.comments[1].replies[1].body == "Keep this reply")
assert(new_state.comments[1].anchor.original.commit_sha == missing_head and not new_state.viewed["a.lua"])
for _, hunk in ipairs(assert(chunks.inventory(root, base, amended)).hunks) do
  assert((new_state.read_hunks[hunk.id] == true) == (hunk.path ~= "a.lua"), hunk.path)
  assert(not advanced.review_recent[hunk.id], "Committed edits are not recent")
end
assert(
  vim.wait(5000, function()
    for _, request in ipairs(vim.fn.glob(root .. "/guide-requests/*.json", false, true)) do
      local queued = vim.json.decode(vim.fn.readfile(request)[1])
      if queued.head_oid == amended then
        return queued.action == "refine" and queued.body:find("a.lua", 1, true)
      end
    end
  end, 20),
  "Guide update must request only affected guidance on the new boundary"
)
settle()
local agent = require("utils.diffview_review_agent")
assert(agent.guide_status(root .. "/diffview-review.json", advanced.review_guide_request).status == "queued")
local reply_dir = root .. "/guide-replies"
vim.fn.mkdir(reply_dir, "p")
vim.fn.writefile({ vim.json.encode({ status = "completed", head_oid = amended }) },
  reply_dir .. "/" .. advanced.review_guide_request .. ".json")
for _, file in advanced.files:iter() do
  if file.path == "a.lua" then advanced:set_file(file, true); break end
end
assert(vim.wait(5000, function()
  return advanced.cur_entry and advanced.cur_entry.path == "a.lua" and advanced.cur_entry.opened
end, 20))
vim.fn.writefile({ "staged version" }, root .. "/a.lua")
git("add", "a.lua")
vim.fn.writefile({ "working version" }, root .. "/a.lua")
local index = git("diff", "--cached")
assert(review.advance_review())
local preview = lib.get_current_view()
local snapshot = preview.right.commit
assert(preview.left.commit == base and snapshot ~= amended and preview.review_working_copy)
assert(git("show", snapshot .. ":a.lua") == "working version")
assert(git("rev-parse", "HEAD") == amended and git("diff", "--cached") == index)
assert(require("utils.diffview_review_advance").working_head(root, amended) == snapshot)
assert(vim.wait(5000, function()
  return preview.cur_entry and preview.cur_entry.path == "a.lua" and preview.cur_entry.opened
end, 20))
settle()
review.clear_active_guide_context()
vim.cmd.DiffviewClose()
settle()
vim.cmd.cd(repo)
-- Diffview's VimLeavePre logger still needs the isolated cache; Neovim cleans its temp directory.
print("diffview_review_integration: all tests passed")
