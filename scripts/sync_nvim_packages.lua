local lockfile = vim.fn.stdpath("config") .. "/nvim-pack-lock.json"
local locked = vim.json.decode(table.concat(vim.fn.readfile(lockfile), "\n")).plugins

-- vim.pack.get() reports the locked revision, not the current Git checkout.
local function revision(path)
  local result = vim.system({ "git", "rev-parse", "HEAD" }, { cwd = path, text = true }):wait()
  assert(result.code == 0, result.stderr)
  return vim.trim(result.stdout)
end

local active = 0
local changed = {}
for _, plugin in ipairs(vim.pack.get(nil, { info = false })) do
  if plugin.active then
    active = active + 1
    local name = plugin.spec.name
    assert(locked[name], "Missing lock entry for " .. name)
    if revision(plugin.path) ~= locked[name].rev then
      changed[name] = plugin.path
    end
  end
end
assert(active > 0, "No active Neovim packages")

if next(changed) then
  vim.pack.update(vim.tbl_keys(changed), { target = "lockfile", force = true })
  for name, path in pairs(changed) do
    assert(revision(path) == locked[name].rev, "Could not restore locked revision for " .. name)
  end
end
