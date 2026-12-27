local paper_icon = require("utils.paper_icons")
local M = {}

local github_icon = paper_icon("roles", "github")

function M.focus_label(win, label)
	return ("%%#DiffviewReviewPatchProgress#%%{v:lua.require('utils.diffview_review_format').focused(%d,'%s')}%%*"):format(win, label)
end

function M.focused(win, label)
	if tonumber(vim.g.actual_curwin) ~= win then return string.rep(" ", #label + (label == "" and 3 or 4)) end
	local mark = " " .. paper_icon("review", "focused_pane") .. " "
	return label == "" and mark or (mark .. label .. " ")
end

local function code_bar(win)
	if not vim.api.nvim_win_is_valid(win) then return end
	local bar = vim.w[win].diffview_review_code_bar
	return bar and bar.buf == vim.api.nvim_win_get_buf(win) and bar or nil
end

-- Keep deletions quiet until the reviewer enters Before.
local focused_before
local border = "WinSeparator:DiffviewReviewFocusBorder"

function M.update_before_focus()
	local win = vim.api.nvim_get_current_win()
	local bar = code_bar(win)
	local before = bar and bar.side == "LEFT" and win or nil
	if focused_before and focused_before.win == before then return end
	if focused_before and vim.api.nvim_win_is_valid(focused_before.win) then
		local opts = vim.wo[focused_before.win]
		if opts.winhighlight == focused_before.active then opts.winhighlight = focused_before.original end
	end
	focused_before = nil
	if not before then return end
	local original = vim.wo[win].winhighlight:gsub(",?" .. border, "")
	local active = original:gsub(":DiffviewReviewRemovedLine", ":DiffviewReviewBeforeLine")
		:gsub(":DiffviewLeftDiffText", ":DiffviewReviewBeforeWord")
		:gsub(":DiffviewReviewContext", ":Normal")
	local extra = "DiffviewReviewRemovedLine:DiffviewReviewBeforeLine,DiffviewLeftDiffText:DiffviewReviewBeforeWord"
	active = active == "" and extra or active .. "," .. extra
	vim.wo[win].winhighlight = active
	focused_before = { win = win, active = active, original = original }
end

-- The separator belongs to the window on its left. Keep the Before contrast
-- override reversible when the middle pane shares that same separator.
function M.focus_border(win, active)
	local opts = vim.wo[win]
	local current = opts.winhighlight
	local style = current:gsub(",?" .. border, "")
	if active then style = style == "" and border or style .. "," .. border end
	if current == style then return end
	if focused_before and focused_before.win == win and focused_before.active == current then
		focused_before.active = style
	end
	opts.winhighlight = style
end

function M.set_code_winbar(win, side, text, file, stats)
	vim.w[win].diffview_review_code_bar = { buf = vim.api.nvim_win_get_buf(win), side = side, text = text, file = file, stats = stats }
	local bar = ("%%{%%v:lua.require('utils.diffview_review_format').code_winbar(%d)%%}"):format(win)
	if vim.wo[win].winbar ~= bar then vim.wo[win].winbar = bar end
	M.update_before_focus()
end

function M.code_winbar(win)
	local bar = code_bar(win)
	if not bar then return "" end
	if vim.w[win].review_indicators then
		local active = tonumber(vim.g.actual_curwin) == win
		local name = bar.side == "LEFT" and "Before" or "After"
		local group = active and "DiffviewReviewPaneActive" or "DiffviewReviewPaneIdle"
		return "%#" .. group .. "#%=" .. (active and name:upper() or name) .. "%="
	end
	local label = bar.text
	if tonumber(vim.g.actual_curwin) ~= win then return label end
	local text = label:gsub("%%%%", "\1"):gsub("%%#[^#]+#", ""):gsub("%%%*", ""):gsub("\1", "%%%%")
	return "%#DiffviewReviewFocusedWinbar#" .. text .. (text:find("%=", 1, true) and "" or "%=")
end

function M.thread_marker(comment)
	local status = M.thread_state(comment)
	return {
		count = 1 + #(comment.replies or {}), unread = M.unread_count(comment),
		done = status == "Done", busy = status == "Queued" or status == "Replying",
		attention = status == "Needs input",
	}
end

function M.add_indicator(markers, line, last, comment)
	local marker = M.thread_marker(comment)
	marker.line, marker.last = line, last
	table.insert(markers, marker)
end

function M.comment_sign(row, first, last, icon)
	if row == first then
		local text = (first == last and "│" or "╭") .. icon
		return vim.fn.strdisplaywidth(text) <= 2 and text or icon
	end
	return row == last and "╰" or "│"
end

-- Use the native diff for the number column, even without a Guide catalog.
function M.gutter(side)
	if vim.v.virtnum ~= 0 then return "" end
	if vim.fn.foldclosed(vim.v.lnum) >= 0 then
		return "%#DiffviewReviewFold#%= " .. paper_icon("review", "folded_content") .. "   "
	end
	local changed = vim.fn.diff_hlID(vim.v.lnum, 1) ~= 0
	local before = side == "LEFT"
	local group = "DiffviewReviewGutter"
	if vim.v.relnum == 0 and tonumber(vim.g.actual_curwin) == vim.api.nvim_get_current_win() then
		group = "DiffviewReviewCurrentNumber"
	elseif changed then
		group = before and "DiffviewReviewRemoved" or "DiffviewReviewAdded"
	end
	return "%#" .. group .. "#%= %l " .. (changed and paper_icon("review", before and "before" or "after") or " ") .. "  "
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
			table.insert(labels, ("moved L%d%sL%d"):format(original_line, paper_icon("navigation", "next"), resolved_line))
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
	return text .. paper_icon("navigation", "ellipsis")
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
	guide = paper_icon("review", "guide_note") .. " Guide note",
	ask = paper_icon("review", "question") .. " Ask Pi",
	note = paper_icon("review", "private_note") .. " Private note",
	finding = paper_icon("review", "finding") .. " Finding",
	verification_gap = paper_icon("review", "verification_gap") .. " Needs a check",
	question = paper_icon("review", "question") .. " Question",
	curiosity = paper_icon("review", "question") .. " Curiosity",
	nit = paper_icon("review", "nit") .. " Nit",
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

-- Old reviews only recorded thread state. An agent notification identifies the latest reply.
local function read_through(comment)
	if comment.read_through ~= nil then return comment.read_through end
	local total = 1 + #(comment.replies or {})
	if comment.agent_unread then return total - 1 end
	if comment.review_status then return comment.review_status == "Unread" and 0 or total end
	return (comment.resolved or comment.local_resolved) and total or 0
end

function M.message_unread(comment, index)
	return index > read_through(comment) and not (comment.read_ahead or {})[tostring(index)]
end

function M.unread_count(comment)
	return math.max(0, 1 + #(comment.replies or {}) - read_through(comment) - vim.tbl_count(comment.read_ahead or {}))
end

function M.thread_unread(comment)
	return M.unread_count(comment) > 0
end

function M.set_thread_state(comment, state)
	comment.review_status = state
	if state == "Done" then
		comment.read_through = 1 + #(comment.replies or {})
		comment.read_ahead, comment.agent_unread = nil, nil
	end
end

function M.mark_thread_read(comment, visible)
	if not M.thread_unread(comment) then return false end
	if not visible then
		comment.read_through = 1 + #(comment.replies or {})
		comment.read_ahead, comment.agent_unread = nil, nil
		return true
	end
	local through, ahead = read_through(comment), comment.read_ahead or {}
	local changed = false
	for _, index in ipairs(visible) do
		if index <= 1 + #(comment.replies or {}) and M.message_unread(comment, index) then
			ahead[tostring(index)] = true
			changed = true
		end
	end
	if not changed then return false end
	while ahead[tostring(through + 1)] do
		through = through + 1
		ahead[tostring(through)] = nil
	end
	comment.read_through, comment.read_ahead = through, next(ahead) and ahead or nil
	if not M.thread_unread(comment) then comment.agent_unread = nil end
	return true
end

function M.thread_matches(comment, key)
	if key == "u" then return M.thread_unread(comment) end
	return key == "T" or M.thread_state(comment) ~= "Done"
end

function M.thread_state(comment)
	local job = comment.agent_status
	if job == "pending" then return "Queued" end
	if job == "running" then return "Replying" end
	if job == "blocked" then return "Needs input" end
	return comment.review_status == "Done" and "Done" or "Open"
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
