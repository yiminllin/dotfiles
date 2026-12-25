-- Keys are Neovim server names. Julia installs its server with Pkg.
return {
  clangd = { mason = "clangd" },
  lua_ls = { mason = "lua-language-server" },
  julials = {},
  rust_analyzer = { mason = "rust-analyzer" },
  pyright = { mason = "pyright" },
  marksman = { mason = "marksman" },
}
