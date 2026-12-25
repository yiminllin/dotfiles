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
    widgets::{block::Padding, Block, Clear, List, ListItem, ListState, Paragraph, Wrap},
    DefaultTerminal, Frame,
};
use serde::{Deserialize, Serialize};

use unicode_width::UnicodeWidthStr;

mod help;
#[path = "../../paper/icons.rs"]
mod icons;
mod notes;

use icons::icon;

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
    percent: Option<usize>,
    position: Option<[usize; 2]>,
    #[serde(default)]
    thread_counts: ThreadCounts,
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
}

#[derive(Deserialize, PartialEq)]
struct DockRoute {
    serial: u64,
    mode: Option<String>,
    id: Option<String>,
}

#[derive(Default, Deserialize, PartialEq)]
struct ThreadCounts {
    open: usize,
    unread: usize,
    done: usize,
}

#[derive(Deserialize, PartialEq)]
struct SectionProgress {
    done: usize,
    total: usize,
    weight: usize,
    active: bool,
}

fn section_rail(
    sections: &[SectionProgress],
    percent: usize,
    width: usize,
    viewed: Style,
    muted: Style,
    accent: Style,
) -> (Line<'static>, Option<(usize, usize)>) {
    let mut line = Line::default();
    let mut active_span = None;
    let cells = width.min(32);
    if cells >= 4 {
        let overall = [SectionProgress {
            done: percent,
            total: 100,
            weight: 1,
            active: false,
        }];
        let mut trailing = false;
        let sections = if sections.len() * 2 > cells + 1 && cells >= 8 {
            let count = (cells - 1) / 2;
            let anchor = sections.iter().position(|s| s.active).unwrap_or_default();
            let start = anchor.saturating_sub(count / 2).min(sections.len() - count);
            if start > 0 {
                line.push_span(Span::styled(icon("navigation", "ellipsis"), muted));
            }
            trailing = start + count < sections.len();
            &sections[start..start + count]
        } else if sections.is_empty() || sections.len() * 2 > cells + 1 {
            &overall[..]
        } else {
            sections
        };
        let extra = cells + 1 - sections.len() * 2 - line.width() - usize::from(trailing);
        let total: usize = sections.iter().map(|s| s.weight.max(1)).sum();
        let (mut weight, mut assigned) = (0, 0);
        for (i, section) in sections.iter().enumerate() {
            if i > 0 {
                line.push_span(" ");
            }
            weight += section.weight.max(1);
            let share = extra * weight / total;
            let size = 1 + share - assigned;
            if section.active {
                active_span = Some((line.width(), size));
            }
            assigned = share;
            let filled = (size * section.done / section.total.max(1))
                .clamp(usize::from(section.done > 0), size);
            line.push_span(Span::styled(
                "━".repeat(filled),
                if section.active { accent } else { viewed },
            ));
            line.push_span(Span::styled(
                "─".repeat(size - filled),
                if section.active { accent } else { muted },
            ));
        }
        if trailing {
            line.push_span(Span::styled(icon("navigation", "ellipsis"), muted));
        }
    }
    (line.centered(), active_span)
}

#[derive(Deserialize, PartialEq)]
struct Row {
    id: String,
    label: String,
    section_pos: Option<usize>,
    path: Option<String>,
    preview: Option<String>,
    state: Option<String>,
    distance: Option<usize>,
    end_line: Option<usize>,
    line: Option<usize>,
    side: Option<String>,
    detail: Vec<String>,
    #[serde(default)]
    message_count: usize,
    #[serde(default)]
    unread: usize,
    indent: Option<usize>,
    viewed: Option<bool>,
    jumpable: bool,
    #[serde(default)]
    scroll_jump: bool,
    parent: Option<String>,
    fold_key: Option<String>,
    #[serde(default)]
    replyable: bool,
    #[serde(default)]
    current: bool,
}

impl Row {
    fn done(&self) -> bool {
        self.viewed == Some(true) || self.state.as_deref() == Some("Done")
    }

    fn is_group(&self) -> bool {
        self.id.starts_with("thread-tree:")
            || self.id.starts_with("section:")
            || self.id.starts_with("file-group:")
    }

    fn section_title(&self) -> &str {
        self.label
            .split_once(". ")
            .map_or(&self.label, |(_, title)| title)
    }

    fn location(&self) -> String {
        let Some(start) = self.line else {
            return "file".into();
        };
        let side = if self.side.as_deref() == Some("LEFT") {
            icon("review", "before")
        } else {
            icon("review", "after")
        };
        match self.end_line {
            Some(end) if start != end => format!("{side}L{start}–{end}"),
            _ => format!("{side}L{start}"),
        }
    }
}

fn summary_lines(text: &str, first: usize, second: usize) -> (String, String) {
    fn split(text: &str, width: usize) -> (&str, &str) {
        let span = Span::raw(text);
        let mut end = 0;
        let mut space = 0;
        let mut used = 0;
        for g in span.styled_graphemes(Style::default()) {
            used += g.symbol.width();
            if used > width {
                let at = if space > 0 && g.symbol != " " {
                    space
                } else {
                    end
                };
                return (text[..at].trim_end(), text[at..].trim_start());
            }
            if g.symbol == " " {
                space = end;
            }
            end += g.symbol.len();
        }
        (text, "")
    }
    let (title, rest) = split(text, first);
    let continuation = if rest.width() > second {
        format!(
            "{}{}",
            split(rest, second.saturating_sub(1)).0,
            icon("navigation", "ellipsis")
        )
    } else {
        rest.to_owned()
    };
    (title.to_owned(), continuation)
}

#[derive(Serialize)]
struct Request<'a> {
    op: &'a str,
    id: Option<&'a str>,
    viewed: Option<bool>,
}

#[derive(Deserialize)]
struct Reply<T> {
    result: Option<T>,
    error: Option<String>,
}

fn request(path: &Path, op: &str, id: Option<&str>, viewed: Option<bool>) -> Result<Snapshot> {
    send(path, Request { op, id, viewed })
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

#[derive(Default, PartialEq)]
enum Filter {
    #[default]
    Open,
    Unread,
    Done,
    All,
}

#[derive(Default)]
struct App {
    snapshot: Snapshot,
    dock_serial: u64,
    filter: Filter,
    retained_thread: Option<String>,
    query: String,
    search_before: Option<String>,
    tab: usize,
    lists: [ListState; 2],
    folds: HashMap<String, bool>,
    scroll: u16,
    horizontal: usize,
    status: String,
    list_area: Rect,
    theme: Theme,
    detail: bool,
    wide: bool,
    file_tree: bool,
    guide_viewed: Option<bool>,
    other_query: String,
    help: Option<u16>,
    prefix: Option<char>,
    index_offsets: Vec<usize>,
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
        if row.id.starts_with("section:") {
            return revealed.contains(&row.id.as_str())
                || (self
                    .selected()
                    .is_some_and(|selected| selected.id == row.id)
                    && self.fold_override(row) != Some(false));
        }
        self.fold_override(row).unwrap_or(true) || revealed.contains(&row.id.as_str())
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

    fn indexed(&self) -> bool {
        self.tab == 1 || self.snapshot.scrollview
    }

    fn visible_rows(&self) -> Vec<usize> {
        let rows = self.rows(self.tab);
        if self.indexed() {
            return self.index_rows();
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

    fn follow_diffview(&mut self) {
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
        if self.snapshot.scrollview != snapshot.scrollview {
            self.detail = false;
            self.wide = false;
        }
        let moved = self.snapshot.guide_cursor != snapshot.guide_cursor
            || self.snapshot.scrollview != snapshot.scrollview
            || (self.snapshot.dock_focused && !snapshot.dock_focused);
        let follow_code = !snapshot.dock_focused || !self.snapshot.dock_focused;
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
            if index != self.lists[tab].selected() {
                self.lists[tab].select(index);
            }
        }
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
                    if let Some(index) =
                        id.and_then(|id| self.rows(self.tab).iter().position(|row| row.id == id))
                    {
                        self.select(index);
                    }
                    self.sync_index(false);
                    return;
                }
            }
        }
        self.sync_index(follow_code);
        if !self.indexed() && moved && follow_code {
            self.follow_diffview();
        }
    }

    fn clicked_row(&self, y: usize) -> Option<usize> {
        let offset = self.lists[self.tab].offset();
        if !self.indexed() {
            return Some(offset + y);
        }
        let line = self.index_offsets.get(offset)? + y;
        let row = self.index_offsets.partition_point(|&start| start <= line) - 1;
        (self.index_offsets.get(row + 1)? - self.index_offsets[offset]
            <= usize::from(self.list_area.height))
        .then_some(row)
    }

    fn half_page(&self, down: bool) -> isize {
        let height = if self.detail {
            self.detail_height
        } else {
            self.list_area.height
        };
        let half = usize::from((height / 2).max(1));
        let sign = if down { 1 } else { -1 };
        if !self.indexed() || self.detail {
            return sign * half as isize;
        }
        let visible = self.visible_rows();
        let Some(current) = visible
            .iter()
            .position(|&i| Some(i) == self.lists[self.tab].selected())
        else {
            return 0;
        };
        let start = self.index_offsets[current];
        let mut steps = 0;
        for (pos, &i) in visible.iter().enumerate() {
            let ahead = if down { pos > current } else { pos < current };
            if ahead
                && self.index_offsets[pos].abs_diff(start) <= half
                && (self.tab == 0 || self.rows(1)[i].id.starts_with("thread:"))
            {
                steps += 1;
            }
        }
        sign * steps.max(1)
    }

    fn index_rows(&self) -> Vec<usize> {
        let mut rows = Vec::new();
        let mut heading = None;
        let mut group_matches = false;
        let query = self.query.to_lowercase();
        let source = self.rows(self.tab);
        let files = self.tab == 0
            && (self.file_tree
                || !source
                    .iter()
                    .any(|r| r.id.starts_with("hunk:") && r.distance.is_some()));
        for (i, row) in source.iter().enumerate() {
            let id = row.id.as_str();
            if !files && row.is_group() {
                heading = Some(i);
                group_matches = !query.is_empty() && row.label.to_lowercase().contains(&query);
                continue;
            }
            let matches = if self.tab == 0 {
                if id == "overview" || (files && id.starts_with("folder:")) {
                    if self.guide_viewed.is_none() && query.is_empty() {
                        rows.push(i);
                    }
                    continue;
                }
                (if files {
                    id.starts_with("file:")
                } else {
                    id.starts_with("hunk:") && row.distance.is_some()
                }) && (self.guide_viewed.is_none() || row.viewed == self.guide_viewed)
            } else {
                match self.filter {
                    Filter::Open => row.state.as_deref() != Some("Done"),
                    Filter::All => true,
                    Filter::Done => row.state.as_deref() == Some("Done"),
                    Filter::Unread => row.unread > 0 || row.state.as_deref() == Some("Unread"),
                }
            };
            if !matches && self.retained_thread.as_ref() != Some(&row.id) {
                continue;
            }
            if !group_matches
                && !query.is_empty()
                && !std::iter::once(&row.label)
                    .chain(&row.path)
                    .chain(&row.preview)
                    .chain(&row.detail)
                    .any(|text| text.to_lowercase().contains(&query))
            {
                continue;
            }
            if let Some(header) = heading.take() {
                rows.push(header);
            }
            rows.push(i);
        }
        rows
    }

    fn sync_index(&mut self, follow_code: bool) {
        if !self.indexed() {
            return;
        }
        if follow_code {
            self.retained_thread = None;
        }
        let rows = self.navigable_rows();
        let selected = self.lists[self.tab].selected().filter(|i| rows.contains(i));
        if follow_code || selected.is_none() {
            let nearest = rows
                .iter()
                .copied()
                .filter_map(|i| {
                    self.rows(self.tab)[i]
                        .distance
                        .map(|distance| (distance, i))
                })
                .min()
                .map(|(_, i)| i);
            self.lists[self.tab].select(nearest.or(selected).or_else(|| rows.first().copied()));
        }
    }

    fn cycle_filter(&mut self) {
        self.retained_thread = None;
        if self.tab == 0 {
            self.guide_viewed = match self.guide_viewed {
                None => Some(false),
                Some(false) => Some(true),
                Some(true) => None,
            };
        } else {
            self.filter = match self.filter {
                Filter::Open => Filter::Unread,
                Filter::Unread => Filter::Done,
                Filter::Done => Filter::All,
                Filter::All => Filter::Open,
            };
        }
        self.sync_index(false);
    }

    fn vertical(&self) -> bool {
        !self.snapshot.dock_wide
    }

    fn jump(&mut self, path: &Path) {
        let Some(row) = self.selected() else { return };
        if row.id == "overview" && self.snapshot.scrollview {
            self.detail = true;
            return;
        }
        let result = if row.id == "overview" {
            request(path, "continuous", None, None)
        } else if row.jumpable {
            request(path, "jump", Some(&row.id), None)
        } else {
            return;
        };
        self.update(result);
    }

    fn select(&mut self, index: usize) {
        if index < self.rows(self.tab).len() {
            if self.lists[self.tab].selected() != Some(index) {
                self.retained_thread = None;
            }
            self.lists[self.tab].select(Some(index));
            self.scroll = 0;
            self.horizontal = 0;
        }
    }

    fn move_by(&mut self, delta: isize) {
        if self.detail {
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
        if self.lists[self.tab].selected() != before {
            self.preview(path);
        }
    }

    fn preview(&self, path: &Path) {
        let _: Result<bool> = send(
            path,
            Request {
                op: "preview",
                id: self.selected().map(|row| row.id.as_str()),
                viewed: None,
            },
        );
    }

    fn switch(&mut self, tab: usize) {
        if self.tab != tab {
            std::mem::swap(&mut self.query, &mut self.other_query);
        }
        self.tab = tab;
        self.detail = false;
        self.wide = false;
        self.scroll = 0;
        self.horizontal = 0;
        if !self.indexed() {
            self.follow_diffview();
        }
        self.sync_index(true);
    }

    fn toggle_fold(&mut self, index: usize) {
        let row = &self.rows(0)[index];
        if let Some(key) = &row.fold_key {
            self.folds
                .insert(key.clone(), !self.is_open(row, &self.revealed()));
        }
    }

    fn step(&mut self, kind: char, forward: bool) {
        if self.tab == 1 {
            self.retained_thread = None;
            self.filter = match kind {
                'T' => Filter::All,
                'u' => Filter::Unread,
                _ => Filter::Open,
            };
        }
        let indexes = if self.tab == 1 {
            self.navigable_rows()
        } else {
            let mut rows = if self.snapshot.scrollview {
                self.visible_rows()
            } else {
                (0..self.rows(0).len()).collect()
            };
            rows.retain(|&i| self.rows(0)[i].id.starts_with("hunk:"));
            rows
        };
        let current = self.lists[self.tab].selected();
        let next = if forward {
            indexes
                .iter()
                .find(|&&i| Some(i) > current)
                .or(indexes.first())
        } else {
            indexes
                .iter()
                .rev()
                .find(|&&i| Some(i) < current)
                .or(indexes.last())
        };
        if let Some(&index) = next {
            self.select(index);
        } else if self.tab == 1 {
            self.lists[1].select(None);
        }
    }

    fn color(&self, role: &str) -> Color {
        self.theme
            .get(role)
            .and_then(|hex| hex.parse().ok())
            .unwrap_or(Color::Reset)
    }

    fn draw(&mut self, frame: &mut Frame) {
        let focused = self.snapshot.dock_focused;
        let base = Style::new()
            .fg(self.color("text"))
            .bg(self.color("background"));
        let accent = Style::new().fg(self.color("accent"));
        let selected = if self.color("selection") == Color::Reset {
            Style::default().add_modifier(Modifier::REVERSED)
        } else {
            Style::default().bg(self.color("selection"))
        };
        let surface = self.color("panel");
        let highlight = self.color("heading");
        let muted = Style::new().fg(self.color("severity_info"));
        let dim = Style::new().add_modifier(Modifier::DIM);
        let bold = Style::new().add_modifier(Modifier::BOLD);
        let amber = Style::new().fg(self.color("severity_low"));
        let green = Style::new().fg(self.color("viewed"));
        let blue = Style::new().fg(highlight);
        let heading = Style::new().fg(highlight).add_modifier(Modifier::BOLD);
        frame.render_widget(Clear, frame.area());
        frame.render_widget(Block::default().style(base), frame.area());
        let counts = &self.snapshot.thread_counts;
        let mut summary = Line::raw(" ");
        let mut guide_filter = Line::default();
        let mut progress = Vec::new();
        if self.tab == 0 {
            if let Some(percent) = self.snapshot.percent {
                let (rail, active_span) = section_rail(
                    &self.snapshot.section_rail,
                    percent,
                    usize::from(frame.area().width.saturating_sub(2)),
                    green.patch(dim),
                    dim,
                    amber,
                );
                if let Some([pos, total]) = self.snapshot.position {
                    let (start, size) = active_span
                        .filter(|_| !self.snapshot.scrollview)
                        .unwrap_or((0, rail.width()));
                    let length = total.saturating_sub(1).max(1);
                    let dot = start
                        + (pos.saturating_sub(1).min(length) * size.saturating_sub(1) + length / 2)
                            / length;
                    let track = Style::new().fg(self.color("border"));
                    progress.push(
                        Line::from(vec![
                            Span::styled("─".repeat(dot), track),
                            Span::styled(icon("progress", "current"), blue),
                            Span::styled("─".repeat(rail.width().saturating_sub(dot + 1)), track),
                        ])
                        .centered(),
                    );
                }
                summary = rail;
            }
        } else {
            for (icon, count, tone) in [
                (icon("progress", "unread"), counts.unread, accent),
                (icon("links", "conversation"), counts.open, blue),
                (icon("progress", "done"), counts.done, green.patch(dim)),
            ] {
                if count > 0 {
                    summary.push_span(Span::styled(format!("{icon} {count}   "), tone));
                }
            }
        }
        if self.indexed() {
            let mut filter = if self.tab == 0 {
                match self.guide_viewed {
                    None => "",
                    Some(true) => "Viewed",
                    Some(false) => "Unviewed",
                }
            } else {
                match self.filter {
                    Filter::Open => "",
                    Filter::All => "All",
                    Filter::Done => "Done",
                    Filter::Unread => "Unread",
                }
            }
            .to_owned();
            if !self.query.is_empty() && self.search_before.is_none() {
                if !filter.is_empty() {
                    filter.push_str("  ");
                }
                filter.push('/');
                filter.push_str(&self.query);
            }
            if !filter.is_empty() {
                let label = Span::styled(format!("  {filter}"), blue);
                if self.tab == 0 {
                    guide_filter.push_span(label);
                } else {
                    if summary.width() + label.width() > usize::from(frame.area().width) {
                        summary = Line::raw(" ");
                    }
                    summary.push_span(label);
                }
            }
        }
        let paired = !progress.is_empty();
        progress.push(summary);
        let [header, progress_area, body, footer] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(progress.len() as u16),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .areas(frame.area());
        let sizes = [Constraint::Percentage(32), Constraint::Percentage(68)];
        let side_by_side = !self.indexed() && !self.vertical() && body.width >= 56 && !self.wide;
        let [list, detail] = if self.indexed() && !self.detail {
            [body, Rect::default()]
        } else if self.wide || self.indexed() {
            [Rect::default(), body]
        } else if side_by_side {
            Layout::horizontal(sizes).areas(body)
        } else {
            let rows = self.rows(0).len();
            let height = (usize::from(body.height) * 32 / 100).min(rows + 2);
            Layout::vertical([Constraint::Length(height as u16), Constraint::Min(0)]).areas(body)
        };
        let mut bar = TABS
            .iter()
            .enumerate()
            .flat_map(|(i, &label)| {
                [
                    Span::styled(
                        label,
                        if i == self.tab {
                            selected.patch(bold)
                        } else {
                            dim
                        },
                    ),
                    Span::raw(" "),
                ]
            })
            .collect::<Vec<_>>();
        if counts.unread > 0 && self.tab == 0 {
            bar.push(Span::styled(
                format!("{} {}", icon("progress", "unread"), counts.unread),
                accent,
            ));
        }
        if let Some(status) = self.snapshot.guide_status.as_deref().filter(|s| {
            matches!(*s, "queued" | "running" | "failed") || (self.tab == 0 && *s != "idle")
        }) {
            let (glyph, label, style) = match status {
                "queued" => (icon("activity", "queued"), "Queued", accent),
                "running" => (icon("activity", "running"), "Updating", accent),
                "failed" => (
                    icon("status", "failed"),
                    "Failed",
                    Style::new().fg(self.color("error")),
                ),
                "cancelled" => (icon("status", "cancelled"), "Cancelled", muted),
                "completed" => (
                    icon("progress", "done"),
                    "Updated",
                    Style::new().fg(self.color("viewed")),
                ),
                "missing" => (icon("status", "no_guide"), "No guide", muted),
                _ => ("", "", muted),
            };
            if !label.is_empty() {
                bar.push(Span::styled(format!(" {glyph} {label} "), style));
            }
        }
        frame.render_widget(Paragraph::new(progress).style(base), progress_area);
        if self.snapshot.scope.as_deref() == Some("Phoenix") {
            bar.push(Span::styled(" Phoenix ", accent));
        }
        if frame.area().width > 95 {
            bar.push(Span::styled(format!(" {}", self.snapshot.label), muted));
        }
        frame.render_widget(Paragraph::new(Line::from(bar)).style(base), header);
        let block = Block::default().style(base).padding(Padding::new(
            1,
            1,
            u16::from(self.tab == 0 && !paired),
            0,
        ));
        self.list_area = block.inner(list);
        let visible = self.visible_rows();
        let rows = if self.tab == 0 {
            &self.snapshot.guide
        } else {
            &self.snapshot.thread_tree
        };
        let cursor = self.lists[self.tab].selected();
        let index = visible.iter().position(|&i| Some(i) == cursor);
        let group = index.and_then(|pos| {
            visible[..=pos]
                .iter()
                .copied()
                .rfind(|&i| rows[i].is_group())
        });
        let title_style = |i: usize| {
            let row = &rows[i];
            if Some(i) == cursor || Some(i) == group {
                bold
            } else if row.done() {
                dim
            } else {
                muted
            }
        };
        let check = |i| {
            if Some(i) == cursor {
                green
            } else {
                green.patch(dim)
            }
        };
        let (items, offset) = if self.indexed() {
            let width = usize::from(self.list_area.width);
            let locations: Vec<_> = visible.iter().map(|&i| rows[i].location()).collect();
            let column = locations
                .iter()
                .map(|s| s.width())
                .max()
                .unwrap_or_default();
            let rows: Vec<_> = visible
                .iter()
                .zip(locations)
                .map(|(&i, location)| {
                    let row = &rows[i];
                    let style = title_style(i);
                    let metadata = if Some(i) == cursor { muted } else { dim };
                    if row.id.starts_with("section:") {
                        let number = row.section_pos.unwrap_or_default();
                        let progress = self.snapshot.section_rail.get(number.saturating_sub(1));
                        let count = progress
                            .map(|s| format!("{}/{}", s.done, s.total))
                            .unwrap_or_default();
                        let (title, rest) = summary_lines(
                            row.section_title(),
                            width.saturating_sub(6 + count.width()),
                            width.saturating_sub(4),
                        );
                        let mut line = Line::from(vec![
                            Span::styled(
                                format!("{number:02}  "),
                                if Some(i) == group { amber } else { dim },
                            ),
                            Span::styled(title, style),
                        ]);
                        line.push_span(
                            " ".repeat(width.saturating_sub(line.width() + count.width())),
                        );
                        line.push_span(Span::styled(count, metadata));
                        let mut lines = vec![Line::default(), line];
                        if !rest.is_empty() {
                            lines.push(Line::styled(format!("    {rest}"), style));
                        }
                        return ListItem::new(lines);
                    }
                    if row.id == "overview" || row.id.starts_with("folder:") {
                        let label = format!(
                            "{}{}",
                            " ".repeat(row.indent.unwrap_or_default()),
                            row.label
                        );
                        return ListItem::new(Line::styled(label, style));
                    }
                    if row.id.starts_with("thread-tree:") || row.id.starts_with("file-group:") {
                        let (dir, name) = row.label.rsplit_once('/').unwrap_or(("", &row.label));
                        let mut file = Line::styled(name, style);
                        let path = Span::styled(dir, dim);
                        if file.width() + path.width() + 3 <= width {
                            file.push_span(" ".repeat(width - file.width() - path.width() - 1));
                            file.push_span(path);
                        }
                        return ListItem::new(vec![Line::default(), file]);
                    }
                    let (icon, tone) = match row.state.as_deref() {
                        Some("Needs input") => (icon("status", "needs_input"), amber.patch(bold)),
                        Some("Replying") => (icon("activity", "running"), blue),
                        Some("Queued") => (icon("activity", "queued"), amber),
                        Some("Unread") => (icon("progress", "unread"), accent),
                        _ if row.unread > 0 => (icon("progress", "unread"), accent),
                        _ if row.done() => (icon("progress", "done"), check(i)),
                        _ if row.current => (icon("progress", "current"), blue),
                        _ => (" ", dim),
                    };
                    let preview = if self.tab == 1 {
                        notes::preview(row.preview.as_deref().unwrap_or_default())
                    } else {
                        row.label.clone()
                    };
                    let mut line = Line::default();
                    let file = row.id.starts_with("file:");
                    if file {
                        line.push_span(" ".repeat(row.indent.unwrap_or_default()));
                    } else if self.tab == 0 && width >= column + 16 {
                        line.push_span("    ");
                    }
                    line.push_span(Span::styled(format!("{icon} "), tone));
                    if !file {
                        line.push_span(Span::styled(format!("{location:column$}  "), metadata));
                    }
                    let indent = line.width();
                    let available = width.saturating_sub(indent);
                    let count = format!(
                        "  {} {}",
                        crate::icon("links", "conversation"),
                        row.message_count
                    );
                    let count = if row.message_count > 1 && available >= count.width() + 3 {
                        count
                    } else {
                        String::new()
                    };
                    let (first, second) =
                        summary_lines(&preview, available - count.width(), available);
                    line.push_span(Span::styled(first, style));
                    if !count.is_empty() {
                        line.push_span(
                            " ".repeat(width.saturating_sub(line.width() + count.width())),
                        );
                        line.push_span(Span::styled(count, metadata));
                    }
                    let mut lines = vec![line];
                    if !second.is_empty() {
                        lines.push(Line::from(vec![
                            Span::raw(" ".repeat(indent)),
                            Span::styled(second, style),
                        ]));
                    }
                    ListItem::new(lines)
                })
                .collect();
            let mut offsets = vec![0];
            for row in &rows {
                offsets.push(offsets.last().unwrap() + row.height());
            }
            let page = usize::from(self.list_area.height);
            let top = offsets[index.unwrap_or_default()]
                .saturating_sub(page / 2)
                .min(offsets[rows.len()].saturating_sub(page));
            let offset = offsets.partition_point(|&start| start < top);
            self.index_offsets = offsets;
            (rows, offset)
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
                    let here = current.is_some_and(|location| location.id == row.id);
                    let section = row.id.starts_with("section:");
                    let active = section && self.snapshot.section_cursor.as_ref() == Some(&row.id);
                    let icon = if active {
                        Span::styled(format!("{} ", icon("progress", "current")), amber)
                    } else if row.viewed == Some(true) {
                        Span::styled(format!("{} ", icon("progress", "viewed")), check(index))
                    } else if here {
                        Span::styled(format!("{} ", icon("progress", "current")), blue)
                    } else if section || row.viewed.is_some() && row.fold_key.is_none() {
                        Span::styled(format!("{} ", icon("progress", "unviewed")), dim)
                    } else if row.fold_key.is_some() {
                        Span::styled(
                            if self.is_open(row, &revealed) {
                                icon("navigation", "expanded")
                            } else {
                                icon("navigation", "folded")
                            }
                            .to_owned()
                                + " ",
                            muted,
                        )
                    } else {
                        Span::raw("  ")
                    };
                    let mut line = Line::from(vec![
                        Span::raw("  ".repeat(row.indent.unwrap_or_default())),
                        icon,
                    ]);
                    let mut label = row.label.as_str();
                    if section {
                        if let Some((number, title)) = label.split_once(". ") {
                            line.push_span(Span::styled(
                                format!("{number:0>2}  "),
                                if active { amber } else { dim },
                            ));
                            label = title;
                        }
                    }
                    line.push_span(Span::styled(label, title_style(index)));
                    ListItem::new(line)
                })
                .collect();
            (labels, self.lists[0].offset())
        };
        let stripe = match self.color("background") {
            Color::Rgb(r, g, b) => Color::Rgb(
                r.saturating_sub(8),
                g.saturating_sub(8),
                b.saturating_sub(8),
            ),
            color => color,
        };
        let group_background = self.color("group_background");
        let current_background = self.color("current_background");
        let is_current = |row: &Row| {
            if row.id.starts_with("section:") {
                self.snapshot.section_cursor.as_ref() == Some(&row.id)
            } else {
                row.current && (row.is_group() || row.id.starts_with("file:"))
            }
        };
        let items = items
            .into_iter()
            .zip(&visible)
            .enumerate()
            .map(|(i, (item, &row))| {
                if current_background != Color::Reset && is_current(&rows[row]) {
                    item.style(Style::new().bg(current_background))
                } else if rows[row].is_group() && group_background != Color::Reset {
                    item.style(Style::new().bg(group_background))
                } else if i % 2 == 1 {
                    item.style(Style::new().bg(stripe))
                } else {
                    item
                }
            });
        let list_selection = if current_background != Color::Reset
            && cursor.and_then(|row| rows.get(row)).is_some_and(is_current)
        {
            Style::new()
                .bg(current_background)
                .add_modifier(Modifier::UNDERLINED)
        } else {
            selected
        };
        let rows = List::new(items)
            .block(block)
            .highlight_style(list_selection);
        let mut viewport = ListState::default()
            .with_selected(index)
            .with_offset(offset);
        frame.render_stateful_widget(rows, list, &mut viewport);
        *self.lists[self.tab].offset_mut() = viewport.offset();
        if self.indexed() && visible.is_empty() {
            frame.render_widget(
                Paragraph::new(if self.tab == 1 {
                    "No matching threads"
                } else {
                    "No matching changes"
                })
                .style(muted),
                self.list_area,
            );
        }
        if self.tab == 0 && !detail.is_empty() {
            let context = self
                .selected()
                .map(|row| row.detail.join("\n"))
                .unwrap_or_default();
            let styles = notes::Styles {
                heading,
                accent,
                muted,
                code: Style::new()
                    .fg(self.color("code"))
                    .bg(self.color("code_background")),
            };
            let separator = if self.indexed() {
                ratatui::widgets::Borders::NONE
            } else if side_by_side {
                ratatui::widgets::Borders::LEFT
            } else {
                ratatui::widgets::Borders::TOP
            };
            let block = Block::default()
                .borders(separator)
                .border_style(if focused && self.detail {
                    blue
                } else {
                    Style::new().fg(self.color("border"))
                })
                .padding(Padding::new(1, 1, 1, 0));
            let inner = block.inner(detail);
            let (mut lines, horizontal_limit) = notes::render(
                &context,
                &styles,
                usize::from(inner.width),
                &mut self.horizontal,
            );
            if let Some((row, path)) = self
                .selected()
                .and_then(|row| Some((row, row.path.as_ref()?)))
            {
                let mut header = Vec::new();
                if let Some(section) = self
                    .guide_parents(row)
                    .find(|r| r.id.starts_with("section:") && r.section_title() != row.label)
                {
                    header.push(Line::styled(
                        format!(
                            "{:02}  {}",
                            section.section_pos.unwrap_or_default(),
                            section.section_title()
                        ),
                        heading,
                    ));
                    header.push(Line::default());
                }
                header.push(Line::styled(
                    row.label.clone(),
                    Style::default().add_modifier(Modifier::BOLD),
                ));
                let location = row.location();
                let width = usize::from(inner.width);
                let mut source = Line::styled(path.clone(), muted);
                if source.width() + 2 + location.width() > width {
                    header.push(source);
                    source = Line::default();
                }
                source
                    .push_span(" ".repeat(width.saturating_sub(source.width() + location.width())));
                source.push_span(Span::styled(location, accent));
                header.push(source);
                if !lines.is_empty() {
                    header.push(Line::default());
                    header.push(Line::styled(
                        "─".repeat(width),
                        Style::new().fg(self.color("border")),
                    ));
                    header.push(Line::default());
                }
                lines.splice(..0, header);
            }
            let detail_widget = Paragraph::new(lines).wrap(Wrap { trim: false });
            self.detail_height = inner.height;
            let total = detail_widget.line_count(inner.width);
            let height = usize::from(inner.height);
            let max_scroll = total.saturating_sub(height);
            self.scroll = self
                .scroll
                .min(u16::try_from(max_scroll).unwrap_or(u16::MAX));
            let mut block = block;
            if !side_by_side && (max_scroll > 0 || horizontal_limit > 0) {
                let mut pos = String::new();
                if max_scroll > 0 {
                    let first = usize::from(self.scroll);
                    pos = format!(" {}–{}/{total} ", first + 1, (first + height).min(total));
                }
                if horizontal_limit > 0 {
                    pos += &format!(
                        " {} {}/{} ",
                        icon("navigation", "horizontal"),
                        self.horizontal,
                        horizontal_limit
                    );
                }
                block = block.title(Line::styled(pos, muted).right_aligned());
            }
            frame.render_widget(detail_widget.block(block).scroll((self.scroll, 0)), detail);
        }
        let footer_line = if !self.status.is_empty() {
            Line::styled(self.status.as_str(), Style::new().fg(self.color("error")))
        } else if self.search_before.is_some() {
            Line::styled(
                format!("/{}{}", self.query, icon("navigation", "text_cursor")),
                accent,
            )
        } else {
            guide_filter
        };
        frame.render_widget(Paragraph::new(footer_line).style(base), footer);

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
            let block = Block::bordered()
                .border_set(ratatui::symbols::border::EMPTY)
                .style(base.bg(surface))
                .title(Line::styled(title, heading))
                .padding(Padding::horizontal(1));
            let inner = block.inner(popup);
            let [body, footer] =
                Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(inner);
            let content = Paragraph::new(help::shortcuts(
                self.tab == 0,
                self.snapshot.scrollview,
                vertical,
                accent,
                heading,
            ))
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
                Event::FocusGained | Event::FocusLost => {
                    app.update(request(&path, "snapshot", None, None));
                    refreshed = Instant::now();
                }
                Event::Mouse(mouse)
                    if app.help.is_none()
                        && mouse.kind == MouseEventKind::Down(MouseButton::Left)
                        && app
                            .list_area
                            .contains(Position::new(mouse.column, mouse.row)) =>
                {
                    let Some(row) = app.clicked_row(usize::from(mouse.row - app.list_area.y))
                    else {
                        continue;
                    };
                    if let Some(&index) = app.visible_rows().get(row) {
                        if app.tab == 1 && !app.rows(1)[index].id.starts_with("thread:") {
                            continue;
                        }
                        if !app.indexed() {
                            app.toggle_fold(index);
                        }
                        app.select(index);
                        app.preview(&path);
                        app.detail = false;
                        app.status.clear();
                    }
                }
                Event::Paste(text) if app.search_before.is_some() => {
                    app.query.push_str(text.trim());
                    app.sync_index(false);
                }
                Event::Key(key) if key.kind != KeyEventKind::Release => {
                    app.status.clear();
                    if app.search_before.is_some() {
                        match key.code {
                            KeyCode::Esc => app.query = app.search_before.take().unwrap(),
                            KeyCode::Enter => app.search_before = None,
                            KeyCode::Backspace => {
                                app.query.pop();
                            }
                            KeyCode::Char(ch) => app.query.push(ch),
                            _ => {}
                        }
                        app.sync_index(false);
                        if app.search_before.is_none() {
                            app.preview(&path);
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
                        match key.code {
                            KeyCode::Char('d' | 'u') => {
                                app.move_and_preview(
                                    &path,
                                    app.half_page(key.code == KeyCode::Char('d')),
                                );
                            }
                            KeyCode::Char('l') if app.vertical() || app.indexed() => {
                                app.update(request(&path, "focus_right", None, None));
                            }
                            KeyCode::Char('l') => app.detail = true,
                            KeyCode::Char('j')
                                if !app.indexed() && app.vertical() && !app.detail =>
                            {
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
                            if app.snapshot.scrollview {
                                app.switch(0);
                            }
                            continue;
                        }
                        if kind == 'c' && app.tab == 1 {
                            app.switch(0);
                        }
                        if matches!((app.tab, kind), (0, 'c') | (1, 't' | 'T' | 'u')) {
                            app.detail = false;
                            app.wide = false;
                            app.step(kind, bracket == ']');
                            app.preview(&path);
                            continue;
                        }
                    }
                    match key.code {
                        KeyCode::Esc if app.detail => {
                            app.detail = false;
                            app.wide = false;
                            app.scroll = 0;
                        }
                        KeyCode::Char('?') => app.help = Some(0),
                        KeyCode::Tab => {
                            let next = 1 - app.tab;
                            app.update(request(&path, "end_preview", None, None));
                            app.switch(next);
                        }
                        KeyCode::Esc if app.indexed() => {
                            app.update(request(&path, "return_code", None, None))
                        }
                        KeyCode::Char('/') if app.indexed() && !app.detail => {
                            app.retained_thread = None;
                            app.search_before = Some(std::mem::take(&mut app.query));
                            app.sync_index(false);
                        }
                        KeyCode::BackTab if app.indexed() && !app.detail => {
                            app.cycle_filter();
                            app.preview(&path);
                        }
                        KeyCode::Char('A') if app.tab == 1 => {
                            if let Some(row) = app
                                .selected()
                                .filter(|row| row.state.as_deref() == Some("Needs input"))
                            {
                                app.update(request(&path, "answer", Some(&row.id), None));
                            }
                        }
                        KeyCode::Left if app.detail => {
                            app.horizontal = app.horizontal.saturating_sub(8);
                        }
                        KeyCode::Right if app.detail => {
                            app.horizontal = app.horizontal.saturating_add(8);
                        }
                        KeyCode::Char('0') if app.detail => app.horizontal = 0,
                        KeyCode::Char('$') if app.detail => app.horizontal = usize::MAX,
                        KeyCode::Char('C') if app.tab == 0 && app.snapshot.scrollview => {
                            if app
                                .selected()
                                .is_some_and(|row| row.path.is_some() || !row.detail.is_empty())
                            {
                                app.detail = !app.detail;
                                app.scroll = 0;
                                app.horizontal = 0;
                            }
                        }
                        KeyCode::Char('z') if app.tab == 0 && app.snapshot.scrollview => {
                            app.file_tree = !app.file_tree;
                            app.detail = false;
                            app.sync_index(true);
                            app.preview(&path);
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
                        KeyCode::Char(ch @ ('C' | 'r')) if app.tab == 1 => {
                            if let Some(row) =
                                app.selected().filter(|row| ch == 'C' || row.replyable)
                            {
                                let op = if ch == 'C' { "inline" } else { "inline_reply" };
                                app.update(request(&path, op, Some(&row.id), None));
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
                                if app.snapshot.scrollview && !app.visible_rows().contains(&index) {
                                    continue;
                                }
                                app.select(index);
                                app.preview(&path);
                            }
                        }
                        KeyCode::Char(ch @ ('g' | 'G')) if ch == 'G' || prefix == Some('g') => {
                            let first = ch == 'g';
                            if app.detail {
                                app.scroll = if first { 0 } else { u16::MAX };
                            } else {
                                let rows = app.navigable_rows();
                                if let Some(&index) = if first { rows.first() } else { rows.last() }
                                {
                                    app.select(index);
                                    app.preview(&path);
                                }
                            }
                        }
                        KeyCode::Char(ch @ ('g' | '[' | ']')) => app.prefix = Some(ch),
                        KeyCode::Enter => {
                            app.jump(&path);
                        }
                        KeyCode::Char('n') if app.tab == 0 && app.snapshot.scrollview => {
                            if let Some(row) = app.selected().filter(|row| {
                                row.id.starts_with("file:") || row.id.starts_with("file-group:")
                            }) {
                                app.update(request(&path, "file_note", Some(&row.id), None));
                            }
                        }
                        KeyCode::Char('Z') => {
                            app.update(request(&path, "zoom", None, None));
                        }
                        KeyCode::Char(ch @ ('s' | 'd')) if app.tab == 1 => {
                            if let Some(row) = app.selected().filter(|row| row.state.is_some()) {
                                let op = if ch == 'd' {
                                    "toggle_done"
                                } else {
                                    "cycle_thread"
                                };
                                let result = request(&path, op, Some(&row.id), None);
                                if result.is_ok() {
                                    // Keep the row even if its new state no longer matches the filter.
                                    app.retained_thread = Some(row.id.clone());
                                }
                                app.update(result);
                                app.preview(&path);
                            }
                        }
                        KeyCode::Char(' ') if !app.indexed() => {
                            if let Some(index) = app.lists[0].selected() {
                                app.toggle_fold(index);
                            }
                        }
                        KeyCode::Char('=') if app.tab == 0 => {
                            if app.snapshot.scrollview {
                                app.sync_index(true);
                            } else {
                                app.follow_diffview();
                            }
                            app.preview(&path);
                        }
                        KeyCode::Char('r') if app.tab == 0 => {
                            app.update(request(&path, "generate", None, None));
                        }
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

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let path = args.next().context("Usage: review-tui <Diffview socket>")?;
    let mut terminal = ratatui::try_init()?;
    let result = execute!(
        terminal.backend_mut(),
        EnableMouseCapture,
        event::EnableFocusChange,
        event::EnableBracketedPaste
    )
    .map_err(Into::into)
    .and_then(|()| run(&mut terminal, path.into()));
    let _ = execute!(
        terminal.backend_mut(),
        DisableMouseCapture,
        event::DisableFocusChange,
        event::DisableBracketedPaste
    );
    ratatui::restore();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_rail_uses_the_full_track_width() {
        // SETUP: Uneven sections include a zero-weight section.
        let sections = [
            SectionProgress {
                done: 4,
                total: 9,
                weight: 2,
                active: true,
            },
            SectionProgress {
                done: 0,
                total: 6,
                weight: 0,
                active: false,
            },
            SectionProgress {
                done: 9,
                total: 9,
                weight: 6,
                active: false,
            },
        ];
        let plain = Style::default();
        let accent = plain.fg(Color::Yellow);
        // TEST: Render the weighted rail at normal and narrow widths.
        let (line, active) = section_rail(&sections, 54, 20, plain, plain, accent);
        let (narrow, _) = section_rail(&sections, 54, 6, plain, plain, accent);
        assert_eq!(active, Some((0, 4)));
        assert_eq!(line.width(), 20);
        assert_eq!(line.spans[0].style, accent);
        assert_eq!(narrow.width(), 6);
        assert!(!line.to_string().contains('%'));
    }

    #[test]
    fn guide_follows_code_cursor_updates() {
        let snapshot = |cursor: &str| {
            let guide = serde_json::json!([
                {"id":"section:a","fold_key":"a","label":"1. A","detail":[],"jumpable":true},
                {"id":"hunk:first","parent":"section:a","label":"First","detail":[],"jumpable":true},
                {"id":"section:b","fold_key":"b","label":"2. B","detail":[],"jumpable":true},
                {"id":"hunk:second","parent":"section:b","label":"Second","detail":[],"jumpable":true, "current":cursor=="hunk:second"}
            ]);
            serde_json::from_value(serde_json::json!({
                "label": "Fixture", "guide": guide, "thread_tree": [], "guide_cursor": cursor, "section_cursor":"section:b",
            }))
            .unwrap()
        };
        // SETUP: Start on the first hunk, then browse away from it.
        let mut app = App::default();
        app.update(Ok(snapshot("hunk:first")));
        app.select(0);
        // TEST: Receive a new code cursor position.
        app.update(Ok(snapshot("hunk:second")));
        // VERIFY: Guide selects the new hunk and collapses the previous section.
        assert_eq!(app.selected().unwrap().id, "hunk:second");
        assert_eq!(app.visible_rows(), [0, 2, 3]);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(40, 30)).unwrap();
        let frame = terminal.draw(|f| app.draw(f)).unwrap();
        assert_eq!(frame.buffer[(1, 3)].symbol(), "");
        assert_eq!(frame.buffer[(1, 4)].symbol(), "");
        assert_eq!(frame.buffer[(1, 5)].symbol(), "");
        // TEST: Explicitly fold the second section.
        app.move_by(-1);
        app.toggle_fold(2);
        // VERIFY: Only the two section headings remain.
        assert_eq!(app.visible_rows(), [0, 2]);
    }

    #[test]
    fn scroll_guide_follows_code_and_filters_whole_groups() {
        let mut app = App::default();
        let guide = [
            ("overview", None, None),
            ("section:a", None, None),
            ("hunk:a", Some(true), Some(20)),
            ("section:b", None, None),
            ("hunk:b", Some(false), Some(0)),
            ("file:a.rs", Some(false), Some(0)),
        ].map(|(id, viewed, distance)| serde_json::json!({
            "id":id, "label":id, "detail":[], "jumpable":true, "viewed":viewed, "distance":distance
        }));
        app.update(Ok(serde_json::from_value(serde_json::json!({
            "label":"Review", "scrollview":true, "guide":guide, "thread_tree":[]
        }))
        .unwrap()));
        assert_eq!(app.selected().unwrap().id, "hunk:b");
        app.cycle_filter();
        assert_eq!(app.visible_rows(), [3, 4]);
        app.cycle_filter();
        assert_eq!(app.visible_rows(), [1, 2]);
        app.cycle_filter();
        app.query = "section:b".into();
        assert_eq!(app.visible_rows(), [3, 4]);
        app.query.clear();
        app.file_tree = true;
        assert_eq!(app.visible_rows(), [0, 5]);
    }

    #[test]
    fn thread_index_aligns_locations_and_tracks_wrapped_lines() {
        // SETUP: One wrapping Before range followed by single-line After notes.
        let mut app = App {
            tab: 1,
            ..App::default()
        };
        let rows = (0..8).map(|i| serde_json::json!({
            "id":format!("thread:{i}"), "label":"note", "detail":[], "jumpable":true,
            "side":if i==0 {"LEFT"} else {"RIGHT"}, "line":42,"end_line":if i==0 {48} else {42},
            "preview":if i==0 {"Check the connection before attempting to retry the request"} else {"Test"},
            "message_count":if i==0 {10} else {1}
        })).collect::<Vec<_>>();
        app.update(Ok(serde_json::from_value(serde_json::json!({
            "label":"Index","guide":[],"thread_tree":rows
        }))
        .unwrap()));
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(36, 11)).unwrap();
        // TEST: Render in a narrow dock.
        let frame = terminal.draw(|f| app.draw(f)).unwrap();
        // VERIFY: Wrapping preserves columns, click targets and half-page movement.
        let line = |y| {
            (0..36)
                .map(|x| frame.buffer[(x, y)].symbol())
                .collect::<String>()
        };
        assert!(line(2).contains("−L42–48  Check") && line(2).ends_with(" 10 "));
        assert!(line(3).trim_end().ends_with('…'));
        assert!(line(4).contains("+L42     Test"));
        assert_eq!(app.clicked_row(1), Some(0));
        assert_eq!(app.clicked_row(2), Some(1));
        assert_eq!(app.half_page(true), 3);
        assert_eq!(
            summary_lines("界面 test", 4, 4),
            ("界面".into(), "test".into())
        );
    }

    #[test]
    fn thread_filters_skip_empty_files_and_preserve_selection() {
        // SETUP: The closest thread is Done, between two unread threads.
        let rows = [
            ("thread-tree:a.rs", None),
            ("thread:1", Some("Unread")),
            ("thread-tree:b.rs", None),
            ("thread:2", Some("Done")),
            ("thread:3", Some("Unread")),
        ]
        .map(|(id, state)| serde_json::json!({"id": id, "label": id, "detail": [], "jumpable": false, "state": state}));
        let snapshot = |focused, distance| {
            let mut snapshot: Snapshot = serde_json::from_value(serde_json::json!({
                "label": "Fixture", "guide": [], "thread_tree": rows, "dock_focused": focused
            }))
            .unwrap();
            snapshot.thread_tree[1].distance = Some(distance);
            snapshot.thread_tree[3].distance = Some(0);
            snapshot.thread_tree[4].distance = Some(2);
            snapshot
        };
        // TEST: Enter Threads, then move the preview cursor while Threads has focus.
        let mut app = App::default();
        app.update(Ok(snapshot(false, 4)));
        app.switch(1);
        let nearest = app.selected().unwrap().id.clone();
        app.update(Ok(snapshot(true, 0)));
        app.update(Ok(snapshot(true, 4)));
        // VERIFY: Entry follows the nearest visible thread, not subsequent previews.
        assert_eq!(nearest, "thread:3");
        assert_eq!(app.selected().unwrap().id, "thread:1");
        // Marking Done keeps the preview and file heading until the user moves.
        let mut done = snapshot(true, 4);
        done.thread_tree[1].state = Some("Done".into());
        app.retained_thread = Some(app.selected().unwrap().id.clone());
        app.update(Ok(done));
        assert_eq!(app.selected().unwrap().id, "thread:1");
        assert_eq!(app.visible_rows(), vec![0, 1, 2, 4]);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(40, 14)).unwrap();
        let frame = terminal.draw(|f| app.draw(f)).unwrap();
        // The retained Done row and its file still have focus.
        assert!(frame.buffer[(1, 3)].modifier.contains(Modifier::BOLD));
        assert!(!frame.buffer[(1, 4)].modifier.contains(Modifier::DIM));
        assert!(!frame.buffer[(1, 6)].modifier.contains(Modifier::BOLD));
        assert!(frame.buffer[(3, 7)].modifier.contains(Modifier::DIM));
        app.move_by(1);
        assert_eq!(app.selected().unwrap().id, "thread:3");
        assert_eq!(app.visible_rows(), vec![2, 4]);
        app.update(Ok(snapshot(true, 4)));
        // TEST: Browse across file headings and switch filters.
        app.move_by(-1);
        assert_eq!(app.selected().unwrap().id, "thread:1");
        app.step('t', false);
        assert_eq!(app.selected().unwrap().id, "thread:3");
        app.step('t', true);
        assert_eq!(app.selected().unwrap().id, "thread:1");
        assert_eq!(app.selected().unwrap().state.as_deref(), Some("Unread"));
        app.step('T', true);
        assert_eq!(app.selected().unwrap().id, "thread:2");
        app.step('u', true);
        assert_eq!(app.selected().unwrap().id, "thread:3");
        app.cycle_filter();
        assert_eq!(app.visible_rows(), vec![2, 3]);
        assert_eq!(app.selected().unwrap().id, "thread:2");
        app.cycle_filter();
        assert_eq!(app.visible_rows().len(), 5);
        app.cycle_filter();
        assert!(app.filter == Filter::Open);
        assert_eq!(app.selected().unwrap().id, "thread:3");
        app.query = "THREAD:2".into();
        app.cycle_filter();
        assert!(app.filter == Filter::Unread && app.selected().is_none());
        assert!(app.visible_rows().is_empty());
        app.cycle_filter();
        // VERIFY: Search keeps only the matching thread and its file.
        assert_eq!(app.visible_rows(), vec![2, 3]);
        assert_eq!(app.selected().unwrap().id, "thread:2");
    }
}
