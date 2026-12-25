local system_clangd = vim.fn.executable("clangd") == 1

vim.pack.add({ "https://github.com/williamboman/mason.nvim.git" }, { confirm = false })
require("mason").setup()

local registry = require("mason-registry")
local servers = require("lsp_servers")
local missing = {}
for name, server in pairs(servers) do
  local use_system = name == "clangd" and system_clangd
  if server.mason and not use_system and not registry.is_installed(server.mason) then
    table.insert(missing, server.mason)
  end
end
if #missing > 0 then
  vim.cmd.MasonInstall({ args = missing })
end

if not servers.julials then
  return
end

local julia = {
  "julia",
  "--startup-file=no",
  "--project=@nvim-lspconfig",
  "-e",
  [[if Base.find_package("LanguageServer") === nothing; using Pkg; Pkg.add("LanguageServer"); end]],
}
local result = vim.system(julia, { text = true }):wait()
if result.code ~= 0 then
  error("Could not install Julia LanguageServer.jl:\n" .. result.stderr, 0)
end
