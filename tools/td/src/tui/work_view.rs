use super::{title_lookup::PrStatus, *};

pub(super) fn draw_search(frame: &mut Frame, app: &App, header: Rect, used: usize) {
    let editing = matches!(app.mode, Mode::Search);
    if !editing && app.filter.is_empty() {
        return;
    }
    let query = if editing { &app.input } else { &app.filter };
    let width = usize::from(header.width);
    let available = width.saturating_sub(used).max(12).min(width);
    let prefix = format!(" {} ", icon("actions", "search"));
    let cells = Line::from(query.as_str()).width();
    let prompt = Line::from(prefix.as_str()).width();
    let field = (prompt + cells + 1).max(16).min(available);
    let area = Rect::new(
        header.right() - field as u16,
        header.y,
        field as u16,
        header.height,
    );
    let style = Style::default()
        .fg(paper_color("ink", Color::Black))
        .bg(paper_color("amber_wash", Color::Yellow));
    frame.render_widget(ratatui::widgets::Clear, area);
    frame.render_widget(Paragraph::new(prefix).style(style), area);
    if field > prompt && area.height > 0 {
        let input = Rect::new(area.x + prompt as u16, area.y, (field - prompt) as u16, 1);
        let scroll = cells.saturating_sub(usize::from(input.width) - 1);
        frame.render_widget(
            Paragraph::new(query.as_str())
                .style(style)
                .scroll((0, scroll as u16)),
            input,
        );
        if editing {
            frame.set_cursor_position((input.x + (cells - scroll) as u16, input.y));
        }
    }
}

pub(super) fn draw_dashboard(frame: &mut Frame, app: &mut App) {
    let searching = matches!(app.mode, Mode::Search);
    let merging = matches!(app.mode, Mode::Merge);
    let choosing_category = app.list_prefix == Some('f');
    let selected_tab = Style::default()
        .fg(paper_color("ink", Color::Rgb(15, 23, 32)))
        .bg(paper_color("selection", accent()))
        .add_modifier(Modifier::BOLD);
    let tab = |label, key, selected| {
        let style = if selected {
            selected_tab.bg(paper_color("selection", Color::Rgb(250, 226, 191)))
        } else {
            Style::default().add_modifier(Modifier::DIM)
        };
        Line::from(choice_label(label, key, style))
    };
    let mut tab_lines = Vec::new();
    if choosing_category {
        let tabs = std::iter::once(tab("All", '0', app.category_filter.is_none())).chain(
            category::options(app.project.unwrap_or_default())
                .iter()
                .map(|choice| {
                    tab(
                        choice.label,
                        choice.key,
                        app.category_filter == Some(*choice),
                    )
                }),
        );
        let mut line = Line::default();
        for tab in tabs {
            if line.width() > 0 {
                if line.width() + 2 + tab.width() > usize::from(frame.area().width) {
                    tab_lines.push(std::mem::take(&mut line));
                } else {
                    line.push_span("  ");
                }
            }
            line.spans.extend(tab.spans);
        }
        tab_lines.push(line);
    }
    let tab_height = (tab_lines.len() as u16).min(frame.area().height.saturating_sub(4));
    let footer_lines = if searching {
        vec![shortcut_line("{Enter} apply · {Esc} cancel")]
    } else if merging {
        let mut summary = shortcut_line("{[1]} keeps metadata");
        summary.spans.insert(
            0,
            Span::raw(format!("Merge · {} marked · ", app.merge_ids.len())),
        );
        let keys = shortcut_line("{m} toggle · {Enter} preview (2+) · {Esc} cancel");
        if summary.width() + 3 + keys.width() <= frame.area().width as usize {
            summary.push_span(" · ");
            summary.spans.extend(keys.spans);
            vec![summary]
        } else {
            vec![summary, keys]
        }
    } else {
        Vec::new()
    };
    let [header, tabs_area, body, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(tab_height),
        Constraint::Min(1),
        Constraint::Length(footer_lines.len() as u16),
    ])
    .areas(frame.area());

    frame.render_widget(Paragraph::new(tab_lines), tabs_area);
    let mut scope = project_heading(app.project);
    if app.path.is_dir() {
        if let Some(host) = crate::data::local_host() {
            scope = format!("{} {host}  {scope}", agent::host_icon(host));
        }
    }
    let category = app.category_filter.map(|choice| choice.label);
    if app.board.is_some() {
        board::draw(frame, app, header, body, scope, category);
        if searching {
            app.hyperlinks.clear();
        }
        return;
    }
    if let Some(category) = category {
        scope.push_str(&format!(" {} ", icon("navigation", "breadcrumb")));
        scope.push_str(category);
    }
    let visible = app.visible_tasks();
    let done = visible
        .iter()
        .filter(|view| view.task.status == TaskStatus::Completed)
        .count();
    let digits = if frame.area().width >= 60 { 3 } else { 2 };
    let count = |icon, n: usize, style: Style| {
        Span::styled(
            format!("{icon} {n:<digits$}"),
            style.add_modifier(Modifier::BOLD),
        )
    };
    let mut project = Span::styled(format!(" {scope} "), selected_tab);
    let project_padding = 16usize.saturating_sub(project.width());
    project
        .content
        .to_mut()
        .extend(std::iter::repeat_n(' ', project_padding));
    let status = app.status_label();
    let status_gap = " ".repeat(11usize.saturating_sub(status.width()));
    let mut heading = vec![project, Span::raw(" "), status, Span::raw(status_gap)];
    let status_end: usize = heading.iter().map(Span::width).sum();
    match app.view {
        DashboardView::Pending => {
            for state in [TaskState::InProgress, TaskState::Next, TaskState::Waiting] {
                let total = visible
                    .iter()
                    .filter(|view| {
                        view.task.status == TaskStatus::Pending && view.task.state == state
                    })
                    .count();
                heading.extend([
                    count(state_icon(state), total, state_style(state)),
                    Span::raw(" "),
                ]);
            }
            heading.push(count(icon("progress", "done"), done, task_done_style()));
            heading.push(Span::styled(
                " (24h)",
                Style::default().add_modifier(Modifier::DIM),
            ));
        }
        DashboardView::State(state) => {
            heading.push(count(state_icon(state), visible.len(), state_style(state)));
        }
        DashboardView::Done => {
            heading.push(count(icon("progress", "done"), done, task_done_style()))
        }
    }
    if searching || !app.filter.is_empty() {
        heading.push(Span::raw("  "));
        if heading.iter().map(Span::width).sum::<usize>() + 16 > usize::from(header.width) {
            heading.truncate(4);
        }
        if status_end + 12 > usize::from(header.width) {
            heading.truncate(2);
        }
    } else if app.pr_titles.is_loading() {
        heading.push(Span::raw("  · refreshing links"));
    }
    let heading = Line::from(heading);
    let used = heading.width();
    frame.render_widget(heading, header);
    draw_search(frame, app, header, used);
    draw_task_table(frame, app, body);
    if searching {
        app.hyperlinks.clear();
    }

    frame.render_widget(
        Paragraph::new(footer_lines).style(Style::default().add_modifier(Modifier::DIM)),
        footer,
    );
}

fn keycap(key: &str) -> Span<'static> {
    Span::styled(format!("[{key}]"), key_style(Style::default()))
}

pub(super) const DASHBOARD_SHORTCUTS: &[(&str, &str)] = &[
    ("Space", "Switch between Board and Table"),
    ("c / C", "Open workspace / Agent settings"),
    ("h / l", "Board: left / right; {Ctrl-H/L} changes stage"),
    ("d", "Board: dim or restore linked Pi session"),
    ("p", "Switch project"),
    ("/ / Esc", "Search / Clear applied filter"),
    ("Tab / S-Tab", "Cycle Table task views"),
    (
        "f + digit",
        "Filter categories: Work {0–5}, Improve {0–6} ({0} = all)",
    ),
    ("j / k / ↑ / ↓", "Move between tasks (e.g. {5j} or {5k})"),
    (
        "gg / G / zz",
        "First task / Last task / Center selected task (Table only)",
    ),
    ("Ctrl-U / Ctrl-D", "Scroll half a page"),
    ("a / e / A", "Add / Edit / Add from template"),
    ("Ctrl-Space e", "Open linked notes in the tmux popup"),
    ("s / S", "State picker / Advance state through Done"),
    ("*", "Pin or unpin a non-recurring pending task"),
    ("y", "Copy title and description"),
    ("L", "Expand or collapse description and links"),
    ("m", "Mark tasks to merge"),
    ("r", "Re-sort Board; refresh links in Work, Read, Improve"),
    ("x", "Delete task"),
    ("Esc / q", "Return to All projects / Quit"),
];

pub(super) fn draw_shortcuts(
    frame: &mut Frame,
    scroll: u16,
    title: &str,
    shortcuts: &[(&str, &str)],
) {
    let panel = sized_popup_panel(frame, title, 76, (shortcuts.len() as u16 + 4).min(24));
    let [body, footer] = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(2.min(panel.height.saturating_sub(1))),
    ])
    .areas(panel);
    let lines: Vec<_> = shortcuts
        .iter()
        .skip(scroll as usize)
        .map(|&(key, label)| {
            let mut line = Line::from(vec![keycap(key), Span::raw(" ")]);
            line.spans.extend(shortcut_line(label).spans);
            line
        })
        .collect();
    frame.render_widget(
        Paragraph::new(lines).wrap(ratatui::widgets::Wrap { trim: true }),
        body,
    );
    draw_popup_help(
        frame,
        shortcut_line("{↑/↓} or {j/k} scroll · {Esc} close"),
        footer,
    );
}

pub(super) fn draw_task_table(frame: &mut Frame, app: &mut App, body: Rect) {
    let visible = app.visible_tasks();
    let show_project = app.project.is_none();
    let compact_width = (body.width / 4).clamp(8, 30);
    // Use the same width in every view, with a smaller share in narrow popups.
    let links_width = ((u32::from(body.width) * 55 / 100) as u16)
        .min(body.width.saturating_sub(35))
        .max(compact_width);
    let merging = matches!(app.mode, Mode::Merge);
    let mut widths = Vec::new();
    if merging {
        widths.push(Constraint::Length(4));
    }
    widths.push(Constraint::Length(5));
    if show_project {
        widths.push(Constraint::Length(5));
    }
    widths.extend([
        Constraint::Length(5),
        Constraint::Min(4),
        Constraint::Length(links_width),
    ]);
    let block = Block::bordered().border_style(
        Style::default()
            .fg(paper_color("border_strong", Color::Reset))
            .add_modifier(Modifier::DIM),
    );
    let [_, columns_area] =
        Layout::horizontal([Constraint::Length(3), Constraint::Fill(0)]).areas(block.inner(body));
    let columns = Layout::horizontal(widths.iter().copied())
        .flex(Flex::Start)
        .spacing(1)
        .split(columns_area);
    let text_width = columns[columns.len() - 2].width as usize;
    let links_column = columns[columns.len() - 1];
    let mut headers = vec![
        (UiField::State, UiField::State.label()),
        (UiField::Project, "Proj"),
        (UiField::Agent, UiField::Agent.label()),
        (
            UiField::Description,
            if text_width >= 11 {
                UiField::Description.label()
            } else {
                "Desc"
            },
        ),
        (UiField::Links, "Links"),
    ];
    if !show_project {
        headers.remove(1);
    }
    let mut headers: Vec<_> = headers
        .into_iter()
        .map(|(field, label)| Cell::from(format!("{}\n{label}", field.icon())))
        .collect();
    if merging {
        headers.insert(0, Cell::from("\nMark"));
    }
    let mut rows = Vec::new();
    let mut row_links = Vec::new();
    let mut heights = Vec::new();
    let mut pinned = None;
    for (task_index, view) in visible.iter().enumerate() {
        let task = &view.task;
        let work = &task.work;
        let start = rows.len();
        let project = task.project.as_deref().unwrap_or("");
        let mut style = task_row_style(project, task_index);
        if style.bg.is_some() {
            style = style.fg(paper_color("muted", Color::Rgb(104, 116, 124)));
        }
        if task.state.is_waiting() || task.status == TaskStatus::Completed {
            style = style.add_modifier(Modifier::DIM);
        }
        let links = references::display_links(work);
        // Reading presets duplicate their URL in Description. Show a plain title instead.
        let reading_label = (project == "read")
            .then(|| {
                links
                    .iter()
                    .filter_map(|link| link.2.as_ref())
                    .find(|link| link.url == task.description.trim())
                    .map(|link| {
                        if task.title.is_some() {
                            String::new()
                        } else {
                            link_title(link, work, &app.pr_titles)
                                .unwrap_or(&link.label)
                                .to_owned()
                        }
                    })
            })
            .flatten();
        let expanded = task_index == app.selected && app.expanded_details == Some(task.id);
        let mut layout = LinkLayout::new(usize::from(links_column.width));
        if expanded {
            layout.expand(links, work, &app.pr_titles);
        } else {
            layout.compact(&links);
        }
        row_links.extend(
            layout
                .targets
                .into_iter()
                .map(|(row, col, width, url)| (start + row, col, width, url)),
        );
        let mut link_lines = layout.lines;
        if link_lines.is_empty() {
            link_lines.push(Line::from("-"));
        }
        let done = task.status == TaskStatus::Completed;
        let state_entry = if done {
            icon("progress", "done")
        } else {
            state_icon(task.state)
        };

        let mark = app.merge_ids.iter().position(|&id| id == task.id);
        let body = reading_label.as_deref().unwrap_or(&task.description);
        let (mut text_lines, title_height) =
            task_text(task.title.as_deref(), body, text_width, expanded);
        if let Some(cadence) = task.cadence {
            let next = task
                .waiting_until
                .map_or_else(String::new, |date| format!(" · Next: {date}"));
            text_lines
                .extend(wrap_description(&format!("{}{next}", cadence.label()), text_width).lines);
        }
        if done {
            for line in &mut text_lines {
                for span in &mut line.spans {
                    span.style = span.style.add_modifier(Modifier::CROSSED_OUT);
                }
            }
        }
        let height = text_lines.len().max(link_lines.len());
        for index in 0..height {
            let line = text_lines.get(index).cloned().unwrap_or_default();
            let state_cell = if index == 0 {
                Cell::from(state_entry).style(task_state_style(task))
            } else {
                Cell::default()
            };
            let mut cells = vec![state_cell];
            if merging {
                let badge = match (index, mark) {
                    (0, Some(0)) => Cell::from("[1]").style(
                        Style::default()
                            .fg(accent())
                            .add_modifier(Modifier::BOLD)
                            .remove_modifier(Modifier::DIM),
                    ),
                    (0, Some(order)) => Cell::from(format!("+{}", order + 1)),
                    _ => Cell::default(),
                };
                cells.insert(0, badge);
            }
            if show_project {
                cells.push(
                    Cell::from(if index == 0 {
                        // Keep a cell for the wide glyph when Kitty receives erased blanks.
                        format!("{}\u{2002}", project_entry(project))
                    } else {
                        String::new()
                    })
                    .style(enum_style(PROJECT_FIELD, project)),
                );
            }
            cells.extend([
                if index == 0 {
                    app.agents.cell(task)
                } else {
                    Cell::default()
                },
                Cell::from(line).style({
                    let is_title = index < title_height;
                    let text_style = task_description_style(
                        style,
                        is_title,
                        task.status == TaskStatus::Pending && task.state == TaskState::None,
                        done,
                    );
                    if !expanded && !is_title && !done {
                        text_style.fg(paper_color("secondary", Color::Rgb(114, 125, 134)))
                    } else {
                        text_style
                    }
                }),
                Cell::from(link_lines.get(index).cloned().unwrap_or_default()).style(
                    Style::default()
                        .fg(paper_color("secondary", Color::Rgb(114, 125, 134)))
                        .remove_modifier(Modifier::BOLD),
                ),
            ]);
            rows.push(Row::new(cells).style(style));
        }
        if task.is_pinned_pending() {
            pinned.get_or_insert(start..start).end = rows.len();
        }
        heights.push(rows.len() - start);
    }
    if visible.is_empty() {
        let message = if app.active_filter().is_empty() {
            "No tasks here. Press a to add one."
        } else {
            "No matching tasks."
        };
        for mut line in wrap_description(message, text_width).lines {
            line.spans = line
                .spans
                .iter()
                .flat_map(|span| span.content.split_inclusive(' '))
                .map(|word| {
                    if word.trim_end() == "a" {
                        Span::styled(word.to_owned(), key_style(Style::default()))
                    } else {
                        Span::raw(word.to_owned())
                    }
                })
                .collect();
            let mut cells = vec![Cell::default(); widths.len() - 2];
            cells.extend([Cell::from(line), Cell::default()]);
            rows.push(Row::new(cells));
        }
    }
    let is_empty = visible.is_empty();
    let border_background = visible
        .get(app.selected)
        .and_then(|view| {
            task_row_style(view.task.project.as_deref().unwrap_or(""), app.selected).bg
        })
        .unwrap_or(Color::Reset);
    app.selected = app.selected.min(heights.len().saturating_sub(1));
    let height = heights.get(app.selected).copied().unwrap_or(1);
    app.selected_line = app.selected_line.min(height.saturating_sub(1));
    let selected_start = heights.iter().take(app.selected).sum::<usize>();
    let selected_end = selected_start + heights.get(app.selected).copied().unwrap_or(0);
    let selected_row = selected_start + app.selected_line;
    app.row_heights = heights;
    app.half_page = (body.height.saturating_sub(4) as usize / 2).max(1);
    app.table_state.select((!is_empty).then_some(selected_row));
    let inner = block.inner(body);
    let rows_area = Rect::new(
        body.x,
        inner.y + 2,
        body.width,
        inner.height.saturating_sub(2),
    );
    let border = TaskBorders {
        selected: selected_start..selected_end,
        pinned,
    };
    if rows_area.height > 0 && std::mem::take(&mut app.center_selected_task) && !is_empty {
        let viewport = usize::from(rows_area.height);
        *app.table_state.offset_mut() = if height + 2 <= viewport {
            selected_start.saturating_sub((viewport - height - 2) / 2)
        } else {
            selected_row.saturating_sub(viewport / 2)
        };
    }
    frame.render_stateful_widget(
        Table::new(border.rows(rows), widths)
            .header(
                Row::new(headers).height(2).style(
                    Style::default()
                        .fg(paper_color("secondary", accent()))
                        .bg(paper_color("surface", Color::Reset))
                        .add_modifier(Modifier::BOLD),
                ),
            )
            .flex(Flex::Start)
            .highlight_spacing(ratatui::widgets::HighlightSpacing::Always)
            .column_spacing(1)
            .block(block)
            .highlight_symbol(Span::styled(
                format!("█{} ", icon("navigation", "selected")),
                Style::default()
                    .fg(paper_color("blue", Color::Rgb(0, 51, 153)))
                    .add_modifier(Modifier::BOLD)
                    .remove_modifier(Modifier::DIM),
            )),
        body,
        &mut app.table_state,
    );
    border.draw(
        frame,
        rows_area,
        app.table_state.offset(),
        border_background,
    );
    if links_column.width > 0 {
        let separator_x = links_column.x - 1;
        for row in 0..app.row_heights.iter().sum() {
            if let Some(y) = border.row_y(row, app.table_state.offset(), rows_area) {
                frame.buffer_mut()[(separator_x, y)]
                    .set_symbol("│")
                    .set_style(
                        Style::default()
                            .fg(paper_color("border_strong", Color::Rgb(157, 169, 178)))
                            .remove_modifier(Modifier::BOLD),
                    );
            }
        }
    }
    for (row, indent, width, url) in row_links {
        if let Some(y) = border.row_y(row, app.table_state.offset(), rows_area) {
            let indent = indent as u16;
            let width = (width as u16).min(links_column.width - indent);
            if width > 0 {
                let area = Rect::new(links_column.x + indent, y, width, 1);
                app.hyperlinks.push(Hyperlink { area, url });
            }
        }
    }
}

type DisplayLink = (String, references::Kind, Option<Reference>, Option<String>);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum LinkGroup {
    Pr,
    Jira,
    Document,
    Web,
    Video,
}

impl LinkGroup {
    const ALL: [Self; 5] = [Self::Pr, Self::Jira, Self::Document, Self::Web, Self::Video];

    fn of(link: &DisplayLink) -> Self {
        use references::Kind;
        match link.1 {
            Kind::Pr => Self::Pr,
            Kind::Jira => Self::Jira,
            Kind::Document => {
                let url = link.2.as_ref().map_or("", |link| link.url.as_str());
                let extension = url
                    .split(['?', '#'])
                    .next()
                    .unwrap_or("")
                    .rsplit('.')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                match hyperlinks::web_link_kind(url).0 {
                    "Video" => Self::Video,
                    "Google Sheet"
                    | "Google Slides"
                    | "Google Form"
                    | "Google Doc"
                    | "Google Drive folder"
                    | "Google Drive"
                    | "Notion"
                    | "Confluence"
                    | "GitHub wiki" => Self::Document,
                    _ if url.starts_with("file://") => Self::Document,
                    _ if matches!(
                        extension.as_str(),
                        "pdf"
                            | "md"
                            | "txt"
                            | "doc"
                            | "docx"
                            | "ppt"
                            | "pptx"
                            | "csv"
                            | "xls"
                            | "xlsx"
                    ) =>
                    {
                        Self::Document
                    }
                    _ if matches!(extension.as_str(), "mp4" | "webm" | "mov") => Self::Video,
                    _ => Self::Web,
                }
            }
        }
    }

    fn icon(self) -> &'static str {
        use references::Kind;
        match self {
            Self::Pr => Kind::Pr.icon(),
            Self::Jira => Kind::Jira.icon(),
            Self::Document => Kind::Document.icon(),
            Self::Web => icon("links", "web"),
            Self::Video => icon("links", "video"),
        }
    }

    fn heading(self) -> &'static str {
        match self {
            Self::Pr => "PRs",
            Self::Jira => "Jira",
            Self::Document => "Docs",
            Self::Web => "Links",
            Self::Video => "Videos",
        }
    }
}

pub(super) struct LinkLayout {
    width: usize,
    pub(super) lines: Vec<Line<'static>>,
    pub(super) targets: Vec<(usize, usize, usize, String)>,
}

impl LinkLayout {
    pub(super) fn expanded(width: usize, work: &WorkDetails, cache: &pr_titles::Cache) -> Self {
        let mut layout = Self::new(width);
        layout.expand(references::display_links(work), work, cache);
        layout
    }

    fn new(width: usize) -> Self {
        Self {
            width,
            lines: Vec::new(),
            targets: Vec::new(),
        }
    }

    fn compact(&mut self, links: &[DisplayLink]) {
        const SLOT: usize = 5;
        let columns = (self.width / SLOT).max(1);
        let mut counts = [0; LinkGroup::ALL.len()];
        for link in links {
            counts[LinkGroup::of(link) as usize] += 1;
        }
        for (slot, (group, count)) in LinkGroup::ALL.into_iter().zip(counts).enumerate() {
            if count == 0 {
                continue;
            }
            let row = slot / columns;
            let col = (slot % columns) * SLOT;
            self.lines.resize_with(row + 1, Line::default);
            let line = &mut self.lines[row];
            let padding = col.saturating_sub(line.width());
            if padding > 0 {
                line.spans.push(Span::raw(" ".repeat(padding)));
            }
            let count = if count > 99 {
                "99+".into()
            } else {
                count.to_string()
            };
            let label = references::link_label(group.icon(), &count);
            line.spans
                .extend(compact_line(&label, self.width - col).spans);
        }
    }

    fn expand(
        &mut self,
        mut links: Vec<DisplayLink>,
        work: &WorkDetails,
        cache: &pr_titles::Cache,
    ) {
        use references::Kind;
        if self.width == 0 {
            return;
        }
        links.sort_by_key(LinkGroup::of);
        let mixed = links
            .first()
            .zip(links.last())
            .is_some_and(|(a, b)| LinkGroup::of(a) != LinkGroup::of(b));
        let mut previous = None;
        for link in links {
            let group = LinkGroup::of(&link);
            let (icon, kind, reference, tag) = link;
            if mixed && previous != Some(group) {
                let mut heading = compact_line(group.heading(), self.width);
                for span in &mut heading.spans {
                    span.style = Style::default()
                        .fg(paper_color("ink", Color::Rgb(15, 23, 32)))
                        .add_modifier(Modifier::BOLD)
                        .remove_modifier(Modifier::DIM);
                }
                let rule_width = self.width.saturating_sub(heading.width() + 1);
                if rule_width > 0 {
                    heading.spans.extend([
                        Span::raw(" "),
                        Span::styled(
                            "─".repeat(rule_width),
                            Style::default().fg(form_divider_color()),
                        ),
                    ]);
                }
                self.lines.push(heading);
            }
            previous = Some(group);
            let Some(link) = reference else {
                self.lines.extend(wrap_link_label(&icon, self.width));
                continue;
            };
            let title = link_title(&link, work, cache);
            let (indent, lines) = if kind == Kind::Document {
                let name = title.unwrap_or(&link.label);
                let label =
                    tagged_title(tag.as_deref(), Some(name)).unwrap_or_else(|| name.to_owned());
                (
                    0,
                    wrap_link_label(&references::link_label(&icon, &label), self.width),
                )
            } else {
                let label = references::link_label(icon.trim(), &link.label);
                let detail = tagged_title(tag.as_deref(), title);
                if Line::from(label.as_str()).width() > self.width {
                    let mut lines = wrap_link_label(&label, self.width);
                    if let Some(text) = detail.as_deref().or(title) {
                        lines.extend(wrap_description(text, self.width).lines);
                    }
                    (0, lines)
                } else if kind == Kind::Pr {
                    let indent = if icon.starts_with(' ') {
                        self.width
                            .saturating_sub(Line::from(label.as_str()).width() + 2)
                            .min(2)
                    } else {
                        0
                    };
                    let width = self.width - indent;
                    let heading = pr_link(label, cache.pr_status(&link.url), width);
                    (
                        indent,
                        link_detail(heading, detail.as_deref().or(title), width),
                    )
                } else {
                    let heading = compact_line(&label, self.width);
                    (
                        0,
                        link_detail(heading, detail.as_deref().or(title), self.width),
                    )
                }
            };
            for mut line in lines {
                let width = line.width();
                if indent > 0 {
                    line.spans.insert(0, Span::raw(" ".repeat(indent)));
                }
                self.targets
                    .push((self.lines.len(), indent, width, link.url.clone()));
                self.lines.push(line);
            }
        }
    }
}

fn link_title<'a>(
    link: &Reference,
    work: &WorkDetails,
    cache: &'a pr_titles::Cache,
) -> Option<&'a str> {
    cache
        .title(&link.url)
        .filter(|_| !work.link_labels.contains_key(&link.url))
}

fn tagged_title(tag: Option<&str>, title: Option<&str>) -> Option<String> {
    tag.map(|tag| title.map_or_else(|| format!("[{tag}]"), |title| format!("[{tag}] {title}")))
}

fn link_detail(
    mut heading: Line<'static>,
    detail: Option<&str>,
    width: usize,
) -> Vec<Line<'static>> {
    let Some(detail) = detail else {
        return vec![heading];
    };
    let detail = wrap_description(detail, width).lines;
    if detail.len() == 1 && heading.width() + 1 + detail[0].width() <= width {
        heading.spans.push(Span::raw(" "));
        heading
            .spans
            .extend(detail.into_iter().flat_map(|line| line.spans));
        vec![heading]
    } else {
        std::iter::once(heading).chain(detail).collect()
    }
}

fn pr_link(label: String, status: Option<PrStatus>, width: usize) -> Line<'static> {
    let (icon, color) = match status {
        Some(PrStatus::Open) => (
            icon("pull_request_status", "open"),
            paper_color("green", Color::Rgb(80, 118, 21)),
        ),
        Some(PrStatus::Draft) => (
            icon("pull_request_status", "draft"),
            paper_color("secondary", Color::Rgb(82, 97, 116)),
        ),
        Some(PrStatus::Queued) => (
            icon("pull_request_status", "queued"),
            paper_color("amber", Color::Rgb(123, 101, 31)),
        ),
        Some(PrStatus::Merged) => (
            icon("pull_request_status", "merged"),
            Color::Rgb(112, 69, 158),
        ),
        Some(PrStatus::Closed) => (
            icon("pull_request_status", "closed"),
            paper_color("red", Color::Rgb(177, 62, 53)),
        ),
        None => (
            icon("pull_request_status", "unknown"),
            paper_color("disabled", Color::Rgb(140, 149, 159)),
        ),
    };
    let badge = Span::styled(icon, Style::default().fg(color));
    let heading_width = Line::from(label.as_str()).width() + 1 + badge.width();
    if heading_width > width {
        return compact_line(&label, width);
    }
    Line::from(vec![Span::raw(label), Span::raw(" "), badge])
}

fn wrap_link_label(label: &str, width: usize) -> Vec<Line<'static>> {
    let mut lines = wrap_description(label, width).lines;
    if let Some(span) = lines.first_mut().and_then(|line| line.spans.first_mut()) {
        // Text wrapping normalizes whitespace. Keep one cell after the icon.
        if span.content.contains(' ') {
            span.content = span.content.replacen(' ', "\u{2002}", 1).into();
        } else if span.width() < width {
            span.content.to_mut().push('\u{2002}');
        }
    }
    lines
}

pub(super) fn title_body<'a>(title: Option<&'a str>, body: &'a str) -> (&'a str, &'a str) {
    let body = body.trim();
    title.map_or_else(
        || body.split_once('\n').unwrap_or((body, "")),
        |title| (title, body),
    )
}

fn task_text(
    title: Option<&str>,
    body: &str,
    width: usize,
    expanded: bool,
) -> (Vec<Line<'static>>, usize) {
    let has_title = title.is_some();
    let (title, body) = title_body(title, body);
    let mut lines = if title.is_empty() {
        Vec::new()
    } else if expanded {
        wrap_description(title, width).lines
    } else {
        vec![compact_line(title, width)]
    };
    let title_height = if has_title {
        lines.len()
    } else {
        lines.len().min(1)
    };
    let body = body.trim();
    if !body.is_empty() {
        let indent = if width > 4 { "  " } else { "" };
        let body_width = width - indent.len();
        let mut description = if expanded {
            wrap_description(body, body_width).lines
        } else {
            let first = body.split_once('\n').map_or_else(
                || body.to_owned(),
                |(first, _)| format!("{}{}", first.trim_end(), icon("navigation", "ellipsis")),
            );
            vec![compact_line(&first, body_width)]
        };
        for line in &mut description {
            if line.width() > 0 {
                line.spans.insert(0, Span::raw(indent));
            }
        }
        lines.extend(description);
    }
    (lines, title_height)
}

pub(super) fn compact_line(label: &str, width: usize) -> Line<'static> {
    let label = label
        .split(|ch: char| ch.is_whitespace() && ch != '\u{2002}')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let line = Line::from(label.as_str());
    if line.width() <= width {
        return Line::from(label);
    }
    if width == 0 {
        return Line::default();
    }
    let mut shortened = String::new();
    let mut used = 0;
    for grapheme in line.styled_graphemes(Style::default()) {
        let next = Line::from(grapheme.symbol).width();
        if used + next >= width {
            break;
        }
        shortened.push_str(grapheme.symbol);
        used += next;
    }
    shortened.push_str(icon("navigation", "ellipsis"));
    Line::from(shortened)
}

pub(super) fn task_state_style(task: &crate::data::Task) -> Style {
    if task.status == TaskStatus::Completed {
        task_done_style()
    } else {
        state_style(task.state)
    }
}

pub(super) fn task_done_style() -> Style {
    Style::default()
        .fg(paper_color("green", Color::Rgb(75, 105, 77)))
        .bg(paper_color("green_wash", Color::Rgb(232, 240, 228)))
        .remove_modifier(Modifier::DIM)
}

pub(super) fn state_style(state: TaskState) -> Style {
    let (foreground, background) = match state {
        TaskState::None => (
            paper_color("muted", Color::Rgb(100, 100, 96)),
            paper_color("surface_alt", Color::Rgb(238, 237, 233)),
        ),
        TaskState::Next => (
            paper_color("teal", Color::Rgb(70, 103, 104)),
            paper_color("teal_wash", Color::Rgb(229, 240, 238)),
        ),
        TaskState::InProgress => (
            paper_color("blue", Color::Rgb(103, 80, 115)),
            paper_color("blue_wash", Color::Rgb(239, 231, 242)),
        ),
        TaskState::Waiting => (
            paper_color("amber", Color::Rgb(117, 100, 64)),
            paper_color("amber_wash", Color::Rgb(245, 238, 217)),
        ),
    };
    Style::default()
        .fg(foreground)
        .bg(background)
        .remove_modifier(Modifier::DIM)
}

pub(super) fn draw_state_picker(frame: &mut Frame, app: &App) {
    let Some(view) = app.selected_task() else {
        return;
    };
    let task = &view.task;
    let current = state_picker_index(task);
    let context = if task.project.as_deref() == Some("work") {
        task.work.category.label()
    } else {
        task.project.as_deref().unwrap_or("No project")
    };
    let choices = TaskState::ALL
        .into_iter()
        .map(|state| {
            (
                state_icon(state),
                state_name(state),
                state_shortcut(state),
                state_style(state),
            )
        })
        .chain(std::iter::once((
            icon("progress", "done"),
            "Complete",
            DONE_SHORTCUT,
            task_done_style(),
        )));
    let help = shortcut_line("{↑/↓} move · {Enter} apply · {Esc} cancel");
    let footer_rows = if frame.area().width as usize >= help.width() + 4 {
        1
    } else {
        2
    };
    let inner = sized_popup_panel(
        frame,
        &format!(" {} Set state ", UiField::State.icon()),
        48,
        TaskState::ALL.len() as u16 + 4 + footer_rows,
    );
    let [header, body, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(footer_rows.min(inner.height.saturating_sub(2))),
    ])
    .areas(inner);
    let current_label = if task.status == TaskStatus::Completed {
        "Done"
    } else {
        state_name(task.state)
    };
    frame.render_widget(
        Paragraph::new(format!("{context} · current: {current_label}")),
        header,
    );
    let lines: Vec<_> = choices
        .enumerate()
        .map(|(index, (icon, label, shortcut, style))| {
            let mut spans = vec![
                focus_marker(index == app.state_selected),
                Span::styled(format!("{icon} "), style),
            ];
            spans.extend(choice_label(label, shortcut, style));
            if index == current {
                spans.push(Span::raw(format!(
                    "  {}",
                    crate::icons::icon("progress", "current")
                )));
            }
            Line::from(spans)
        })
        .collect();
    draw_picker_rows(frame, lines, Some(app.state_selected), body);
    draw_popup_help(frame, help, footer);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;

    fn type_text(app: &mut App, text: &str) {
        for ch in text.chars() {
            handle_key(app, KeyCode::Char(ch)).unwrap();
        }
    }

    #[test]
    fn linked_work_task_is_centered_without_dimming_neighbors() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        for index in 0..24 {
            app.form.values = [format!("Work item {index}"), "work".into()];
            save_form(&mut app, None).unwrap();
        }
        let task = &mut app.tasks.last_mut().unwrap().task;
        task.description = "Linked task\nSecond line".into();
        task.agent = Some(crate::agent::AgentSession {
            session_id: "linked-session".into(),
            worktree: dir.path().into(),
            name: String::new(),
        });
        // TEST: Open the linked task and render the dashboard.
        app.open_linked_task("linked-session");
        assert_eq!(app.project, None);
        let mut terminal = Terminal::new(TestBackend::new(100, 20)).unwrap();
        terminal
            .draw(|frame| draw_task_table(frame, &mut app, frame.area()))
            .unwrap();
        // VERIFY: The two-line task is centered and its neighbors stay visible.
        assert!(matches!(app.mode, Mode::Normal));
        let screen = terminal.backend().buffer();
        assert_eq!(screen[(0, 9)].symbol(), "┏");
        assert_eq!(screen[(0, 12)].symbol(), "┗");
        let dim = Modifier::DIM;
        let other = (0..100).find(|&x| screen[(x, 8)].symbol() == "W").unwrap();
        let linked = (0..100).find(|&x| screen[(x, 10)].symbol() == "L").unwrap();
        assert!(!screen[(other, 8)].modifier.contains(dim));
        assert!(!screen[(linked, 10)].modifier.contains(dim));

        let id = app.selected_task().unwrap().task.id;
        app.tasks.last_mut().unwrap().task.state = TaskState::Next;
        app.open_linked_task("linked-session");
        app.toggle_board();
        assert_eq!(app.project, None);
        assert_eq!(app.category_filter, None);
        assert_eq!(app.selected_task().unwrap().task.id, id);
    }

    #[test]
    fn duplicate_session_links_leave_the_dashboard_open() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        for name in ["First task", "Second task"] {
            app.form.values = [name.into(), "work".into()];
            save_form(&mut app, None).unwrap();
        }
        app.select_project(None);
        for view in &mut app.tasks {
            view.task.agent = Some(crate::agent::AgentSession {
                session_id: "shared".into(),
                worktree: dir.path().into(),
                name: "Pi".into(),
            });
        }
        app.open_linked_task("shared");
        assert_eq!(app.project, None);
        assert!(matches!(app.mode, Mode::Normal));
    }

    #[test]
    fn zz_centers_selected_task_without_moving_selection() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        for index in 0..24 {
            app.form.values[0] = format!("Task {index}");
            save_form(&mut app, None).unwrap();
        }
        app.selected = 10;
        let mut terminal = Terminal::new(TestBackend::new(100, 20)).unwrap();
        type_text(&mut app, "z");
        terminal
            .draw(|frame| draw_task_table(frame, &mut app, frame.area()))
            .unwrap();
        assert_eq!(app.table_state.offset(), 0);

        type_text(&mut app, "z");
        terminal
            .draw(|frame| draw_task_table(frame, &mut app, frame.area()))
            .unwrap();
        assert_eq!(app.selected, 10);
        assert_eq!(terminal.backend().buffer()[(0, 9)].symbol(), "┏");
        assert_eq!(terminal.backend().buffer()[(0, 11)].symbol(), "┗");
    }

    #[test]
    fn work_form_saves_optional_fields_and_review_waiting_is_not_done() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("events.jsonl");
        let mut app = App::new(path.clone()).unwrap();
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        type_text(&mut app, "Review startup");
        handle_key(&mut app, KeyCode::Tab).unwrap();
        handle_key(&mut app, KeyCode::Tab).unwrap();
        handle_key(&mut app, KeyCode::Char('w')).unwrap();
        app.form.focus(CATEGORY_FIELD);
        handle_key(&mut app, KeyCode::Char('2')).unwrap();
        assert_eq!(app.form.state, TaskState::None);
        app.form.focus(LINKS_FIELD);
        type_text(
            &mut app,
            "FSW-12345 https://github.com/example/repo/pull/1 #2 #3",
        );
        handle_key(&mut app, KeyCode::Tab).unwrap();
        type_text(&mut app, ":wq");
        handle_key(&mut app, KeyCode::Enter).unwrap();
        assert!(matches!(app.mode, Mode::Normal));
        let mut loaded = App::new(path).unwrap();
        loaded.select_project(Some("work"));
        assert_eq!(loaded.visible_tasks().len(), 1);
        assert_eq!(
            loaded.selected_task().unwrap().task.work.jira,
            "https://flyzipline.atlassian.net/browse/FSW-12345"
        );
        assert_eq!(loaded.selected_task().unwrap().task.work.prs,
            "https://github.com/example/repo/pull/1 > https://github.com/ZiplineTeam/FlightSystems/pull/2 > https://github.com/ZiplineTeam/FlightSystems/pull/3");
        handle_key(&mut loaded, KeyCode::Char('s')).unwrap();
        handle_key(&mut loaded, KeyCode::Char('o')).unwrap();
        assert!(matches!(loaded.mode, Mode::Normal));
        let task = &loaded.selected_task().unwrap().task;
        assert_eq!(task.status, TaskStatus::Pending);
        assert_eq!(task.state, TaskState::Waiting);
        assert!(task.work.reviewed_at.is_none());
        assert_eq!(loaded.project, Some("work"));
        handle_key(&mut loaded, KeyCode::Char('s')).unwrap();
        handle_key(&mut loaded, KeyCode::Char('n')).unwrap();
        assert_eq!(loaded.selected_task().unwrap().task.state, TaskState::Next);
        handle_key(&mut loaded, KeyCode::Tab).unwrap();
        assert!(loaded.visible_tasks().is_empty());
    }

    #[test]
    fn work_form_categories_are_visible_and_selected_in_small_terminals() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        handle_key(&mut app, KeyCode::Tab).unwrap();
        handle_key(&mut app, KeyCode::Tab).unwrap();
        handle_key(&mut app, KeyCode::Char('w')).unwrap();
        app.form.focus(CATEGORY_FIELD);
        for (width, height) in [(100, 24), (45, 16)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let text = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>();
            for choice in category::options("work") {
                let label = choice.hint();
                assert!(text.contains(&label), "missing {label}");
            }
            assert!(text.contains("Decide later"));
        }
        app.form.state = TaskState::Waiting;
        for choice in category::options("work") {
            handle_key(&mut app, KeyCode::Char(choice.key)).unwrap();
            assert_eq!(app.form.category(), *choice);
            assert_eq!(app.form.state, TaskState::Waiting);
            let mut terminal = Terminal::new(TestBackend::new(45, 8)).unwrap();
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let buffer = terminal.backend().buffer();
            let text = buffer
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>();
            assert!(text.contains(&choice.hint()));
            let key = choice.key.to_string();
            assert!(buffer
                .content
                .iter()
                .any(|cell| cell.fg == choice_key_color()
                    && cell.symbol().eq_ignore_ascii_case(&key)));
            assert!(buffer.content.iter().any(|cell| cell.symbol() == "●"
                && cell.fg == Color::Rgb(85, 100, 102)
                && cell.bg == Color::Rgb(253, 246, 227)
                && !cell.modifier.contains(Modifier::BOLD)));
        }
        assert!(!app.path.exists());
    }

    #[test]
    fn work_form_states_use_subtle_nested_choices_and_keep_selection_visible() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        app.select_project(Some("work"));
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        app.form.active = STATE_FIELD;
        for (width, height) in [(100, 24), (45, 12)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let text = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>();
            assert!(text.contains(">  State:        │ Backlog"));
            for label in ["[B]acklog", "[N]ext", "[D]oing", "[O]n hold"] {
                assert!(text.contains(label));
            }
            assert!(text.contains("Not a current"));
            assert!(text.contains("Waiting on"));
        }
        for (state, label) in
            TaskState::ALL
                .iter()
                .zip(["[B]acklog", "[N]ext", "[D]oing", "[O]n hold"])
        {
            handle_key(&mut app, KeyCode::Char(state_shortcut(*state))).unwrap();
            assert_eq!(app.form.state, *state);
            let mut terminal = Terminal::new(TestBackend::new(45, 8)).unwrap();
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let row = terminal
                .backend()
                .buffer()
                .content
                .chunks(45)
                .find(|row| {
                    row.iter().any(|cell| cell.symbol() == "●")
                        && row
                            .iter()
                            .map(|cell| cell.symbol())
                            .collect::<String>()
                            .contains(label)
                })
                .unwrap();
            let text = row.iter().map(|cell| cell.symbol()).collect::<String>();
            assert!(text.contains(&format!("{} {label}", state_icon(*state))));
            assert!(row.iter().any(|cell| cell.symbol() == "["
                && cell.fg == choice_key_color()
                && cell.modifier.contains(Modifier::BOLD)));
            let marker = row.iter().position(|cell| cell.symbol() == "●").unwrap();
            assert_eq!(marker, 6);
            assert_eq!(row[marker].fg, Color::Rgb(85, 100, 102));
            assert_eq!(row[marker].bg, Color::Rgb(253, 246, 227));
            assert!(!row[marker].modifier.contains(Modifier::BOLD));
        }
        handle_key(&mut app, KeyCode::Down).unwrap();
        assert_eq!(app.form.state, TaskState::None);
        handle_key(&mut app, KeyCode::Up).unwrap();
        assert_eq!(app.form.state, TaskState::Waiting);
        handle_key(&mut app, KeyCode::Char('j')).unwrap();
        assert_eq!(app.form.state, TaskState::None);
        handle_key(&mut app, KeyCode::Char('k')).unwrap();
        assert_eq!(app.form.state, TaskState::Waiting);
        handle_key(&mut app, KeyCode::Enter).unwrap();
        assert_eq!(app.form.active, LINKS_FIELD);
        handle_key(&mut app, KeyCode::BackTab).unwrap();
        assert_eq!(app.form.active, STATE_FIELD);
        assert_eq!(app.form.state, TaskState::Waiting);
        assert!(!app.path.exists());
    }

    #[test]
    fn shift_s_cycles_work_states_and_preserves_selection_and_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        app.select_project(Some("work"));
        handle_key(&mut app, KeyCode::Char('S')).unwrap();
        assert!(!app.path.exists());
        app.form.work.category = WorkCategory::Review;
        app.form.work.jira = "FSW-12345".into();
        app.form.work.prs = "#123".into();
        app.form.work.notes = "Keep this context".into();
        for title in ["Other item", "Cycle this item"] {
            app.form.values = [title.into(), "work".into()];
            save_form(&mut app, None).unwrap();
        }
        app.category_filter = category::find("work", "review");
        app.selected = 0;
        let id = app.selected_task().unwrap().task.id;
        let expected = app.selected_task().unwrap().task.work.clone();
        for state in [TaskState::Next, TaskState::InProgress, TaskState::Waiting] {
            handle_key_event(
                &mut app,
                KeyEvent::new(KeyCode::Char('S'), KeyModifiers::SHIFT),
            )
            .unwrap();
            assert!(matches!(app.mode, Mode::Normal));
            let task = &app.selected_task().unwrap().task;
            assert_eq!(task.id, id);
            assert_eq!(task.status, TaskStatus::Pending);
            assert_eq!(task.state, state);
            assert_eq!(task.work, expected);
        }
        handle_key(&mut app, KeyCode::Char('S')).unwrap();
        let task = &app.selected_task().unwrap().task;
        assert_eq!(task.id, id);
        assert_eq!(task.status, TaskStatus::Completed);
        assert_eq!(task.work, expected);
        let before = std::fs::read(&app.path).unwrap();
        handle_key(&mut app, KeyCode::Char('S')).unwrap();
        app.select_project(None);
        handle_key(&mut app, KeyCode::Char('g')).unwrap();
        handle_key(&mut app, KeyCode::Char('g')).unwrap();
        handle_key(&mut app, KeyCode::Char('S')).unwrap();
        assert_eq!(std::fs::read(&app.path).unwrap(), before);
    }

    #[test]
    fn state_picker_navigates_cancels_and_applies_without_leaving_dashboard() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        app.form.values = ["Review item".into(), "work".into()];
        app.form.work.category = WorkCategory::Review;
        save_form(&mut app, None).unwrap();
        app.select_project(Some("work"));
        let before = std::fs::read(&app.path).unwrap();
        handle_key(&mut app, KeyCode::Char('s')).unwrap();
        assert_eq!(app.state_selected, 0);
        handle_key(&mut app, KeyCode::Up).unwrap();
        assert_eq!(app.state_selected, 4);
        handle_key(&mut app, KeyCode::Char('j')).unwrap();
        assert_eq!(app.state_selected, 0);
        for (width, height) in [(100, 30), (45, 12)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let buffer = terminal.backend().buffer();
            let text = buffer
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>();
            assert!(text.contains("Set state"));
            assert!(text.contains(" [C]omplete"));
            assert!(text.contains("Enter apply"));
            assert!(text.contains("Esc cancel"));
            for key in ["Enter", "Esc"] {
                assert!(buffer.content.windows(key.len()).any(|cells| cells
                    .iter()
                    .zip(key.bytes())
                    .all(|(cell, byte)| cell.symbol().as_bytes() == [byte]
                        && cell.fg == choice_key_color()
                        && !cell.modifier.contains(Modifier::DIM))));
            }
            assert!(text.contains(""));
            assert!(buffer
                .content
                .iter()
                .any(|cell| cell.symbol() == ">" && Some(cell.bg) == focus_style().bg));
            assert!(buffer
                .content
                .iter()
                .any(|cell| cell.bg == state_style(TaskState::None).bg.unwrap()));
        }
        handle_key(&mut app, KeyCode::Esc).unwrap();
        assert!(matches!(app.mode, Mode::Normal));
        assert_eq!(std::fs::read(&app.path).unwrap(), before);
        handle_key(&mut app, KeyCode::Char('s')).unwrap();
        handle_key(&mut app, KeyCode::Down).unwrap();
        handle_key(&mut app, KeyCode::Char('j')).unwrap();
        handle_key(&mut app, KeyCode::Char('j')).unwrap();
        handle_key(&mut app, KeyCode::Enter).unwrap();
        assert!(matches!(app.mode, Mode::Normal));
        let task = &app.selected_task().unwrap().task;
        assert_eq!(task.state, TaskState::Waiting);
        assert_eq!(task.status, TaskStatus::Pending);
        assert!(task.work.reviewed_at.is_none());
        let mut terminal = Terminal::new(TestBackend::new(100, 16)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert!(terminal
            .backend()
            .buffer()
            .content
            .iter()
            .any(|cell| cell.symbol() == "󰏤"
                && cell.bg == state_style(TaskState::Waiting).bg.unwrap()));
        assert_ne!(
            state_style(TaskState::Waiting).bg,
            state_style(TaskState::InProgress).bg
        );
    }

    #[test]
    fn done_badge_is_green_and_reopening_applies_the_chosen_state() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        app.form.values = ["Work item".into(), "work".into()];
        app.form.state = TaskState::InProgress;
        save_form(&mut app, None).unwrap();
        app.select_project(Some("work"));
        let work = app.selected_task().unwrap().task.work.clone();
        pick_task_state(&mut app, 'c');
        handle_key(&mut app, KeyCode::BackTab).unwrap();
        assert_eq!(app.view, DashboardView::Done);
        assert_eq!(app.selected_task().unwrap().task.work, work);
        let mut terminal = Terminal::new(TestBackend::new(80, 16)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let marker = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .find(|cell| cell.symbol() == "❯")
            .unwrap();
        assert_eq!(marker.fg, Color::Rgb(0, 51, 153));
        assert!(marker.modifier.contains(Modifier::BOLD));
        assert!(!marker.modifier.contains(Modifier::DIM));
        let green = Color::Rgb(232, 240, 228);
        assert!(terminal
            .backend()
            .buffer()
            .content
            .iter()
            .any(|cell| cell.symbol() == ""
                && cell.bg == green
                && !cell.modifier.contains(Modifier::DIM)));
        for (index, state) in TaskState::ALL.iter().enumerate() {
            assert_ne!(state_style(*state).bg, Some(green));
            for other in &TaskState::ALL[index + 1..] {
                assert_ne!(state_style(*state).bg, state_style(*other).bg);
            }
        }
        handle_key(&mut app, KeyCode::Char('s')).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(text.contains("current: Done"));
        assert!(text.contains(">  [C]omplete  "));
        for label in ["[B]acklog", "[N]ext", "[D]oing", "[O]n hold"] {
            assert!(text.contains(label));
        }
        handle_key(&mut app, KeyCode::Up).unwrap();
        handle_key(&mut app, KeyCode::Enter).unwrap();
        handle_key(&mut app, KeyCode::Tab).unwrap();
        assert_eq!(app.view, DashboardView::Pending);
        assert_eq!(app.selected_task().unwrap().task.work, work);
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert!(terminal.backend().buffer().content.iter().any(
            |cell| cell.symbol() == "󰏤" && Some(cell.bg) == state_style(TaskState::Waiting).bg
        ));
    }

    #[test]
    fn links_column_stays_fixed_across_views_at_each_width() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        app.form.values = ["Review item".into(), "work".into()];
        app.form.work.prs = "#123".into();
        save_form(&mut app, None).unwrap();
        app.form = Form::default();
        app.form.values = ["Improve item".into(), "improve".into()];
        save_form(&mut app, None).unwrap();
        for width in [45, 80, 100] {
            let mut terminal = Terminal::new(TestBackend::new(width, 16)).unwrap();
            let mut header = |project| {
                app.select_project(project);
                terminal.draw(|frame| draw(frame, &mut app)).unwrap();
                let buffer = terminal.backend().buffer();
                let row = buffer
                    .content
                    .chunks(width as usize)
                    .find(|row| {
                        row.windows(5).any(|cells| {
                            cells
                                .iter()
                                .map(|cell| cell.symbol())
                                .eq(["S", "t", "a", "t", "e"])
                        })
                    })
                    .unwrap();
                row.windows(5)
                    .position(|cells| {
                        cells
                            .iter()
                            .map(|cell| cell.symbol())
                            .eq(["L", "i", "n", "k", "s"])
                    })
                    .unwrap()
            };
            let work = header(Some("work"));
            assert_eq!(work, header(Some("improve")));
            assert_eq!(work, header(None));
            if width >= 80 {
                assert_eq!(work, (width - 1 - width * 55 / 100) as usize);
            }
        }
    }

    #[test]
    fn work_columns_show_metadata_and_keep_long_task_tails_reachable() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        app.form.values = ["Item".into(), "work".into()];
        app.form.work.jira = "https://example.atlassian.net/browse/FSW-12345".into();
        app.form.work.prs = "#64310 > #64311 > #64312; #64313".into();
        app.form.state = TaskState::InProgress;
        save_form(&mut app, None).unwrap();
        app.select_project(Some("work"));
        let before = std::fs::read_to_string(&app.path).unwrap();
        handle_key(&mut app, KeyCode::Char('L')).unwrap();
        for width in [100, 80, 45] {
            let mut terminal = Terminal::new(TestBackend::new(width, 16)).unwrap();
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let lines: Vec<String> = terminal
                .backend()
                .buffer()
                .content
                .chunks(width as usize)
                .map(|row| row.iter().map(|cell| cell.symbol()).collect())
                .collect();
            let icons = lines.iter().find(|line| line.contains("")).unwrap();
            for icon in ["", "", "", ""] {
                assert!(icons.contains(icon), "missing {icon} at width {width}");
            }
            let row = lines.iter().find(|line| line.contains("Item")).unwrap();
            assert!(row.contains("❯"));
            assert!(!row.contains("󰃖"));
            assert!(lines[0].contains("󰃖 Work"));
            if width < 70 {
                continue;
            }
            let first = lines
                .iter()
                .position(|line| line.contains("#64310"))
                .unwrap();
            let link = |number| {
                app.hyperlinks
                    .iter()
                    .find(|link| link.url.ends_with(&format!("/pull/{number}")))
                    .unwrap()
            };
            let root_x = link(64310).area.x;
            assert_eq!(link(64313).area.x, root_x);
            for number in [64311, 64312] {
                let area = link(number).area;
                assert_eq!(area.x, root_x + 2);
                let buffer = terminal.backend().buffer();
                assert_eq!(buffer[(root_x, area.y)].symbol(), " ");
                assert_eq!(buffer[(area.x, area.y)].symbol(), "↳");
                assert!(lines[usize::from(area.y)].contains(&format!("↳\u{2002}#{number}")));
            }
            assert!(lines[first - 1].contains("PRs"));
            assert!(lines[first + 3].contains("\u{2002}#64313 "));
            assert!(lines[first + 4].contains("Jira"));
            assert!(lines[first + 5].contains("FSW-12345"));
            assert_eq!(app.row_heights, [7]);
            let header = lines
                .iter()
                .find(|line| line.contains("Description") && line.contains("State"))
                .unwrap();
            let positions: Vec<_> = ["State", "Agent", "Description", "Links"]
                .iter()
                .map(|label| header.find(label).unwrap())
                .collect();
            assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
            let positions: Vec<_> = ["❯", "Item", "PRs"]
                .iter()
                .map(|value| row.find(value).unwrap())
                .collect();
            assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
            if width == 100 {
                assert!(!header.contains("Pri") && !header.contains("Est"));
            }
        }
        assert_eq!(std::fs::read_to_string(&app.path).unwrap(), before);
        app.tasks[0].task.description = format!("{}LAST", "long wrapped description ".repeat(40));
        let mut small = Terminal::new(TestBackend::new(45, 12)).unwrap();
        small.draw(|frame| draw(frame, &mut app)).unwrap();
        for _ in 0..app.row_heights[0] {
            small.draw(|frame| draw(frame, &mut app)).unwrap();
            handle_key_event(
                &mut app,
                KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL),
            )
            .unwrap();
        }
        small.draw(|frame| draw(frame, &mut app)).unwrap();
        let screen = small
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(screen.contains("LAST"));
        assert_eq!(app.selected, 0);
        assert_eq!(std::fs::read_to_string(&app.path).unwrap(), before);
        app.tasks[0].task.description = "Short task with a long PR chain".into();
        app.tasks[0].task.work.prs = (10001..=10030)
            .map(|number| format!("#{number}"))
            .collect::<Vec<_>>()
            .join(" > ");
        app.selected_line = 0;
        app.table_state = TableState::default();
        for _ in 0..50 {
            small.draw(|frame| draw(frame, &mut app)).unwrap();
            handle_key_event(
                &mut app,
                KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL),
            )
            .unwrap();
        }
        small.draw(|frame| draw(frame, &mut app)).unwrap();
        assert_eq!(app.row_heights[0], 33); // 31 links and two group headings.
        assert_eq!(app.selected, 0);
        assert!(app
            .hyperlinks
            .iter()
            .any(|link| link.url.ends_with("/pull/10030")));
        for link in &app.hyperlinks {
            assert!(link.area.right() <= 45 && link.area.bottom() <= 12);
            let label = (link.area.x..link.area.right())
                .map(|x| small.backend().buffer()[(x, link.area.y)].symbol())
                .collect::<String>();
            let number = label
                .split_whitespace()
                .nth(1)
                .unwrap()
                .trim_start_matches('#');
            assert!(link.url.ends_with(&format!("/{number}")));
        }
        assert_eq!(std::fs::read_to_string(&app.path).unwrap(), before);
    }

    #[test]
    fn compact_link_types_keep_their_slots_when_other_types_are_missing() {
        let mixed = references::display_links(&WorkDetails {
            prs: "#64310".into(),
            jira: "FSW-12345".into(),
            design_docs:
                "https://example.org/manual.pdf https://example.org/article https://youtu.be/abc"
                    .into(),
            ..WorkDetails::default()
        });
        let reading = references::display_links(&WorkDetails {
            design_docs: "https://example.org/article https://youtu.be/abc".into(),
            ..WorkDetails::default()
        });
        for width in [25, 12] {
            let mut full = LinkLayout::new(width);
            let mut sparse = LinkLayout::new(width);
            full.compact(&mixed);
            sparse.compact(&reading);
            for (slot, group) in LinkGroup::ALL.into_iter().enumerate() {
                let columns = width / 5;
                let (row, col) = (slot / columns, (slot % columns) * 5);
                let icon = group.icon().chars().next().unwrap();
                assert_eq!(full.lines[row].to_string().chars().nth(col), Some(icon));
                if matches!(group, LinkGroup::Web | LinkGroup::Video) {
                    assert_eq!(sparse.lines[row].to_string().chars().nth(col), Some(icon));
                }
            }
            assert!(full.targets.is_empty() && sparse.targets.is_empty());
        }
    }

    #[test]
    fn compact_links_fit_the_column_without_splitting_graphemes() {
        assert_eq!(compact_line("#73970", 6).to_string(), "#73970");
        assert_eq!(compact_line("改善 test", 5).to_string(), "改善…");
        assert_eq!(compact_line("👩‍💻 Project", 2).to_string(), "…");
    }

    #[test]
    fn design_documents_round_trip_without_pr_placeholder_and_use_compact_fallbacks() {
        let dir = tempfile::tempdir().unwrap();
        let events = dir.path().join("events.jsonl");
        let mut app = App::new(events.clone()).unwrap();
        app.form.values = ["Review designs".into(), "work".into()];
        app.form.focus(LINKS_FIELD);
        open_reference_editor(&mut app.form);
        app.form.references.as_mut().unwrap().paste("https://example.com/design\nhttps://example.com/followup#notes\nhttps://example.com/design");
        handle_reference_key(&mut app.form, KeyCode::Tab);
        assert_eq!(app.form.active, CATEGORY_FIELD);
        let docs = "https://example.com/design https://example.com/followup#notes";
        assert_eq!(app.form.work.design_docs, docs);
        save_form(&mut app, None).unwrap();
        let mut app = App::new(events).unwrap();
        app.select_project(Some("work"));
        assert_eq!(app.selected_task().unwrap().task.work.design_docs, docs);
        handle_key(&mut app, KeyCode::Char('L')).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert_eq!(
            app.row_heights,
            [2],
            "no empty PR placeholder before the two documents"
        );
        let path = dir.path().join("titles.json");
        std::fs::write(&path, serde_json::to_vec(&serde_json::json!({
            "https://example.com/design": {"title": "Design architecture 改善", "fetched_at": 1000}
        })).unwrap()).unwrap();
        app.pr_titles = pr_titles::Cache::load(path);
        let before = std::fs::read_to_string(&app.path).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(text.contains("Design architecture"));
        for link in &app.hyperlinks {
            let cell = &terminal.backend().buffer()[(link.area.x, link.area.y)];
            assert_eq!(cell.fg, Color::Rgb(114, 125, 134));
            assert!(!cell.modifier.contains(Modifier::BOLD));
            assert_eq!(
                terminal.backend().buffer()[(link.area.x - 1, link.area.y)].symbol(),
                "│"
            );
        }
        assert!(text.contains("Doc 2"));
        assert!(!text.contains("https://example.com"));
        assert!(app
            .hyperlinks
            .iter()
            .any(|link| link.url == "https://example.com/design"));
        assert!(app
            .hyperlinks
            .iter()
            .any(|link| link.url == "https://example.com/followup#notes"));
        assert!(app
            .hyperlinks
            .iter()
            .all(|link| link.area.right() <= 120 && link.area.bottom() <= 30));
        assert_eq!(std::fs::read_to_string(&app.path).unwrap(), before);
    }

    #[test]
    fn buildkite_tag_survives_reload_and_keeps_fetched_title_and_target() {
        let dir = tempfile::tempdir().unwrap();
        let events = dir.path().join("events.jsonl");
        let url = "https://buildkite.com/org/integration/builds/42";
        let mut app = App::new(events.clone()).unwrap();
        app.form.values = ["Check build".into(), "work".into()];
        app.form.focus(LINKS_FIELD);
        open_reference_editor(&mut app.form);
        app.form
            .references
            .as_mut()
            .unwrap()
            .paste(&format!("{url} | Nightly"));
        handle_reference_key(&mut app.form, KeyCode::Tab);
        save_form(&mut app, None).unwrap();

        let mut app = App::new(events).unwrap();
        app.select_project(Some("work"));
        let work = &app.selected_task().unwrap().task.work;
        assert_eq!(references::title_links(work).next().unwrap().url, url);
        handle_key(&mut app, KeyCode::Char('L')).unwrap();
        let cache = dir.path().join("titles.json");
        let titles = serde_json::json!({(url): {"title": "Integration build", "fetched_at": 1000}});
        std::fs::write(&cache, titles.to_string()).unwrap();
        app.pr_titles = pr_titles::Cache::load(cache);
        let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let link = app.hyperlinks.iter().find(|link| link.url == url).unwrap();
        let buffer = terminal.backend().buffer();
        let text: String = (link.area.x..link.area.right())
            .map(|x| buffer[(x, link.area.y)].symbol())
            .collect();
        assert_eq!(text, "\u{2002}[Nightly] Integration build");

        open_edit_form(&mut app);
        open_reference_editor(&mut app.form);
        let editor = app.form.references.as_mut().unwrap();
        editor.key(KeyCode::Up);
        editor.key(KeyCode::Enter);
        for _ in " | Nightly".chars() {
            editor.key(KeyCode::Backspace);
        }
        handle_reference_key(&mut app.form, KeyCode::Tab);
        assert!(app.form.work.link_tags.is_empty());
        assert_eq!(app.form.work.design_docs, url);
    }

    #[test]
    fn expanded_titles_wrap_and_keep_each_pr_linked_without_changing_tasks() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        app.form.values = ["Original task\nPreview\nFull details".into(), "work".into()];
        app.form.work.prs = "#64310 > #64311".into();
        save_form(&mut app, None).unwrap();
        app.select_project(Some("work"));
        let id = app.selected_task().unwrap().task.id;
        let before = std::fs::read_to_string(&app.path).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert_eq!(app.row_heights, [2]);
        let text: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(text.contains("Preview…"));
        assert!(!text.contains("Full details"));
        assert!(app.hyperlinks.is_empty());
        let path = dir.path().join("pr-titles.json");
        let cache = serde_json::json!({
            "https://github.com/ZiplineTeam/FlightSystems/pull/64310": {"title": "Camera 改善 observation interfaces ".repeat(4), "fetched_at": 1000, "pr_status": "merged"},
            "https://github.com/ZiplineTeam/FlightSystems/pull/64311": {"title": "Final title", "fetched_at": 1000, "pr_status": "queued"},
        });
        std::fs::write(&path, serde_json::to_vec(&cache).unwrap()).unwrap();
        app.pr_titles = pr_titles::Cache::load(path);
        handle_key(&mut app, KeyCode::Char('L')).unwrap();
        for width in [100, 80, 45] {
            let height = if width == 45 { 14 } else { 12 };
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            app.selected_line = 0;
            app.table_state = TableState::default();
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let text: String = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(text.contains("\u{2002}#64310 "));
            let links_x = app.hyperlinks[0].area.x;
            assert!(app.row_heights[0] > 2);
            assert!(text.contains("Camera"));
            if width > 45 {
                assert!(text.contains("Full details"));
                let link = &app.hyperlinks[0];
                let buffer = terminal.backend().buffer();
                let marker = &buffer[(link.area.x, link.area.y)];
                let number = &buffer[(link.area.x + 2, link.area.y)];
                let badge = &buffer[(link.area.x + 9, link.area.y)];
                let title = &buffer[(link.area.x, link.area.y + 1)];
                assert_eq!(app.hyperlinks[1].url, link.url);
                assert_eq!(marker.fg, number.fg);
                assert_eq!(number.fg, Color::Rgb(114, 125, 134));
                assert_eq!(badge.symbol(), "");
                assert_eq!(badge.fg, Color::Rgb(112, 69, 158));
                assert_eq!(title.symbol(), "C");
                assert_eq!(title.fg, Color::Rgb(114, 125, 134));
                assert!(!number.modifier.contains(Modifier::BOLD));
                assert!(!title.modifier.contains(Modifier::BOLD));
                assert_eq!(title.bg, project_row_style("work").bg.unwrap());
                let header_start = terminal
                    .backend()
                    .buffer()
                    .content
                    .windows(3)
                    .position(|cells| {
                        cells[0].symbol() == "L"
                            && cells[1].symbol() == "i"
                            && cells[2].symbol() == "n"
                    })
                    .unwrap()
                    % width as usize;
                let pr_width = width as usize - header_start - 1;
                assert_eq!(pr_width, (usize::from(width) * 55 / 100).min(90));
                assert!(text.contains("Agent"));
            }
            let second_heading = |link: &Hyperlink, buffer: &ratatui::buffer::Buffer| {
                link.url.ends_with("/pull/64311")
                    && buffer[(link.area.x, link.area.y)].symbol() == "↳"
            };
            let has_second_pr = |app: &App, buffer: &ratatui::buffer::Buffer| {
                app.hyperlinks
                    .iter()
                    .any(|link| second_heading(link, buffer))
            };
            for _ in 0..100 {
                if has_second_pr(&app, terminal.backend().buffer()) {
                    break;
                }
                handle_key_event(
                    &mut app,
                    KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL),
                )
                .unwrap();
                terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            }
            assert!(
                has_second_pr(&app, terminal.backend().buffer()),
                "second PR is not visible at width {width}: {:?}",
                app.hyperlinks
            );
            let second = app
                .hyperlinks
                .iter()
                .find(|link| second_heading(link, terminal.backend().buffer()))
                .unwrap();
            let badge = &terminal.backend().buffer()[(second.area.x + 9, second.area.y)];
            assert_eq!(badge.symbol(), "");
            assert_eq!(badge.fg, Color::Rgb(123, 101, 31));
            assert!(second.area.right() > second.area.x + 9);
            assert!(app
                .hyperlinks
                .iter()
                .all(|link| link.area.right() <= width && link.area.bottom() <= height));
            for link in &app.hyperlinks {
                let separator = &terminal.backend().buffer()[(links_x - 1, link.area.y)];
                assert_eq!(separator.symbol(), "│");
                assert_eq!(separator.fg, Color::Rgb(157, 169, 178));
            }
            assert_eq!(app.selected_task().unwrap().task.id, id);
        }
        handle_key(&mut app, KeyCode::Char('r')).unwrap();
        assert_eq!(app.selected_task().unwrap().task.id, id);
        assert_eq!(std::fs::read_to_string(&app.path).unwrap(), before);
    }

    #[test]
    fn hyperlinks_track_visible_cells_and_clear_when_opening_forms() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        app.form.values = ["Unlinked task".into(), "work".into()];
        save_form(&mut app, None).unwrap();
        app.form.values = ["Linked task".into(), "work".into()];
        app.form.work.jira = "FSW-65048".into();
        app.form.work.prs = "#64310 > #64311; https://github.com/other/repo/pull/42".into();
        app.form.work.design_docs = "https://example.org/notes".into();
        save_form(&mut app, None).unwrap();
        app.select_project(Some("work"));
        for key in ['*', 'j', '*'] {
            handle_key(&mut app, KeyCode::Char(key)).unwrap();
        }
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert!(app.hyperlinks.is_empty());
        let rows: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(rows.contains("\u{2002}3  \u{2002}1       \u{2002}1"));
        assert!(!rows.contains("#64310"));
        handle_key(&mut app, KeyCode::Char('L')).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert_eq!(app.hyperlinks.len(), 5, "expanded links keep each target");
        let buffer = terminal.backend().buffer();
        for (target, name) in [(0, "PRs"), (3, "Jira"), (4, "Links")] {
            let area = app.hyperlinks[target].area;
            for (offset, ch) in name.chars().enumerate() {
                let heading = &buffer[(area.x + offset as u16, area.y - 1)];
                assert_eq!(heading.symbol(), ch.to_string());
                assert!(heading.modifier.contains(Modifier::BOLD));
            }
            let rule = &buffer[(area.x + name.len() as u16 + 1, area.y - 1)];
            assert_eq!(rule.symbol(), "─");
            assert!(!rule.modifier.contains(Modifier::BOLD));
            assert!(!buffer[(area.x, area.y)].modifier.contains(Modifier::BOLD));
        }
        let pr_rows: Vec<_> = app.hyperlinks[..3].iter().map(|link| link.area.y).collect();
        assert_eq!(pr_rows, [pr_rows[0], pr_rows[0] + 1, pr_rows[0] + 2]);
        for (link, expected) in app.hyperlinks[..3].iter().zip(["#64310", "#64311", "#42"]) {
            let label = (link.area.x..link.area.right())
                .map(|x| terminal.backend().buffer()[(x, link.area.y)].symbol())
                .collect::<String>();
            let mut parts = label.split_whitespace();
            assert_eq!(parts.nth(1), Some(expected));
            assert_eq!(parts.next(), Some(""));
            assert!(link.url.ends_with(&format!("/{}", &expected[1..])));
        }
        let link = &app.hyperlinks[3];
        assert_eq!(
            link.url,
            "https://flyzipline.atlassian.net/browse/FSW-65048"
        );
        let label = (link.area.x..link.area.right())
            .map(|x| terminal.backend().buffer()[(x, link.area.y)].symbol())
            .collect::<String>();
        assert_eq!(label, "\u{2002}FSW-65048");
        handle_key(&mut app, KeyCode::Enter).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let urls: std::collections::BTreeSet<_> = app
            .hyperlinks
            .iter()
            .map(|link| link.url.as_str())
            .collect();
        assert_eq!(urls.len(), 5);
        assert!(urls.contains("https://example.org/notes"));
        assert!(urls.contains("https://github.com/other/repo/pull/42"));
        assert!(urls.contains("https://github.com/ZiplineTeam/FlightSystems/pull/64310"));
        let mut painter = super::super::hyperlinks::LinkPainter::default();
        painter
            .encode(terminal.backend().buffer(), &app.hyperlinks)
            .unwrap();
        handle_key(&mut app, KeyCode::Char('L')).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert!(app.hyperlinks.is_empty(), "L hides all targets again");
        handle_key(&mut app, KeyCode::Char('e')).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert!(app.hyperlinks.is_empty());
        let encoded = painter
            .encode(terminal.backend().buffer(), &app.hyperlinks)
            .unwrap();
        assert!(!encoded.is_empty());
        assert!(!encoded
            .windows(b"\x1b]8;id=".len())
            .any(|part| part == b"\x1b]8;id="));
    }

    #[test]
    fn new_work_tasks_start_uncategorized_in_every_category_view() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("events.jsonl");
        let mut app = App::new(path.clone()).unwrap();
        app.select_project(Some("work"));
        for view in '0'..='5' {
            handle_key(&mut app, KeyCode::Char('f')).unwrap();
            handle_key(&mut app, KeyCode::Char(view)).unwrap();
            handle_key(&mut app, KeyCode::Char('a')).unwrap();
            assert_eq!(app.form.work.category, WorkCategory::Uncategorized);
            assert_eq!(app.form.state, TaskState::None);
            app.form.values[0] = format!("New task from view {view}");
            save_form(&mut app, None).unwrap();
            if view == '0' {
                assert_eq!(app.category_filter, None);
            } else {
                assert_eq!(app.category_filter, category::find("work", "uncategorized"));
                assert_eq!(
                    app.selected_task().unwrap().task.description,
                    format!("New task from view {view}")
                );
            }
        }
        let mut app = App::new(path).unwrap();
        app.select_project(Some("work"));
        assert_eq!(app.visible_tasks().len(), 6);
        assert!(app
            .visible_tasks()
            .iter()
            .all(|view| view.task.work.category == WorkCategory::Uncategorized));
        handle_key(&mut app, KeyCode::Char('e')).unwrap();
        app.form.active = CATEGORY_FIELD;
        handle_key(&mut app, KeyCode::Char('1')).unwrap();
        assert_eq!(app.form.work.category, WorkCategory::Feature);
        handle_key(&mut app, KeyCode::Char('5')).unwrap();
        assert_eq!(app.form.work.category, WorkCategory::Uncategorized);
    }

    #[test]
    fn administrative_tasks_are_compact_and_keep_their_category_after_reload() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("events.jsonl");
        let mut app = App::new(path.clone()).unwrap();
        for title in ["Rearrange Jira tickets", "Reply to team message"] {
            app.form = Form::default();
            app.form.values[0] = title.into();
            app.form.values[1] = "work".into();
            app.form.active = CATEGORY_FIELD;
            app.mode = Mode::Form(None);
            handle_key(&mut app, KeyCode::Char('4')).unwrap();
            assert_eq!(app.form.work.category, WorkCategory::Administrative);
            save_form(&mut app, None).unwrap();
        }
        let mut app = App::new(path).unwrap();
        app.select_project(Some("work"));
        handle_key(&mut app, KeyCode::Char('f')).unwrap();
        handle_key(&mut app, KeyCode::Char('4')).unwrap();
        assert_eq!(app.visible_tasks().len(), 2);
        assert_eq!(app.selected_task().unwrap().task.state, TaskState::None);
        let mut terminal = Terminal::new(TestBackend::new(100, 16)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let lines: Vec<String> = terminal
            .backend()
            .buffer()
            .content
            .chunks(100)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect())
            .collect();
        let first = lines
            .iter()
            .position(|line| line.contains("Rearrange Jira tickets"))
            .unwrap();
        let second = lines
            .iter()
            .position(|line| line.contains("Reply to team message"))
            .unwrap();
        assert_eq!(
            second,
            first + 2,
            "only the selection border separates adjacent tasks"
        );
        let mut narrow = Terminal::new(TestBackend::new(32, 16)).unwrap();
        handle_key(&mut app, KeyCode::Char('f')).unwrap();
        narrow.draw(|frame| draw(frame, &mut app)).unwrap();
        let buffer = narrow.backend().buffer();
        let tabs: Vec<String> = buffer
            .content
            .chunks(32)
            .skip(1)
            .take(4)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect())
            .collect();
        for label in [
            "[0] All",
            "[F]eatures",
            "[R]eviews",
            "[D]esign",
            "[L]earning",
            "[A]dministrative",
            "[U]ncategorized",
        ] {
            assert!(
                tabs.iter().any(|line| line.contains(label)),
                "split or missing tab: {label}"
            );
        }
        let (y, x) = tabs
            .iter()
            .enumerate()
            .find_map(|(row, line)| line.find("[A]dministrative").map(|col| (row + 1, col)))
            .unwrap();
        let key = &buffer[((x + 1) as u16, y as u16)];
        let label = &buffer[((x + 3) as u16, y as u16)];
        assert_eq!(key.fg, choice_key_color());
        assert_ne!(label.fg, key.fg);
        assert_eq!(key.bg, label.bg);
        assert_eq!(key.bg, paper_color("selection", Color::Rgb(250, 226, 191)));
        assert!(!handle_key(&mut app, KeyCode::Esc).unwrap());
        assert_eq!(app.project, Some("work"));
        assert_eq!(
            app.category_filter,
            category::find("work", "administrative")
        );
        handle_key(&mut app, KeyCode::Char('j')).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert_eq!(
            app.selected_task().unwrap().task.description,
            "Reply to team message"
        );
        handle_key(&mut app, KeyCode::Char('s')).unwrap();
        handle_key(&mut app, KeyCode::Char('o')).unwrap();
        assert_eq!(app.selected_task().unwrap().task.state, TaskState::Waiting);
        assert_eq!(
            app.selected_task().unwrap().task.status,
            TaskStatus::Pending
        );
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        assert_eq!(app.form.work.category, WorkCategory::Uncategorized);
        assert_eq!(app.form.state, TaskState::None);
    }

    #[test]
    fn work_pending_sorts_by_state_then_date_in_all_and_focused_categories() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        for category in [WorkCategory::Feature, WorkCategory::Review] {
            for (label, state, completed) in [
                ("waiting", TaskState::Waiting, false),
                ("no state", TaskState::None, false),
                ("next", TaskState::Next, false),
                ("in progress", TaskState::InProgress, false),
                ("done", TaskState::Waiting, true),
            ] {
                for age in ["older", "newer"] {
                    let description = format!("{label} {age} {}", category.label());
                    app.form = Form::default();
                    app.form.values[0] = description.clone();
                    app.form.values[1] = "work".into();
                    app.form.work.category = category;
                    app.form.state = state;
                    save_form(&mut app, None).unwrap();
                    if completed {
                        let id = app
                            .tasks
                            .iter()
                            .find(|view| view.task.description == description)
                            .unwrap()
                            .task
                            .id;
                        append_event(
                            &app.path,
                            &new_envelope(id, "test", Event::TaskCompleted).unwrap(),
                        )
                        .unwrap();
                    }
                }
            }
        }
        app.reload().unwrap();
        let all_order: Vec<_> = app
            .visible_tasks()
            .iter()
            .map(|view| view.task.id)
            .collect();
        app.select_project(Some("work"));
        assert_eq!(
            app.visible_tasks()
                .iter()
                .map(|view| view.task.id)
                .collect::<Vec<_>>(),
            all_order
        );
        for category in [
            None,
            Some(WorkCategory::Feature),
            Some(WorkCategory::Review),
        ] {
            app.category_filter = category
                .map(|value| category::selected("work", None, value, ImproveCategory::default()));
            let mut expected = Vec::new();
            for label in ["done", "in progress", "next", "no state", "waiting"] {
                for value in [WorkCategory::Feature, WorkCategory::Review] {
                    for age in ["older", "newer"] {
                        if category.is_none_or(|category| category == value) {
                            expected.push(format!("{label} {age} {}", value.label()));
                        }
                    }
                }
            }
            let visible: Vec<_> = app
                .visible_tasks()
                .iter()
                .map(|view| view.task.description.clone())
                .collect();
            assert_eq!(visible, expected);
            app.filter = "in progress".into();
            assert_eq!(
                app.visible_tasks()
                    .iter()
                    .map(|view| view.task.description.clone())
                    .collect::<Vec<_>>(),
                expected
                    .into_iter()
                    .filter(|description| description.starts_with("in progress"))
                    .collect::<Vec<_>>()
            );
            app.filter.clear();
        }
    }

    #[test]
    fn dashboard_keeps_header_slots_aligned_when_switching_projects() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
        let mut columns = |project| {
            for key in ['p', project, 'f'] {
                handle_key(&mut app, KeyCode::Char(key)).unwrap();
            }
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let buffer = terminal.backend().buffer();
            assert_eq!(
                buffer.content[..100]
                    .iter()
                    .take_while(|cell| cell.bg == accent())
                    .count(),
                16
            );
            assert_eq!(buffer[(0, 1)].symbol(), "[");
            ["P", "󰔟", "󰓦", "󰏤", ""].map(|symbol| {
                (0..100)
                    .find(|&x| buffer[(x, 0)].symbol() == symbol)
                    .unwrap()
            })
        };
        let work = columns('w');
        assert_eq!(work, columns('i'));
        assert!(work[..5].windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn dashboard_filters_categories_in_small_terminals() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        for (category, title) in WorkCategory::ALL.into_iter().zip([
            "Feature item",
            "Review item",
            "Design item",
            "Admin item",
            "Uncategorized item",
        ]) {
            app.form = Form::default();
            app.form.values[0] = title.into();
            app.form.values[1] = "work".into();
            app.form.work.category = category;
            if category == WorkCategory::Review {
                app.form.state = TaskState::Waiting;
            }
            app.form.work.prs = "#1 > #2; #3".into();
            save_form(&mut app, None).unwrap();
        }
        app.select_project(Some("work"));
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let screen = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        let visible = app.visible_tasks();
        assert_eq!(
            visible.last().unwrap().task.description,
            "Review item",
            "Waiting follows other states"
        );
        assert!(visible[..4]
            .windows(2)
            .all(|pair| pair[0].task.created_at <= pair[1].task.created_at));
        let lines: Vec<String> = terminal
            .backend()
            .buffer()
            .content
            .chunks(100)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect())
            .collect();
        let positions: Vec<_> = visible
            .iter()
            .map(|view| {
                lines
                    .iter()
                    .position(|line| line.contains(&view.task.description))
                    .unwrap()
            })
            .collect();
        assert!(
            positions.windows(2).enumerate().all(|(index, pair)| {
                let outline =
                    usize::from(index == app.selected) + usize::from(index + 1 == app.selected);
                pair[1] == pair[0] + 1 + outline
            }),
            "one packed line per task, with extra space only for the selection outline"
        );
        for header in [
            "Features (1)",
            "Reviews (1)",
            "Design / learning (1)",
            "Administrative (1)",
            "Uncategorized (1)",
        ] {
            assert!(!screen.contains(header));
        }
        for (key, category) in ('1'..='5').zip(WorkCategory::ALL) {
            handle_key(&mut app, KeyCode::Char('f')).unwrap();
            handle_key(&mut app, KeyCode::Char(key)).unwrap();
            assert_eq!(app.visible_tasks().len(), 1);
            assert_eq!(app.selected_task().unwrap().task.work.category, category);
        }
        handle_key(&mut app, KeyCode::Char('f')).unwrap();
        handle_key(&mut app, KeyCode::Char('0')).unwrap();
        assert_eq!(app.visible_tasks().len(), 5);
        handle_key(&mut app, KeyCode::Char('f')).unwrap();
        handle_key(&mut app, KeyCode::Char('2')).unwrap();
        assert_eq!(app.visible_tasks().len(), 1);
        assert_eq!(
            app.selected_task().unwrap().task.work.category,
            WorkCategory::Review
        );
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        assert_eq!(app.form.work.category, WorkCategory::Uncategorized);
        assert_eq!(app.form.state, TaskState::None);
        app.form.active = CATEGORY_FIELD;
        let mut small = Terminal::new(TestBackend::new(45, 8)).unwrap();
        small.draw(|frame| draw(frame, &mut app)).unwrap();
        let screen = small
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(!screen.contains("Notes"));
        app.mode = Mode::Normal;
        app.filter = "#2".into();
        assert_eq!(app.visible_tasks().len(), 1);
        handle_key(&mut app, KeyCode::Esc).unwrap();
        assert!(app.filter.is_empty());
        assert_eq!(app.project, Some("work"));
        handle_key(&mut app, KeyCode::Esc).unwrap();
        assert_eq!(app.project, None);
    }
}
