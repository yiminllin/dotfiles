local paper_icon = require("utils.paper_icons")
local M = {}
local format = require("utils.diffview_review_format")

function M.open(title, initial, on_save, close_after_save, placement)
  title = " " .. title .. " "
  local source_win = vim.api.nvim_get_current_win()
  local source_cursor = vim.api.nvim_win_get_cursor(source_win)
  local bufnr = vim.api.nvim_create_buf(false, true)

  vim.api.nvim_buf_set_lines(bufnr, 0, -1, false, format.split_comment_text(initial))
  pcall(vim.api.nvim_buf_set_name, bufnr, "diffview-review-comment")
  vim.bo[bufnr].bufhidden = "wipe"
  vim.bo[bufnr].buftype = "acwrite"
  vim.bo[bufnr].filetype = "markdown"
  vim.bo[bufnr].swapfile = false

  local minimum = vim.w[source_win].review_indicators and 1 or 32
  local width = math.min(68, math.max(minimum, vim.api.nvim_win_get_width(source_win) - 4), vim.o.columns - 2)
  local origin = vim.fn.win_screenpos(source_win)
  local cursor_row = origin[1] + vim.fn.winline() - 2 + (vim.wo[source_win].winbar ~= "" and 1 or 0)
  local below = vim.o.lines - vim.o.cmdheight - 2 - cursor_row - 1
  local above = below < 7 and cursor_row > below
  local height = math.max(1, math.min(5, (above and cursor_row or below) - 2))
  local config = {
    relative = "editor",
    row = above and math.max(0, cursor_row - height - 2) or cursor_row + 1,
    col = math.min(origin[2], vim.o.columns - width - 2),
    width = width,
    height = height,
    style = "minimal",
    border = "rounded",
    zindex = 60,
    title = title,
  }
  if placement then config = vim.tbl_extend("force", config, placement) end
  local winid = vim.api.nvim_open_win(bufnr, false, config)
  -- A floating editor can inherit window-local options from the diff pane.
  local options = vim.wo[winid]
  options.diff, options.cursorbind, options.scrollbind = false, false, false
  options.foldenable, options.wrap, options.smoothscroll = false, true, true
  options.winhl = "Normal:DiffviewReviewEditor,FloatBorder:DiffviewReviewEditorBorder,FloatTitle:DiffviewReviewEditorTitle"
  vim.api.nvim_set_current_win(winid)
  local function restore_source()
    if vim.api.nvim_win_is_valid(source_win) then
      vim.api.nvim_set_current_win(source_win)
      pcall(vim.api.nvim_win_set_cursor, source_win, source_cursor)
    end
  end

  local overflow = ""
  local function update_title()
    if vim.api.nvim_get_current_win() ~= winid then
      return
    end
    local view = vim.fn.winsaveview()
    local total = vim.api.nvim_win_text_height(winid, {}).all
    local remaining = vim.api.nvim_win_text_height(winid, {
      start_row = view.topline - 1,
      start_vcol = view.skipcol,
    }).all
    local above, below = total - remaining, math.max(0, remaining - vim.api.nvim_win_get_height(winid))
    local badge = (above > 0 and (" %s %d"):format(paper_icon("navigation", "up"), above) or "")
      .. (below > 0 and (" %s %d"):format(paper_icon("navigation", "down"), below) or "")
    if badge ~= overflow then
      overflow = badge
      vim.api.nvim_win_set_config(winid, {
        title = badge == "" and title or {
          { badge .. " ", "DiffviewReviewWinbarUnviewed" },
          { title, "DiffviewReviewEditorTitle" },
        },
      })
    end
  end
  vim.api.nvim_create_autocmd({ "TextChanged", "TextChangedI" }, { buffer = bufnr, callback = update_title })
  local scroll = vim.api.nvim_create_autocmd("WinScrolled", {
    pattern = tostring(winid),
    callback = function() vim.schedule(update_title) end,
  })
  update_title()
  local submitted = false
  vim.api.nvim_create_autocmd("BufWriteCmd", {
    buffer = bufnr,
    callback = function()
      local body = table.concat(vim.api.nvim_buf_get_lines(bufnr, 0, -1, false), "\n")
      if submitted or (close_after_save and vim.trim(body) == "") then
        return
      end
      on_save(body)
      vim.bo[bufnr].modified = false
      if close_after_save then
        submitted = true
        -- Let :wq close the draft; close it here after a plain :w.
        vim.schedule(function()
          if vim.api.nvim_win_is_valid(winid) then
            vim.api.nvim_win_close(winid, true)
          end
        end)
      end
    end,
  })
  vim.api.nvim_create_autocmd("WinClosed", {
    pattern = tostring(winid),
    once = true,
    callback = function()
      vim.api.nvim_del_autocmd(scroll)
      vim.schedule(restore_source)
    end,
  })
  vim.bo[bufnr].modified = false
  vim.cmd.startinsert()
  return winid
end

return M
