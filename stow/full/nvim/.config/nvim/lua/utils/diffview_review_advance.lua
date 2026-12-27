local M = {}
local chunks = require("utils.diffview_review_chunks")
local anchor = require("utils.diffview_review_anchor")

-- Yield to Neovim between Git operations. Standalone callers can still use the synchronous API.
function M.run(args, opts)
  local async = require("diffview.async")
  local spawn = async.wrap(function(done)
    vim.system(args, opts, vim.schedule_wrap(done))
  end, 1)
  return async.await(spawn())
end

-- Use the same exclusions for snapshots, change detection and LSP comparisons.
function M.paths(private)
  local paths = private and {} or { "." }
  for _, pattern in ipairs({
    ".env", ".env.*", ".netrc", ".npmrc", ".pypirc", ".git-credentials", ".aws/**", ".ssh/**",
    "id_rsa", "id_ed25519", "id_ecdsa", "*.pem", "*.key", "*.p12", "*.pfx", "*.jks",
    "credentials", "credentials.*", "secrets.*", "*.tfstate*",
  }) do
    paths[#paths + 1] = (private and ":(icase,glob)**/" or ":(exclude,icase,glob)**/") .. pattern
  end
  return paths
end

local last_index

-- Compare with the last private index, not HEAD: already reviewed edits are not new.
function M.check_disk(root, changed)
  local index = last_index
  if not index or index.root ~= root or index.busy then return end
  index.busy = true
  local args = vim.list_extend({ "git", "--no-optional-locks", "status", "--porcelain=v2", "--branch",
    "--no-ahead-behind", "--untracked-files=normal", "-z", "--" }, M.paths())
  vim.system(args, { cwd = root, env = { GIT_INDEX_FILE = index.path } }, vim.schedule_wrap(function(result)
    index.busy = false
    if result.code ~= 0 or last_index ~= index then return end
    for item in result.stdout:gmatch("[^%z]+") do
      local oid = item:match("^# branch%.oid (%x+)")
      if (oid and oid ~= index.head) or item:match("^[12] .[^.]") or item:match("^[?u] ") then
        changed()
        return
      end
    end
  end))
end

function M.working_head(root, head, run)
  local function git(args, env)
    local cmd = vim.list_extend({ "git" }, args)
    local opts = { cwd = root, text = true, env = env }
    if run then return run(cmd, opts) end
    return vim.system(cmd, opts):wait()
  end
  local index = git({ "rev-parse", "--path-format=absolute", "--git-path", "index" })
  if index.code ~= 0 then return nil, vim.trim(index.stderr) end
  local temporary = vim.fn.tempname()
  local env = { GIT_INDEX_FILE = temporary }
  local live = vim.env.TD_LOCAL_REVIEW == "1"
  local copied, err = vim.uv.fs_copyfile(vim.trim(index.stdout), temporary)
  if not copied then return nil, err end
  if live then
    -- Excluding a file from add alone would retain its staged content in the copy.
    local reset = git(vim.list_extend({ "reset", "-q", head, "--" }, M.paths(true)), env)
    if reset.code ~= 0 then
      vim.uv.fs_unlink(temporary)
      return nil, vim.trim(reset.stderr)
    end
  end
  local add = git(live and vim.list_extend({ "add", "-A", "--" }, M.paths()) or { "add", "-u", "--", "." }, env)
  local tree = add.code == 0 and git({ "write-tree" }, env) or add
  if live and tree.code == 0 then
    if last_index then vim.uv.fs_unlink(last_index.path) end
    last_index = { path = temporary, root = root, head = head }
  else
    vim.uv.fs_unlink(temporary)
  end
  if tree.code ~= 0 then return nil, vim.trim(tree.stderr) end

  local original = git({ "rev-parse", head .. "^{tree}" })
  if original.code ~= 0 then return nil, vim.trim(original.stderr) end
  if tree.stdout == original.stdout then return head end
  local date = git({ "show", "-s", "--format=%cI", head })
  if date.code ~= 0 then return nil, vim.trim(date.stderr) end
  local snapshot = git({ "commit-tree", "--no-gpg-sign", vim.trim(tree.stdout), "-p", head, "-m", "Diffview working copy" }, {
    GIT_AUTHOR_NAME = "Diffview", GIT_AUTHOR_EMAIL = "review@localhost", GIT_AUTHOR_DATE = vim.trim(date.stdout),
    GIT_COMMITTER_NAME = "Diffview", GIT_COMMITTER_EMAIL = "review@localhost", GIT_COMMITTER_DATE = vim.trim(date.stdout),
  })
  if snapshot.code ~= 0 then return nil, vim.trim(snapshot.stderr) end
  local oid = vim.trim(snapshot.stdout)
  if live then
    -- One local ref per checkout keeps the latest snapshot reachable. Git expires older reflog entries.
    local ref = "refs/td-review/" .. vim.fn.sha256(root)
    local pin = git({ "update-ref", "--create-reflog", ref, oid })
    if pin.code ~= 0 then return nil, vim.trim(pin.stderr) end
  end
  return oid
end

local function unique_hunks(catalog, at_base_line)
  local by_patch = {}
  for _, hunk in ipairs(catalog.hunks) do
    local patch = table.concat(hunk.patch, "\n", hunk.kind == "hunk" and 2 or 1)
    local key = vim.json.encode({
      hunk.path,
      hunk.oldpath or "",
      hunk.status,
      hunk.file_change or "",
      patch,
      at_base_line and hunk.left_start or false,
    })
    if by_patch[key] == nil then
      by_patch[key] = hunk.id
    else
      by_patch[key] = false
    end
  end
  return by_patch
end

-- Compare full-diff hunks at the same base line. Earlier edits can shift the working-copy line.
function M.recent(root, base, baseline, head, paths, catalog, run, prior, commit)
  if head == baseline or head == commit then return {} end
  local known = {}
  -- A partial commit must not make older uncommitted hunks recent again.
  for _, revision in ipairs({ baseline, commit ~= baseline and commit or nil }) do
    if revision ~= base then
      local inventory, err = revision == baseline and prior
      if not inventory then inventory, err = chunks.inventory(root, base, revision, paths, true, run) end
      if not inventory then return nil, err end
      for key in pairs(unique_hunks(inventory, true)) do known[key] = true end
    end
  end
  local recent = {}
  for key, id in pairs(unique_hunks(catalog, true)) do
    if id and not known[key] then recent[id] = true end
  end
  return recent
end

function M.prepare(root, base, previous, head, paths, load_state, is_manual, run, baseline, commit)
  local old, err = chunks.inventory(root, base, previous, paths, true, run)
  if not old then
    return nil, err
  end
  local new
  new, err = chunks.inventory(root, base, head, paths, true, run)
  if not new then
    return nil, err
  end
  local recent
  recent, err = M.recent(root, base, baseline, head, paths, new, run, previous == baseline and old, commit)
  if not recent then return nil, err end
  local delta
  delta, err = chunks.inventory(root, previous, head, paths, false, run)
  if not delta then
    return nil, err
  end

  -- Read marks and replies may have changed while Git was running.
  local state = load_state()
  if not state then return nil end
  local next_state = vim.deepcopy(state)
  next_state.read_hunks = {}
  local previous_ids = {}
  local function match_hunks(at_base_line)
    local old_hunks, new_hunks = unique_hunks(old, at_base_line), unique_hunks(new, at_base_line)
    for key, old_id in pairs(old_hunks) do
      local new_id = new_hunks[key]
      if old_id and new_id then
        previous_ids[new_id] = previous_ids[new_id] or old_id
      end
    end
  end
  match_hunks(true)
  match_hunks(false)

  local affected, renames, files = {}, {}, {}
  for _, hunk in ipairs(delta.hunks) do
    affected[hunk.path] = true
    if hunk.oldpath then
      affected[hunk.oldpath] = true
      if hunk.status:match("^R") then
        renames[hunk.oldpath] = hunk.path
      end
    end
  end
  for _, hunk in ipairs(new.hunks) do
    local previous_id = previous_ids[hunk.id]
    if previous_id and state.read_hunks[previous_id] then
      next_state.read_hunks[hunk.id] = true
    end
  end
  for path in pairs(affected) do
    next_state.viewed[path] = nil
  end

  for _, comment in ipairs(next_state.comments or {}) do
    if is_manual(comment) and affected[comment.file] and (comment.side or "RIGHT") == "RIGHT" then
      local path = renames[comment.file] or comment.file
      if files[path] == nil then
        local source = vim.system({ "git", "show", head .. ":" .. path }, { cwd = root, text = true }):wait()
        files[path] = source.code == 0 and vim.split(source.stdout:gsub("\n$", ""), "\n", { plain = true }) or false
      end
      if not files[path] then
        comment.anchor_status = "stale"
      elseif comment.anchor then
        local resolution = anchor.resolve(comment.anchor, files[path], true)
        if path ~= comment.file and resolution.line then
          comment.anchor_history = comment.anchor_history or {}
          table.insert(comment.anchor_history, vim.deepcopy(comment.anchor))
          comment.file, comment.anchor.path = path, path
        end
        anchor.apply_resolution(comment, resolution)
      elseif comment.line then
        comment.anchor_status = "stale"
      else
        comment.file = path
      end
    end
  end
  local changed = vim.tbl_keys(affected)
  table.sort(changed)
  return { delta = delta, recent = recent, state = next_state, carried = vim.tbl_count(next_state.read_hunks), changed = changed, total = #new.hunks, catalog = new }
end

return M
