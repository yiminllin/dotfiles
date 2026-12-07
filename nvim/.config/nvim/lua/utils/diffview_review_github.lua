-- Keep public drafts separate from private notes and send only a confirmed batch.
local M = {}
local edit = require("utils.diffview_review_editor").open
local busy = {}

local function select(items, prompt, callback, format)
  vim.ui.select(items, { prompt = prompt, format_item = format }, function(item)
    if item then callback(item) end
  end)
end

local function graphql(payload, callback)
  vim.system({ "gh", "api", "graphql", "--hostname", "github.com", "--method", "POST", "--input", "-" }, {
    stdin = vim.json.encode(payload), text = true,
  }, vim.schedule_wrap(function(result)
    local ok, response = pcall(vim.json.decode, result.stdout or "")
    if not ok or type(response) ~= "table" or response.errors or result.code ~= 0 or type(response.data) ~= "table" then
      callback(nil, (ok and type(response) == "table" and response.errors and response.errors[1].message)
        or vim.trim(result.stderr or ""))
    else
      callback(response.data)
    end
  end))
end

local events = { Comment = "COMMENT", Approve = "APPROVE", ["Request changes"] = "REQUEST_CHANGES" }

function M.open(pr, ctx, load, save, anchor)
  local state_path = ctx.state_path
  local key = table.concat({ pr.owner, pr.repo, pr.pull_number, pr.base_oid, pr.head_oid }, ":")
  local function draft(state)
    state.github_review_drafts = state.github_review_drafts or {}
    return state.github_review_drafts[key] or { body = "", threads = {} }
  end
  local function update(change)
    if busy[state_path] then return false end
    local state = load()
    local current = draft(state)
    change(current)
    state.github_review_drafts[key] = current
    return save(state)
  end
  local open
  local function submit(action)
    local current = draft(load())
    if action ~= "Approve" and vim.trim(current.body) == "" and #current.threads == 0 then
      return vim.notify("Add a review message or inline comment first", vim.log.levels.WARN)
    end
    local target = ("%s/%s #%s"):format(pr.owner, pr.repo, pr.pull_number)
    local preview = { ("%s on %s · %s"):format(action, target, pr.head_oid:sub(1, 12)), "", current.body }
    for _, item in ipairs(current.threads) do
      vim.list_extend(preview, { "", ("%s:%s–%s (%s)"):format(item.path, item.startLine or item.line, item.line, item.side), item.body })
    end
    -- The preview is read-only; its send action asks for explicit confirmation.
    local buf = vim.api.nvim_create_buf(false, true)
    local lines = vim.split(table.concat(preview, "\n"), "\n", { plain = true })
    vim.api.nvim_buf_set_lines(buf, 0, -1, false, lines)
    vim.bo[buf].modifiable, vim.bo[buf].bufhidden = false, "wipe"
    local width = math.max(1, math.min(100, vim.o.columns - 4))
    local height = math.max(1, math.min(#lines, vim.o.lines - 6))
    local win = vim.api.nvim_open_win(buf, true, { relative = "editor", row = math.max(0, math.floor((vim.o.lines - height) / 2) - 1),
      col = math.floor((vim.o.columns - width) / 2), width = width, height = height, style = "minimal", border = "rounded",
      title = " GitHub review preview · Enter to confirm · Esc to go back " })
    for _, keymap in ipairs({ "<Esc>", "q" }) do
      vim.keymap.set("n", keymap, function() vim.api.nvim_win_close(win, true); open() end, { buffer = buf })
    end
    vim.keymap.set("n", "<CR>", function()
      select({ "Cancel", "Send review" }, "Publish to " .. target .. "?", function(choice)
        if choice ~= "Send review" or busy[state_path] then return end
        if vim.fn.executable("gh") ~= 1 then return vim.notify("Install gh before submitting a review", vim.log.levels.WARN) end
        if not vim.deep_equal(current, draft(load())) then
          return vim.notify("Review draft changed. Open a new preview.", vim.log.levels.WARN)
        end
        vim.api.nvim_win_close(win, true)
        busy[state_path] = true
        local function finish(message, level)
          busy[state_path] = nil
          vim.notify(message, level)
        end
        graphql({ query = [[query($owner:String!, $repo:String!, $number:Int!) {
          repository(owner:$owner,name:$repo) { pullRequest(number:$number) { id headRefOid baseRefOid state } }
        }]], variables = { owner = pr.owner, repo = pr.repo, number = tonumber(pr.pull_number) } }, function(data, err)
          local pull = data and type(data.repository) == "table" and data.repository.pullRequest
          if type(pull) ~= "table" then return finish("Could not verify the GitHub PR: " .. (err or "not found"), vim.log.levels.ERROR) end
          local merge_base = type(pull.baseRefOid) == "string" and pull.baseRefOid:match("^[0-9a-f]+$")
            and vim.fn.systemlist({ "git", "-C", ctx.root, "merge-base", pull.baseRefOid, pr.head_oid })[1]
          if pull.state ~= "OPEN" or pull.headRefOid ~= pr.head_oid or merge_base ~= pr.base_oid then
            return finish("The PR changed or closed. Draft kept; reopen the PR and check its anchors.", vim.log.levels.WARN)
          end
          local input = { pullRequestId = pull.id, commitOID = pr.head_oid, event = events[action] }
          if #current.threads > 0 then input.threads = current.threads end
          if vim.trim(current.body) ~= "" then input.body = current.body end
          graphql({ query = [[mutation($input:AddPullRequestReviewInput!) {
            addPullRequestReview(input:$input) { pullRequestReview { url } }
          }]], variables = { input = input } }, function(result, mutation_error)
            local response = result and result.addPullRequestReview
            local review = type(response) == "table" and response.pullRequestReview
            if type(review) ~= "table" or type(review.url) ~= "string" then
              return finish("Submission not confirmed. Draft kept; check GitHub before retrying. " .. (mutation_error or ""), vim.log.levels.ERROR)
            end
            local state = load()
            if vim.deep_equal(current, draft(state)) then
              state.github_review_drafts[key] = nil
              if not save(state) then return finish("Published, but could not clear local draft: " .. review.url, vim.log.levels.WARN) end
            end
            finish("Published review: " .. review.url)
          end)
        end)
      end)
    end, { buffer = buf })
  end

  open = function()
    if busy[state_path] then return vim.notify("GitHub review submission is in progress") end
    local current = draft(load())
    local menu = {}
    local function item(label, run) menu[#menu + 1] = { label = label, run = run } end
    if anchor then
      item("+ Add inline comment here", function()
        edit("GitHub inline draft · " .. anchor.path, "", function(body)
          if body and vim.trim(body) ~= "" then
            update(function(next) next.threads[#next.threads + 1] = vim.tbl_extend("force", anchor, { body = body }) end)
          end
        end)
      end)
    end
    item("Edit top-level review message", function()
      edit("GitHub review message", current.body, function(body)
        if body then update(function(next) next.body = body end) end
      end)
    end)
    for i, thread in ipairs(current.threads) do
      local label = ("%s:%s · %s"):format(thread.path, thread.startLine or thread.line, vim.split(thread.body, "\n")[1])
      item(label, function()
        select({ "Edit draft", "Remove draft", "Back" }, label, function(choice)
          if choice == "Edit draft" then
            edit("GitHub inline draft", thread.body, function(body)
              if body and vim.trim(body) ~= "" then
                update(function(next)
                  if vim.deep_equal(next.threads[i], thread) then next.threads[i].body = body end
                end)
              end
            end)
          else
            if choice == "Remove draft" then
              update(function(next)
                if vim.deep_equal(next.threads[i], thread) then table.remove(next.threads, i) end
              end)
            end
            open()
          end
        end)
      end)
    end
    item("Preview and submit…", function()
      select({ "Comment", "Approve", "Request changes" }, "GitHub review outcome", submit)
    end)
    select(menu, ("Review & Submit · %s/%s #%s · %d inline"):format(pr.owner, pr.repo, pr.pull_number, #current.threads),
      function(choice) choice.run() end, function(choice) return choice.label end)
  end
  open()
end

return M
