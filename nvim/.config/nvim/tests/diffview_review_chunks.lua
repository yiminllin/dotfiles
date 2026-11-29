-- SETUP: Real Git fixtures separate same-file/cross-file hunks and unequal revision lengths.
local repo = vim.fn.getcwd()
local plugin = vim.env.DIFFVIEW_PLUGIN or (vim.fn.stdpath("data") .. "/lazy/diffview.nvim")
vim.opt.runtimepath:append(repo .. "/nvim/.config/nvim")
vim.opt.runtimepath:append(plugin)
local root = vim.fn.tempname()
vim.fn.mkdir(root, "p")
vim.env.XDG_CACHE_HOME = root .. "/cache"
local function git(...)
  local args = { "git", "-C", root }
  vim.list_extend(args, { ... })
  local result = vim.system(args, { text = true }):wait()
  assert(result.code == 0, result.stderr)
  return vim.trim(result.stdout)
end
local function commit(label)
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
    label
  )
  return git("rev-parse", "HEAD")
end
local function write(path, lines)
  vim.fn.writefile(lines, root .. "/" .. path)
end
git("init", "-q")
git("config", "diff.suppressBlankEmpty", "true")
git("config", "core.filemode", "true")
vim.fn.mkdir(root .. "/.github", "p")
write(".github/CODEOWNERS", { "*.lua @ZiplineTeam/phoenix-reviewers", "b.lua @other/team" })
local source = {}
for number = 1, 90 do
  source[number] = "local value_" .. number .. " = " .. number
end
write("a.lua", source)
write("b.lua", { "old_b()" })
write("old name.lua", { "unchanged()" })
write("empty.txt", {})
git("add", ".")
local base = commit("base")
source[10], source[60] = "local value_10 = 1000", "local value_60 = 6000"
write("a.lua", source)
assert(vim.uv.fs_chmod(root .. "/a.lua", 493))
write("b.lua", { "new_b()", "prepare()", "complete()" })
git("mv", "old name.lua", "new name.lua")
git("rm", "empty.txt")
local head = commit("head")
local chunks = require("utils.diffview_review_chunks")
-- TEST: Partition the pinned inventory, then exercise the same ranges in real Diffview.
local catalog, err = chunks.inventory(root, base, head)
assert(catalog, err) -- VERIFY: Later ownership/progress checks use Git-derived identities.
assert(#catalog.hunks == 5, "two separated hunks, one b.lua hunk, deletion and rename")
assert(vim.deep_equal(catalog, chunks.inventory(root, base, head)), "hunk identity is deterministic")
local a, b, metadata = {}, nil, {}
for _, hunk in ipairs(catalog.hunks) do
  if hunk.path == "a.lua" then
    table.insert(a, hunk)
  elseif hunk.path == "b.lua" then
    b = hunk
  else
    table.insert(metadata, hunk.id)
  end
end
assert(#a == 2 and a[1].right_start == 7 and a[2].right_start == 57)
assert(chunks.jump_source(a[1], catalog).line == 10 and chunks.jump_source(a[2], catalog).line == 60)
assert(a[1].file_change:find("100755", 1, true), "code hunks retain their accompanying file-attribute change")
for _, hunk in ipairs(catalog.hunks) do
  if hunk.path == "empty.txt" then
    assert(hunk.kind == "file" and chunks.source(hunk).side == "LEFT")
  end
end
local hidden = chunks.hidden_ranges({ a[1] }, "a.lua", "RIGHT", 90)
assert(vim.deep_equal(hidden, { { 1, 6 }, { 14, 90 } }), "focus hides the other hunk, retaining pinned line numbers")
assert(not chunks.hidden_ranges({ a[1] }, "a.lua", "RIGHT", 1), "unloaded or invalid ranges must not be clamped")
local document = {
  context = { base_oid = base, head_oid = head },
  summary = "Two mechanisms in one file.",
  diagram = { "entry → configuration → runtime" },
  core_code = {
    {
      id = "runtime",
      label = "Source excerpt",
      title = "PR entry point",
      code = { "new_b()" },
      sources = { { path = "b.lua", side = "RIGHT", line = 1, revision = head } },
    },
  },
  files = {
    {
      path = "a.lua",
      suggestions = {
        { id = "runtime-question", side = "RIGHT", line = 60, body = "Question: Is value_60 validated?" },
      },
    },
    { path = "b.lua" },
    { path = "empty.txt" },
    { path = "new name.lua" },
  },
  chunks = {
    {
      id = "configuration",
      title = "1. Configuration",
      summary = "Change value_10 and its caller.",
      relationship = "Entry → [Configuration] → Runtime",
      diagram = { "new_b → value_10" },
      hunks = { b.id, a[1].id },
      checks = { "Check the caller contract" },
    },
    {
      id = "runtime",
      title = "Runtime",
      summary = "Change value_60 without changing value_10 again.",
      depends_on = { "configuration" },
      hunks = { a[2].id },
      core_code = {
        {
          id = "1",
          label = "Source excerpt",
          title = "value_60 at head",
          code = { source[60] },
          sources = { { path = "a.lua", side = "RIGHT", line = 60, revision = head } },
        },
      },
    },
    {
      id = "support",
      title = "Supporting changes",
      summary = "Rename a file and remove an empty file.",
      depends_on = { "runtime" },
      depth = "skim",
      hunks = metadata,
    },
  },
}
local plan = assert(chunks.plan(catalog, document))
assert(plan.owner[a[1].id] ~= plan.owner[a[2].id], "one file can belong to multiple semantic chunks")
for _, kind in ipairs({ "missing", "duplicate", "unknown", "boundary", "dependency" }) do
  local invalid = vim.deepcopy(document)
  if kind == "missing" then
    table.remove(invalid.chunks[1].hunks)
  elseif kind == "duplicate" then
    table.insert(invalid.chunks[2].hunks, a[1].id)
  elseif kind == "unknown" then
    invalid.chunks[1].hunks[1] = "invented"
  elseif kind == "boundary" then
    invalid.context.head_oid = base
  else
    invalid.chunks[1].depends_on = { "runtime" }
  end
  assert(not chunks.plan(catalog, invalid), "reject " .. kind .. " plans")
end
local guide_path = root .. "/guide.json"
local function save_guide()
  write("guide.json", { vim.json.encode(document) })
end
save_guide()
vim.cmd.cd(root)
vim.cmd.runtime("plugin/diffview.lua")
local review = require("utils.diffview_review")
require("diffview").setup({
  use_icons = false,
  keymaps = review.diffview_keymaps(),
  default_args = { DiffviewOpen = { "--imply-local" } },
})
review.setup()
review.set_active_guide_context({
  repo = root,
  path = guide_path,
  base_oid = base,
  head_oid = head,
  diffview_rev_arg = base .. ".." .. head,
  assistant_name = "fixture",
})
assert(git("rev-parse", "HEAD") == head)
vim.cmd("DiffviewOpen --imply-local=false " .. base .. ".." .. head)
local view = require("diffview.lib").get_current_view()
assert(view.left.commit == base and view.right.commit == head, "review keeps checkout HEAD pinned")
assert(vim.wait(3000, function()
  return view.cur_entry and view.cur_entry.opened
end))
review.refresh_visible()
local workspace = view.review_chunks
assert(workspace and workspace.plan and #workspace.plan.chunks == 3, workspace and workspace.error)
assert(
  vim.wait(3000, function()
    return workspace.active == "configuration"
      and view.cur_entry
      and view.cur_entry.opened
      and view.cur_entry.path == "b.lua"
  end),
  "a new review focuses its first section"
)
assert(vim.fn.filereadable(root .. "/review-hunks.json") == 1, "Pi receives the exact immutable inventory")
local function source_window(side)
  local result
  for _, file in ipairs(view.cur_entry.layout:files()) do
    if (file.symbol == "a" and "LEFT" or "RIGHT") == side and file.bufnr then
      for _, win in ipairs(vim.api.nvim_tabpage_list_wins(0)) do
        if vim.api.nvim_win_get_buf(win) == file.bufnr then
          result = win
        end
      end
    end
  end
  return result
end
local function at_hunk(chunk_id, hunk)
  review.chunk_action("open", { chunk_id = chunk_id, hunk_id = hunk.id })
  assert(
    vim.wait(3000, function()
      local win = source_window("RIGHT")
      return view.cur_entry.path == hunk.path
        and view.cur_entry.opened
        and win
        and vim.api.nvim_get_current_win() == win
        and vim.api.nvim_win_get_cursor(win)[1] == chunks.jump_source(hunk, workspace.catalog).line
    end),
    "wait for the exact pinned hunk: "
      .. vim.inspect({
        wanted = hunk.path,
        actual = view.cur_entry.path,
        opened = view.cur_entry.opened,
        current = vim.api.nvim_get_current_win(),
        right = source_window("RIGHT"),
        scope = view.review_scope.enabled,
        line = source_window("RIGHT") and vim.api.nvim_win_get_cursor(source_window("RIGHT"))[1],
      })
  )
  review.refresh_visible()
end
local state_module = require("utils.diffview_review_state")
local ctx = { root = root, state_path = root .. "/diffview-review.json", view = view }
-- Section progress is written through the same actions used by the TUI.
assert(review.chunk_action("viewed", { chunk_id = "configuration" }))
assert(chunks.read_count(plan.chunks[1].hunks, state_module.load(ctx, error)) == 2)
assert(not state_module.load(ctx, error).read_hunks[a[2].id])
assert(review.chunk_action("unviewed", { chunk_id = "configuration" }))
assert(chunks.read_count(plan.chunks[1].hunks, state_module.load(ctx, error)) == 0)
at_hunk("configuration", b)
assert(
  vim.api.nvim_buf_line_count(vim.api.nvim_get_current_buf()) == 3,
  "unequal before/after hunk lengths remain intact"
)
at_hunk("configuration", a[1])
local win = source_window("RIGHT")
assert(vim.api.nvim_win_call(win, function()
  return vim.fn.foldclosed(60)
end) >= 0, "the other semantic chunk is folded, not displayed as part of this review")
assert(vim.api.nvim_win_call(win, function()
  return vim.fn.foldclosed(10)
end) == -1)
assert(
  vim.api.nvim_buf_get_lines(vim.api.nvim_win_get_buf(win), 59, 60, false)[1] == source[60],
  "underlying revision buffers remain intact"
)
local paths = {}
for _, entry in ipairs(view.panel:ordered_file_list()) do
  table.insert(paths, entry.path)
end
assert(vim.deep_equal(paths, { "b.lua", "a.lua" }), "file panel follows the active chunk, not the full PR")
local function toggle_hunk()
  vim.api.nvim_feedkeys((vim.g.mapleader or "\\") .. "gdv", "mx", false)
end
assert(vim.w[win].diffview_review_code_bar.text:find("%#DiffviewReviewWinbarUnviewed# ○ ", 1, true))
toggle_hunk()
local state = state_module.load(ctx, error)
assert(state.read_hunks[a[1].id] and not state.viewed["a.lua"], "hunk progress is not whole-file progress")
assert(chunks.read_count(plan.chunks[1].hunks, state) == 1)
local winbar = vim.w[win].diffview_review_code_bar.text
assert(winbar:match("Sec.-0/3") and winbar:match("Hunks.-1/5"), "both totals are visible while reading the diff")
if vim.api.nvim_win_get_width(win) >= 39 then
  assert(winbar:match("Sec[^·]*|") and winbar:match("Hunks[^·]*|"), winbar)
end
assert(chunks.progress_bar(1, 3, 4, nil, 0) == "[|█---] 1/3")
assert(chunks.progress_bar(1, 3, 4, nil, 2) == "[█-|--] 1/3")
local rail = vim.api.nvim_buf_get_extmarks(
  vim.api.nvim_win_get_buf(win),
  vim.api.nvim_create_namespace("diffview_review"),
  0,
  -1,
  { details = true }
)
local viewed_rows = vim.tbl_map(function(line)
  return line - 1
end, catalog.changed_lines[a[1].id].RIGHT)
local double_rows = {}
for _, mark in ipairs(rail) do
  if vim.trim(mark[4].sign_text or "") == "║" and mark[4].sign_hl_group == "DiffviewReviewActiveGroup" then
    double_rows[#double_rows + 1] = mark[2]
  end
end
assert(vim.deep_equal(double_rows, viewed_rows), "every changed line in the active viewed hunk has a bright amber double rail")
for _, mark in ipairs(rail) do
  if mark[4].sign_hl_group == "DiagnosticOk" then
    assert(vim.tbl_contains(catalog.changed_lines[a[2].id].RIGHT, mark[2] + 1), "context lines have no gutter marker")
  end
end
assert(vim.w[win].diffview_review_code_bar.text:find("%#DiffviewReviewWinbarUnviewed# ○ ", 1, true), "A partially viewed file stays yellow")
at_hunk("runtime", a[2])
toggle_hunk()
assert(vim.w.diffview_review_code_bar.text:find("%#DiffviewReviewWinbarViewed# ● ", 1, true), "The last viewed hunk turns the file badge green")
toggle_hunk()
assert(vim.w.diffview_review_code_bar.text:find("%#DiffviewReviewWinbarUnviewed# ○ ", 1, true), "Unviewing a hunk resets the badge")
at_hunk("configuration", a[1])
vim.api.nvim_set_current_win(win)
vim.api.nvim_feedkeys("]c", "mx", false)
assert(
  vim.wait(3000, function()
    return workspace.active == "configuration"
      and view.cur_entry.path == "b.lua"
      and source_window("RIGHT") == vim.api.nvim_get_current_win()
  end),
  "]c wraps to the first hunk without leaving its section"
)
-- Force a cold jump to a different file without changing the current split.
for _, set in ipairs(view.files.sets) do
  for _, entry in ipairs(set) do
    if entry.path == "a.lua" then
      for _, file in ipairs(entry.layout:files()) do
        if file:is_valid() then vim.api.nvim_buf_delete(file.bufnr, { force = true }) end
      end
    end
  end
end
local blanked = false
local watch = vim.api.nvim_create_autocmd("BufWinEnter", {
  callback = function(args)
    if vim.api.nvim_buf_get_name(args.buf) == "diffview://null" then blanked = true end
  end,
})
vim.api.nvim_feedkeys("]r", "mx", false)
assert(vim.wait(3000, function()
  local right = source_window("RIGHT")
  return workspace.active == "runtime"
    and right
    and vim.api.nvim_get_current_win() == right
    and vim.api.nvim_win_get_cursor(right)[1] == 60
    and vim.api.nvim_win_call(right, function() return vim.fn.foldclosed(10) end) >= 0
end))
vim.api.nvim_del_autocmd(watch)
assert(not blanked, "Cold section jumps keep the old diff visible while loading")
win = source_window("RIGHT")
assert(#chunks.comment_hunks(workspace.plan, { file = "a.lua", side = "RIGHT", line = 10, end_line = 60 }) == 2)
assert(vim.api.nvim_win_call(win, function()
  return vim.fn.foldclosed(10)
end) >= 0)
assert(vim.api.nvim_win_call(win, function()
  return vim.fn.foldclosed(60)
end) == -1)
vim.api.nvim_win_set_cursor(win, { 61, 2 })
review.chunk_action("open", { chunk_id = "configuration" })
assert(vim.wait(3000, function()
  return workspace.active == "configuration"
    and source_window("RIGHT")
    and vim.api.nvim_get_current_win() == source_window("RIGHT")
end))
review.chunk_action("open", { chunk_id = "runtime" })
assert(
  vim.wait(3000, function()
    return workspace.active == "runtime"
      and source_window("RIGHT")
      and vim.api.nvim_win_get_cursor(source_window("RIGHT"))[1] == 61
  end),
  "chunk navigation restores its source reading position"
)
local function step_with_guide_closed(key, active, line)
  vim.api.nvim_feedkeys(vim.api.nvim_replace_termcodes(key, true, false, true), "mx", false)
  assert(
    vim.wait(3000, function()
      local right = source_window("RIGHT")
      return workspace.active == active
        and right
        and vim.api.nvim_get_current_win() == right
        and vim.api.nvim_win_get_cursor(right)[1] == line
    end),
    key .. " jumps to the pinned diff"
  )
end
step_with_guide_closed("[c", "runtime", 60)
step_with_guide_closed("]c", "runtime", 60)
step_with_guide_closed("[r", "configuration", 1)
step_with_guide_closed("]r", "runtime", 60)
win = source_window("RIGHT")
vim.api.nvim_win_set_cursor(win, { 61, 2 })
local before = state_module.load(ctx, error)
document.chunks[2].title = "Runtime refinement"
document.chunks[2].summary = "More precise explanation of value_60."
save_guide()
require("utils.diffview_review_guide").cache = nil
review.refresh_visible()
assert(workspace.active == "runtime" and vim.api.nvim_win_get_cursor(win)[1] == 61)
assert(vim.deep_equal(before, state_module.load(ctx, error)), "refinement does not change comments or progress")
document.chunks[1].hunks, document.chunks[2].hunks = { b.id }, { a[1].id, a[2].id }
save_guide()
require("utils.diffview_review_guide").cache = nil
review.chunk_action("viewed", { chunk_id = "runtime" })
assert(
  vim.deep_equal(before, state_module.load(ctx, error)),
  "a just-regrouped section must not mark unseen hunks read"
)
assert(workspace.active == "runtime" and workspace.plan.owner[a[1].id] == "runtime")
assert(state_module.load(ctx, error).read_hunks[a[1].id], "regrouping does not reset hunk progress")
local valid_plan = workspace.plan
table.remove(document.chunks[2].hunks, 1)
document.files[1].suggestions = {}
save_guide()
require("utils.diffview_review_guide").cache = nil
review.refresh_visible()
assert(
  workspace.plan == valid_plan and workspace.error:find("Unassigned"),
  "invalid updates cannot replace a valid partition"
)
assert(vim.deep_equal(before, state_module.load(ctx, error)), "an invalid update cannot prune existing discussions")
review.toggle_ownership_filter()
assert(
  vim.wait(5000, function()
    return view.review_scope.enabled and view.files:len() == 2
  end),
  "ownership scope: "
    .. vim.inspect({
      enabled = view.review_scope.enabled,
      count = view.files:len(),
      paths = vim.tbl_map(function(entry)
        return entry.path
      end, view.panel:ordered_file_list()),
    })
)
local scoped_state = state_module.load(ctx, error)
review.chunk_action("viewed", { chunk_id = "configuration" })
assert(vim.deep_equal(scoped_state, state_module.load(ctx, error)), "section actions cannot mark ownership-hidden hunks")
assert(
  not require("utils.diffview_review_chunk_workspace").can_read(ctx, b),
  "out-of-scope hunks cannot be marked read"
)
review.toggle_ownership_filter()
assert(vim.wait(5000, function()
  return not view.review_scope.enabled and view.files:len() == 4
end))
review.chunk_action("all")
assert(not workspace.active and vim.wo[win].foldmethod ~= "manual", "all-changes restores native diff folds")
assert(#view.panel:ordered_file_list() == 4, "leaving chunk focus restores the full file panel")
assert(state_module.load(ctx, error).read_hunks[a[1].id], "progress survives leaving section focus")
review.clear_active_guide_context()
vim.cmd.DiffviewClose()
vim.wait(200)
assert(vim.v.errmsg == "", vim.v.errmsg)
vim.cmd.cd(repo)
-- Keep the isolated cache alive until Diffview's VimLeavePre logger finishes.
print(
  "diffview_review_chunks: inventory, coverage, focused native diffs, navigation, progress and stable updates passed"
)
