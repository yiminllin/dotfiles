use std::{
    collections::HashMap,
    env, fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{bail, Context, Result};
use crossterm::{
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
        MouseButton, MouseEventKind,
    },
    execute,
};
use ratatui::{
    layout::{Constraint, Layout, Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{
        block::Padding, Block, BorderType, Clear, List, ListState, Paragraph, Row as TableRow,
        Table, TableState, Wrap,
    },
    DefaultTerminal, Frame,
};
use serde::{Deserialize, Serialize};

mod help;
mod notes;

const TABS: [&str; 2] = [" Guide ", " Threads "];
const REFRESH: Duration = Duration::from_millis(800);

type Theme = std::collections::HashMap<String, String>;

fn load_theme() -> Theme {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
        .and_then(|p| fs::read(p.join("paper/review-tui.json")).ok())
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default()
}

#[derive(Default, Deserialize, PartialEq)]
struct Snapshot {
    label: String,
    guide: Vec<Row>,
    thread_tree: Vec<Row>,
    scope: Option<String>,
    #[serde(default)]
    section_rail: Vec<SectionProgress>,
    guide_cursor: Option<String>,
    guide_status: Option<String>,
    #[serde(default)]
    dock_wide: bool,
    dock_route: Option<DockRoute>,
    #[serde(default)]
    dock_focused: bool,
    #[serde(default)]
    dock_resize_generation: u64,
    #[serde(default)]
    scrollview: bool,
    section_cursor: Option<String>,
    thread_cursor: Option<String>,
}

#[derive(Deserialize, PartialEq)]
struct DockRoute {
    serial: u64,
    mode: Option<String>,
    id: Option<String>,
}

#[derive(Deserialize, PartialEq)]
struct SectionProgress {
    done: usize,
    total: usize,
    weight: usize,
}

fn section_rail(
    sections: &[SectionProgress],
    active: Option<usize>,
    width: usize,
    viewed: Style,
    muted: Style,
    accent: Style,
) -> Vec<Line<'static>> {
    if sections.is_empty() || width < 5 {
        return Vec::new();
    }
    let labels: Vec<_> = sections
        .iter()
        .map(|section| {
            if section.done > 0 && section.done < section.total {
                format!("{}/{}", section.done, section.total)
            } else {
                String::new()
            }
        })
        .collect();
    let minimum = |i: usize| labels[i].len().max(3) + 2;
    let (mut start, mut end) = (0, sections.len());
    let anchor = active.unwrap_or(0).min(end - 1);
    let mut used: usize = (start..end).map(minimum).sum();
    while used + usize::from(start > 0) + usize::from(end < sections.len()) > width {
        if end - start == 1 {
            return Vec::new();
        }
        if anchor - start > end - 1 - anchor {
            used -= minimum(start);
            start += 1;
        } else {
            end -= 1;
            used -= minimum(end);
        }
    }
    let leading = start > 0;
    let trailing = end < sections.len();
    let extra =
        (width - used - usize::from(leading) - usize::from(trailing)).min(7 * (end - start));
    let weight: usize = sections[start..end]
        .iter()
        .map(|section| section.weight)
        .sum();
    let (mut cumulative, mut assigned) = (0, 0);
    let mut rail = Vec::new();
    let mut fractions = Vec::new();
    if leading {
        rail.push(Span::styled("…", muted));
        fractions.push(Span::raw(" "));
    }
    for i in start..end {
        let section = &sections[i];
        cumulative += section.weight;
        let share = extra * cumulative / weight.max(1);
        let cells = minimum(i) - 2 + share - assigned;
        assigned = share;
        let filled = if section.done == section.total {
            cells
        } else {
            (section.done * cells / section.total.max(1)).max(usize::from(section.done > 0))
        };
        let brackets = if active == Some(i) { accent } else { muted };
        rail.extend([
            Span::styled("[", brackets),
            Span::styled("█".repeat(filled), viewed),
            Span::styled("░".repeat(cells - filled), muted),
            Span::styled("]", brackets),
        ]);
        fractions.push(Span::styled(
            format!("{:^width$}", labels[i], width = cells + 2),
            brackets,
        ));
    }
    if trailing {
        rail.push(Span::styled("…", muted));
    }
    let mut lines = vec![Line::from(rail)];
    if labels[start..end].iter().any(|label| !label.is_empty()) {
        lines.push(Line::from(fractions));
    }
    lines
}

#[derive(Deserialize, PartialEq)]
struct Row {
    id: String,
    label: String,
    preview: Option<String>,
    state: Option<String>,
    icon: Option<String>,
    severity: Option<String>,
    badge: Option<String>,
    line: Option<usize>,
    side: Option<String>,
    detail: Vec<String>,
    #[serde(default)]
    messages: Vec<notes::Message>,
    indent: Option<usize>,
    viewed: Option<bool>,
    jumpable: bool,
    #[serde(default)]
    scroll_jump: bool,
    parent: Option<String>,
    fold_key: Option<String>,
    section_pos: Option<usize>,
    #[serde(default)]
    replyable: bool,
    #[serde(default)]
    current: bool,
}

#[derive(Serialize)]
struct Request<'a> {
    op: &'a str,
    id: Option<&'a str>,
    viewed: Option<bool>,
    body: Option<&'a str>,
}

#[derive(Deserialize)]
struct Reply<T> {
    result: Option<T>,
    error: Option<String>,
}

fn request(path: &Path, op: &str, id: Option<&str>, viewed: Option<bool>) -> Result<Snapshot> {
    send(
        path,
        Request {
            op,
            id,
            viewed,
            body: None,
        },
    )
}

fn send<T: serde::de::DeserializeOwned>(path: &Path, request: Request<'_>) -> Result<T> {
    let mut socket = UnixStream::connect(path).context("Diffview disconnected")?;
    socket.set_read_timeout(Some(Duration::from_secs(10)))?;
    socket.set_write_timeout(Some(Duration::from_secs(2)))?;
    serde_json::to_writer(&mut socket, &request)?;
    socket.write_all(b"\n")?;
    let mut response = String::new();
    if BufReader::new(socket).read_line(&mut response)? == 0 {
        bail!("Diffview closed the connection");
    }
    let reply: Reply<T> = serde_json::from_str(&response)?;
    reply
        .result
        .context(reply.error.unwrap_or_else(|| "Missing review data".into()))
}

#[derive(Default)]
struct App {
    snapshot: Snapshot,
    dock_serial: u64,
    draft: Option<(String, String)>,
    draft_insert: bool,
    draft_cursor: usize,
    draft_command: Option<String>,
    draft_delete: bool,
    at_bottom: bool,
    new_reply: bool,
    tab: usize,
    lists: [ListState; 2],
    expanded: Option<String>,
    folds: HashMap<String, bool>,
    scroll: u16,
    message_rows: Vec<usize>,
    message_jump: Option<usize>,
    horizontal: usize,
    status: String,
    list_area: Rect,
    theme: Theme,
    detail: bool,
    wide: bool,
    overview_files: bool,
    help: Option<u16>,
    prefix: Option<char>,
    list_height: usize,
    detail_height: u16,
}

impl App {
    fn rows(&self, tab: usize) -> &[Row] {
        match tab {
            0 => &self.snapshot.guide,
            _ => &self.snapshot.thread_tree,
        }
    }

    fn selected(&self) -> Option<&Row> {
        self.rows(self.tab).get(self.lists[self.tab].selected()?)
    }

    fn fold_override(&self, row: &Row) -> Option<bool> {
        self.folds.get(row.fold_key.as_ref()?).copied()
    }

    fn is_open(&self, row: &Row, revealed: &[&str]) -> bool {
        self.fold_override(row).unwrap_or_else(|| {
            !row.id.starts_with("section:") || self.expanded.as_deref() == Some(&row.id)
        }) || revealed.contains(&row.id.as_str())
    }

    fn revealed(&self) -> Vec<&str> {
        self.selected()
            .into_iter()
            .flat_map(|row| self.guide_parents(row))
            .map(|row| row.id.as_str())
            .collect()
    }

    fn guide_parents<'a>(&'a self, row: &'a Row) -> impl Iterator<Item = &'a Row> {
        let parent = |row: &'a Row| {
            let id = row.parent.as_ref()?;
            self.rows(0).iter().find(|candidate| &candidate.id == id)
        };
        std::iter::successors(parent(row), move |row| parent(row))
    }

    fn visible_rows(&self) -> Vec<usize> {
        let rows = self.rows(self.tab);
        if self.tab != 0 {
            return (0..rows.len()).collect();
        }
        if self.snapshot.scrollview {
            return rows
                .iter()
                .enumerate()
                .filter_map(|(i, row)| {
                    (row.id == "overview"
                        || (self.overview_files
                            && (row.id.starts_with("file:") || row.id.starts_with("folder:"))))
                    .then_some(i)
                })
                .collect();
        }
        let revealed = self.revealed();
        let mut open = std::collections::HashSet::new();
        rows.iter()
            .enumerate()
            .filter_map(|(index, row)| {
                if row
                    .parent
                    .as_deref()
                    .is_some_and(|parent| !open.contains(parent))
                {
                    return None;
                }
                if (row.fold_key.is_some() || row.id == "overview") && self.is_open(row, &revealed)
                {
                    open.insert(row.id.as_str());
                }
                Some(index)
            })
            .collect()
    }

    fn navigable_rows(&self) -> Vec<usize> {
        let mut rows = self.visible_rows();
        if self.tab == 1 {
            rows.retain(|&index| self.rows(1)[index].id.starts_with("thread:"));
        }
        rows
    }

    fn follow_diffview(&mut self) -> bool {
        let index = self
            .snapshot
            .guide_cursor
            .as_ref()
            .and_then(|id| self.rows(0).iter().position(|row| &row.id == id));
        if let Some(index) = index {
            let rows = self.rows(0);
            let folded = self
                .guide_parents(&rows[index])
                .filter(|row| self.fold_override(row) == Some(false))
                .last();
            let index = folded
                .and_then(|row| rows.iter().position(|item| item.id == row.id))
                .unwrap_or(index);
            self.select(index);
        }
        index.is_some()
    }

    fn update(&mut self, result: Result<Snapshot>) {
        let snapshot = match result {
            Ok(snapshot) => snapshot,
            Err(error) => {
                self.status = format!("{error:#}");
                return;
            }
        };
        let ids: [Option<String>; 2] = std::array::from_fn(|tab| {
            self.rows(tab)
                .get(self.lists[tab].selected()?)
                .map(|row| row.id.clone())
        });
        let moved = self.snapshot.guide_cursor != snapshot.guide_cursor
            || self.snapshot.scrollview != snapshot.scrollview
            || (self.snapshot.dock_focused && !snapshot.dock_focused);
        let thread_moved = self.snapshot.thread_cursor != snapshot.thread_cursor
            || (self.snapshot.dock_focused && !snapshot.dock_focused);
        if self.tab == 1 {
            if let Some(before) = self.selected() {
                let grew = snapshot.thread_tree.iter().any(|row| {
                    row.id == before.id
                        && (row.messages.len() > before.messages.len()
                            || (row.messages.len() > 1
                                && row.messages.last() != before.messages.last()))
                });
                if grew && self.at_bottom {
                    self.scroll = u16::MAX;
                } else if grew {
                    self.new_reply = true;
                }
            }
        }
        self.snapshot = snapshot;
        for (tab, id) in ids.iter().enumerate() {
            let rows = self.rows(tab);
            let index = id
                .as_ref()
                .and_then(|id| rows.iter().position(|row| row.id == *id));
            let index = index.or_else(|| {
                if tab == 1 {
                    rows.iter().position(|row| row.id.starts_with("thread:"))
                } else {
                    (!rows.is_empty())
                        .then(|| self.lists[tab].selected().unwrap_or(0).min(rows.len() - 1))
                }
            });
            let index = if tab == 0
                && self.snapshot.scrollview
                && (moved && !self.snapshot.dock_focused
                    || index.is_some_and(|i| {
                        let id = &rows[i].id;
                        id != "overview" && !id.starts_with("file:") && !id.starts_with("folder:")
                    })) {
                rows.iter().position(|row| row.id == "overview")
            } else {
                index
            };
            if tab == 1 && id.as_deref() != index.map(|i| rows[i].id.as_str()) {
                self.message_jump = None;
            }
            if index != self.lists[tab].selected() {
                self.lists[tab].select(index);
            }
        }
        if self.draft.is_none() {
            if let Some(route) = &self.snapshot.dock_route {
                if route.serial != self.dock_serial {
                    self.dock_serial = route.serial;
                    if let Some(mode) = route.mode.clone() {
                        let id = route.id.clone();
                        let tab = match mode.as_str() {
                            "toggle" => 1 - self.tab,
                            "threads" | "reply" | "read_thread" | "done_thread" => 1,
                            _ => 0,
                        };
                        self.switch(tab);
                        if let Some(index) = id
                            .and_then(|id| self.rows(self.tab).iter().position(|row| row.id == id))
                        {
                            self.select(index);
                            if self.tab == 1 {
                                self.detail = true;
                                self.scroll = u16::MAX;
                            }
                        }
                        match mode.as_str() {
                            "reply" => self.start_reply(),
                            "read_thread" => {
                                self.detail = true;
                                self.wide = true;
                            }
                            _ => {}
                        }
                        return;
                    }
                }
            }
        }
        if thread_moved && !self.snapshot.dock_focused && self.tab == 1 && self.draft.is_none() {
            if let Some(index) = self
                .snapshot
                .thread_cursor
                .as_ref()
                .and_then(|id| self.rows(1).iter().position(|row| &row.id == id))
            {
                self.select(index);
            }
        }
        if self.tab == 0 {
            if moved && !self.snapshot.dock_focused && self.follow_diffview() {
                return;
            }
            if let Some(index) = self.lists[0].selected() {
                self.reveal(index);
            }
        }
    }

    fn start_reply(&mut self) {
        if let Some(row) = self.selected().filter(|row| row.replyable) {
            self.draft = Some((row.id.clone(), String::new()));
            self.draft_insert = true;
            self.draft_cursor = 0;
            self.draft_command = None;
            self.draft_delete = false;
            self.detail = true;
            self.scroll = u16::MAX;
            self.message_jump = None;
        }
    }

    fn thread_state_style(&self, state: &str) -> (&'static str, Style) {
        let (marker, ink, wash) = match state {
            "Done" => ("✓", "viewed", "state_done"),
            "Unread" => ("●", "error", "state_attention"),
            "Replying" => ("▶", "severity_low", "state_pending"),
            "Queued" => ("…", "severity_low", "state_pending"),
            "Pending" => ("◷", "viewed", "state_done"),
            "Needs input" => ("!", "error", "state_attention"),
            _ => ("○", "muted", "state_open"),
        };
        (
            marker,
            Style::new().fg(self.color(ink)).bg(self.color(wash)),
        )
    }

    fn zoomed_thread(&self) -> bool {
        self.tab == 1 && self.detail && (self.wide || self.snapshot.dock_wide)
    }

    fn vertical(&self) -> bool {
        !self.snapshot.dock_wide
    }

    fn jump(&mut self, path: &Path) {
        let Some(row) = self.selected() else { return };
        let result = if row.id == "overview" {
            request(path, "continuous", None, None)
        } else if row.jumpable {
            request(path, "jump", Some(&row.id), None)
        } else {
            return;
        };
        self.update(result);
    }

    fn reveal(&mut self, index: usize) {
        if self.tab == 0 {
            let parent = self
                .guide_parents(&self.rows(0)[index])
                .find(|row| row.id.starts_with("section:"))
                .map(|row| row.id.clone());
            if let Some(parent) = parent {
                self.expanded = Some(parent);
            }
        }
    }

    fn select(&mut self, index: usize) {
        if index < self.rows(self.tab).len() {
            self.reveal(index);
            self.lists[self.tab].select(Some(index));
            self.message_jump = None;
            self.scroll = if self.tab == 1 { u16::MAX } else { 0 };
            self.at_bottom = self.tab == 1;
            self.new_reply = false;
            self.horizontal = 0;
        }
    }

    fn move_by(&mut self, delta: isize) {
        if self.detail {
            self.message_jump = None;
            self.scroll = usize::from(self.scroll)
                .saturating_add_signed(delta)
                .min(usize::from(u16::MAX)) as u16;
        } else {
            let visible = self.navigable_rows();
            let position = visible
                .iter()
                .position(|&index| Some(index) == self.lists[self.tab].selected())
                .map_or(0, |current| current.saturating_add_signed(delta))
                .min(visible.len().saturating_sub(1));
            if let Some(&index) = visible.get(position) {
                if self.lists[self.tab].selected() != Some(index) {
                    self.select(index);
                }
            }
        }
    }

    fn move_and_preview(&mut self, path: &Path, delta: isize) {
        let before = self.lists[self.tab].selected();
        self.move_by(delta);
        if self.tab == 0 && self.lists[0].selected() != before {
            let _: Result<bool> = send(
                path,
                Request {
                    op: "preview",
                    id: self.selected().map(|row| row.id.as_str()),
                    viewed: None,
                    body: None,
                },
            );
        }
    }

    fn switch(&mut self, tab: usize) {
        self.tab = tab;
        self.detail = false;
        self.wide = false;
        self.message_jump = None;
        self.scroll = 0;
        self.horizontal = 0;
        if tab == 0 {
            self.follow_diffview();
        } else if let Some(index) = self
            .snapshot
            .thread_cursor
            .as_ref()
            .and_then(|id| self.rows(1).iter().position(|row| &row.id == id))
        {
            self.select(index);
        }
    }

    fn toggle_fold(&mut self) {
        let Some(row) = self.selected() else { return };
        if let Some(key) = &row.fold_key {
            self.folds.insert(key.clone(), !self.is_open(row, &[]));
        }
    }

    fn step(&mut self, kind: char, forward: bool) {
        let rows = self.rows(self.tab);
        let current = self.lists[self.tab].selected().unwrap_or(0);
        let matching = |row: &Row| match kind {
            'c' => !self.snapshot.scrollview && row.id.starts_with("hunk:"),
            't' => row.state.as_deref() == Some("Unread"),
            _ => false,
        };
        let indexes = (1..rows.len())
            .map(|step| (current + if forward { step } else { rows.len() - step }) % rows.len());
        if let Some(index) = indexes.into_iter().find(|&i| matching(&rows[i])) {
            self.select(index);
        } else if kind == 't' && !rows.iter().any(matching) {
            self.status = "No unread threads".into();
        }
    }

    fn color(&self, role: &str) -> Color {
        self.theme
            .get(role)
            .and_then(|hex| hex.parse().ok())
            .unwrap_or(Color::Reset)
    }

    fn draw(&mut self, frame: &mut Frame) {
        let base = Style::new()
            .fg(self.color("text"))
            .bg(self.color("background"));
        let accent = Style::new().fg(self.color("accent"));
        let selected = if self.color("selection") == Color::Reset {
            base.add_modifier(Modifier::REVERSED)
        } else {
            base.bg(self.color("selection"))
                .add_modifier(Modifier::BOLD)
        };
        let surface = self.color("panel");
        let border = self.color("border");
        let highlight = self.color("heading");
        let muted = Style::new().fg(self.color("muted"));
        let heading = Style::new().fg(highlight).add_modifier(Modifier::BOLD);
        let active_tab = if highlight == Color::Reset {
            selected
        } else {
            Style::new()
                .fg(self.color("background"))
                .bg(highlight)
                .add_modifier(Modifier::BOLD)
        };
        let panel = |title, active, background| {
            Block::bordered()
                .border_type(if active {
                    BorderType::Thick
                } else {
                    BorderType::Rounded
                })
                .style(base.bg(background))
                .border_style(Style::new().fg(if active && highlight != Color::Reset {
                    highlight
                } else {
                    border
                }))
                .title(Line::styled(title, if active { heading } else { muted }))
        };
        frame.render_widget(Clear, frame.area());
        frame.render_widget(Block::default().style(base), frame.area());
        let progress_lines = if self.tab == 0 {
            section_rail(
                &self.snapshot.section_rail,
                self.selected()
                    .and_then(|row| row.section_pos)
                    .and_then(|pos| pos.checked_sub(1)),
                frame.area().width.into(),
                Style::new().fg(self.color("viewed")),
                muted,
                Style::new()
                    .fg(self.color("severity_low"))
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Vec::new()
        };
        let [header, progress_area, body, footer] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(progress_lines.len() as u16),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .areas(frame.area());
        let list_share = if self.tab == 1 { 53 } else { 32 };
        let sizes = [
            Constraint::Percentage(list_share),
            Constraint::Percentage(100 - list_share),
        ];
        let [list, mut detail] = if self.wide {
            [Rect::default(), body]
        } else if !self.vertical() && body.width >= 56 {
            Layout::horizontal(sizes).areas(body)
        } else {
            Layout::vertical(sizes).areas(body)
        };
        let draft_area = if self.draft.is_some() && detail.height > 0 {
            let height = (detail.height / 3).clamp(1, 9);
            detail.height -= height;
            Rect::new(detail.x, detail.bottom(), detail.width, height)
        } else {
            Rect::default()
        };
        let mut bar = TABS
            .iter()
            .enumerate()
            .flat_map(|(i, &label)| {
                [
                    Span::styled(
                        label,
                        if i == self.tab {
                            active_tab
                        } else {
                            muted.bg(self.color("selection"))
                        },
                    ),
                    Span::raw(" "),
                ]
            })
            .collect::<Vec<_>>();
        if let Some(status) = self.snapshot.guide_status.as_deref() {
            let (label, style) = match status {
                "queued" => ("… Queued", accent),
                "running" => ("↻ Updating", accent),
                "failed" => ("! Failed", Style::new().fg(self.color("error"))),
                "cancelled" => ("⊘ Cancelled", muted),
                "completed" => ("✓ Updated", Style::new().fg(self.color("viewed"))),
                "missing" => ("○ No guide", muted),
                _ => ("○ Idle", muted),
            };
            bar.push(Span::styled(format!(" {label} "), style));
        }
        frame.render_widget(
            Paragraph::new(progress_lines).style(base.bg(surface)),
            progress_area,
        );
        if self.snapshot.scope.as_deref() == Some("Phoenix") {
            bar.push(Span::styled(" Phoenix ", accent));
        }
        if frame.area().width > 95 {
            bar.push(Span::styled(format!(" {}", self.snapshot.label), muted));
        }
        frame.render_widget(
            Paragraph::new(Line::from(bar)).style(base.bg(surface)),
            header,
        );
        let visible = self.visible_rows();
        let index = visible
            .iter()
            .position(|&index| Some(index) == self.lists[self.tab].selected());
        let list_title = if self.tab == 0 {
            " Route "
        } else {
            " Conversations "
        };
        let focused = self.snapshot.dock_focused;
        let block = panel(list_title.to_owned(), focused && !self.detail, surface);
        self.list_area = block.inner(list);
        if self.tab == 1 {
            let widths = [Constraint::Length(13), Constraint::Min(10)];
            let rows = self.rows(1).iter().map(|row| {
                let max_depth = if self.list_area.width < 45 { 2 } else { 6 };
                let depth = row.indent.unwrap_or(0).min(max_depth);
                let indent = "  ".repeat(depth);
                if row.id.starts_with("thread-tree:") {
                    let icon = if row.label.ends_with('/') {
                        "▾"
                    } else {
                        "▤"
                    };
                    return TableRow::new([
                        Line::default(),
                        Line::styled(format!("{indent}{icon} {}", row.label), heading),
                    ]);
                }
                let summary = row
                    .preview
                    .as_deref()
                    .map(notes::preview)
                    .filter(|text| !text.is_empty())
                    .unwrap_or_else(|| row.label.clone());
                let state = row.state.as_deref().unwrap_or("Unread");
                let (marker, tone) = self.thread_state_style(state);
                let icon = row.icon.as_deref().unwrap_or("󰌾");
                let color = self.color(match row.severity.as_deref() {
                    Some("High") => "error",
                    Some("Medium") => "code",
                    Some("Low") => "severity_low",
                    Some("Info") => "severity_info",
                    _ => "text",
                });
                let side = if row.side.as_deref() == Some("LEFT") {
                    'L'
                } else {
                    'R'
                };
                let location = row
                    .line
                    .map(|line| format!("{side}{line} "))
                    .unwrap_or_default();
                let summary = Line::from(vec![
                    Span::raw(indent),
                    Span::styled(format!("{icon} "), Style::new().fg(color)),
                    Span::styled(location, muted),
                    Span::raw(summary),
                ]);
                TableRow::new([Line::styled(format!("{marker} {state:<11}"), tone), summary])
            });
            let table = Table::new(rows, widths)
                .block(block)
                .header(TableRow::new(["State", "Files and threads"]).style(heading))
                .highlight_symbol("▸ ")
                .row_highlight_style(Style::new().add_modifier(Modifier::BOLD));
            let mut viewport = TableState::default()
                .with_selected(self.lists[1].selected())
                .with_offset(self.lists[1].offset());
            frame.render_stateful_widget(table, list, &mut viewport);
            *self.lists[1].offset_mut() = viewport.offset();
        } else {
            let revealed = self.revealed();
            let current = self.rows(0).iter().find(|row| row.current).and_then(|row| {
                std::iter::once(row)
                    .chain(self.guide_parents(row))
                    .find(|ancestor| visible.iter().any(|&i| self.rows(0)[i].id == ancestor.id))
            });
            let labels: Vec<_> = visible
                .iter()
                .map(|&index| {
                    let row = &self.rows(self.tab)[index];
                    let icon = if self.snapshot.scrollview && row.id == "overview" {
                        Span::styled(if self.overview_files { "⌄ " } else { "› " }, muted)
                    } else if row.fold_key.is_some() {
                        Span::styled(
                            if self.is_open(row, &revealed) {
                                "⌄ "
                            } else {
                                "› "
                            },
                            muted,
                        )
                    } else {
                        match row.viewed {
                            Some(true) => Span::styled("● ", Style::new().fg(self.color("viewed"))),
                            Some(false) => Span::styled("○ ", muted),
                            None => Span::raw("  "),
                        }
                    };
                    Line::from(vec![
                        Span::styled(
                            if current.is_some_and(|location| location.id == row.id)
                                || (self.snapshot.scrollview && row.current)
                            {
                                "│ "
                            } else {
                                "  "
                            },
                            accent,
                        ),
                        Span::raw("  ".repeat(row.indent.unwrap_or_default())),
                        icon,
                        Span::styled(
                            row.label.clone(),
                            if row.id.starts_with("section:") {
                                heading
                            } else if row.id.starts_with("related:") || row.id.starts_with("file:")
                            {
                                Style::new().fg(self.color("code"))
                            } else if row.id.starts_with("hunk:") {
                                accent
                            } else if row.id.starts_with("folder:") {
                                Style::new()
                                    .fg(self.color("accent"))
                                    .add_modifier(Modifier::BOLD)
                            } else {
                                Style::default()
                            },
                        ),
                    ])
                })
                .collect();
            let rows = List::new(labels).block(block).highlight_style(selected);
            let mut viewport = ListState::default()
                .with_selected(index)
                .with_offset(self.lists[self.tab].offset());
            frame.render_stateful_widget(rows, list, &mut viewport);
            *self.lists[self.tab].offset_mut() = viewport.offset();
        }
        // The Threads table has one header row above its selectable rows.
        if self.tab == 1 && self.list_area.height > 0 {
            self.list_area.y += 1;
            self.list_area.height -= 1;
        }
        self.list_height = usize::from(self.list_area.height);
        let context = self
            .selected()
            .map(|row| row.detail.join("\n"))
            .unwrap_or_else(|| match self.tab {
                0 => String::new(),
                _ => "No comments yet. Add one with <leader>gda in Diffview.".into(),
            });
        let styles = notes::Styles {
            heading,
            accent,
            muted,
            code: Style::new()
                .fg(self.color("code"))
                .bg(self.color("code_background")),
        };
        let messages = self
            .selected()
            .map_or(&[][..], |row| row.messages.as_slice());
        let left_padding = if messages.is_empty() { 1 } else { 3 };
        let width = detail.width.saturating_sub(left_padding + 3);
        let mut pan = self.horizontal;
        let (lines, horizontal_limit, cards) =
            notes::conversation(&context, messages, &styles, width, &mut pan);
        self.horizontal = pan;
        self.message_rows = cards.iter().map(|card| card.start).collect();
        if let Some(target) = self.message_jump {
            if let Some(&row) = self.message_rows.get(target) {
                self.scroll = u16::try_from(row).unwrap_or(u16::MAX);
            } else {
                self.message_jump = None;
            }
        }
        let detail_widget = Paragraph::new(lines).wrap(Wrap { trim: false });
        self.detail_height = detail.height.saturating_sub(2);
        let total = detail_widget.line_count(width);
        let height = usize::from(self.detail_height);
        let max_scroll = total.saturating_sub(height);
        self.scroll = self
            .scroll
            .min(u16::try_from(max_scroll).unwrap_or(u16::MAX));
        self.at_bottom = usize::from(self.scroll) == max_scroll;
        if self.at_bottom {
            self.new_reply = false;
        }
        let thread = (self.tab == 1).then(|| self.selected()).flatten();
        let severity = thread.and_then(|row| row.severity.as_deref());
        let thread_color = Style::new().fg(self.color(match severity {
            Some("High") => "error",
            Some("Medium") => "code",
            Some("Low") => "severity_low",
            Some("Info") => "severity_info",
            _ => "accent",
        }));
        let mut title = if self.tab == 0 {
            " Guide".to_owned()
        } else {
            format!(
                " {}",
                thread
                    .and_then(|row| row.badge.as_deref())
                    .unwrap_or("Thread")
            )
        };
        let mut suffix = String::new();
        if let Some(message) = self.message_jump.filter(|_| cards.len() > 1) {
            suffix += &format!(" · Message {}/{}", message + 1, cards.len());
        }
        if max_scroll > 0 && height > 0 {
            let first = usize::from(self.scroll);
            suffix += &format!(" · {}–{}/{total}", first + 1, (first + height).min(total));
        }
        if horizontal_limit > 0 {
            let keys = if self.zoomed_thread() {
                "h/l"
            } else {
                "←/→"
            };
            suffix += &format!(" · {keys} {}/{}", self.horizontal, horizontal_limit);
        }
        if self.new_reply && thread.is_some() {
            suffix += " · New reply below";
        }
        suffix.push(' ');
        let block = panel(
            if thread.is_some() {
                String::new()
            } else {
                title.clone() + &suffix
            },
            focused && self.detail,
            self.color("background"),
        )
        .padding(Padding::new(left_padding, 1, 0, 0));
        let block = if let Some(thread) = thread {
            let title_style = thread_color.add_modifier(Modifier::BOLD);
            let state = thread.state.as_deref().unwrap_or("Unread");
            let (marker, tone) = self.thread_state_style(state);
            title.push(' ');
            block.border_style(thread_color).title(Line::from(vec![
                Span::styled(title, title_style),
                Span::styled(
                    format!(" {marker} {state} "),
                    tone.add_modifier(Modifier::BOLD),
                ),
                Span::styled(suffix, title_style),
            ]))
        } else {
            block
        };
        frame.render_widget(detail_widget.block(block).scroll((self.scroll, 0)), detail);
        if width > 0 && !cards.is_empty() {
            let first = usize::from(self.scroll);
            let mut rail = vec![Line::default(); height];
            for card in &cards {
                for row in first.max(card.start)..(first + height).min(card.end + 1) {
                    let edge = if row == card.start {
                        "╭"
                    } else if row == card.end {
                        "╰"
                    } else {
                        "│"
                    };
                    rail[row - first] = Line::styled(
                        edge,
                        if card.start == cards[0].start {
                            thread_color
                        } else {
                            card.style
                        },
                    );
                }
            }
            frame.render_widget(
                Paragraph::new(rail),
                Rect::new(detail.x + 2, detail.y + 1, 1, self.detail_height),
            );
        }

        let list_key = if self.vertical() { "Ctrl-k" } else { "Ctrl-h" };
        let detail_key = if self.vertical() { "Ctrl-j" } else { "Ctrl-l" };
        let hints: &[(&str, &str)] = if thread
            .is_some_and(|row| row.state.as_deref() == Some("Needs input"))
            && self.draft.is_none()
        {
            &[("a", "Answer Pi"), ("C", "Conversation")]
        } else if self.tab == 1 && self.wide && self.draft.is_none() {
            if thread.is_some_and(|row| row.replyable) {
                &[("C", "Threads"), ("r", "Reply"), ("S", "State")]
            } else {
                &[("C", "Threads"), ("S", "State")]
            }
        } else if self.detail {
            if horizontal_limit > 0 {
                &[("←/→", "Pan"), (list_key, "List"), ("z", "Expand")]
            } else {
                &[(list_key, "List"), ("z", "Expand")]
            }
        } else if self.tab == 0 {
            let id = self.selected().map_or("", |row| row.id.as_str());
            if self.snapshot.scrollview && id == "overview" {
                &[("z", "Files"), (detail_key, "Details")]
            } else if id.starts_with("file:") {
                &[("Enter", "Code"), ("n", "Note")]
            } else if id.starts_with("folder:") {
                &[("Enter", "Toggle folder")]
            } else if self
                .selected()
                .is_some_and(|row| row.id == "overview" || row.scroll_jump)
            {
                &[("Enter", "Scroll diff"), (detail_key, "Details")]
            } else {
                &[("Enter", "Code"), (detail_key, "Details")]
            }
        } else {
            &[("C", "Conversation"), ("r", "Reply"), ("gm", "Actions")]
        };
        let footer_line = if !self.status.is_empty() {
            Line::styled(self.status.as_str(), Style::new().fg(self.color("error")))
        } else if self.draft.is_some() {
            Line::default()
        } else {
            help::hints(hints, footer.width, accent)
        };
        frame.render_widget(Paragraph::new(footer_line).style(base), footer);

        if let Some((_, body)) = &self.draft {
            let height = draft_area.height;
            let area = draft_area;
            frame.render_widget(Clear, area);
            let label = if self.draft_insert {
                " Reply · INSERT ".into()
            } else if let Some(command) = &self.draft_command {
                format!(" Reply · :{command} ")
            } else {
                " Reply · NORMAL ".into()
            };
            let block = panel(label, focused, surface);
            let cursor = self.draft_cursor;
            let before = &body[..cursor];
            let after = &body[cursor..];
            let left = before.rsplit('\n').next().unwrap_or("");
            let next = after.chars().next().filter(|ch| *ch != '\n');
            let mut line = vec![Span::raw(left)];
            let rest = after.split('\n').next().unwrap_or("");
            if self.draft_insert {
                if let Some(ch) = next {
                    line.push(Span::styled(
                        ch.to_string(),
                        accent.add_modifier(Modifier::UNDERLINED),
                    ));
                    line.push(Span::raw(&rest[ch.len_utf8()..]));
                } else {
                    line.push(Span::styled("▏", accent));
                }
            } else {
                let cell = next.unwrap_or(' ');
                line.push(Span::styled(
                    cell.to_string(),
                    base.add_modifier(Modifier::REVERSED),
                ));
                if let Some(ch) = next {
                    line.push(Span::raw(&rest[ch.len_utf8()..]));
                }
            }
            let mut lines = before[..before.len() - left.len()]
                .split_terminator('\n')
                .map(Line::raw)
                .collect::<Vec<_>>();
            let current = lines.len();
            lines.push(Line::from(line));
            if let Some((_, tail)) = after.split_once('\n') {
                lines.extend(tail.split('\n').map(Line::raw));
            }
            let wrap = Wrap { trim: false };
            let cursor_row = Paragraph::new(lines[..=current].to_vec())
                .wrap(wrap)
                .line_count(area.width.saturating_sub(2));
            let scroll = cursor_row.saturating_sub(usize::from(height.saturating_sub(2)));
            frame.render_widget(
                Paragraph::new(lines)
                    .wrap(wrap)
                    .scroll((scroll as u16, 0))
                    .block(block)
                    .style(base),
                area,
            );
        }
        let vertical = self.vertical();
        if let Some(scroll) = &mut self.help {
            let area = frame.area();
            let width = area.width.saturating_sub(2).clamp(4, 72).min(area.width);
            let height = area.height.saturating_sub(2).clamp(4, 26).min(area.height);
            let popup = Rect::new(
                area.x + (area.width - width) / 2,
                area.y + (area.height - height) / 2,
                width,
                height,
            );
            let title = if self.tab == 0 {
                " Guide shortcuts "
            } else {
                " Threads shortcuts "
            };
            let block = panel(title.to_owned(), false, surface).padding(Padding::horizontal(1));
            let inner = block.inner(popup);
            let [body, footer] =
                Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(inner);
            let content = Paragraph::new(help::shortcuts(self.tab == 0, vertical, accent, heading))
                .wrap(Wrap { trim: true });
            let max = content
                .line_count(body.width)
                .saturating_sub(usize::from(body.height));
            *scroll = (*scroll).min(u16::try_from(max).unwrap_or(u16::MAX));
            frame.render_widget(Clear, popup);
            frame.render_widget(block, popup);
            frame.render_widget(content.scroll((*scroll, 0)), body);
            frame.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled("[Esc]", accent),
                    Span::raw(" Close  "),
                    Span::styled("[j/k]", accent),
                    Span::raw(" Scroll"),
                ])),
                footer,
            );
        }
    }
}

fn run(terminal: &mut DefaultTerminal, path: PathBuf) -> Result<()> {
    let mut app = App {
        theme: load_theme(),
        overview_files: true,
        ..App::default()
    };
    app.update(Ok(request(&path, "snapshot", None, None)?));
    let mut refreshed = Instant::now();
    let mut drawn_resize_generation = app.snapshot.dock_resize_generation;
    let mut redraw = true;
    loop {
        if redraw {
            let resize_generation = app.snapshot.dock_resize_generation;
            // A resize and its reversal can change the screen without changing its final size.
            if resize_generation != drawn_resize_generation {
                terminal.clear()?;
            }
            terminal.draw(|frame| app.draw(frame))?;
            drawn_resize_generation = resize_generation;
            redraw = false;
        }
        if event::poll(Duration::from_millis(100))? {
            redraw = true;
            match event::read()? {
                Event::Mouse(mouse)
                    if app.help.is_none()
                        && app.draft.is_none()
                        && mouse.kind == MouseEventKind::Down(MouseButton::Left)
                        && app
                            .list_area
                            .contains(Position::new(mouse.column, mouse.row)) =>
                {
                    let row =
                        app.lists[app.tab].offset() + usize::from(mouse.row - app.list_area.y);
                    if let Some(&index) = app.visible_rows().get(row) {
                        if app.tab == 1 && !app.rows(1)[index].id.starts_with("thread:") {
                            continue;
                        }
                        app.select(index);
                        app.detail = false;
                        app.status.clear();
                        if app.tab == 0 && app.selected().is_some_and(|row| row.fold_key.is_some())
                        {
                            app.toggle_fold();
                        }
                    }
                }
                Event::Paste(text) if app.draft_insert && app.draft.is_some() => {
                    if let Some((_, body)) = &mut app.draft {
                        let text = text.replace("\r\n", "\n");
                        body.insert_str(app.draft_cursor, &text);
                        app.draft_cursor += text.len();
                    }
                }
                Event::Key(key) if key.kind != KeyEventKind::Release => {
                    app.status.clear();
                    if app.draft.is_some()
                        && key.modifiers.contains(KeyModifiers::CONTROL)
                        && matches!(key.code, KeyCode::Char('u' | 'd'))
                    {
                        let half = (app.detail_height / 2).max(1) as isize;
                        app.move_by(if key.code == KeyCode::Char('d') {
                            half
                        } else {
                            -half
                        });
                        continue;
                    }
                    if app.draft.is_some()
                        && key.modifiers.contains(KeyModifiers::CONTROL)
                        && key.code == KeyCode::Char('j')
                    {
                        app.update(request(&path, "focus_down", None, None));
                        continue;
                    }
                    if let Some((id, body)) = &mut app.draft {
                        // The terminal can encode Esc followed by a Normal command as Alt+key.
                        if app.draft_insert
                            && key.modifiers.contains(KeyModifiers::ALT)
                            && matches!(key.code, KeyCode::Char(':' | 'd' | 'h' | 'l' | 'i' | 'a'))
                        {
                            app.draft_insert = false;
                        }
                        let cursor = &mut app.draft_cursor;
                        let left = body[..*cursor]
                            .char_indices()
                            .next_back()
                            .map_or(0, |(i, _)| i);
                        let right =
                            *cursor + body[*cursor..].chars().next().map_or(0, char::len_utf8);
                        if app.draft_insert {
                            match key.code {
                                KeyCode::Esc => app.draft_insert = false,
                                KeyCode::Enter => {
                                    body.insert(*cursor, '\n');
                                    *cursor += 1;
                                }
                                KeyCode::Backspace => {
                                    body.drain(left..*cursor);
                                    *cursor = left;
                                }
                                KeyCode::Left => *cursor = left,
                                KeyCode::Right => *cursor = right,
                                KeyCode::Char(ch)
                                    if !key
                                        .modifiers
                                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                                {
                                    body.insert(*cursor, ch);
                                    *cursor += ch.len_utf8();
                                }
                                _ => {}
                            }
                        } else if let Some(command) = &mut app.draft_command {
                            match key.code {
                                KeyCode::Esc => app.draft_command = None,
                                KeyCode::Backspace => {
                                    command.pop();
                                }
                                KeyCode::Char(ch) => command.push(ch),
                                KeyCode::Enter => {
                                    let command = app.draft_command.take().unwrap_or_default();
                                    match command.as_str() {
                                        "wq" => {
                                            let result = send(
                                                &path,
                                                Request {
                                                    op: "submit_reply",
                                                    id: Some(id),
                                                    viewed: None,
                                                    body: Some(body),
                                                },
                                            );
                                            let saved = result.is_ok();
                                            app.update(result);
                                            if saved {
                                                app.draft = None;
                                                app.message_jump = None;
                                                app.scroll = u16::MAX;
                                            }
                                        }
                                        "q!" => app.draft = None,
                                        _ => {
                                            app.status = "Use :wq to save or :q! to discard".into()
                                        }
                                    }
                                }
                                _ => {}
                            }
                        } else {
                            let deleting = std::mem::take(&mut app.draft_delete);
                            match key.code {
                                KeyCode::Char('d') if deleting => {
                                    let start = body[..*cursor].rfind('\n').map_or(0, |i| i + 1);
                                    let end = body[*cursor..]
                                        .find('\n')
                                        .map_or(body.len(), |i| *cursor + i + 1);
                                    body.drain(start..end);
                                    *cursor = start;
                                }
                                KeyCode::Char('w') if deleting => {
                                    let tail = &body[*cursor..];
                                    let class = |ch: char| {
                                        if ch.is_whitespace() {
                                            0
                                        } else if ch.is_alphanumeric() || ch == '_' {
                                            1
                                        } else {
                                            2
                                        }
                                    };
                                    if let Some(first) = tail.chars().next().map(class) {
                                        let end = tail
                                            .char_indices()
                                            .find(|&(_, ch)| class(ch) != first)
                                            .map_or(tail.len(), |(i, _)| i);
                                        let end = if first == 0 {
                                            end
                                        } else {
                                            tail.len()
                                                - tail[end..].trim_start_matches([' ', '\t']).len()
                                        };
                                        body.drain(*cursor..*cursor + end);
                                    }
                                }
                                KeyCode::Char('d') => app.draft_delete = true,
                                KeyCode::Char(':') => app.draft_command = Some(String::new()),
                                KeyCode::Left | KeyCode::Char('h') => *cursor = left,
                                KeyCode::Right | KeyCode::Char('l') => *cursor = right,
                                KeyCode::Char('i') => app.draft_insert = true,
                                KeyCode::Char('a') => {
                                    *cursor = right;
                                    app.draft_insert = true;
                                }
                                _ => {}
                            }
                        }
                        continue;
                    }
                    if let Some(scroll) = &mut app.help {
                        match key.code {
                            KeyCode::Esc | KeyCode::Char('?') => app.help = None,
                            KeyCode::Down | KeyCode::Char('j') => {
                                *scroll = scroll.saturating_add(1)
                            }
                            KeyCode::Up | KeyCode::Char('k') => *scroll = scroll.saturating_sub(1),
                            KeyCode::Char('d') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                                *scroll = scroll.saturating_add(8);
                            }
                            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                                *scroll = scroll.saturating_sub(8);
                            }
                            _ => {}
                        }
                        continue;
                    }
                    if key.modifiers.contains(KeyModifiers::CONTROL) {
                        let height = if app.detail {
                            usize::from(app.detail_height)
                        } else {
                            app.list_height
                        };
                        let half = (height / 2).max(1) as isize;
                        match key.code {
                            KeyCode::Char('d' | 'u') => {
                                app.move_by(if key.code == KeyCode::Char('d') {
                                    half
                                } else {
                                    -half
                                });
                            }
                            KeyCode::Char('l') if app.vertical() => {
                                app.update(request(&path, "focus_right", None, None));
                            }
                            KeyCode::Char('l') => app.detail = true,
                            KeyCode::Char('j') if app.vertical() && !app.detail => {
                                app.detail = true
                            }
                            KeyCode::Char('j') => {
                                app.update(request(&path, "focus_down", None, None));
                            }
                            KeyCode::Char('h') if app.vertical() || !app.detail => {
                                app.update(request(&path, "focus_left", None, None));
                            }
                            KeyCode::Char(ch)
                                if (ch == 'k' && app.vertical())
                                    || (ch == 'h' && !app.vertical()) =>
                            {
                                app.detail = false;
                                app.wide = false;
                            }
                            _ => {}
                        }
                        app.prefix = None;
                        continue;
                    }
                    let prefix = app.prefix.take();
                    if let (Some(bracket @ ('[' | ']')), KeyCode::Char(kind)) = (prefix, key.code) {
                        if kind == 'r' {
                            let id = if bracket == ']' { "next" } else { "previous" };
                            app.update(request(&path, "step_section", Some(id), None));
                            continue;
                        }
                        if kind == 'c' && app.tab == 1 {
                            app.switch(0);
                        }
                        if matches!((app.tab, kind), (0, 'c') | (1, 't')) {
                            app.detail = false;
                            app.wide = false;
                            app.step(kind, bracket == ']');
                            continue;
                        }
                    }
                    match key.code {
                        KeyCode::Esc if app.detail => {
                            app.detail = false;
                            app.wide = false;
                            app.message_jump = None;
                            app.scroll = 0;
                        }
                        KeyCode::Char('?') => app.help = Some(0),
                        KeyCode::Tab => app.switch((app.tab + 1) % TABS.len()),
                        KeyCode::BackTab => app.switch((app.tab + TABS.len() - 1) % TABS.len()),
                        KeyCode::Char('h') if app.zoomed_thread() => {
                            app.message_jump = None;
                            app.horizontal = app.horizontal.saturating_sub(8);
                        }
                        KeyCode::Char('l') if app.zoomed_thread() => {
                            app.message_jump = None;
                            app.horizontal = app.horizontal.saturating_add(8);
                        }
                        KeyCode::Char('a')
                            if app.tab == 1
                                && app.selected().is_some_and(|row| {
                                    row.state.as_deref() == Some("Needs input")
                                }) =>
                        {
                            let id = app.selected().map(|row| row.id.as_str());
                            app.update(request(&path, "answer", id, None));
                        }
                        KeyCode::Left if app.detail => {
                            app.horizontal = app.horizontal.saturating_sub(8);
                        }
                        KeyCode::Right if app.detail => {
                            app.horizontal = app.horizontal.saturating_add(8);
                        }
                        KeyCode::Char('0') if app.detail => app.horizontal = 0,
                        KeyCode::Char('$') if app.detail => app.horizontal = usize::MAX,
                        KeyCode::Char('z' | ' ')
                            if app.tab == 0
                                && app.snapshot.scrollview
                                && app.selected().is_some_and(|row| row.id == "overview") =>
                        {
                            app.overview_files = !app.overview_files;
                        }
                        KeyCode::Char(' ')
                            if app.tab == 0
                                && app.snapshot.scrollview
                                && app
                                    .selected()
                                    .is_some_and(|row| row.id.starts_with("folder:")) =>
                        {
                            app.jump(&path);
                        }
                        KeyCode::Char('z') if app.tab == 0 => {
                            app.wide = !app.wide;
                            app.detail = true;
                        }
                        KeyCode::Char('C') if app.tab == 1 => {
                            if app.wide {
                                app.wide = false;
                                app.detail = false;
                            } else if let Some(row) =
                                app.selected().filter(|row| row.id.starts_with("thread:"))
                            {
                                app.update(request(&path, "read", Some(&row.id), None));
                                app.wide = true;
                                app.detail = true;
                                app.scroll = u16::MAX;
                            }
                        }
                        KeyCode::Down | KeyCode::Char('j') => app.move_and_preview(&path, 1),
                        KeyCode::Up | KeyCode::Char('k') => app.move_and_preview(&path, -1),
                        KeyCode::Char('o' | 's') if app.tab == 0 && prefix == Some('g') => {
                            let id = if key.code == KeyCode::Char('o') {
                                "overview"
                            } else {
                                app.snapshot.section_cursor.as_deref().unwrap_or("overview")
                            };
                            if let Some(index) = app.rows(0).iter().position(|row| row.id == id) {
                                app.detail = false;
                                app.wide = false;
                                app.select(index);
                            }
                        }
                        KeyCode::Char('g') if prefix == Some('g') => {
                            if app.detail {
                                app.message_jump = None;
                                app.scroll = 0;
                            } else if let Some(&index) = app.navigable_rows().first() {
                                app.select(index);
                            }
                        }
                        KeyCode::Char('G') => {
                            if app.detail {
                                app.message_jump = None;
                                app.scroll = u16::MAX;
                            } else {
                                if let Some(&index) = app.navigable_rows().last() {
                                    app.select(index);
                                }
                            }
                        }
                        KeyCode::Char(ch @ ('g' | '[' | ']')) => app.prefix = Some(ch),
                        KeyCode::Enter => {
                            app.jump(&path);
                        }
                        KeyCode::Char('n') if app.tab == 0 && app.snapshot.scrollview => {
                            if let Some(row) =
                                app.selected().filter(|row| row.id.starts_with("file:"))
                            {
                                app.update(request(&path, "file_note", Some(&row.id), None));
                            }
                        }
                        KeyCode::Char('Z') => {
                            app.update(request(&path, "zoom", None, None));
                        }
                        KeyCode::Char('S') if app.tab == 1 => {
                            if let Some(row) = app.selected().filter(|row| row.state.is_some()) {
                                app.update(request(&path, "cycle_thread", Some(&row.id), None));
                            }
                        }
                        KeyCode::Char(' ')
                            if app.tab == 0
                                && app.selected().is_some_and(|row| row.fold_key.is_some()) =>
                        {
                            app.toggle_fold()
                        }
                        KeyCode::Char('=') if app.tab == 0 => {
                            app.follow_diffview();
                        }
                        KeyCode::Char(' ') if app.tab == 1 => {
                            if let Some(row) = app
                                .selected()
                                .filter(|row| row.state.as_deref() == Some("Unread"))
                            {
                                app.update(request(&path, "read", Some(&row.id), None));
                            }
                        }
                        KeyCode::Char(' ') => app.detail = true,
                        KeyCode::Char('r') if app.tab == 0 => {
                            app.update(request(&path, "generate", None, None));
                        }
                        KeyCode::Char('r') if app.tab == 1 => app.start_reply(),
                        KeyCode::Char('m') if app.tab == 1 && prefix == Some('g') => {
                            if let Some(row) = app.selected().filter(|row| row.replyable) {
                                app.update(request(&path, "thread_actions", Some(&row.id), None));
                            }
                        }
                        KeyCode::Char('u') if app.tab == 0 && prefix == Some('g') => {
                            app.update(request(&path, "refine", None, None));
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        if refreshed.elapsed() >= REFRESH {
            if !path.exists() {
                return Ok(());
            }
            match request(&path, "snapshot", None, None) {
                Ok(snapshot) if snapshot != app.snapshot => {
                    app.update(Ok(snapshot));
                    redraw = true;
                }
                Err(error) => {
                    let status = format!("{error:#}");
                    if status != app.status {
                        app.status = status;
                        redraw = true;
                    }
                }
                _ => {}
            }
            refreshed = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_rail_weights_width_and_labels_only_partial_sections() {
        let sections = [
            SectionProgress {
                done: 4,
                total: 9,
                weight: 2,
            },
            SectionProgress {
                done: 0,
                total: 6,
                weight: 0,
            },
            SectionProgress {
                done: 9,
                total: 9,
                weight: 6,
            },
        ];
        let plain = Style::default();
        let accent = plain.fg(Color::Yellow);
        let text = |line: &Line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
        };
        let lines = section_rail(&sections, Some(0), 23, plain, plain, accent);
        assert_eq!(text(&lines[0]), "[██░░░][░░░][█████████]");
        assert_eq!(text(&lines[1]).trim_end(), "  4/9");
        assert_eq!(lines[0].spans[0].style, accent);

        let narrow = section_rail(&sections, Some(2), 6, plain, plain, accent);
        assert_eq!(narrow.len(), 1);
        assert_eq!(text(&narrow[0]), "…[███]");
        assert_eq!(narrow[0].spans[1].style, accent);
    }

    #[test]
    fn guide_follows_code_cursor_updates() {
        let snapshot = |cursor: &str| {
            let guide = ["overview", "hunk:first", "hunk:second"].map(
                |id| serde_json::json!({"id": id, "label": id, "detail": [], "jumpable": true}),
            );
            serde_json::from_value(serde_json::json!({
                "label": "Fixture", "guide": guide, "thread_tree": [], "guide_cursor": cursor,
            }))
            .unwrap()
        };
        // SETUP: Start on the first hunk, then browse away from it.
        let mut app = App::default();
        app.update(Ok(snapshot("hunk:first")));
        app.select(0);
        // TEST: Receive a new code cursor position.
        app.update(Ok(snapshot("hunk:second")));
        // VERIFY: Guide selects the new hunk.
        assert_eq!(app.selected().unwrap().id, "hunk:second");
    }

    #[test]
    fn thread_navigation_skips_folder_and_file_headings() {
        let rows = [
            ("thread-tree:src/", None),
            ("thread-tree:a.rs", None),
            ("thread:1", Some("Unread")),
            ("thread-tree:b.rs", None),
            ("thread:2", Some("Done")),
            ("thread:3", Some("Unread")),
        ]
        .map(|(id, state)| serde_json::json!({"id": id, "label": id, "detail": [], "jumpable": false, "state": state}));
        let snapshot = serde_json::from_value(serde_json::json!({
            "label": "Fixture", "guide": [], "thread_tree": rows,
        }))
        .unwrap();
        let mut app = App {
            tab: 1,
            ..App::default()
        };
        app.update(Ok(snapshot));
        assert_eq!(app.selected().unwrap().id, "thread:1");
        app.move_by(1);
        assert_eq!(app.selected().unwrap().id, "thread:2");
        app.move_by(-1);
        assert_eq!(app.selected().unwrap().id, "thread:1");
        app.step('t', false);
        assert_eq!(app.selected().unwrap().id, "thread:3");
        app.step('t', true);
        assert_eq!(app.selected().unwrap().id, "thread:1");
        assert_eq!(app.selected().unwrap().state.as_deref(), Some("Unread"));
    }
}

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let path = args.next().context("Usage: review-tui <Diffview socket>")?;
    let mut terminal = ratatui::try_init()?;
    let result = execute!(
        terminal.backend_mut(),
        EnableMouseCapture,
        event::EnableBracketedPaste
    )
    .map_err(Into::into)
    .and_then(|()| run(&mut terminal, path.into()));
    let _ = execute!(
        terminal.backend_mut(),
        DisableMouseCapture,
        event::DisableBracketedPaste
    );
    ratatui::restore();
    result
}
