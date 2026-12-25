vim.opt.runtimepath:prepend(vim.fn.getcwd() .. "/nvim/.config/nvim")

local state = { comments = { { body = "private; never send" } } }
local pr = { owner = "test", repo = "fixture", pull_number = "42", base_oid = string.rep("a", 40), head_oid = string.rep("b", 40) }
local menu, respond, editor, requests = nil, nil, nil, {}
vim.ui.select = function(items, _, callback) menu, respond = items, callback end
require("utils.diffview_review_editor").open = function(_, _, callback) editor = callback end
local github = require("utils.diffview_review_github")
local function open(anchor)
  github.open(pr, { state_path = "/fixture", root = "/fixture" }, function() return vim.deepcopy(state) end, function(next)
    state = next
    return true
  end, anchor)
end
local function choose(label)
  for _, item in ipairs(menu) do
    if (type(item) == "table" and item.label or item) == label then return respond(item) end
  end
  error("Missing choice: " .. label)
end
local function preview(outcome)
  open()
  choose("Preview and submit…")
  choose(outcome)
end
local function confirm()
  vim.fn.maparg("<CR>", "n", false, true).callback()
  choose("Send review")
end
vim.fn.executable = function(name) assert(name == "gh"); return 1 end
vim.fn.systemlist = function(argv)
  assert(vim.deep_equal(argv, { "git", "-C", "/fixture", "merge-base", pr.base_oid, pr.head_oid }))
  return { pr.base_oid }
end
local head, fail = string.rep("c", 40), true
vim.system = function(argv, opts, callback)
  assert(vim.deep_equal(argv, { "gh", "api", "graphql", "--hostname", "github.com", "--method", "POST", "--input", "-" }))
  local request = vim.json.decode(opts.stdin)
  table.insert(requests, request)
  local response = request.variables.input and (fail and { errors = { { message = "offline fixture" } } }
    or { data = { addPullRequestReview = { pullRequestReview = { url = "https://github.com/test/fixture/pull/42#review" } } } })
    or { data = { repository = { pullRequest = { id = "PR_fixture", headRefOid = head, baseRefOid = pr.base_oid, state = "OPEN" } } } }
  callback({ code = 0, stdout = vim.json.encode(response) })
end
local messages = {}
vim.notify = function(message) messages[#messages + 1] = message end
local function wait_for(text)
  assert(vim.wait(1000, function() return (messages[#messages] or ""):find(text, 1, true) end))
end

open({ path = "src/a.lua", side = "LEFT", line = 7, startSide = "LEFT", startLine = 5 })
choose("+ Add inline comment here")
editor("First inline")
local storage = require("utils.diffview_review_state")
local ctx = { root = vim.fn.tempname() }
ctx.state_path = ctx.root .. "/diffview-review.json"
assert(storage.save(ctx, state, error))
state = storage.load(ctx, error)
assert(state.github_review_drafts, "Saved drafts must survive reload")
open({ path = "src/b.lua", side = "RIGHT", line = 12 })
choose("+ Add inline comment here")
editor("Second inline")
open()
choose("Edit top-level review message")
editor("Overview")
preview("Request changes")
assert(table.concat(vim.api.nvim_buf_get_lines(0, 0, -1, false), "\n"):find("First inline", 1, true))
vim.fn.maparg("<CR>", "n", false, true).callback()
choose("Cancel")
assert(#requests == 0, "Preview and cancel must not contact GitHub")
confirm()
wait_for("changed or closed")
assert(#requests == 1, "Stale head must block mutation")
head = pr.head_oid
preview("Request changes")
confirm()
wait_for("Submission not confirmed")
assert(next(state.github_review_drafts) ~= nil, "A failed submission must keep the draft")
fail = false
preview("Request changes")
confirm()
wait_for("Published review")
local input = requests[#requests].variables.input
assert(input.event == "REQUEST_CHANGES" and input.commitOID == pr.head_oid and input.body == "Overview")
assert(#input.threads == 2 and input.threads[1].startLine == 5 and input.threads[1].line == 7 and input.threads[1].side == "LEFT")
assert(not vim.json.encode(input):find("private", 1, true))
assert(next(state.github_review_drafts) == nil and #state.comments == 1)
print("diffview_review_github: draft, preview, confirmation, stale PR, retry and privacy passed")
