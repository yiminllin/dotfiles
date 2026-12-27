local function load(path)
  local ok, data = pcall(function()
    return vim.json.decode(table.concat(vim.fn.readfile(path), "\n"))
  end)
  return ok and type(data) == "table" and data or {}
end

local config = vim.env.XDG_CONFIG_HOME
if not config or config == "" then
  config = vim.fn.expand("~/.config")
end
local installed = load(config .. "/paper/icons.json")
local source = debug.getinfo(1, "S").source:sub(2)
local dir = vim.fs.dirname(vim.uv.fs_realpath(source) or source)
local defaults = load(dir .. "/../../../../../../shared/paper/.config/paper/icons.json")

return function(category, name)
  for _, catalog in ipairs({ installed, defaults }) do
    local group = catalog[category]
    local glyph = type(group) == "table" and group[name]
    if type(glyph) == "string" and vim.fn.strchars(glyph) == 1 and not glyph:find("%s") then
      return glyph
    end
  end
  return ""
end
