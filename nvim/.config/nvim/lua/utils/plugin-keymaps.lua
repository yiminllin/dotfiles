return function(maps)
  for _, map in ipairs(maps) do
    vim.keymap.set(map.mode or "n", map[1], map[2], { desc = map.desc, nowait = map.nowait, silent = map.silent })
  end
end
