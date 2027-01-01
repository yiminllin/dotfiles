use super::*;
use crate::{
    agent::{
        sessions::{ProgressLine, ProgressState, Remote, Snapshot as Session},
        status::{self, Hosts},
    },
    data::Task,
};
use ratatui::style::Stylize;
use std::{
    collections::HashSet,
    thread::JoinHandle,
    time::{Duration, Instant},
};

const COLUMNS: [TaskState; 3] = [TaskState::Next, TaskState::InProgress, TaskState::Waiting];
const REMOTE_INTERVAL: Duration = Duration::from_secs(5);
const REMOTE_EXPIRY: Duration = Duration::from_secs(90);

pub(super) fn eligible(task: &Task) -> bool {
    task.status == TaskStatus::Pending
        && task.waiting_until.is_none()
        && COLUMNS.contains(&task.state)
}

fn sessions() -> Option<Vec<Session>> {
    crate::agent::sessions::snapshots().ok()
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Rank {
    Blocked,
    Error,
    Waiting,
    Running,
    Unknown,
    Offline,
    Unlinked,
    Dimmed,
}

#[derive(Default)]
pub(super) struct Board {
    // An empty column has focus but must not expose another column's task to actions.
    pub(super) empty: Option<TaskState>,
    pub(super) offsets: [usize; 3],
    grid: bool,
    // First rendered line of each task, before scrolling its column.
    card_starts: Vec<usize>,
    pub(super) expanded: Option<Uuid>,
    // Live progress changes every second; only snapshot the order on entry or r.
    order: Option<HashMap<String, Rank>>,
}

// Keep the last snapshot and any pending read across layout switches.
#[derive(Default)]
pub(super) struct Sessions {
    sessions: Option<Vec<Session>>,
    remote: RemoteSessions,
    stale: bool,
    worker: Option<JoinHandle<Option<Vec<Session>>>>,
    checked: Option<Instant>,
}

/// Agents of other hosts, from the status server.
#[derive(Default)]
struct RemoteSessions {
    hosts: Hosts,
    // False while showing cached agents, or the last known ones after a failure.
    confirmed: bool,
    linked: bool,
    received: Option<Instant>,
    worker: Option<JoinHandle<anyhow::Result<Hosts>>>,
    checked: Option<Instant>,
}

impl RemoteSessions {
    fn refresh(&mut self, linked: bool) -> bool {
        self.linked = linked;
        if self.worker.as_ref().is_some_and(JoinHandle::is_finished) {
            let result = self.worker.take().unwrap().join();
            let now = Instant::now();
            self.checked = Some(now);
            let was_confirmed = self.confirmed;
            self.confirmed = matches!(result, Ok(Ok(_)));
            let hosts = match result {
                Ok(Ok(hosts)) => {
                    self.received = Some(now);
                    Some(hosts)
                }
                // Ride out short failures, but do not show old status as live.
                _ if self.received.is_some_and(|t| t.elapsed() < REMOTE_EXPIRY) => None,
                _ => Some(Hosts::new()),
            };
            let changed = hosts.as_ref().is_some_and(|hosts| *hosts != self.hosts);
            self.hosts = hosts.unwrap_or_else(|| std::mem::take(&mut self.hosts));
            return changed || self.confirmed != was_confirmed;
        }
        // Fetch without linked tasks too, to notice agents whose task has not arrived.
        if self.worker.is_none() && self.checked.is_none_or(|t| t.elapsed() >= REMOTE_INTERVAL) {
            self.worker = Some(std::thread::spawn(status::fetch));
        }
        false
    }

    /// Agents on other hosts whose task has not arrived through notes sync.
    fn missing_tasks(&self, tasks: &[TaskView]) -> usize {
        let known: HashSet<_> = tasks
            .iter()
            .filter_map(|view| Some(view.task.agent.as_ref()?.session_id.as_str()))
            .collect();
        self.hosts
            .iter()
            .filter(|(host, _)| Some(host.as_str()) != crate::data::local_host())
            .flat_map(|(_, agents)| agents.keys())
            .filter(|session| !known.contains(session.as_str()))
            .count()
    }

    /// Shown after the Remote heading: tasks still on their way, and an unconfirmed status.
    fn markers(&self, tasks: &[TaskView]) -> Vec<Span<'static>> {
        let mut markers = Vec::new();
        let missing = self.missing_tasks(tasks);
        if missing > 0 {
            let text = format!("  {} {missing} incoming", icon("activity", "arriving"));
            markers.push(text.fg(paper_color("blue", Color::Blue)));
        }
        if self.fetching() {
            markers.push(format!("  {}", icon("activity", "fetching")).into());
        }
        markers
    }

    /// Whether the shown agents still wait for a reply from the server.
    fn fetching(&self) -> bool {
        self.linked && !self.confirmed
    }

    fn runtime<'a>(&'a self, host: &'a str, session: &str) -> Agent<'a> {
        match self.hosts.get(host) {
            // This host never reported, or the server is unreachable.
            None => Agent::Remote(host),
            Some(agents) => agents.get(session).map_or(Agent::Offline, Agent::Snapshot),
        }
    }
}

impl Rank {
    fn from_state(state: &str) -> Self {
        match state {
            "BLOCKED" => Self::Blocked,
            "ERR" => Self::Error,
            "WAIT" => Self::Waiting,
            "RUN" => Self::Running,
            _ => Self::Unknown,
        }
    }
}

impl Board {
    pub(super) fn rank(&self, task: &Task, sessions: &Sessions) -> Rank {
        if task.remote_agent().is_some() {
            return match sessions.runtime(task) {
                Agent::Snapshot(snapshot) => Rank::from_state(&snapshot.state),
                _ => Rank::Offline,
            };
        }
        let Some(link) = &task.agent else {
            return Rank::Unlinked;
        };
        self.order
            .as_ref()
            .and_then(|order| order.get(&link.session_id))
            .copied()
            .unwrap_or(Rank::Offline)
    }
}

impl Sessions {
    pub(super) fn load_cached(&mut self) {
        self.remote.hosts = status::cached();
    }

    pub(super) fn loading(&self) -> bool {
        // Later fetches can wait for the next tick. The first one should appear at once.
        let first_fetch = self.remote.worker.is_some() && self.remote.checked.is_none();
        self.worker.is_some() || first_fetch
    }

    fn refresh(&mut self, linked: bool) -> bool {
        if let Some(worker) = &self.worker {
            if !worker.is_finished() {
                return false;
            }
            let next = self.worker.take().unwrap().join().unwrap_or_default();
            self.checked = Some(Instant::now());
            if next.is_none() {
                let changed = self.sessions.is_some() && !self.stale;
                self.stale = self.sessions.is_some();
                return changed;
            }
            let changed = self.stale || next != self.sessions;
            self.stale = false;
            self.sessions = next;
            return changed;
        }
        if linked
            && std::env::var_os("TMUX").is_some()
            && self
                .checked
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
        {
            self.worker = Some(std::thread::spawn(sessions));
        }
        false
    }

    fn order(&self) -> Option<HashMap<String, Rank>> {
        let sessions = self.sessions.as_ref()?;
        let mut order = HashMap::new();
        for session in sessions {
            let rank = if session.dimmed {
                Rank::Dimmed
            } else {
                Rank::from_state(session.state)
            };
            order
                .entry(session.id.clone())
                .and_modify(|r| *r = Rank::Error)
                .or_insert(rank);
        }
        Some(order)
    }

    fn runtime<'a>(&'a self, task: &'a Task) -> Agent<'a> {
        let Some(link) = &task.agent else {
            return Agent::Unlinked;
        };
        if let Some(host) = task.remote_agent() {
            return self.remote.runtime(host, &link.session_id);
        }
        let Some(sessions) = &self.sessions else {
            return Agent::Unknown;
        };
        let mut matches = sessions.iter().filter(|s| s.id == link.session_id);
        match (matches.next(), matches.next()) {
            (None, _) => Agent::Offline,
            (Some(session), None) => Agent::Live(session),
            _ => Agent::Conflict,
        }
    }
}

impl App {
    pub(super) fn refresh_agents(&mut self, linked: bool) -> bool {
        let changed = self.board_sessions.refresh(linked && self.board.is_some());
        let Some(board) = &self.board else {
            return self.agents.refresh(linked);
        };
        if changed && board.order.is_none() {
            self.sort_board();
        }
        let remote = |view: &TaskView| view.task.remote_agent().is_some() && eligible(&view.task);
        let linked = self.tasks.iter().any(remote);
        let selected = self.selected_task().map(|view| view.task.id);
        if self.board_sessions.remote.refresh(linked) {
            self.follow_selection(selected);
            return true;
        }
        changed
    }

    pub(super) fn sort_board(&mut self) {
        let selected = self.selected_task().map(|view| view.task.id);
        let board = self.board.as_mut().unwrap();
        board.order = self.board_sessions.order();
        board.offsets = [0; 3];
        self.follow_selection(selected);
    }

    pub(super) fn toggle_board(&mut self) {
        let id = self.selected_task().map(|t| t.task.id);
        if self.board.take().is_none() {
            self.board = Some(Board {
                order: self.board_sessions.order(),
                ..Board::default()
            });
        }
        self.view = DashboardView::Pending;
        self.focus_dashboard_start();
        self.follow_selection(id);
    }

    fn board_column(&self, tasks: &[&TaskView]) -> usize {
        let state = self
            .board
            .as_ref()
            .and_then(|board| board.empty)
            .or_else(|| tasks.get(self.selected).map(|view| view.task.state))
            .unwrap_or(TaskState::Next);
        COLUMNS
            .iter()
            .position(|&column| column == state)
            .unwrap_or(0)
    }

    pub(super) fn board_page(&mut self, down: bool) {
        let height = self.row_heights.get(self.selected).copied().unwrap_or(1);
        let step = self.half_page.max(1);
        if down && self.selected_line + 1 < height {
            self.selected_line = (self.selected_line + step).min(height - 1);
        } else if !down && self.selected_line > 0 {
            self.selected_line = self.selected_line.saturating_sub(step);
        } else {
            let tasks = self.visible_tasks();
            let column = self.board_column(&tasks);
            let board = self.board.as_ref().unwrap();
            let rows = self.board_rows(
                &tasks,
                COLUMNS[column],
                board.grid,
                board.expanded.is_some(),
            );
            let Some(row) = rows.iter().position(|row| row.contains(&self.selected)) else {
                return;
            };
            let Some(&start) = board.card_starts.get(self.selected) else {
                return;
            };
            let line = start + self.selected_line;
            let dest = if down {
                let target = line + step;
                (row + 1..rows.len())
                    .find(|&i| board.card_starts[rows[i][0]] >= target)
                    .unwrap_or(rows.len() - 1)
            } else {
                let target = line.saturating_sub(step);
                (0..row)
                    .rev()
                    .find(|&i| board.card_starts[rows[i][0]] <= target)
                    .unwrap_or(0)
            };
            if dest != row {
                let lane = usize::from(rows[row].get(1) == Some(&self.selected));
                self.selected = rows[dest][lane.min(rows[dest].len() - 1)];
                self.selected_line = 0;
                let board = self.board.as_mut().unwrap();
                board.expanded = None;
                board.offsets[column] = if down {
                    board.offsets[column] + step
                } else {
                    board.offsets[column].saturating_sub(step)
                };
            }
        }
    }

    // Drawing and navigation must use the same section order and grid pairs.
    fn board_rows(
        &self,
        tasks: &[&TaskView],
        state: TaskState,
        grid: bool,
        expanded: bool,
    ) -> Vec<Vec<usize>> {
        let grid = grid && state == TaskState::InProgress;
        let mut rows: Vec<Vec<usize>> = Vec::new();
        let mut column: Vec<_> = tasks
            .iter()
            .enumerate()
            .filter(|(_, t)| t.task.state == state)
            .map(|(i, view)| (i, self.board_sessions.runtime(&view.task).section()))
            .collect();
        if state == TaskState::InProgress {
            column.sort_by_key(|&(_, section)| section);
        }
        let mut open = None;
        for (i, section) in column {
            let pair = grid && section != Section::Inactive && !(expanded && i == self.selected);
            if pair && open == Some(section) {
                rows.last_mut().unwrap().push(i);
                open = None;
            } else {
                rows.push(vec![i]);
                open = pair.then_some(section);
            }
        }
        rows
    }

    pub(super) fn move_card(&mut self, across: isize, down: isize) {
        let tasks = self.visible_tasks();
        let column = self.board_column(&tasks);
        let grid = self.board.as_ref().unwrap().grid;
        // Move in the grid that will be visible after the detail card closes.
        let rows = self.board_rows(&tasks, COLUMNS[column], grid, false);
        let row = rows
            .iter()
            .position(|r| r.contains(&self.selected))
            .unwrap_or(0);
        let lane = usize::from(
            rows.get(row)
                .is_some_and(|r| r.get(1) == Some(&self.selected)),
        );
        let mut target = column;
        let next = if down == isize::MIN {
            rows.first().map(|r| r[0])
        } else if down == isize::MAX {
            rows.last().and_then(|r| r.last().copied())
        } else if down != 0 {
            let dest = row
                .saturating_add_signed(down)
                .min(rows.len().saturating_sub(1));
            rows.get(dest).map(|r| r[lane.min(r.len() - 1)])
        } else if let Some(&neighbor) = rows
            .get(row)
            .and_then(|r| r.get(lane.checked_add_signed(across)?))
        {
            Some(neighbor)
        } else {
            // Ctrl-H/L skip the other lane and go straight to the next stage.
            target = column
                .saturating_add_signed(across.signum())
                .min(COLUMNS.len() - 1);
            if target == column {
                return;
            }
            let other = self.board_rows(&tasks, COLUMNS[target], grid, false);
            other.get(row).or_else(|| other.last()).map(|r| {
                if across == -1 {
                    *r.last().unwrap()
                } else {
                    r[0]
                }
            })
        };
        if target == column && next.is_none_or(|index| index == self.selected) {
            return;
        }
        let board = self.board.as_mut().unwrap();
        board.expanded = None;
        board.empty = next.is_none().then_some(COLUMNS[target]);
        if let Some(index) = next {
            self.selected = index;
        }
        self.selected_line = 0;
    }

    pub(super) fn board_key(
        &mut self,
        key: KeyCode,
        count: usize,
        prefix: Option<char>,
    ) -> Result<bool> {
        let count = count.min(isize::MAX as usize) as isize;
        match key {
            KeyCode::Left | KeyCode::Char('h') => self.move_card(-1, 0),
            KeyCode::Right | KeyCode::Char('l') => self.move_card(1, 0),

            KeyCode::Down | KeyCode::Char('j') => self.move_card(0, count),
            KeyCode::Up | KeyCode::Char('k') => self.move_card(0, -count),
            KeyCode::Char('g') if prefix == Some('g') => self.move_card(0, isize::MIN),
            KeyCode::Char('G') => self.move_card(0, isize::MAX),
            KeyCode::PageDown => self.board_page(true),
            KeyCode::PageUp => self.board_page(false),
            KeyCode::Char('m') => {
                if self.selected_task().is_none() {
                    return Ok(true);
                }
                self.toggle_board();
                return Ok(false);
            }
            KeyCode::Char('d') => {
                if self.board_sessions.stale {
                    return Ok(true);
                }
                let Some(task) = self.selected_task() else {
                    return Ok(true);
                };
                let Agent::Live(session) = self.board_sessions.runtime(&task.task) else {
                    return Ok(true);
                };
                crate::agent::sessions::toggle_dim(&session.pane, &session.id)?;
                self.board_sessions.checked = None;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

struct Card {
    lines: Vec<Line<'static>>,
    links: Vec<(usize, usize, usize, String)>,
    dim: bool,
}

// A missing snapshot is not evidence that the linked session is offline.
#[derive(Clone, Copy)]
enum Agent<'a> {
    Remote(&'a str),
    Snapshot(&'a Remote),
    Unlinked,
    Offline,
    Unknown,
    Conflict,
    Live(&'a Session),
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Section {
    Local,
    Remote,
    Inactive,
}

impl Agent<'_> {
    fn section(self) -> Section {
        if self.compact_marker().is_some() {
            Section::Inactive
        } else if matches!(self, Self::Snapshot(_)) {
            Section::Remote
        } else {
            Section::Local
        }
    }

    fn compact_marker(self) -> Option<&'static str> {
        match self {
            Self::Remote(_) => Some("·"),
            Self::Unlinked => Some(icon("status", "unlinked")),
            Self::Offline => Some(icon("status", "offline")),
            Self::Live(session) if session.dimmed => Some(icon("actions", "dimmed")),
            _ => None,
        }
    }

    fn status(self) -> (String, Color, Style) {
        let solid = |label, color| {
            let bg = if matches!(self, Self::Live(s) if s.dimmed) {
                paper_color("muted", Color::DarkGray)
            } else {
                color
            };
            (
                label,
                color,
                Style::default()
                    .bold()
                    .fg(paper_color("paper", Color::White))
                    .bg(bg),
            )
        };
        let state = match self {
            Self::Live(s) => s.state,
            Self::Snapshot(s) => &s.state,
            _ => "",
        };
        match self {
            Self::Remote(host) => {
                let color = paper_color("muted", Color::DarkGray);
                (
                    format!("{} {host}", agent::host_icon(host)),
                    color,
                    Style::default().fg(color),
                )
            }
            Self::Unlinked | Self::Offline => {
                let label = if matches!(self, Self::Offline) {
                    format!("{} OFFLINE", icon("status", "offline"))
                } else {
                    format!("{} NONE", icon("status", "unlinked"))
                };
                let color = paper_color("disabled", Color::DarkGray);
                (label, color, Style::default().fg(color))
            }
            Self::Conflict => solid(
                format!("{} CONFLICT", icon("status", "conflict")),
                paper_color("red", Color::Red),
            ),
            _ if state == "RUN" => solid(
                format!("{} RUNNING", icon("activity", "running")),
                paper_color("green", Color::Green),
            ),
            _ if state == "BLOCKED" => solid(
                format!("{} INPUT", icon("status", "needs_input")),
                paper_color("orange", Color::Yellow),
            ),
            _ if state == "ERR" => solid(
                format!("{} ERROR", icon("status", "failed")),
                paper_color("red", Color::Red),
            ),
            _ if state == "WAIT" => {
                let color = paper_color("secondary", Color::Black);
                (
                    format!("{} IDLE", icon("activity", "idle")),
                    color,
                    Style::default()
                        .bold()
                        .fg(color)
                        .bg(paper_color("blue_wash", Color::Gray)),
                )
            }
            _ => {
                let color = paper_color("muted", Color::Black);
                (
                    format!("{} UNKNOWN", icon("status", "unknown")),
                    color,
                    Style::default()
                        .bold()
                        .fg(color)
                        .bg(paper_color("surface_alt", Color::Gray)),
                )
            }
        }
    }
}

fn compact_task(task: &Task, agent: Agent<'_>, width: usize) -> Line<'static> {
    let title = task
        .title
        .as_deref()
        .unwrap_or_else(|| task.description.trim().lines().next().unwrap_or_default());
    // Doing also has faded remote cards, so inactive tasks go one step lighter there.
    let disabled = if task.state == TaskState::InProgress {
        paper_color("border_strong", Color::Gray)
    } else {
        paper_color("disabled", Color::DarkGray)
    };
    let (marker, fg) = match agent.compact_marker() {
        Some(symbol) => (Span::raw(symbol), disabled),
        None => {
            let (status, color, _) = agent.status();
            (
                status.chars().next().unwrap().to_string().bold().fg(color),
                paper_color("ink", Color::Reset),
            )
        }
    };
    let lock = task
        .remote_agent()
        .map_or(" ", |_| icon("status", "read_only"));
    let mut line = Line::raw(" ").fg(fg);
    for span in [marker, Span::raw(lock)] {
        let padding = 2usize.saturating_sub(span.width());
        line.push_span(span);
        line.push_span(" ".repeat(padding));
    }
    let title_width = width.saturating_sub(line.width() + 1);
    line.spans
        .extend(work_view::compact_line(title, title_width).spans);
    line
}

fn card(
    app: &App,
    task: &Task,
    width: usize,
    selected: bool,
    expanded: bool,
    agent: Agent<'_>,
) -> Card {
    let project = task.project.as_deref().unwrap_or_default();
    let dim = matches!(agent, Agent::Live(session) if session.dimmed);
    // Unfocused Doing cards show only what helps to choose the next task.
    let quiet = task.state == TaskState::InProgress && !selected;
    let mut lines = Vec::new();
    let (label, _, style) = agent.status();
    let status = if task.remote_agent().is_some() {
        format!("{} {label:<10}", icon("status", "read_only"))
    } else {
        format!("{label:<10}")
    };
    let mut meta = Line::from(Span::styled(status, style));
    if dim {
        meta.push_span(format!(" {} DIM", icon("actions", "dimmed")).bold());
    }
    let muted = paper_color("muted", Color::DarkGray);
    if let Some(host) = task
        .agent_host
        .as_deref()
        .filter(|_| !matches!(agent, Agent::Remote(_)))
    {
        let blue = paper_color("blue", Color::Blue);
        let (name, color) = match task.remote_agent() {
            Some(_) => (host, muted),
            None if quiet => ("", blue),
            None => (host, blue),
        };
        let label = format!("{} {name}", agent::host_icon(host));
        let label = work_view::compact_line(&label, width.saturating_sub(meta.width() + 1));
        meta.push_span(format!(" {label}").fg(color));
    }
    let choice = category::for_task(task);
    let category = if app.category_filter.is_none() && choice.id != "uncategorized" {
        choice.label
    } else {
        ""
    };
    let label = match (app.project.is_none(), category) {
        _ if quiet => String::new(),
        (true, "") => project_name(project).to_owned(),
        (true, category) => format!("{} · {category}", project_name(project)),
        (false, category) => category.to_owned(),
    };
    let mut footer = None;
    if !label.is_empty() {
        // Right-align the tag beside the status, or below the title if it does not fit.
        let tag = work_view::compact_line(&label, width);
        let fits = meta.width() + 2 + tag.width() <= width;
        let used = if fits { meta.width() } else { 0 };
        let padding = " ".repeat(width - used - tag.width());
        let tag = format!("{padding}{tag}").fg(muted);
        if fits {
            meta.push_span(tag);
        } else {
            footer = Some(Line::from(tag));
        }
    }
    lines.push(meta);
    let pinned = task.is_pinned_pending() && width > 2;
    let text_width = if pinned { width - 2 } else { width };
    let (title, body) = work_view::title_body(task.title.as_deref(), &task.description);
    let mut text = if expanded {
        wrap_description(title, text_width).lines
    } else {
        vec![work_view::compact_line(title, text_width)]
    };
    for (i, line) in text.iter_mut().enumerate() {
        if pinned {
            let prefix = if i == 0 {
                format!("{} ", icon("actions", "pinned")).fg(paper_color("copper", Color::Yellow))
            } else {
                Span::raw("  ")
            };
            line.spans.insert(0, prefix);
        }
        *line = std::mem::take(line).bold();
    }
    lines.extend(text);
    lines.extend(footer);
    let mut links = Vec::new();
    if expanded {
        for paragraph in body.trim().lines() {
            lines.extend(detail_lines(paragraph, width, true));
        }
        let layout = work_view::LinkLayout::expanded(width, &task.work, &app.pr_titles);
        if !layout.lines.is_empty() {
            lines.push(Line::default());
        }
        links = layout.targets;
        for (row, ..) in &mut links {
            *row += lines.len();
        }
        lines.extend(layout.lines);
    }
    let progress = match agent {
        Agent::Live(s) => Some((&s.pin, s.state)),
        Agent::Snapshot(s) => Some((&s.pin, s.state.as_str())),
        _ => None,
    };
    if let Some((pin, state)) = progress {
        let count_only = quiet && state == "RUN";
        append_progress(&mut lines, pin, task, width, expanded, count_only);
    }
    Card { lines, links, dim }
}

// Keep the bullet outside the text when wrapping or truncating.
fn detail_lines(label: &str, width: usize, expanded: bool) -> Vec<Line<'static>> {
    let trimmed = label.trim_start();
    let indent = label.len() - trimmed.len();
    let Some((marker, text)) = trimmed.split_once(' ').filter(|(marker, _)| {
        matches!(*marker, "✓" | "▶" | "○" | "!" | "-" | "*" | "•")
            || marker
                .strip_suffix('.')
                .is_some_and(|n| n.parse::<usize>().is_ok())
    }) else {
        return prefixed_lines(String::new(), label, width, expanded);
    };
    let prefix = format!("{}{marker} ", " ".repeat(indent));
    prefixed_lines(prefix, text, width, expanded)
}

fn prefixed_lines(prefix: String, text: &str, width: usize, expanded: bool) -> Vec<Line<'static>> {
    let render = |text: &str, width| {
        if expanded {
            wrap_description(text, width).lines
        } else {
            vec![work_view::compact_line(text, width)]
        }
    };
    let margin = Line::from(prefix.as_str()).width();
    if margin == 0 {
        return render(text, width);
    }
    if margin >= width {
        return render(&format!("{prefix}{text}"), width);
    }
    let mut lines = render(text, width - margin);
    for (i, line) in lines.iter_mut().enumerate() {
        let pad = if i == 0 {
            prefix.clone()
        } else {
            " ".repeat(margin)
        };
        line.spans.insert(0, Span::raw(pad));
    }
    lines
}

fn append_progress(
    lines: &mut Vec<Line<'static>>,
    pin: &[ProgressLine],
    task: &Task,
    width: usize,
    expanded: bool,
    count_only: bool,
) {
    let Some((goal, steps)) = pin.split_first() else {
        return;
    };
    if goal.text == "No pinned progress" {
        return;
    }
    use ProgressState::*;
    let find = |state| {
        steps
            .iter()
            .find(|line| !line.nested && line.state == Some(state))
    };
    let blocker = find(Blocked);
    let show_goal = task.title.as_ref() != Some(&goal.text);
    if !expanded {
        let milestones = steps
            .iter()
            .filter(|line| !line.nested && matches!(line.state, Some(Done | Current | Pending)));
        let done = milestones
            .clone()
            .filter(|line| line.state == Some(Done))
            .count();
        let total = milestones.count();
        let count = format!("{done}/{total}");
        let muted = paper_color("muted", Color::DarkGray);
        if count_only && blocker.is_none() {
            let remaining = width.saturating_sub(lines[0].width());
            if total > 0 && remaining > count.len() {
                lines[0].push_span(format!("{count:>remaining$}").fg(muted));
            }
            return;
        }
        let finished = ProgressLine {
            text: "Done".into(),
            state: Some(Done),
            nested: false,
        };
        let label = blocker
            .or_else(|| find(Current))
            .or_else(|| find(Pending))
            .or((total > 0).then_some(&finished))
            .or(show_goal.then_some(goal));
        if let Some(label) = label {
            let show_count = total > 0 && width >= count.len() + 12;
            let label_width = if show_count {
                width - count.len() - 2
            } else {
                width
            };
            if let Some(mut line) = progress_lines(label, label_width, false).pop() {
                if show_count {
                    let remaining = width - line.width();
                    line.push_span(format!("{count:>remaining$}").fg(muted));
                }
                lines.push(line);
            }
        }
        return;
    }
    if !show_goal && steps.is_empty() {
        return;
    }
    lines.push(Line::default());
    if show_goal {
        lines.extend(
            wrap_description(&goal.text, width)
                .lines
                .into_iter()
                .map(Line::bold),
        );
    }
    for label in blocker
        .into_iter()
        .chain(steps.iter().filter(|line| line.state != Some(Blocked)))
    {
        lines.extend(progress_lines(label, width, true));
    }
}

fn progress_lines(label: &ProgressLine, width: usize, expanded: bool) -> Vec<Line<'static>> {
    use ProgressState::*;
    let muted = paper_color("muted", Color::DarkGray);
    let (glyph, color) = match label.state {
        Some(Done) => (icon("progress", "done"), paper_color("green", Color::Green)),
        Some(Current) => (
            icon("progress", "current"),
            paper_color("amber", Color::Yellow),
        ),
        Some(Pending) => (icon("progress", "pending"), muted),
        Some(Blocked) => (icon("status", "blocked"), paper_color("red", Color::Red)),
        None => return detail_lines(&label.text, width, expanded),
    };
    let indent = if label.nested { "  " } else { "" };
    let mut rows = prefixed_lines(format!("{indent}{glyph} "), &label.text, width, expanded);
    let style = match label.state {
        Some(Current) => Style::default().bold(),
        Some(Blocked) => Style::default().fg(color).bold(),
        _ => Style::default().fg(muted),
    };
    for row in &mut rows {
        row.style = style;
    }
    if let Some(prefix) = rows.first_mut().and_then(|row| row.spans.first_mut()) {
        prefix.style = Style::default().fg(color).bold();
    }
    rows
}

pub(super) fn popup_height(app: &mut App, width: u16, height: u16) -> usize {
    let max = usize::from(height) * 75 / 100;
    let min = (usize::from(height) * 40 / 100).max(12);
    if app.board.is_none() || max <= min {
        return max;
    }
    if app.visible_tasks().iter().any(|t| t.task.agent.is_some()) {
        app.board_sessions.sessions = sessions();
        app.sort_board();
    }

    // Exclude the popup border and breadcrumb from the Board area.
    let width = (usize::from(width) * 85 / 100).saturating_sub(2) as u16;
    let body = Rect::new(0, 0, width, max as u16 - 3);
    let rows = layout_columns(app, body, None);
    // Border, breadcrumb, column heading, separator and two spare lines.
    (rows + 7).clamp(min, max)
}

pub(super) fn draw(
    frame: &mut Frame,
    app: &mut App,
    header: Rect,
    area: Rect,
    project: String,
    category: Option<&str>,
) {
    let ink = paper_color("ink", Color::Rgb(32, 51, 69));
    let muted = paper_color("muted", Color::DarkGray);
    let separator = paper_color("border_strong", Color::Gray);
    let mut heading = Line::from(vec![
        format!(" {} Board  ", icon("workspace", "board")).fg(muted),
        "│  ".fg(separator),
        project.fg(ink).bold(),
    ]);
    if let Some(category) = category {
        heading.push_span(format!("  {}  ", icon("navigation", "breadcrumb")).fg(separator));
        heading.push_span(category.fg(paper_color("teal", Color::Cyan)));
    }
    let reserve = if matches!(app.mode, Mode::Search) || !app.filter.is_empty() {
        12
    } else {
        0
    };
    if app.board_sessions.stale {
        heading.spans[0] = " ! STALE  ".fg(paper_color("orange", Color::Yellow)).bold();
    } else if heading.width() + reserve > usize::from(header.width) {
        heading.spans.drain(..2);
    }
    if app.dotfiles_behind > 0 {
        let arriving = icon("activity", "arriving");
        let text = format!("    {arriving} dotfiles {} behind", app.dotfiles_behind);
        let update = text.fg(paper_color("copper", Color::Yellow));
        if heading.width() + update.width() + reserve <= usize::from(header.width) {
            heading.push_span(update);
        }
    }
    let used = heading.width() + 2;
    frame.render_widget(heading.bg(paper_color("surface", Color::Reset)), header);
    work_view::draw_search(frame, app, header, used);
    layout_columns(app, area, Some(frame));
}

// The popup measures the same rows without painting them.
fn layout_columns(app: &mut App, area: Rect, mut frame: Option<&mut Frame>) -> usize {
    let muted = paper_color("muted", Color::DarkGray);
    if area.height < 3 || area.width < 5 {
        return 0;
    }
    let wide = area.width >= 128;
    let tasks = app.visible_tasks();
    let active = app.board_column(&tasks);
    let board = app.board.as_ref().unwrap();
    let expanded = board.empty.is_none()
        && tasks
            .get(app.selected)
            .is_some_and(|t| board.expanded == Some(t.task.id));
    let grid = wide && (!expanded || COLUMNS[active] == TaskState::InProgress);
    const SIDE: u16 = 24;
    const DETAIL: u16 = 72;
    let single = area.width < if expanded { 4 * SIDE } else { 3 * SIDE };
    let first = if single { active } else { 0 };
    let widths = if single {
        vec![Constraint::Fill(1)]
    } else if grid {
        vec![
            Constraint::Fill(1),
            Constraint::Fill(2),
            Constraint::Fill(1),
        ]
    } else if expanded && area.width < 3 * DETAIL + 2 {
        let mut widths = vec![Constraint::Fill(1); 3];
        widths[active] = Constraint::Length(DETAIL.min(area.width - 2 * (SIDE + 1)));
        widths
    } else {
        vec![Constraint::Ratio(1, 3); 3]
    };
    let areas = Layout::horizontal(widths).spacing(1).split(area);
    let mut heights = vec![0; tasks.len()];
    let mut card_starts = vec![0; tasks.len()];
    let mut links = Vec::new();
    let mut offsets = board.offsets;
    let page = usize::from(area.height - 2);
    let mut tallest = 0;
    for (n, area) in areas.iter().enumerate() {
        let col = first + n;
        let state = COLUMNS[col];
        let mut rows = Vec::new();
        let mut targets = Vec::new();
        let mut focus = None;
        let mut outlines = Vec::new();
        let column = app.board_rows(&tasks, state, grid, expanded);
        let total = column.iter().map(Vec::len).sum::<usize>();
        let section = |i: usize| app.board_sessions.runtime(&tasks[i].task).section();
        let lanes = Layout::horizontal([Constraint::Fill(1); 2])
            .spacing(1)
            .areas::<2>(*area);
        let mut end = 0;
        let mut gap = false;
        let mut headings = Vec::new();
        if state == TaskState::InProgress {
            let mut start = 0;
            for (kind, label) in [
                (Section::Local, "Local"),
                (Section::Remote, "Remote"),
                (Section::Inactive, "Inactive"),
            ] {
                let first = start;
                let mut count = 0;
                while let Some(group) = column.get(start).filter(|g| section(g[0]) == kind) {
                    count += group.len();
                    start += 1;
                }
                headings.push((first, label, count));
            }
        } else {
            let trailing = column
                .iter()
                .rev()
                .take_while(|g| section(g[0]) == Section::Inactive)
                .count();
            if trailing > 0 && trailing < column.len() {
                headings.push((column.len() - trailing, "Inactive", trailing));
            }
        }
        // Empty sections can share a position, including after the last card.
        for i in 0..=column.len() {
            for &(_, label, count) in headings.iter().filter(|h| h.0 == i) {
                let mut line = Line::from(format!("── {label} · {count} ──")).fg(muted);
                if label == "Remote" {
                    line.spans
                        .extend(app.board_sessions.remote.markers(&app.tasks));
                }
                rows.push((end, *area, line, false, false));
                end += 1;
                gap = count > 0;
            }
            let Some(group) = column.get(i) else { break };
            let mut cards = Vec::new();
            for (lane, &index) in group.iter().enumerate() {
                let task = &tasks[index].task;
                let agent = app.board_sessions.runtime(task);
                let selected = index == app.selected && board.empty.is_none();
                let inactive = agent.compact_marker().is_some();
                let side = wide && state != TaskState::InProgress;
                if (inactive || side) && !task.is_pinned_pending() && !selected {
                    heights[index] = 1;
                    card_starts[index] = end;
                    let line = compact_task(task, agent, area.width as usize - 2);
                    rows.push((end, *area, line, false, false));
                    end += 1;
                    gap = true;
                    continue;
                }
                let in_grid = grid && !side && !inactive && !(selected && expanded);
                let cell = if in_grid { lanes[lane] } else { *area };
                let rail = (!inactive || selected).then(|| agent.status().1);
                let width = cell.width as usize - 2 - 2 * usize::from(rail.is_some());
                let card = card(app, task, width, selected, selected && expanded, agent);
                let pinned = task.is_pinned_pending() && !inactive;
                cards.push((index, cell, card, selected, pinned, rail));
            }
            let Some(height) = cards.iter().map(|(_, _, c, ..)| c.lines.len()).max() else {
                continue;
            };
            let start = end + usize::from(gap);
            for (index, cell, mut card, selected, pinned, rail) in cards {
                heights[index] = height.saturating_sub(page) + 1;
                card_starts[index] = start;
                if selected {
                    focus = Some((start, height));
                }
                if pinned {
                    outlines.push((cell, start, height, paper_color("red", Color::Red)));
                } else if selected {
                    outlines.push((cell, start, height, muted));
                }
                let indent = 2 * usize::from(rail.is_some());
                let dim_remote = state == TaskState::InProgress
                    && !selected
                    && tasks[index].task.remote_agent().is_some();
                targets.extend(
                    card.links
                        .into_iter()
                        .map(|(r, x, w, url)| (start + r, x + indent, w, url)),
                );
                card.lines.resize(height, Line::default());
                if dim_remote {
                    // Keep the status badge, the first span, in full color.
                    let spans = card.lines.iter_mut().flat_map(|line| &mut line.spans);
                    let faded = paper_color("disabled", Color::DarkGray);
                    spans.skip(1).for_each(|span| span.style.fg = Some(faded));
                }
                for (i, mut line) in card.lines.into_iter().enumerate() {
                    if let Some(color) = rail {
                        line.spans.insert(0, "▌ ".fg(color));
                    }
                    rows.push((start + i, cell, line, selected, card.dim));
                }
            }
            end = start + height + 1;
            gap = false;
        }
        tallest = tallest.max(end);
        let Some(frame) = frame.as_deref_mut() else {
            continue;
        };
        let length = end + usize::from(gap);
        let offset = &mut offsets[col];
        *offset = (*offset).min(length.saturating_sub(page + 1));
        if let Some((start, h)) = focus {
            if h > page {
                *offset = start + app.selected_line.min(h - page);
            } else {
                *offset = (*offset).clamp((start + h).saturating_sub(page), start);
            }
        }
        let indicator = match (*offset > 0, length > *offset + page + 1) {
            (true, true) => format!(" {}", icon("navigation", "vertical")),
            (true, false) => format!(" {}", icon("navigation", "up")),
            (false, true) => format!(" {}", icon("navigation", "down")),
            _ => String::new(),
        };
        let title = format!(
            " {} {}  {}{}",
            state_icon(state),
            state_name(state),
            total,
            indicator
        );
        let heading = if col == active {
            Line::from(title)
                .fg(paper_color("ink", Color::Rgb(32, 51, 69)))
                .bold()
        } else {
            Line::from(title).fg(muted)
        };
        frame.render_widget(heading, Rect::new(area.x, area.y, area.width, 1));
        frame.render_widget(
            Line::from("─".repeat(area.width as usize))
                .fg(paper_color("border_strong", Color::Gray)),
            Rect::new(area.x, area.y + 1, area.width, 1),
        );
        for (index, cell, line, selected, dim) in rows {
            if !(*offset..*offset + page).contains(&index) {
                continue;
            }
            let y = index - *offset;
            let row = Rect::new(cell.x, area.y + 2 + y as u16, cell.width, 1);
            if selected {
                frame.render_widget(
                    Block::default().bg(paper_color("surface", Color::Indexed(238))),
                    row,
                );
            }
            let content = Rect::new(row.x + 1, row.y, row.width - 2, 1);
            frame.render_widget(line, content);
            if dim {
                for x in content.x..content.right() {
                    let cell = &mut frame.buffer_mut()[(x, row.y)];
                    if cell.fg != paper_color("paper", Color::White) {
                        cell.set_fg(muted);
                    }
                }
            }
        }
        draw_outlines(frame, *offset, outlines);
        let width = area.width as usize - 2;
        for (r, x, w, url) in targets {
            if (*offset..*offset + page).contains(&r) && x < width {
                let area = Rect::new(
                    area.x + 1 + x as u16,
                    area.y + 2 + (r - *offset) as u16,
                    w.min(width - x) as u16,
                    1,
                );
                links.push(Hyperlink { area, url });
            }
        }
    }
    if frame.is_none() {
        return tallest;
    }
    app.hyperlinks = links;
    app.row_heights = heights;
    app.half_page = (page / 2).max(1);
    let board = app.board.as_mut().unwrap();
    if !expanded {
        board.expanded = None;
    }
    board.grid = wide;
    board.card_starts = card_starts;
    board.offsets = offsets;
    tallest
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;

    #[test]
    fn doing_shows_only_the_focused_tag_and_dims_unfocused_remote_tasks() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        for title in ["Alpha task", "Beta task"] {
            app.form.values = [title.into(), "work".into()];
            app.form.state = TaskState::InProgress;
            save_form(&mut app, None).unwrap();
        }
        let beta = &mut app
            .tasks
            .iter_mut()
            .find(|view| view.task.description == "Beta task")
            .unwrap()
            .task;
        beta.work.category = crate::work::WorkCategory::Review;
        beta.agent = Some(crate::agent::AgentSession {
            session_id: "remote-session".into(),
            worktree: dir.path().into(),
            name: String::new(),
        });
        let host = if crate::data::local_host() == Some("other") {
            "remote"
        } else {
            "other"
        };
        beta.agent_host = Some(host.into());
        let beta = beta.id;
        app.board_sessions.remote.hosts.insert(
            host.into(),
            HashMap::from([(
                "remote-session".into(),
                Remote {
                    state: "RUN".into(),
                    pin: Vec::new(),
                },
            )]),
        );
        app.toggle_board();
        let mut terminal = Terminal::new(TestBackend::new(150, 25)).unwrap();
        for focus_remote in [false, true] {
            app.selected = app
                .visible_tasks()
                .iter()
                .position(|view| (view.task.id == beta) == focus_remote)
                .unwrap();
            terminal
                .draw(|frame| {
                    layout_columns(&mut app, frame.area(), Some(frame));
                })
                .unwrap();
            let screen = terminal.backend().buffer();
            let labels = screen
                .content()
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>();
            assert_eq!(labels.matches("Work").count(), 1);
            assert_eq!(labels.contains("Reviews"), focus_remote);
            let remote_title = screen
                .content()
                .iter()
                .find(|cell| cell.symbol() == "B")
                .unwrap();
            let faded = paper_color("disabled", Color::DarkGray);
            assert_eq!(remote_title.fg == faded, !focus_remote);
        }
    }
}

fn draw_outlines(frame: &mut Frame, offset: usize, outlines: Vec<(Rect, usize, usize, Color)>) {
    let mut previous = [None; 2];
    for (area, start, height, color) in outlines {
        let width = usize::from(area.width) - 2;
        let page = usize::from(area.height) - 2;
        let end = start + height + 1;
        let top = if previous.contains(&Some((area.x, area.width, start))) {
            ("├", "┤")
        } else {
            ("╭", "╮")
        };
        for (index, (left, right)) in [(start, top), (end, ("╰", "╯"))] {
            if (offset..=offset + page).contains(&index) {
                let y = area.y + 1 + (index - offset) as u16;
                let edge = format!("{left}{}{right}", "─".repeat(width));
                frame.render_widget(
                    Line::from(edge).fg(color),
                    Rect::new(area.x, y, area.width, 1),
                );
            }
        }
        for index in start.max(offset)..(start + height).min(offset + page) {
            let y = area.y + 2 + (index - offset) as u16;
            for x in [area.x, area.right() - 1] {
                frame.render_widget(Line::from("│").fg(color), Rect::new(x, y, 1, 1));
            }
        }
        previous.rotate_right(1);
        previous[0] = Some((area.x, area.width, end));
    }
}
