local async = require("diffview.async")
local lib = require("diffview.lib")
local advance = require("utils.diffview_review_advance")
local review = require("utils.diffview_review")
local session = require("utils.diffview_review_session")
local M = {}
local root, waiting, branch, pending, starting, guide_path, waiting_buf
local idle_at = 0
local td = vim.env.TD_REVIEW_BIN or "td"

local function git(...)
  local result = vim.system({ "git", ... }, { cwd = root, text = true }):wait()
  if result.code == 0 then return vim.trim(result.stdout) end
end

M.prepare_lsp = async.void(function(ctx)
  if not vim.uv.fs_stat(ctx.repo .. "/tools/ide/rust_analyzer_json.py") then return end
  local cmd =
    { td, "review-plan", "rust-targets", ctx.repo, ctx.base_oid, ctx.head_oid, ".", ":!notes", ":!.pi/skills" }
  local result = advance.run(cmd, { cwd = ctx.repo, text = true })
  if result.code ~= 0 then return vim.notify(result.stderr, vim.log.levels.WARN) end
  local targets = vim.split(result.stdout, "\n", { trimempty = true })
  if #targets == 0 then return end
  if vim.fn.executable("rust_analyzer_json") == 0 then
    return vim.notify("Load the Bazel IDE tools to prepare Rust LSP", vim.log.levels.WARN)
  end
  local output = advance.run(vim.list_extend({ "rust_analyzer_json" }, targets), {
    cwd = ctx.repo,
    env = { BUILD_WORKSPACE_DIRECTORY = ctx.repo },
  })
  if output.code ~= 0 then vim.notify("Rust LSP preparation failed", vim.log.levels.WARN) end
end)

local function stack()
  local parents = {}
  if vim.fn.executable("git-spice") == 1 then
    local cmd = { "git-spice", "--no-prompt", "log", "short", "--json", "--no-cr-status", "--no-cr-comments" }
    local output = vim.system(cmd, { cwd = root, text = true }):wait()
    for line in output.stdout:gmatch("[^\n]+") do
      local ok, row = pcall(vim.json.decode, line)
      if ok and row.down then parents[row.name] = "refs/heads/" .. row.down.name end
    end
  end
  local admin = git("rev-parse", "--absolute-git-dir")
  if vim.fn.filereadable(admin .. "/td-parent") == 1 then
    local initial = vim.fn.readfile(admin .. "/td-branch")[1]
    parents[initial] = parents[initial] or vim.fn.readfile(admin .. "/td-parent")[1]
  else
    local current = git("branch", "--show-current")
    local remote = git("remote", "get-url", "origin") or ""
    local trunk = remote:find("FlightSystems", 1, true) and "develop" or "main"
    local ref = "refs/heads/" .. trunk
    parents[current] = parents[current]
      or (git("rev-parse", "--verify", ref) and ref or "refs/remotes/origin/" .. trunk)
  end
  return parents
end

local function open_diff(ctx, mode, saved)
  review.set_active_guide_context(ctx)
  local args = { "--imply-local=false", ctx.diffview_rev_arg }
  if ctx.repo_key == "FlightSystems" then vim.list_extend(args, { "--", ".", ":!notes", ":!.pi/skills" }) end
  vim.api.nvim_cmd({ cmd = "DiffviewOpen", args = args }, {})
  local view = lib.get_current_view()
  if not view then return end
  saved = saved or session.load(root, ctx.path or ctx.review_label, ctx.base_oid)
  view.review_session = saved
  local location = saved.location
  if location then view.options.selected_file = location.path end
  if mode or location then
    local event = (location or mode == "guide") and "file_open_post" or "files_updated"
    view.emitter:once(
      event,
      vim.schedule_wrap(function()
        if lib.get_current_view() == view then session.restore(view, location, mode) end
      end)
    )
  end
  return view
end

local function show(name, parent)
  parent = parent or stack()[name]
  local commit = git("rev-parse", "--verify", "refs/heads/" .. name)
  local base = parent and commit and git("merge-base", parent, commit)
  if not base then return vim.notify("No parent for " .. name .. "; track it with git-spice", vim.log.levels.WARN) end
  local live = name == git("branch", "--show-current")
  local head = commit
  if live then
    local snapshot, err = advance.working_head(root, commit, advance.run)
    if not snapshot then return vim.notify(err, vim.log.levels.WARN) end
    head = snapshot
  end
  local common = git("rev-parse", "--path-format=absolute", "--git-common-dir")
  local remote = git("remote", "get-url", "origin") or ""
  local repo = remote:gsub("/+$", ""):gsub("%.git$", ""):match("([^/:]+)$") or vim.fs.basename(vim.fs.dirname(common))
  local path =
    vim.fs.joinpath(vim.env.HOME, "notes/projects", repo, "branch-reviews", name:gsub("[^%w._-]+", "-"), "guide.json")
  local boundary = base .. ".." .. head
  local ctx = {
    repo = root,
    repo_key = repo,
    path = path,
    context_kind = "branch",
    review_label = name,
    assistant_name = live and vim.env.TD_REVIEW_AGENT or nil,
    auto_guide = live and vim.env.TD_REVIEW_AGENT ~= nil,
    base_oid = base,
    head_oid = head,
    diffview_rev_arg = boundary,
    lsp_disabled = not live,
  }
  branch = live and name or nil
  guide_path = path
  local saved = session.load(root, path, base)
  local service = require("utils.diffview_review_agent").service(path)
  saved = session.advance(saved, commit, head, service and service.cwd == root and service.refresh)
  if not git("rev-parse", "--verify", saved.baseline .. "^{commit}") then saved.baseline = head end
  -- A content-identical commit kept the old hunk IDs and Guide. Use the same pin on reopen.
  if live and saved.display and git("rev-parse", saved.display .. "^{tree}") == git("rev-parse", head .. "^{tree}") then
    head = saved.display
    ctx.head_oid, ctx.diffview_rev_arg = head, base .. ".." .. head
  end
  session.save(saved)
  waiting = base == head
  if waiting then
    if not waiting_buf or not vim.api.nvim_buf_is_valid(waiting_buf) then
      waiting_buf = vim.api.nvim_create_buf(false, true)
      vim.api.nvim_buf_set_lines(waiting_buf, 0, -1, false, {
        "Review",
        "",
        "No changes yet.",
        "Save a change in the worktree to open the diff.",
      })
      vim.bo[waiting_buf].modifiable = false
    end
    vim.api.nvim_set_current_buf(waiting_buf)
    return
  end
  local paths = repo == "FlightSystems" and { ".", ":!notes", ":!.pi/skills" } or nil
  local catalog, err = require("utils.diffview_review_chunks").inventory(root, base, head, paths, true, advance.run)
  if not catalog then return vim.notify(err, vim.log.levels.ERROR) end
  local recent, recent_err =
    advance.recent(root, base, saved.display or saved.baseline, head, paths, catalog, advance.run, nil, commit)
  if not recent then return vim.notify(recent_err, vim.log.levels.ERROR) end
  for _, hunk in ipairs(catalog.hunks) do
    hunk.patch = nil
  end
  local view = open_diff(ctx, ctx.auto_guide and "guide", saved)
  if view then
    if waiting_buf and vim.api.nvim_buf_is_valid(waiting_buf) then vim.api.nvim_buf_delete(waiting_buf, {}) end
    waiting_buf = nil
    view.review_catalog = catalog
    view.review_recent = recent
    view.review_working_copy = saved.head ~= commit
  end
  if live then M.prepare_lsp(ctx) end
end

-- Resolve each member once. Switching back must not silently follow a force push.
local function pr_stack(initial, members)
  if #members < 2 then return end
  local pinned = { [members[1]] = initial }
  vim.api.nvim_create_user_command("ReviewStack", function()
    if vim.t.review_first_pass_owner then return vim.notify("Switch to Diffview first") end
    local view = lib.get_current_view()
    if not view then return end
    vim.ui.select(
      members,
      { prompt = "Review PR" },
      async.void(function(member)
        if not member then return end
        if not pinned[member] then
          local result = advance.run({ td, "review-plan", "prepare", initial.repo, member }, { text = true })
          if result.code ~= 0 then return vim.notify(result.stderr, vim.log.levels.ERROR) end
          local ctx = vim.json.decode(result.stdout)
          ctx.lsp_disabled = ctx.head_oid ~= initial.head_oid
          pinned[member] = ctx
        end
        if lib.get_current_view() ~= view then return end
        session.remember(view)
        vim.cmd.DiffviewClose()
        open_diff(pinned[member])
      end)
    )
  end, {})
end

local function owner()
  return vim.t.review_first_pass_owner and lib.tabpage_to_view(vim.t.review_first_pass_owner) or lib.get_current_view()
end

function M.can_refresh(view)
  return vim.uv.now() >= idle_at
    and owner() == view
    and vim.fn.mode() == "n"
    and not vim.bo.modified
    and vim.bo.buftype ~= "terminal"
    and vim.api.nvim_win_get_config(0).relative == ""
end

function M.defer_refresh(view)
  pending = true
  if view then view.review_outdated = true end
end

local start_branch = async.void(function(name, parent)
  if starting then return end
  starting = true
  local ok, err = pcall(show, name, parent)
  starting = false
  if not ok then error(err) end
  vim.schedule(M.resume_refresh)
end)

function M.resume_refresh()
  if not pending or starting then return end
  local view = owner()
  if idle_at > vim.uv.now() then return vim.defer_fn(M.resume_refresh, idle_at - vim.uv.now() + 1) end
  if not branch or not M.can_refresh(view) or (view and view.review_refreshing) then return end
  if waiting then
    pending = false
    return start_branch(branch)
  end
  if not view then return end
  pending = false
  if vim.t.review_first_pass_owner then
    local refresh = vim.fn.maparg("<leader>gdR", "n", false, true).callback
    if refresh then refresh(true) end
  else
    review.advance_review(nil, nil, nil, true)
  end
end

function M.open()
  vim.api.nvim_create_autocmd({ "FocusLost", "VimLeavePre" }, {
    group = vim.api.nvim_create_augroup("TDReviewResume", { clear = true }),
    callback = function() session.remember(owner()) end,
  })
  root = assert(git("rev-parse", "--show-toplevel"))
  if vim.env.TD_REVIEW_CONTEXT then
    local ctx = vim.json.decode(vim.env.TD_REVIEW_CONTEXT)
    vim.env.TD_REVIEW_CONTEXT = nil
    assert(ctx.repo == root and git("rev-parse", "HEAD") == ctx.head_oid, "PR checkout changed; reopen from TD")
    pr_stack(ctx, vim.json.decode(vim.env.TD_REVIEW_STACK or "[]"))
    vim.env.TD_REVIEW_STACK = nil
    open_diff(ctx, "scrollview")
    M.prepare_lsp(ctx)
    return
  end
  vim.api.nvim_create_user_command("ReviewStack", function()
    local parents = stack()
    vim.ui.select(vim.fn.sort(vim.tbl_keys(parents)), { prompt = "Review branch" }, function(name)
      if not name then return end
      if vim.t.review_first_pass_owner then return vim.notify("Switch to Diffview first") end
      session.remember(owner())
      if lib.get_current_view() then vim.cmd.DiffviewClose() end
      pending = false
      start_branch(name, parents[name])
    end)
  end, {})
  local focused, last_refresh, next_check = true, nil, 0
  vim.api.nvim_create_autocmd({ "WinScrolled", "CursorMoved" }, {
    callback = function()
      if not focused or not vim.w.diffview_review_code_bar then return end
      idle_at = vim.uv.now() + 500
    end,
  })
  vim.api.nvim_create_autocmd("FocusLost", { callback = function() focused = false end })
  vim.fn.timer_start(1000, function()
    if not branch or starting or pending or not vim.env.TD_LOCAL_REVIEW then return end

    local view = owner()
    if not waiting and (not view or view.review_refreshing) then return end
    local service = require("utils.diffview_review_agent").service(guide_path)
    local refresh = service and service.cwd == root and service.refresh
    local finished = refresh and refresh.at ~= last_refresh
    if finished then
      last_refresh = refresh.at
    elseif not focused or (view and view.review_outdated) or vim.uv.now() < next_check then
      return
    end
    next_check = vim.uv.now() + 6000
    advance.check_disk(root, function()
      if starting or owner() ~= view then return end
      -- Background work and requested thread fixes can advance. Never move an active reader for other edits.
      if waiting or not focused or (finished and refresh.thread) then
        M.defer_refresh(view)
        M.resume_refresh()
      elseif view and not view.review_refreshing then
        view.review_outdated = true
        require("utils.diffview_review_tui").refresh_header(view)
      end
    end)
  end, { ["repeat"] = -1 })
  vim.api.nvim_create_autocmd("FocusGained", {
    callback = function()
      focused, idle_at = true, 0
      if not branch and not starting then return end
      M.defer_refresh(owner())
      M.resume_refresh()
    end,
  })
  vim.api.nvim_create_autocmd({ "WinEnter", "ModeChanged", "BufWritePost" }, {
    callback = function()
      if pending then vim.schedule(M.resume_refresh) end
    end,
  })
  start_branch(git("branch", "--show-current"))
end

return M
