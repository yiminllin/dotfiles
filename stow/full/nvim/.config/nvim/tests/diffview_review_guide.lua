vim.opt.runtimepath:append("stow/full/nvim/.config/nvim")
local owners = require("utils.codeowners")
local guide = require("utils.diffview_review_guide")
local state = require("utils.diffview_review_state")
local phoenix = "@ZiplineTeam/phoenix-reviewers"
local rules = owners.parse({
  "/ash/ " .. phoenix,
  "/ash/physics/ @ZiplineTeam/phoenix-physics-reviewers",
  "/ash/physics/models/ " .. phoenix .. " @ZiplineTeam/p2-gnc",
  "*.bzl @ZiplineTeam/developer-productivity",
  "/ash/**/BUILD.bazel " .. phoenix .. " @ZiplineTeam/p2-gnc",
  "/ash/core/config_gen.bzl " .. phoenix .. " @ZiplineTeam/developer-productivity",
  "/ash/unowned/ # explicit unowned override",
  "/directory\\ with\\ spaces/ " .. phoenix,
  "!ash/ignored/ " .. phoenix,
  "/ash/[invalid]/ @someone",
})
assert(owners.owned_by(rules, "ash/core/a.rs", phoenix))
assert(not owners.owned_by(rules, "ash/physics/a.rs", phoenix), "last matching rule replaces broad ownership")
assert(owners.owned_by(rules, "ash/physics/models/a.rs", phoenix), "shared ownership includes Phoenix")
assert(not owners.owned_by(rules, "ash/core/a.bzl", phoenix), "global overrides apply after directory rules")
assert(owners.owned_by(rules, "ash/core/config_gen.bzl", phoenix), "later specific overrides restore shared ownership")
assert(owners.owned_by(rules, "ash/BUILD.bazel", phoenix), "double-star matches zero directories")
assert(owners.owned_by(rules, "ash/physics/deep/BUILD.bazel", phoenix))
assert(not owners.owned_by(rules, "ash/unowned/a.rs", phoenix))
assert(owners.owned_by(rules, "directory with spaces/a.rs", phoenix))
assert(not owners.owned_by(rules, "elsewhere/a.rs", phoenix))
assert(owners.matches("docs/", "nested/docs/a.md"), "unanchored directory matches at any depth")
assert(not owners.matches("/docs/", "nested/docs/a.md"))
assert(not owners.matches("/docs/", "docs"), "directory rule does not match a file of the same name")
assert(owners.matches("/docs/*", "docs/subdir/deep/a.md"), "matched directories pass ownership to descendants")
assert(owners.matches("/docs/*.md", "docs/a.md"))
assert(not owners.matches("/docs/*.md", "docs/subdir/a.md"), "single star cannot cross a slash")
assert(owners.matches("/docs/**", "docs/subdir/a.md"))
assert(not owners.matches("/docs/**", "docs"))
assert(owners.matches("/a/?/file.txt", "a/b/file.txt"))
assert(not owners.matches("/a/?/file.txt", "a/bb/file.txt"))

local original_systemlist = vim.fn.systemlist
local commands = {}
vim.fn.systemlist = function(args)
  table.insert(commands, args)
  return { "/ash/ " .. phoenix }
end
assert(owners.owned_by(owners.read("/fixture", "exact-head"), "ash/a.rs", phoenix))
assert(commands[1][5] == "exact-head:.github/CODEOWNERS", "read ownership from the head revision")
vim.fn.systemlist = original_systemlist

local entries = {
  { path = "b.rs", viewed = true },
  { path = "a.rs", viewed = false },
  { path = "c.rs", viewed = false },
}
local progress = guide.progress(entries, "a.rs", true)
assert(progress:find("position 2/3", 1, true))
assert(not progress:find("reviewed", 1, true), "route position must not duplicate completion counters")
assert(guide.progress(entries, "a.rs", true, 15) == "Phoenix 2/3", "narrow windows keep route position visible")
assert(guide.progress({}, nil, true):find("no matching files", 1, true))
local diagram = { "    +-------+", "    | Flow  |", "    +-------+", "", "       |", "       v" }
assert(vim.deep_equal(guide.diagram(diagram), diagram), "diagram indentation and blank lines must survive")
assert(vim.deep_equal(guide.diagram(table.concat(diagram, "\n")), diagram))
assert(vim.deep_equal(guide.diagram({ "first\n  second" }), { "first", "  second" }))
print("diffview_review_guide: all tests passed")
