vim.env.TMUX_PANE = nil
vim.env.TD_LOCAL_REVIEW = "1"
vim.opt.runtimepath:append(vim.fn.getcwd() .. "/stow/full/nvim/.config/nvim")
vim.opt.runtimepath:append(vim.env.DIFFVIEW_PLUGIN or (vim.fn.stdpath("data") .. "/site/pack/core/opt/diffview.nvim"))
local tmp = vim.fn.tempname()
vim.fn.mkdir(tmp, "p")
vim.env.HOME = tmp
local function git(...)
  local out = vim.system(vim.list_extend({ "git" }, { ... }), { cwd = tmp, text = true }):wait()
  assert(out.code == 0, out.stderr)
  return vim.trim(out.stdout)
end
git("init", "-b", "main")
vim.fn.writefile({ "old" }, tmp .. "/a.lua")
git("add", "a.lua")
git("-c", "user.name=Test", "-c", "user.email=t@example.org", "commit", "-m", "base")
local root = tmp .. "/task"
git("worktree", "add", "-b", "td/test", root)
local admin = git("-C", root, "rev-parse", "--absolute-git-dir")
vim.fn.writefile({ "refs/heads/main" }, admin .. "/td-parent")
vim.fn.writefile({ "td/test" }, admin .. "/td-branch")
vim.fn.chdir(root)
vim.cmd.runtime("plugin/diffview.lua")
local review = require("utils.diffview_review")
require("diffview").setup({ use_icons = false, keymaps = review.diffview_keymaps() })
review.setup()
vim.env.TD_REVIEW_AGENT = "demo"
local dir = tmp .. "/notes/projects/" .. vim.fs.basename(tmp) .. "/branch-reviews/td-test"
local function read(path) return vim.json.decode(vim.fn.readfile(dir .. "/" .. path .. ".json")[1]) end
local function write(path, data) vim.fn.writefile({ vim.json.encode(data) }, dir .. "/" .. path .. ".json") end
local function requests() return vim.fn.glob(dir .. "/guide-requests/*.json", false, true) end
local dock
review.open_review_tui = function(mode) dock = mode end
require("utils.diffview_review_task").open()
local lib = require("diffview.lib")
local resume = require("utils.diffview_review_session")
local base_oid = git("rev-parse", "main")
assert(
  vim.wait(3000, function() return resume.load(root, dir .. "/guide.json", base_oid).baseline == base_oid end),
  "Wait for the empty workspace before editing"
)
assert(not lib.get_current_view())
vim.fn.writefile({ "new" }, root .. "/new file.lua")
vim.fn.writefile({ "fixture" }, root .. "/.env.local")
vim.fn.writefile({ "ignored" }, root .. "/hidden.tmp")
vim.fn.writefile({ "*.tmp" }, tmp .. "/.git/info/exclude")
local first
for _, value in ipairs({ "first", "second", "third" }) do
  vim.fn.writefile({ value }, root .. "/a.lua")
  if value == "third" then
    local code = vim.api.nvim_get_current_win()
    local draft = vim.api.nvim_open_win(
      vim.api.nvim_create_buf(false, true),
      true,
      { relative = "editor", width = 20, height = 3, row = 1, col = 1 }
    )
    vim.api.nvim_exec_autocmds("FocusGained", {})
    assert(lib.get_current_view().review_outdated and not lib.get_current_view().review_refreshing)
    vim.api.nvim_win_close(draft, true)
    vim.api.nvim_set_current_win(code)
  elseif value == "first" then
    vim.api.nvim_exec_autocmds("FocusGained", {})
  else
    write("review-service", { cwd = root, updated_at = os.time() * 1000, refresh = { at = 2, thread = true } })
  end
  assert(vim.wait(4000, function()
    local view = lib.get_current_view()
    return view
      and view.cur_entry
      and view.cur_entry.opened
      and view.review_working_copy
      and git("show", view.right.commit .. ":a.lua") == value
  end))
  assert(vim.tbl_count(lib.get_current_view().review_recent) == 2, value)
  local head = lib.get_current_view().right.commit
  assert(git("show", head .. ":a.lua") == value)
  assert(require("utils.diffview_review_lsp").matching_path({ root = root, revision = head, path = "a.lua" }))
  assert(git("-C", root, "diff", "--cached") == "")
  if value == "first" then
    assert(vim.wait(1000, function() return dock == "scrollview" end))
    assert(#requests() == 0)
    vim.fn.mkdir(dir .. "/guide-replies", "p")
    write("review-service", { cwd = root, updated_at = os.time() * 1000 })
    assert(vim.wait(2500, function() return #requests() == 1 end), "Guide should start when Pi is ready")
    first = vim.json.decode(vim.fn.readfile(requests()[1])[1])
    assert(first.action == "generate" and first.head_oid == head and first.development and not first.force)
    assert(git("show", head .. ":new file.lua") == "new")
    assert(git("ls-tree", head, "hidden.tmp", ".env.local") == "")
    assert(git("rev-parse", "refs/td-review/" .. vim.fn.sha256(root)) == head)
    assert(git("-C", root, "ls-files", "new file.lua") == "")
    assert(require("utils.diffview_review_lsp").matching_path({ root = root, revision = head, path = "new file.lua" }))
  end
  assert(#requests() == 1 and read("review-hunks").context.head_oid == first.head_oid)
end
local snapshot = lib.get_current_view().right.commit
local base = git("rev-parse", "main")
write("guide", { context = { base_oid = base, head_oid = first.head_oid } })
write("guide-replies/" .. first.request_id, { status = "completed" })
assert(vim.wait(2500, function() return #requests() == 2 end), "Pending edits should produce one Guide update")
local latest = vim.json.decode(vim.fn.readfile(requests()[2])[1])
assert(latest.action == "refine" and latest.head_oid == snapshot and latest.development)
assert(read("review-hunks").context.head_oid == snapshot)
vim.api.nvim_exec_autocmds("FocusGained", {})
assert(vim.wait(3000, function() return not lib.get_current_view().review_refreshing end))
review.process_agent_reply_artifacts()
assert(#requests() == 2)
write("guide-replies/" .. latest.request_id, { status = "failed", retryable = true })
local view = lib.get_current_view()
review.process_agent_reply_artifacts()
assert(view.review_retry_at)
view.review_retry_at = os.time()
review.process_agent_reply_artifacts()
assert(#requests() == 3)
write("guide-replies/" .. view.review_guide_request, { status = "failed", retryable = true })
review.process_agent_reply_artifacts()
assert(#requests() == 3, "Do not retry indefinitely")
assert(review.generate_guide())
assert(read("guide-requests/" .. view.review_guide_request).force)
write("guide", { context = { base_oid = base, head_oid = snapshot } })
write("guide-replies/" .. view.review_guide_request, { status = "completed" })
local function choose(value)
  vim.ui.select = function(items, _, callback)
    assert(vim.tbl_contains(items, value))
    callback(value)
  end
  vim.cmd.ReviewStack()
end
choose("td/test")
assert(vim.wait(3000, function()
  local view = lib.get_current_view()
  return view and view.cur_entry and view.cur_entry.opened and view.right.commit == snapshot
end))
review.process_agent_reply_artifacts()
assert(#requests() == 4, "Reopening a matching Guide must not queue another request")
local function commit(path, remaining)
  git("-C", root, "add", path)
  git("-C", root, "-c", "user.name=Test", "-c", "user.email=t@example.org", "commit", "-m", path)
  vim.api.nvim_exec_autocmds("FocusLost", {})
  write("review-service", { cwd = root, updated_at = os.time() * 1000, refresh = { at = 4 - remaining } })
  assert(
    vim.wait(4000, function()
      local current = lib.get_current_view()
      return current
        and current.cur_entry
        and current.cur_entry.opened
        and current.review_recent
        and vim.tbl_count(current.review_recent) == remaining
    end),
    "Only uncommitted changes stay recent"
  )
end
commit("a.lua", 1)
local before_commit = lib.get_current_view()
commit("new file.lua", 0)
assert(lib.get_current_view() == before_commit, "Committing the displayed tree must not rebuild the view")
local cycle = resume.advance({}, "base", "a")
assert(cycle.baseline == "a")
cycle.visited = true
cycle = resume.advance(cycle, "base", "ab", { at = 1, thread = true })
assert(cycle.baseline == "a")
cycle = resume.advance(cycle, "base", "ab", { at = 2, edited = false })
assert(cycle.visited and cycle.baseline == "a", "A question does not start a new cycle")
cycle = resume.advance(cycle, "base", "abc", { at = 3, edited = true })
cycle = resume.advance(cycle, "base", "abcd", { at = 4, edited = true })
assert(cycle.baseline == "ab", "Only the first main edit after a visit starts a new batch")
assert(resume.advance(cycle, "partial", "rest").baseline == "ab", "Partial commits retain the cycle boundary")
vim.cmd.DiffviewClose()
vim.api.nvim_del_user_command("ReviewStack")
vim.env.TD_REVIEW_AGENT = nil
vim.env.TD_LOCAL_REVIEW = nil
vim.env.TD_REVIEW_STACK = '["42","43"]'
snapshot = git("-C", root, "rev-parse", "HEAD")
local initial = {
  repo = root,
  repo_key = "fixture",
  path = tmp .. "/pr-reviews/42/guide.json",
  context_kind = "pr",
  review_label = "42",
  pr_number = 42,
  base_oid = base,
  head_oid = snapshot,
  diffview_rev_arg = base .. ".." .. snapshot,
}
vim.env.TD_REVIEW_CONTEXT = vim.json.encode(initial)
local opened
review.open_review_tui = function(mode) opened = mode end
require("utils.diffview_review_task").open()
assert(vim.wait(3000, function()
  local view = lib.get_current_view()
  return opened == "scrollview" and view and view.cur_entry and view.cur_entry.opened
end))
local other = git(
  "-c",
  "user.name=Test",
  "-c",
  "user.email=t@example.org",
  "commit-tree",
  git("rev-parse", "main^{tree}"),
  "-p",
  snapshot,
  "-m",
  "next"
)
local calls = 0
local system = vim.system
vim.system = function(args, opts, callback)
  if args[2] ~= "review-plan" then return system(args, opts, callback) end
  calls = calls + 1
  assert(args[5] == "43")
  local ctx = vim.tbl_extend("force", initial, {
    base_oid = snapshot,
    head_oid = other,
    pr_number = 43,
    diffview_rev_arg = snapshot .. ".." .. other,
    path = tmp .. "/pr-reviews/43/guide.json",
  })
  callback({ code = 0, stdout = vim.json.encode(ctx) })
end
for _, item in ipairs({ { "43", other }, { "42", snapshot }, { "43", other } }) do
  choose(item[1])
  assert(vim.wait(3000, function()
    local view = lib.get_current_view()
    return view and view.right.commit == item[2] and view.cur_entry and view.cur_entry.opened
  end))
end
assert(calls == 1)
vim.cmd.DiffviewClose()
print("Task review: focus refresh, snapshot LSP and pinned stacks passed")
