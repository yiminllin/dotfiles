local M = {}

local github_icon = ""

function M.focus_label(win, label)
	return ("%%#DiffviewReviewPatchProgress#%%{v:lua.require('utils.diffview_review_format').focused(%d,'%s')}%%*"):format(win, label)
end

function M.focused(win, label)
	if tonumber(vim.g.actual_curwin) ~= win then return "" end
	return label == "" and " ◆ " or (" ◆ " .. label .. " ")
end

local focus_separator

local function code_bar(win)
	local bar = vim.w[win].diffview_review_code_bar
	return bar and bar.buf == vim.api.nvim_win_get_buf(win) and bar or nil
end

function M.update_focus_separator()
	local win = vim.api.nvim_get_current_win()
	local bar = code_bar(win)
	-- Neovim takes a vertical separator's highlight from the split on its left.
	local left = bar and bar.side == "RIGHT" and vim.fn.win_getid(vim.fn.winnr("h"))
	local owner = bar and (bar.side == "LEFT" and win or (left and left > 0 and left ~= win and left)) or nil
	if owner and not (code_bar(owner) or vim.w[owner].diffview_review_dock) then owner = nil end
	if focus_separator and focus_separator.win == owner then return end
	if focus_separator and vim.api.nvim_win_is_valid(focus_separator.win) then
		local opts = vim.wo[focus_separator.win]
		if opts.winhighlight == focus_separator.focused then opts.winhighlight = focus_separator.original end
	end
	focus_separator = nil
	if owner then
		local original = vim.wo[owner].winhighlight
		local groups = vim.split(original, ",", { plain = true, trimempty = true })
		groups = vim.tbl_filter(function(group) return not vim.startswith(group, "WinSeparator:") end, groups)
		groups[#groups + 1] = "WinSeparator:DiagnosticHint"
		local focused = table.concat(groups, ",")
		vim.wo[owner].winhighlight = focused
		focus_separator = { win = owner, original = original, focused = focused }
	end
end

function M.set_code_winbar(win, side, text)
	vim.w[win].diffview_review_code_bar = { buf = vim.api.nvim_win_get_buf(win), side = side, text = text }
	vim.wo[win].winbar = ("%%{%%v:lua.require('utils.diffview_review_format').code_winbar(%d)%%}"):format(win)
	M.update_focus_separator()
end

function M.code_winbar(win)
	local bar = code_bar(win)
	if not bar then return "" end
	if tonumber(vim.g.actual_curwin) ~= win then return bar.text end
	-- Keep completed progress cells colored in the focused header.
	local text = bar.text
		:gsub("%%%%", "\1")
		:gsub("%%#DiagnosticOk#(.-)%%%*", "\2%1\3")
		:gsub("%%#[^#]+#", "")
		:gsub("%%%*", "")
		:gsub("\1", "%%%%")
		:gsub("\2(.-)\3", "%%#DiagnosticOk#%1%%#DiffviewReviewFocusedWinbar#")
	return "%#DiffviewReviewFocusedWinbar# ◆ " .. text .. "%="
end

function M.comment_sign(row, first, last, icon)
	if row == first then
		local text = (first == last and "│" or "╭") .. icon
		return vim.fn.strdisplaywidth(text) <= 2 and text or icon
	end
	return row == last and "╰" or "│"
end

function M.pad_comment_lane(buf, namespace, row)
	-- Neovim packs signs left on each row, even with a fixed two-slot gutter.
	vim.api.nvim_buf_set_extmark(buf, namespace, row, 0, { sign_text = "  ", priority = 100 })
end

function M.hunk_sign(viewed)
	return viewed and "║" or "┃", "DiagnosticOk"
end

function M.color_hunk_group(buf, namespace, rails, previous, group)
	if previous == group then return end
	local function paint(key, highlight)
		for _, rail in ipairs(rails[key] or {}) do
			rail.opts.sign_hl_group = highlight
			vim.api.nvim_buf_set_extmark(buf, namespace, rail.row, 0, rail.opts)
		end
	end
	if previous then paint(previous, "DiagnosticOk") end
	if group then paint(group, "DiffviewReviewActiveGroup") end
end

function M.normalize_comment_text(value)
	return vim.trim(tostring(value or ""):gsub("\r\n", " "):gsub("\r", " "):gsub("\n", " "):gsub("%s+", " "))
end

function M.range_label(start_line, end_line)
	if start_line == end_line then
		return tostring(start_line)
	end
	return ("%d-%d"):format(start_line, end_line)
end

function M.is_guide_comment(comment)
	return type(comment) == "table" and comment.source == "guide"
end

function M.is_imported_github_comment(comment)
	return type(comment) == "table" and comment.source == "github"
end

local function is_stale_github_anchor(comment)
	return M.is_imported_github_comment(comment) and comment.github_line == nil and comment.original_line ~= nil
end

function M.is_file_level_comment(comment)
	return type(comment) == "table"
		and (
			comment.file_level == true
			or (M.is_guide_comment(comment) and comment.kind == "guide_note")
			or is_stale_github_anchor(comment)
		)
end

local function is_posted_comment(comment)
	local sync_status = tostring(comment and comment.sync_status or "")
	return sync_status == "posted"
		or sync_status == "exported"
		or sync_status == "exported-to-github"
		or (comment and comment.github_posted_at ~= nil)
		or (comment and comment.github_posted_pr ~= nil)
		or (comment and comment.github_comment_id ~= nil)
		or (comment and comment.github_review_id ~= nil)
end

function M.agent_status_label(status)
	return ({
		pending = "Queued",
		running = "Investigating",
		blocked = "Needs input",
		completed = "Answered",
		cancelled = "Cancelled",
		failed = "Failed",
		unavailable = "Unavailable",
		unread = "Unread",
		attention = "Needs attention",
	})[status] or "Comment"
end

function M.comment_status_text(comment)
	local labels = {}
	if comment and comment.guide_retired then
		table.insert(labels, "earlier guide")
	end
	local sync_status = tostring(comment and comment.sync_status or "")
	if is_stale_github_anchor(comment) then
		table.insert(labels, "stale original anchor")
	elseif comment and (comment.outdated == true or comment.stale == true) then
		table.insert(labels, "outdated")
	end

	if sync_status == "edited-locally" then
		table.insert(labels, "edited locally")
	elseif sync_status == "github-unknown-resolution" then
		table.insert(labels, "unknown resolution")
	elseif M.is_imported_github_comment(comment) and sync_status == "imported" then
		table.insert(labels, "imported")
	elseif is_posted_comment(comment) then
		table.insert(labels, "posted")
	elseif sync_status ~= "" then
		table.insert(labels, sync_status)
	end

	local anchor_status = tostring(comment and comment.anchor_status or "")
	if anchor_status == "moved" then
		local original_line = comment.anchor and comment.anchor.original and tonumber(comment.anchor.original.line)
		local resolved_line = tonumber(comment.line)
		if original_line and resolved_line then
			table.insert(labels, ("moved L%d→L%d"):format(original_line, resolved_line))
		else
			table.insert(labels, "moved anchor")
		end
	elseif anchor_status == "stale" then
		table.insert(labels, "stale anchor")
	elseif anchor_status == "ambiguous" then
		table.insert(labels, "ambiguous anchor")
	elseif anchor_status == "legacy_unverified" then
		table.insert(labels, "unverified legacy anchor")
	end

	return table.concat(labels, "; ")
end

function M.comment_source_label(comment)
	if M.is_imported_github_comment(comment) then
		local author = comment.author and tostring(comment.author) ~= "" and (" @" .. comment.author) or ""
		if comment.sync_status == "edited-locally" then
			return github_icon .. " Local edit" .. author
		end
		return github_icon .. " GitHub" .. author
	end
	local title = M.thread_badge(comment)
	return title
end

local severity_levels = {
	blocker = "High", critical = "High", high = "High",
	medium = "Medium", low = "Low",
	info = "Info", nit = "Info", curiosity = "Info",
}

function M.comment_body(comment)
	local body = tostring(comment and comment.body or "")
	if is_stale_github_anchor(comment) then
		local original_line = tonumber(comment.original_line)
		local original_start_line = tonumber(comment.original_start_line)
		local note = ("Imported from a stale GitHub anchor at original line %d."):format(original_line)
		if original_start_line and original_start_line ~= original_line then
			note = ("Imported from a stale GitHub anchor at original lines %d-%d."):format(
				original_start_line,
				original_line
			)
		end
		body = body ~= "" and (note .. "\n\n" .. body) or note
	end
	if
		M.is_guide_comment(comment)
		and comment.kind == "guide_suggestion"
		and comment.why
		and tostring(comment.why) ~= ""
	then
		body = body .. "\n\nWhy it matters: " .. tostring(comment.why)
	end
	return body
end

local function abbreviate(text, width, has_more)
	if not has_more and vim.fn.strdisplaywidth(text) <= width then
		return text
	end
	text = vim.fn.strcharpart(text, 0, width - 1)
	while vim.fn.strdisplaywidth(text) >= width do
		text = vim.fn.strcharpart(text, 0, vim.fn.strchars(text) - 1)
	end
	return text .. "…"
end

function M.comment_preview(comment, width, has_more)
	local body = vim.trim(tostring(comment and comment.body or ""))
	local first = M.normalize_comment_text(body:match("^[^\r\n]*") or "")
	if first == "" then
		first = "(empty comment)"
	end
	return abbreviate(first, math.max(1, math.min(width or 96, 96)), has_more or body:find("[\r\n]"))
end

function M.thread_kind(comment)
	if M.is_imported_github_comment(comment) then return "remote" end
	if M.is_guide_comment(comment) then return "guide" end
	if comment.agent_status then return "ask" end
	return "note"
end

local suggestion_categories = { finding = true, verification_gap = true, question = true, curiosity = true, nit = true }

function M.suggestion_category(value)
	return suggestion_categories[value] and value or nil
end

function M.thread_category(comment)
	if M.is_imported_github_comment(comment) then return "remote" end
	local category = M.suggestion_category(comment.category)
	if category then return category end
	local body = tostring(comment.body or ""):lower()
	local severity = vim.trim(tostring(comment.severity or "")):lower()
	if body:match("^%s*verification gap:") or severity == "verification gap" then return "verification_gap" end
	if body:match("^%s*curiosity:") or severity == "curiosity" then return "curiosity" end
	if body:match("^%s*question:") or severity == "clarification" or severity == "follow-up" then return "question" end
	if body:match("^%s*nit:") or severity == "nit" then return "nit" end
	local level = severity_levels[severity]
	if body:match("^%s*finding:") or (level and level ~= "Info") then return "finding" end
	return M.thread_kind(comment)
end

local badges = {
	remote = github_icon .. " GitHub thread",
	guide = "i Guide note",
	ask = "? Ask Pi",
	note = "󰌾 Private note",
	finding = "! Finding",
	verification_gap = "… Needs a check",
	question = "? Question",
	curiosity = "? Curiosity",
	nit = "~ Nit",
}

function M.thread_badge(comment)
	local category = M.thread_category(comment)
	local level = severity_levels[vim.trim(tostring(comment.severity or "")):lower()]
	if not level and (category == "nit" or category == "curiosity") then level = "Info" end
	local badge = badges[category]
	local title = level and (badge .. " · " .. level) or badge
	local hl = level and ("DiffviewReviewGuide" .. level) or "DiffviewReviewCommentSign"
	return title, hl, badge:match("^%S+"), level
end

function M.thread_preview(comment)
  local title, hl, icon = M.thread_badge(comment)
  return {
    title = title, hl = hl, icon = icon, text = M.thread_summary(comment, 66),
    show = not (comment.resolved or comment.local_resolved)
      and (comment.agent_status == "pending" or M.thread_unread(comment)),
  }
end

local comment_bubble

function M.close_preview()
  if comment_bubble and vim.api.nvim_win_is_valid(comment_bubble) then
    vim.api.nvim_win_close(comment_bubble, true)
  end
  comment_bubble = nil
end

function M.show_preview()
  local expanded = vim.b.lsp_floating_preview
  if expanded and vim.api.nvim_win_is_valid(expanded) then return end
  local previews = vim.b.diffview_review_previews
  local preview = previews and previews[tostring(vim.api.nvim_win_get_cursor(0)[1])]
  if not preview or not preview.show then return end
  M.close_preview()
  local text = M.comment_preview({ body = preview.text }, vim.api.nvim_win_get_width(0) - 2)
  local width = math.min(vim.api.nvim_win_get_width(0) - 2,
    math.max(vim.fn.strdisplaywidth(text), vim.fn.strdisplaywidth(preview.title) + 2))
  if width < 10 then return end
  local buf = vim.api.nvim_create_buf(false, true)
  vim.bo[buf].bufhidden = "wipe"
  vim.api.nvim_buf_set_lines(buf, 0, -1, false, { text })
  comment_bubble = vim.api.nvim_open_win(buf, false, {
    relative = "cursor", row = 1, col = 0, width = width, height = 1,
    border = "rounded", title = " " .. preview.title .. " ", style = "minimal", focusable = false,
  })
  local options = vim.wo[comment_bubble]
  options.wrap, options.diff, options.scrollbind, options.cursorbind = false, false, false, false
  vim.wo[comment_bubble].winhl = "Normal:DiffviewReviewCommentPreview,FloatBorder:" .. preview.hl .. ",FloatTitle:" .. preview.hl
end

function M.change_to_line_end()
	vim.api.nvim_feedkeys((vim.v.count > 0 and vim.v.count or "") .. "C", "ni", false)
end

function M.thread_unread(comment)
	if comment.agent_unread then return true end
	if comment.review_status then return comment.review_status == "Unread" end
	return not (comment.resolved or comment.local_resolved)
end

function M.mark_thread_read(comment)
	if not M.thread_unread(comment) then return false end
	comment.review_status, comment.agent_unread = "Pending", nil
	return true
end

function M.thread_state(comment)
	local job = comment.agent_status
	if job == "pending" then return "Queued" end
	if job == "running" then return "Replying" end
	if job == "blocked" then return "Needs input" end
	if M.thread_unread(comment) then return "Unread" end
	return comment.review_status or "Done"
end

function M.thread_summary(comment, width)
	local body = tostring(comment.summary or comment.body or "")
	body = body:gsub("^%s*Finding:%s*", ""):gsub("^%s*Question:%s*", ""):gsub("^%s*Verification gap:%s*", "")
	return M.comment_preview({ body = body }, width)
end

function M.split_comment_text(text)
	text = tostring(text or "")
	if text == "" then
		return { "" }
	end
	return vim.split(text, "\n", { plain = true })
end

return M
