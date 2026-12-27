use std::{collections::HashMap, io, ops::Range, path::PathBuf, sync::OnceLock};

use anyhow::Result;
use crossterm::{
    event::{
        self, DisableBracketedPaste, EnableBracketedPaste, Event as TerminalEvent, KeyCode,
        KeyEvent, KeyEventKind, KeyModifiers,
    },
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
    SynchronizedUpdate,
};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Constraint, Flex, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Cell, Paragraph, Row, Table, TableState},
    Frame, Terminal,
};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};
use uuid::Uuid;

use crate::data::{
    append_event, append_events, load_tasks, new_envelope, sorted_task_views, Event, TaskStatus,
    TaskView,
};

use crate::icons::icon;
use crate::improve::ImproveCategory;
use crate::state::TaskState;
use crate::work::{WorkCategory, WorkDetails};

mod agent;
mod board;
mod clipboard;
mod hyperlinks;
mod pr_titles;
mod references;
mod templates;
mod title_lookup;
mod work_view;
use hyperlinks::{jira_links, pr_links, Hyperlink, Reference};
use work_view::draw_dashboard;

static PAPER: OnceLock<HashMap<String, Color>> = OnceLock::new();

fn paper_color(name: &str, fallback: Color) -> Color {
    PAPER
        .get()
        .and_then(|colors| colors.get(name))
        .copied()
        .unwrap_or(fallback)
}

pub fn run(
    path: PathBuf,
    pi_session: Option<&str>,
    review_task: Option<Uuid>,
    desk_size: Option<(u16, u16)>,
) -> Result<()> {
    PAPER.get_or_init(|| {
        std::env::var_os("HOME")
            .and_then(|home| {
                std::fs::read(PathBuf::from(home).join(".config/paper/colors.json")).ok()
            })
            .and_then(|data| serde_json::from_slice::<HashMap<String, String>>(&data).ok())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(name, hex)| Some((name, hex.parse().ok()?)))
            .collect()
    });
    let mut app = App::new(path)?;
    if let Some(id) = review_task {
        app.focus_task(id);
    } else if let Some(session) = pi_session {
        app.open_linked_task(session);
    }
    let open_board = if pi_session.is_some() || review_task.is_some() {
        app.selected_task()
            .is_some_and(|t| board::eligible(&t.task))
    } else {
        app.visible_tasks().iter().any(|t| board::eligible(&t.task))
    };
    if open_board {
        app.toggle_board();
    }
    if let Some(path) = pr_titles::default_path() {
        app.pr_titles = pr_titles::Cache::load(path);
    }
    if let Some((width, height)) = desk_size {
        println!("{}", board::popup_height(&mut app, width, height));
        return Ok(());
    }
    enable_raw_mode()?;
    let cleanup = TerminalCleanup;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableBracketedPaste)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(stdout))?;
    let result = run_app(&mut terminal, app);
    let cursor_result = terminal.show_cursor();
    drop(terminal);
    drop(cleanup);
    result?;
    cursor_result?;
    Ok(())
}

struct TerminalCleanup;

impl Drop for TerminalCleanup {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), DisableBracketedPaste, LeaveAlternateScreen);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DashboardView {
    Pending,
    State(TaskState),
    Done,
}

impl DashboardView {
    fn from_status(status: TaskStatus) -> Self {
        if status == TaskStatus::Completed {
            Self::Done
        } else {
            Self::Pending
        }
    }

    fn cycle(self, backwards: bool) -> Self {
        let views = [
            Self::Pending,
            Self::State(TaskState::None),
            Self::State(TaskState::Next),
            Self::State(TaskState::InProgress),
            Self::State(TaskState::Waiting),
            Self::Done,
        ];
        let index = views.iter().position(|&view| view == self).unwrap();
        let step = if backwards { views.len() - 1 } else { 1 };
        views[(index + step) % views.len()]
    }
}

struct App {
    path: PathBuf,
    tasks: Vec<TaskView>,
    selected: usize,
    merge_ids: Vec<Uuid>,
    selected_line: usize,
    row_heights: Vec<usize>,
    half_page: usize,
    list_prefix: Option<char>,
    move_count: usize,
    note_files: Vec<PathBuf>,
    table_state: TableState,
    center_selected_task: bool,
    expanded_details: Option<Uuid>,
    view: DashboardView,
    board: Option<board::Board>,
    board_sessions: board::Sessions,
    filter: String,
    project: Option<&'static str>,
    work_category: Option<WorkCategory>,
    improve_category: Option<ImproveCategory>,
    state_selected: usize,
    project_selected: usize,
    input: String,
    form: Form,
    initial_form: Form,
    template_selected: usize,
    quick_add: Option<templates::QuickAdd>,
    agent_form: agent::AgentForm,
    agents: agent::Sessions,
    close_target: Option<crate::agent::CloseTarget>,
    review_cleanup: Option<crate::agent::Cleanup>,
    pr_titles: pr_titles::Cache,
    hyperlinks: Vec<Hyperlink>,
    clipboard: Option<String>,
    mode: Mode,
    help_return: Mode,
}

fn accent() -> Color {
    paper_color("teal", Color::Indexed(109))
}
const PROJECTS: &[&str] = &[
    "",
    "improve",
    "work",
    "code",
    "note",
    "read",
    "opensource",
    "recurring",
];
const PROJECT_FIELD: usize = 1;
const STATE_FIELD: usize = 2;
const LINKS_FIELD: usize = 3;
const CATEGORY_FIELD: usize = 4;
const TITLE_FIELD: usize = 5;
const CADENCE_FIELD: usize = 6;
const TASK_FIELDS: [UiField; 6] = [
    UiField::Description,
    UiField::Project,
    UiField::State,
    UiField::Links,
    UiField::Category,
    UiField::Title,
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Category {
    Work(WorkCategory),
    Improve(ImproveCategory),
    Uncategorized,
}

impl Category {
    fn label(self) -> &'static str {
        match self {
            Self::Work(category) => category.label(),
            Self::Improve(category) => category.label(),
            Self::Uncategorized => "Uncategorized",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Work(WorkCategory::Feature) => "Build, fix or investigate",
            Self::Work(WorkCategory::Review) => "Review PRs or design docs; track replies",
            Self::Work(WorkCategory::Design) => "Explore ideas or learn",
            Self::Work(WorkCategory::Administrative) => "Tickets, messages, housekeeping",
            Self::Work(WorkCategory::Uncategorized) => "Decide later",
            _ => "",
        }
    }
}

#[derive(Clone, Copy)]
enum UiField {
    Title,
    Description,
    Project,
    State,
    Links,
    Agent,
    Category,
    Cadence,
}

impl UiField {
    fn label(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Description => "Description",
            Self::Project => "Project",
            Self::State => "State",
            Self::Links => "Useful links",
            Self::Agent => "Agent",
            Self::Category => "Category",
            Self::Cadence => "Cadence",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Title => icon("td_fields", "title"),
            Self::Description => icon("td_fields", "description"),
            Self::Project => icon("links", "folder"),
            Self::State => icon("td_fields", "state"),
            Self::Links => icon("td_fields", "useful_links"),
            Self::Agent => icon("td_fields", "agent_settings"),
            Self::Category => " ",
            Self::Cadence => project_entry("recurring"),
        }
    }
}

fn enum_style(field: usize, value: &str) -> Style {
    match (field, value) {
        (_, "") => Style::default().fg(paper_color("muted", Color::Indexed(244))),
        (1, _) => Style::default().fg(paper_color("green", Color::Rgb(62, 113, 73))),
        _ => Style::default(),
    }
}

fn state_name(state: TaskState) -> &'static str {
    match state {
        TaskState::None => "Backlog",
        TaskState::Next => "Next",
        TaskState::InProgress => "Doing",
        TaskState::Waiting => "On hold",
    }
}

fn state_icon(state: TaskState) -> &'static str {
    match state {
        TaskState::None => icon("td_workflow", "backlog"),
        TaskState::Next => icon("td_workflow", "next"),
        TaskState::InProgress => icon("td_workflow", "doing"),
        TaskState::Waiting => icon("td_workflow", "on_hold"),
    }
}

fn project_entry(project: &str) -> &str {
    match project {
        "work" => icon("td_projects", "work"),
        "improve" => icon("td_projects", "improve"),
        "code" => icon("td_projects", "code"),
        "note" => icon("td_projects", "note"),
        "read" => icon("td_projects", "read"),
        "opensource" => icon("td_projects", "open_source"),
        "recurring" => icon("activity", "recurring"),
        "" => icon("status", "unlinked"),
        name => name,
    }
}

fn project_name(project: &str) -> &str {
    match project {
        "improve" => "Improve",
        "work" => "Work",
        "code" => "Code",
        "note" => "Note",
        "read" => "Read",
        "opensource" => "Open source",
        "recurring" => "Recurring",
        "" => "No project",
        name => name,
    }
}

fn project_shortcut(project: &str) -> char {
    if project == "recurring" {
        'u'
    } else {
        project.chars().next().unwrap_or('-')
    }
}

fn project_heading(project: Option<&str>) -> String {
    let Some(project) = project else {
        return format!("{} All projects", UiField::Project.icon());
    };
    if PROJECTS.contains(&project) {
        format!("{} {}", project_entry(project), project_name(project))
    } else {
        project.to_owned()
    }
}

fn project_row_style(project: &str) -> Style {
    let background = match project {
        "improve" => paper_color("green_wash", Color::Rgb(230, 237, 219)),
        "work" => paper_color("blue_wash", Color::Rgb(226, 234, 240)),
        "code" => paper_color("teal_wash", Color::Rgb(236, 228, 241)),
        "note" => paper_color("amber_wash", Color::Rgb(244, 233, 213)),
        "read" => paper_color("surface", Color::Rgb(244, 227, 222)),
        "opensource" => paper_color("surface_alt", Color::Rgb(220, 237, 232)),
        "recurring" => paper_color("red_wash", Color::Rgb(248, 235, 230)),
        _ => return Style::default(),
    };
    Style::default()
        .bg(background)
        .fg(paper_color("ink", Color::Rgb(76, 91, 98)))
}

fn task_row_style(project: &str, index: usize) -> Style {
    let style = project_row_style(project);
    match style.bg {
        Some(Color::Rgb(r, g, b)) if index % 2 == 1 => style.bg(Color::Rgb(
            r.saturating_sub(8),
            g.saturating_sub(8),
            b.saturating_sub(8),
        )),
        _ => style,
    }
}

#[derive(Clone, Default)]
struct Form {
    values: [String; 2],
    title: String,
    state: TaskState,
    active: usize,
    cursor: usize,
    insert: bool,
    motions: TextMotions,
    work: WorkDetails,
    improve_category: ImproveCategory,
    cadence: Option<crate::data::Cadence>,
    references: Option<references::ReferenceEditor>,
}

impl Form {
    fn has_changes(&self, initial: &Self) -> bool {
        self.values != initial.values
            || self.title != initial.title
            || self.state != initial.state
            || self.cadence != initial.cadence
            || self.work != initial.work
            || (self.values[1] == "improve" && self.improve_category != initial.improve_category)
    }

    fn options(&self) -> &[&str] {
        match self.active {
            PROJECT_FIELD => PROJECTS,
            _ => &[],
        }
    }

    fn categories(&self) -> Vec<Category> {
        match self.values[PROJECT_FIELD].as_str() {
            "work" => WorkCategory::ALL.into_iter().map(Category::Work).collect(),
            "improve" => ImproveCategory::ALL
                .into_iter()
                .map(Category::Improve)
                .collect(),
            _ => vec![Category::Uncategorized],
        }
    }

    fn category(&self) -> Category {
        match self.values[PROJECT_FIELD].as_str() {
            "work" => Category::Work(self.work.category),
            "improve" => Category::Improve(self.improve_category),
            _ => Category::Uncategorized,
        }
    }

    fn set_category(&mut self, category: Category) {
        match category {
            Category::Work(value) => self.work.category = value,
            Category::Improve(value) => self.improve_category = value,
            Category::Uncategorized => {}
        }
    }
    fn focus(&mut self, active: usize) {
        self.active = active;
        self.insert = false;
        self.motions.pending = None;
        self.cursor = 0;
    }

    fn is_text(&self) -> bool {
        self.active == 0 || self.active == TITLE_FIELD
    }

    fn editing_mode(&self) -> &'static str {
        if !self.is_text() {
            "SELECT"
        } else if self.insert {
            "INSERT"
        } else {
            "NORMAL"
        }
    }

    fn text(&self) -> &str {
        if self.active == TITLE_FIELD {
            &self.title
        } else {
            &self.values[0]
        }
    }

    fn choose(&mut self, forward: bool) {
        if self.active == CATEGORY_FIELD {
            let options = self.categories();
            let index = options
                .iter()
                .position(|value| *value == self.category())
                .unwrap();
            let step = if forward { 1 } else { options.len() - 1 };
            self.set_category(options[(index + step) % options.len()]);
            return;
        }
        if self.active == STATE_FIELD {
            let options = TaskState::ALL;
            let index = options
                .iter()
                .position(|value| *value == self.state)
                .unwrap_or(0);
            self.state =
                options[(index + if forward { 1 } else { options.len() - 1 }) % options.len()];
            return;
        }
        let options = self.options();
        let index = options
            .iter()
            .position(|value| *value == self.values[self.active])
            .unwrap_or(0);
        let next = (index + if forward { 1 } else { options.len() - 1 }) % options.len();
        self.values[self.active] = options[next].to_string();
    }

    fn handle_choice_key(&mut self, key: KeyCode) {
        match key {
            KeyCode::Char(ch @ '1'..='9') if self.active == CATEGORY_FIELD => {
                if let Some(category) = self.categories().get((ch as u8 - b'1') as usize).copied() {
                    self.set_category(category);
                }
            }
            KeyCode::Down if self.active == PROJECT_FIELD => self.choose(true),
            KeyCode::Up if self.active == PROJECT_FIELD => self.choose(false),
            KeyCode::Down | KeyCode::Char('j')
                if matches!(self.active, STATE_FIELD | CATEGORY_FIELD) =>
            {
                self.choose(true);
            }
            KeyCode::Up | KeyCode::Char('k')
                if matches!(self.active, STATE_FIELD | CATEGORY_FIELD) =>
            {
                self.choose(false);
            }
            KeyCode::Right | KeyCode::Char(' ') => self.choose(true),
            KeyCode::Char(ch) if self.active == STATE_FIELD => {
                if let Some(state) = TaskState::ALL
                    .into_iter()
                    .find(|state| state_shortcut(*state).eq_ignore_ascii_case(&ch))
                {
                    self.state = state;
                }
            }
            KeyCode::Left => self.choose(false),
            KeyCode::Backspace | KeyCode::Delete | KeyCode::Char('-')
                if self.active == PROJECT_FIELD =>
            {
                self.values[self.active].clear();
            }
            KeyCode::Char(ch) if self.active == PROJECT_FIELD => {
                if let Some(value) = self
                    .options()
                    .iter()
                    .find(|value| project_shortcut(value).eq_ignore_ascii_case(&ch))
                {
                    self.values[self.active] = value.to_string();
                } else if matches!(ch, 'h' | 'l') {
                    self.choose(ch == 'l');
                }
            }
            KeyCode::Char('h' | 'l') => self.choose(true),
            _ => {}
        }
    }

    fn edit_description(&mut self, key: KeyCode) {
        let is_title = self.active == TITLE_FIELD;
        let text = if is_title {
            &mut self.title
        } else {
            &mut self.values[0]
        };
        let key = match key {
            KeyCode::Char('\r' | '\n' | '\t') if is_title => KeyCode::Char(' '),
            key => key,
        };
        edit_text(
            text,
            &mut self.cursor,
            &mut self.insert,
            &mut self.motions,
            key,
            !is_title,
        );
    }
}

#[derive(Clone, Copy)]
enum TextCommand {
    Delete,
    Find { forward: bool },
}

#[derive(Clone, Default)]
struct TextMotions {
    pending: Option<TextCommand>,
    last_find: Option<(char, bool)>,
}

impl TextMotions {
    fn is_finding(&self) -> bool {
        matches!(self.pending, Some(TextCommand::Find { .. }))
    }
}

const FIND_SHORTCUT: (&str, &str) = ("f / F / ;", "Find next/previous character on line / repeat");

fn edit_text(
    text: &mut String,
    cursor: &mut usize,
    insert: &mut bool,
    motions: &mut TextMotions,
    key: KeyCode,
    multiline: bool,
) {
    if *insert {
        match key {
            KeyCode::Char(ch) => {
                text.insert(*cursor, ch);
                *cursor += ch.len_utf8();
            }
            KeyCode::Enter if multiline => {
                text.insert(*cursor, '\n');
                *cursor += 1;
            }
            KeyCode::Left => *cursor = previous(text, *cursor),
            KeyCode::Right => *cursor = next(text, *cursor),
            KeyCode::Up | KeyCode::Down => {
                *cursor = adjacent_line(text, *cursor, key == KeyCode::Down);
            }
            KeyCode::Home => *cursor = 0,
            KeyCode::End => *cursor = text.len(),
            KeyCode::Backspace => {
                let start = previous(text, *cursor);
                text.drain(start..*cursor);
                *cursor = start;
            }
            KeyCode::Delete => {
                text.drain(*cursor..next(text, *cursor));
            }
            _ => {}
        }
        return;
    }
    let pending = motions.pending.take();
    if let Some(TextCommand::Find { forward }) = pending {
        if let KeyCode::Char(ch) = key {
            motions.last_find = Some((ch, forward));
            *cursor = find_character(text, *cursor, ch, forward);
            return;
        }
    }
    if matches!(pending, Some(TextCommand::Delete)) {
        let line_end = text[*cursor..]
            .find('\n')
            .map_or(text.len(), |offset| *cursor + offset);
        match key {
            KeyCode::Char('d') => {
                let start = line_start(text, *cursor);
                if line_end < text.len() {
                    text.drain(start..line_end + 1);
                    *cursor = start;
                } else if start > 0 {
                    text.truncate(start - 1);
                    *cursor = line_start(text, text.len());
                } else {
                    text.clear();
                    *cursor = 0;
                }
            }
            KeyCode::Char('w') => {
                let end = next_word(&text[..line_end], *cursor);
                text.drain(*cursor..end);
            }
            _ => {}
        }
        if matches!(key, KeyCode::Char('d' | 'w')) {
            *cursor = (*cursor).min(previous(text, text.len()));
            return;
        }
    }
    match key {
        KeyCode::Char('d') => motions.pending = Some(TextCommand::Delete),
        KeyCode::Char('f' | 'F') => {
            motions.pending = Some(TextCommand::Find {
                forward: key == KeyCode::Char('f'),
            });
            return;
        }
        KeyCode::Char(';') => {
            if let Some((ch, forward)) = motions.last_find {
                *cursor = find_character(text, *cursor, ch, forward);
            }
            return;
        }
        KeyCode::Char('o') if multiline => {
            let end = text[*cursor..]
                .find('\n')
                .map_or(text.len(), |offset| *cursor + offset);
            text.insert(end, '\n');
            *cursor = end + 1;
            *insert = true;
        }
        KeyCode::Char('O') if multiline => {
            *cursor = line_start(text, *cursor);
            text.insert(*cursor, '\n');
            *insert = true;
        }
        KeyCode::Char('i') => *insert = true,
        KeyCode::Char('a') => {
            *cursor = next(text, *cursor);
            *insert = true;
        }
        KeyCode::Char('I') => {
            *cursor = 0;
            *insert = true;
        }
        KeyCode::Char('A') => {
            *cursor = text.len();
            *insert = true;
        }
        KeyCode::Up | KeyCode::Down | KeyCode::Char('j' | 'k') => {
            *cursor = adjacent_line(
                text,
                *cursor,
                matches!(key, KeyCode::Down | KeyCode::Char('j')),
            );
            return;
        }
        KeyCode::Left | KeyCode::Char('h') => *cursor = previous(text, *cursor),
        KeyCode::Right | KeyCode::Char('l') => *cursor = next(text, *cursor),
        KeyCode::Home | KeyCode::Char('0') => *cursor = 0,
        KeyCode::End | KeyCode::Char('$') => *cursor = previous(text, text.len()),
        KeyCode::Char('w') => *cursor = next_word(text, *cursor),
        KeyCode::Char('e') => *cursor = word_end(text, *cursor),
        KeyCode::Char('b') => {
            *cursor = previous(text, *cursor);
            while *cursor > 0 && text[*cursor..].starts_with(char::is_whitespace) {
                *cursor = previous(text, *cursor);
            }
            let kind = text[*cursor..].chars().next().map(word_kind);
            while *cursor > 0
                && text[previous(text, *cursor)..]
                    .chars()
                    .next()
                    .map(word_kind)
                    == kind
            {
                *cursor = previous(text, *cursor);
            }
        }
        KeyCode::Char('x') | KeyCode::Delete => {
            text.drain(*cursor..next(text, *cursor));
        }
        _ => {}
    }
    if !*insert {
        *cursor = (*cursor).min(previous(text, text.len()));
    }
}

fn open_reference_editor(form: &mut Form) {
    if form.references.is_none() {
        form.references = Some(references::ReferenceEditor::new(&form.work));
    }
}

fn handle_reference_key(form: &mut Form, key: KeyCode) {
    if form.references.as_mut().unwrap().key(key) {
        form.references.take().unwrap().apply(&mut form.work);
        if matches!(key, KeyCode::Tab | KeyCode::BackTab) {
            form.active = if key == KeyCode::Tab {
                (form.active + 1) % TASK_FIELDS.len()
            } else {
                form.active - 1
            };
        }
        form.insert = false;
        form.cursor = if form.insert { form.text().len() } else { 0 };
    }
}

fn previous(text: &str, cursor: usize) -> usize {
    text[..cursor]
        .char_indices()
        .next_back()
        .map_or(0, |(index, _)| index)
}

fn next(text: &str, cursor: usize) -> usize {
    cursor + text[cursor..].chars().next().map_or(0, char::len_utf8)
}

fn line_start(text: &str, cursor: usize) -> usize {
    text[..cursor].rfind('\n').map_or(0, |index| index + 1)
}

fn find_character(text: &str, cursor: usize, ch: char, forward: bool) -> usize {
    if forward {
        let rest = text[cursor..].split('\n').next().unwrap_or_default();
        let start = next(rest, 0);
        rest[start..]
            .find(ch)
            .map_or(cursor, |i| cursor + start + i)
    } else {
        let start = line_start(text, cursor);
        text[start..cursor].rfind(ch).map_or(cursor, |i| start + i)
    }
}

fn adjacent_line(text: &str, cursor: usize, down: bool) -> usize {
    let start = line_start(text, cursor);
    let column = text[start..cursor].chars().count();
    let (target, end) = if down {
        let Some(newline) = text[cursor..].find('\n') else {
            return cursor;
        };
        let target = cursor + newline + 1;
        let end = text[target..]
            .find('\n')
            .map_or(text.len(), |offset| target + offset);
        (target, end)
    } else {
        let Some(end) = start.checked_sub(1) else {
            return cursor;
        };
        (line_start(text, end), end)
    };
    text[target..end]
        .char_indices()
        .nth(column)
        .map_or(end, |(offset, _)| target + offset)
}

fn next_word(text: &str, mut cursor: usize) -> usize {
    let kind = text[cursor..].chars().next().map(word_kind);
    while cursor < text.len() && text[cursor..].chars().next().map(word_kind) == kind {
        cursor = next(text, cursor);
    }
    while text[cursor..].starts_with(char::is_whitespace) {
        cursor = next(text, cursor);
    }
    cursor
}

fn word_end(text: &str, cursor: usize) -> usize {
    let mut cursor = next(text, cursor);
    while text[cursor..].starts_with(char::is_whitespace) {
        cursor = next(text, cursor);
    }
    let kind = text[cursor..].chars().next().map(word_kind);
    while let Some(ch) = text[next(text, cursor)..].chars().next() {
        if Some(word_kind(ch)) != kind {
            break;
        }
        cursor = next(text, cursor);
    }
    cursor
}

fn word_kind(ch: char) -> u8 {
    if ch.is_whitespace() {
        0
    } else if ch.is_alphanumeric() || ch == '_' {
        1
    } else {
        2
    }
}

#[derive(Clone, Copy)]
enum Mode {
    Normal,
    Templates,
    QuickAdd,
    Agent,
    Form(Option<Uuid>),
    Command(Option<Uuid>),
    ConfirmDiscard(Option<Uuid>),
    ConfirmDone(Uuid),
    ConfirmDelete(Uuid),
    ReadOnly { merging: bool },
    ConfirmQuickReview(Uuid),
    Merge,
    Search,
    Project,
    State,
    Notes(usize),
    Help(u16),
}

type ShortcutHelp = (&'static str, &'static [(&'static str, &'static str)], bool);

impl App {
    fn shortcut_help(&self, mode: Mode) -> Option<ShortcutHelp> {
        let form = match mode {
            Mode::Form(_) => &self.form,
            Mode::QuickAdd => self.quick_add.as_ref()?.help_form()?,
            Mode::Normal => {
                return Some((
                    " Dashboard shortcuts ",
                    work_view::DASHBOARD_SHORTCUTS,
                    false,
                ));
            }
            Mode::Agent => {
                return Some((
                    " Agent settings shortcuts ",
                    agent::SHORTCUTS,
                    self.agent_form.expects_character(),
                ));
            }
            _ => return None,
        };
        if let Some(editor) = &form.references {
            return Some((
                " Useful links shortcuts ",
                references::SHORTCUTS,
                editor.expects_character(),
            ));
        }
        Some((
            " Task form shortcuts ",
            &[
                ("Tab / Shift-Tab", "Move between fields"),
                ("i / Esc", "Insert text / return to Normal mode"),
                ("w / b / e", "Move by word in Normal mode"),
                FIND_SHORTCUT,
                (
                    "j / k / o / O",
                    "Move between lines / open a line below or above",
                ),
                (
                    "Enter",
                    "Add a description line, open links, or advance a choice",
                ),
                ("↑ / ↓", "Move between lines or choices"),
                (":wq / :q!", "Save / discard in Normal mode"),
                ("Esc", "Cancel from Normal mode"),
            ],
            form.is_text() && (form.insert || form.motions.is_finding()),
        ))
    }

    fn new(path: PathBuf) -> Result<Self> {
        let mut app = Self {
            path,
            tasks: Vec::new(),
            selected: 0,
            merge_ids: Vec::new(),
            selected_line: 0,
            row_heights: Vec::new(),
            half_page: 1,
            list_prefix: None,
            move_count: 0,
            note_files: Vec::new(),
            table_state: TableState::default(),
            center_selected_task: false,
            expanded_details: None,
            view: DashboardView::Pending,
            board: None,
            board_sessions: board::Sessions::default(),
            filter: String::new(),
            project: None,
            work_category: None,
            improve_category: None,
            state_selected: 0,
            project_selected: 0,
            input: String::new(),
            form: Form::default(),
            initial_form: Form::default(),
            template_selected: 0,
            quick_add: None,
            agent_form: agent::AgentForm::default(),
            agents: agent::Sessions::default(),
            close_target: None,
            review_cleanup: None,
            pr_titles: pr_titles::Cache::default(),
            hyperlinks: Vec::new(),
            clipboard: None,
            mode: Mode::Normal,
            help_return: Mode::Normal,
        };
        app.reload()?;
        app.focus_dashboard_start();
        Ok(app)
    }

    fn open_linked_task(&mut self, session: &str) {
        if let Ok(Some(task)) =
            crate::agent::linked_task(session, self.tasks.iter().map(|view| &view.task))
        {
            self.focus_task(task.id);
        }
    }

    fn focus_task(&mut self, id: Uuid) {
        let Some(task) = self
            .tasks
            .iter()
            .map(|view| &view.task)
            .find(|task| task.id == id && task.status != TaskStatus::Deleted)
        else {
            return;
        };
        let status = task.status;
        let project = if board::eligible(task) {
            PROJECTS
                .iter()
                .copied()
                .find(|&p| Some(p) == task.project.as_deref())
        } else {
            None
        };
        self.select_project(project);
        self.view = DashboardView::from_status(status);
        self.selected = self
            .visible_tasks()
            .iter()
            .position(|view| view.task.id == id)
            .expect("linked task is visible");
        self.center_selected_task = true;
    }

    fn reload(&mut self) -> Result<()> {
        self.tasks = sorted_task_views(load_tasks(&self.path)?.into_values());
        self.reload_remote();
        self.selected_line = 0;
        self.selected = self
            .selected
            .min(self.visible_tasks().len().saturating_sub(1));
        Ok(())
    }

    fn follow_selection(&mut self, id: Option<Uuid>) {
        if let Some(index) = self
            .visible_tasks()
            .iter()
            .position(|view| Some(view.task.id) == id)
        {
            self.selected = index;
        }
    }

    fn reload_and_follow(&mut self, id: Uuid) -> Result<()> {
        self.reload()?;
        self.follow_selection(Some(id));
        Ok(())
    }

    fn active_filter(&self) -> &str {
        if matches!(self.mode, Mode::Search) {
            self.input.trim()
        } else {
            &self.filter
        }
    }

    fn reset_selection(&mut self) {
        if let Some(board) = &mut self.board {
            board.empty = None;
            board.offsets = [0; 3];
        }
        self.selected = 0;
        self.selected_line = 0;
        self.table_state = TableState::default();
    }

    fn visible_tasks(&self) -> Vec<&TaskView> {
        let filter = self.active_filter().to_ascii_lowercase();
        let now = OffsetDateTime::now_utc();
        let cutoff = now - time::Duration::days(1);
        let mut tasks: Vec<_> =
            self.tasks
                .iter()
                .filter(|view| {
                    let matches_view = match self.view {
                        _ if self.board.is_some() => board::eligible(&view.task),
                        DashboardView::Pending => {
                            view.task.status == TaskStatus::Pending
                                || (view.task.status == TaskStatus::Completed
                                    && view.task.completed_at.as_deref().is_some_and(|at| {
                                        OffsetDateTime::parse(at, &Rfc3339)
                                            .is_ok_and(|at| at > cutoff && at <= now)
                                    }))
                        }
                        DashboardView::State(state) => {
                            view.task.status == TaskStatus::Pending && view.task.state == state
                        }
                        DashboardView::Done => view.task.status == TaskStatus::Completed,
                    };
                    matches_view
                        && self.project.is_none_or(|project| {
                            view.task.project.as_deref().unwrap_or_default() == project
                        })
                        && (self.project != Some("improve")
                            || self
                                .improve_category
                                .is_none_or(|category| view.task.improve_category == category))
                        && (self.project != Some("work")
                            || self
                                .work_category
                                .is_none_or(|category| view.task.work.category == category))
                        && (view
                            .task
                            .title
                            .as_ref()
                            .is_some_and(|title| title.to_ascii_lowercase().contains(&filter))
                            || view.task.description.to_ascii_lowercase().contains(&filter)
                            || (self.project == Some("work")
                                && ([
                                    &view.task.work.jira,
                                    &view.task.work.prs,
                                    &view.task.work.design_docs,
                                    &view.task.work.notes,
                                ]
                                .iter()
                                .any(|value| value.to_ascii_lowercase().contains(&filter))
                                    || pr_links(&view.task.work.prs)
                                        .iter()
                                        .any(|reference| reference.label.contains(&filter))))
                            || view.task.project.as_deref().is_some_and(|project| {
                                project.to_ascii_lowercase().contains(&filter)
                            }))
                })
                .collect();
        if self.board.is_none() && self.view == DashboardView::Done {
            tasks.sort_by_cached_key(|view| {
                let completed = view
                    .task
                    .completed_at
                    .as_deref()
                    .and_then(|at| OffsetDateTime::parse(at, &Rfc3339).ok());
                (std::cmp::Reverse(completed), view.task.id)
            });
        } else {
            tasks.sort_by_key(|view| {
                (
                    self.board
                        .as_ref()
                        .map(|board| board.rank(&view.task, &self.board_sessions)),
                    view.task.status != TaskStatus::Completed,
                    view.task.cadence.is_none(),
                    !view.task.is_pinned_pending(),
                )
            });
        }
        tasks
    }

    fn fetches_link_titles(&self) -> bool {
        matches!(self.project, Some("work" | "read" | "improve"))
    }

    fn update_pr_titles(&mut self) -> bool {
        let urls: Vec<_> =
            if self.fetches_link_titles() && matches!(self.mode, Mode::Normal | Mode::State) {
                self.visible_tasks()
                    .iter()
                    .flat_map(|view| references::title_links(&view.task.work))
                    .map(|reference| reference.url)
                    .collect()
            } else {
                Vec::new()
            };
        self.pr_titles.update(urls)
    }

    fn focus_dashboard_start(&mut self) {
        self.reset_selection();
        self.center_selected_task = false;
        if self.view == DashboardView::Pending {
            let first_pending = self
                .visible_tasks()
                .iter()
                .position(|view| view.task.status == TaskStatus::Pending);
            if let Some(index) = first_pending {
                self.selected = index;
                self.center_selected_task = true;
            }
        }
    }

    fn select_project(&mut self, project: Option<&'static str>) {
        let selected = if self.board.is_some() && self.project.is_some() && project.is_none() {
            self.selected_task().map(|view| view.task.id)
        } else {
            None
        };
        self.project = project;
        self.work_category = None;
        self.improve_category = None;
        self.mode = Mode::Normal;
        self.focus_dashboard_start();
        if selected.is_some() {
            self.follow_selection(selected);
        }
        self.row_heights.clear();
    }

    fn status_name(&self) -> &'static str {
        match self.view {
            DashboardView::Pending => "Pending",
            DashboardView::State(state) => state_name(state),
            DashboardView::Done => "Done",
        }
    }

    fn status_label(&self) -> Span<'static> {
        let style = match self.view {
            DashboardView::Pending => Style::default()
                .fg(paper_color("amber", Color::Rgb(111, 74, 21)))
                .bg(paper_color("amber_wash", Color::Rgb(239, 216, 164))),
            DashboardView::State(state) => work_view::state_style(state),
            DashboardView::Done => work_view::task_done_style(),
        };
        Span::styled(
            format!(" {} ", self.status_name()),
            style.add_modifier(Modifier::BOLD),
        )
    }

    fn move_half_page(&mut self, down: bool) {
        if self.board.is_some() {
            self.board_page(down);
            return;
        }
        let current =
            self.row_heights.iter().take(self.selected).sum::<usize>() + self.selected_line;
        let target = if down {
            current
                .saturating_add(self.half_page)
                .min(self.row_heights.iter().sum::<usize>().saturating_sub(1))
        } else {
            current.saturating_sub(self.half_page)
        };
        let mut remaining = target;
        for (index, height) in self.row_heights.iter().enumerate() {
            if remaining < *height {
                self.selected = index;
                self.selected_line = remaining;
                break;
            }
            remaining -= height;
        }
    }

    fn selected_task(&self) -> Option<&TaskView> {
        if self.board.as_ref().is_some_and(|b| b.empty.is_some()) {
            return None;
        }
        self.visible_tasks().get(self.selected).copied()
    }
}

fn run_app(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>, mut app: App) -> Result<()> {
    use io::Write;
    let mut link_painter = hyperlinks::LinkPainter::default();
    let mut redraw = true;
    loop {
        let saving = app
            .quick_add
            .as_ref()
            .is_some_and(templates::QuickAdd::is_saving);
        templates::poll(&mut app)?;
        redraw |= saving
            != app
                .quick_add
                .as_ref()
                .is_some_and(templates::QuickAdd::is_saving);
        let today = OffsetDateTime::now_utc().date();
        let next_repeat = app
            .tasks
            .iter()
            .filter_map(|view| view.task.waiting_until)
            .min();
        if next_repeat.is_some_and(|date| date <= today) {
            if let Some(id) = app.selected_task().map(|view| view.task.id) {
                app.reload_and_follow(id)?;
            } else {
                app.reload()?;
            }
            redraw = true;
        }
        redraw |= app.update_pr_titles();
        let has_agents = app.tasks.iter().any(|view| view.task.agent.is_some());
        redraw |= app.refresh_agents(has_agents);
        if redraw {
            // Present the frame and its OSC 8 links together, even across backend flushes.
            io::stdout().sync_update(|out| -> io::Result<()> {
                let painted = terminal.draw(|frame| draw(frame, &mut app))?;
                out.write_all(&link_painter.encode(painted.buffer, &app.hyperlinks)?)
            })??;
            redraw = false;
        }
        let wakeup = if app.board_sessions.loading()
            || app.pr_titles.is_loading()
            || app
                .quick_add
                .as_ref()
                .is_some_and(templates::QuickAdd::is_saving)
        {
            Some(std::time::Duration::from_millis(50))
        } else if app.fetches_link_titles() || has_agents {
            Some(std::time::Duration::from_secs(1))
        } else if next_repeat.is_some() {
            Some(std::time::Duration::from_secs(30))
        } else {
            None
        };
        if let Some(wakeup) = wakeup {
            if !event::poll(wakeup)? {
                continue;
            }
        }
        let event = event::read()?;
        redraw = true;
        if let TerminalEvent::Paste(value) = &event {
            if matches!(app.mode, Mode::Agent) {
                agent::paste(&mut app, value);
            } else if matches!(app.mode, Mode::QuickAdd) {
                templates::paste(&mut app, value);
            } else if matches!(app.mode, Mode::Search | Mode::Command(_)) {
                app.input.push_str(value);
                if matches!(app.mode, Mode::Search) {
                    app.reset_selection();
                }
            } else if matches!(app.mode, Mode::Form(_)) {
                if app.form.active == LINKS_FIELD {
                    open_reference_editor(&mut app.form);
                    app.form.references.as_mut().unwrap().paste(value);
                } else if app.form.is_text() && app.form.insert {
                    for ch in value.chars() {
                        app.form.edit_description(KeyCode::Char(ch));
                    }
                }
            }
        }
        if let TerminalEvent::Key(key) = event {
            if key.kind == KeyEventKind::Press {
                let movement = matches!(app.mode, Mode::Normal)
                    && app.list_prefix.is_none()
                    && matches!(
                        key.code,
                        KeyCode::Left
                            | KeyCode::Right
                            | KeyCode::Up
                            | KeyCode::Down
                            | KeyCode::Backspace
                            | KeyCode::PageUp
                            | KeyCode::PageDown
                            | KeyCode::Char('h' | 'j' | 'k' | 'l')
                    );
                let position = |app: &App| {
                    (
                        app.selected,
                        app.selected_line,
                        app.board.as_ref().and_then(|board| board.empty),
                    )
                };
                let before = position(&app);
                if handle_key_event(&mut app, key)? {
                    return Ok(());
                }
                if movement && position(&app) == before {
                    redraw = false;
                    continue;
                }
                if let Some(launch) = app.agent_form.launch_requested.take() {
                    let opened = agent::launch(&mut app, launch, |app| {
                        io::stdout().sync_update(|_| {
                            terminal
                                .draw(|frame| {
                                    draw(frame, app);
                                    agent::draw_preparing(frame);
                                })
                                .map(|_| ())
                        })??;
                        link_painter = hyperlinks::LinkPainter::default();
                        Ok(())
                    })?;
                    if opened && std::env::var("TD_POPUP").is_ok_and(|value| value == "1") {
                        return Ok(());
                    }
                }
                let link_session = std::mem::take(&mut app.agent_form.link_requested);
                let pick_worktree = std::mem::take(&mut app.agent_form.pick_requested);
                if link_session || pick_worktree {
                    disable_raw_mode()?;
                    execute!(
                        terminal.backend_mut(),
                        DisableBracketedPaste,
                        LeaveAlternateScreen
                    )?;
                    if link_session {
                        agent::pick_session(&mut app)?;
                    } else {
                        agent::pick_worktree(&mut app);
                    }
                    execute!(
                        terminal.backend_mut(),
                        EnterAlternateScreen,
                        EnableBracketedPaste
                    )?;
                    enable_raw_mode()?;
                    terminal.clear()?;
                    link_painter = hyperlinks::LinkPainter::default();
                }
                if let Some(description) = app.clipboard.take() {
                    clipboard::copy(terminal.backend_mut(), &description)?;
                }
            }
        }
    }
}

fn open_note_in_tmux(path: &std::path::Path) -> Result<bool> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let status =
        std::process::Command::new(home.join("dotfiles/scripts/open_in_tmux_nvim_pane.sh"))
            .env("TMUX_PANE", std::env::var("TD_SOURCE_PANE")?)
            .arg(path)
            .status()?;
    anyhow::ensure!(
        status.success(),
        "Could not open {} in Neovim",
        path.display()
    );
    Ok(true) // Close the tmux popup to show the window again.
}

fn handle_key_event(app: &mut App, key: KeyEvent) -> Result<bool> {
    let control = key.modifiers.contains(KeyModifiers::CONTROL);
    if app.board.is_some() && matches!(app.mode, Mode::Normal) {
        // Some terminals encode Ctrl-H as Backspace.
        if key.code == KeyCode::Backspace
            || (control && matches!(key.code, KeyCode::Char('h' | 'l')))
        {
            app.list_prefix = None;
            app.move_count = 0;
            app.move_card(
                if key.code == KeyCode::Char('l') {
                    2
                } else {
                    -2
                },
                0,
            );
            return Ok(false);
        }
    }
    if matches!(app.mode, Mode::Normal)
        && (key.code == KeyCode::Null || (control && key.code == KeyCode::Char(' ')))
        && std::env::var_os("TD_SOURCE_PANE").is_some()
    {
        // In a tmux popup the application receives the prefix key.
        app.list_prefix = Some(' ');
        app.move_count = 0;
        return Ok(false);
    }
    if app.list_prefix == Some(' ') && !key.modifiers.is_empty() {
        app.list_prefix = None;
    }
    if control {
        app.list_prefix = None;
        app.move_count = 0;
        if matches!(app.mode, Mode::Agent) {
            app.agent_form.unlink_pending = false;
            match key.code {
                KeyCode::Char('u') => agent::clear_field(app),
                KeyCode::Char('p') => app.agent_form.pick_requested = true,
                _ => {}
            }
        }
        if matches!(app.mode, Mode::Normal | Mode::Merge) {
            match key.code {
                KeyCode::Char('u' | 'U') => app.move_half_page(false),
                KeyCode::Char('d' | 'D') => app.move_half_page(true),
                _ => {}
            }
        }
        return Ok(false);
    }
    handle_key(app, key.code)
}

fn handle_key(app: &mut App, key: KeyCode) -> Result<bool> {
    let list_prefix = app.list_prefix.take();
    let move_count = std::mem::take(&mut app.move_count);
    if matches!(app.mode, Mode::Normal | Mode::Merge) && list_prefix != Some('f') {
        match key {
            KeyCode::Char(digit @ '0'..='9') => {
                app.move_count = move_count
                    .saturating_mul(10)
                    .saturating_add(digit as usize - '0' as usize);
                return Ok(false);
            }
            KeyCode::Esc if move_count > 0 => return Ok(false),
            _ => {}
        }
    }
    if matches!(app.mode, Mode::Normal) && list_prefix == Some(' ') && key == KeyCode::Char('e') {
        app.note_files = app
            .selected_task()
            .map_or_else(Vec::new, |view| references::note_files(&view.task.work));
        if let [path] = app.note_files.as_slice() {
            return open_note_in_tmux(path);
        }
        app.mode = Mode::Notes(0);
        return Ok(false);
    }
    if app
        .shortcut_help(app.mode)
        .is_some_and(|(_, _, text_input)| {
            key == KeyCode::F(1) || (!text_input && key == KeyCode::Char('?'))
        })
    {
        app.help_return = app.mode;
        app.agent_form.unlink_pending = false;
        app.mode = Mode::Help(0);
        return Ok(false);
    }
    if let Mode::ConfirmDone(id) | Mode::ConfirmDelete(id) = app.mode {
        let confirm = matches!(key, KeyCode::Char('y' | 'Y'));
        let keep = matches!(app.mode, Mode::ConfirmDone(_))
            && matches!(key, KeyCode::Char('k' | 'K'))
            && app.review_cleanup.is_some();
        if confirm || keep {
            if matches!(app.mode, Mode::ConfirmDelete(_)) {
                append_event(&app.path, &new_envelope(id, "tui", Event::TaskDeleted)?)?;
            } else if let Some(task) = app.tasks.iter().find(|view| view.task.id == id) {
                let cleanup = if confirm {
                    app.review_cleanup.as_ref()
                } else {
                    None
                };
                crate::agent::complete(
                    &app.path,
                    &task.task,
                    app.close_target.as_ref(),
                    cleanup,
                    "tui",
                )?;
            }
            app.close_target = None;
            app.review_cleanup = None;
            app.reload_and_follow(id)?;
            app.mode = Mode::Normal;
        } else if matches!(
            key,
            KeyCode::Esc | KeyCode::Enter | KeyCode::Char('n' | 'N')
        ) {
            app.close_target = None;
            app.review_cleanup = None;
            app.mode = Mode::Normal;
        }
        return Ok(false);
    }
    if let Mode::ConfirmQuickReview(id) = app.mode {
        match key {
            KeyCode::Char('y' | 'Y') => {
                app.mode = Mode::Normal;
                if app.selected_task().is_some_and(|view| view.task.id == id) {
                    app.agent_form.launch_requested = Some(agent::Launch::Quick);
                }
            }
            KeyCode::Esc | KeyCode::Enter | KeyCode::Char('n' | 'N') => app.mode = Mode::Normal,
            _ => {}
        }
        return Ok(false);
    }
    if matches!(app.mode, Mode::Agent) {
        agent::handle_key(app, key)?;
        return Ok(false);
    }
    let modifies_task = match (app.mode, key) {
        (Mode::Normal, KeyCode::Char('c' | 'C' | 'R' | 'e' | 's' | 'S' | '*' | 'x')) => true,
        (Mode::Normal, KeyCode::Char('d')) => app.board.is_some(),
        (Mode::Normal, KeyCode::Char('m')) => app.board.is_none(),
        (Mode::Merge, KeyCode::Char('m')) => true,
        _ => false,
    };
    if modifies_task
        && app
            .selected_task()
            .is_some_and(|v| v.task.remote_agent().is_some())
    {
        app.mode = Mode::ReadOnly {
            merging: matches!(app.mode, Mode::Merge),
        };
        return Ok(false);
    }
    if matches!(app.mode, Mode::Normal) && key == KeyCode::Char('R') {
        if let Some(task) = app.selected_task().map(|view| &view.task) {
            if crate::agent::review_pr(task).is_some() {
                if task.agent.is_some() {
                    app.mode = Mode::ConfirmQuickReview(task.id);
                } else {
                    app.agent_form.launch_requested = Some(agent::Launch::Quick);
                }
            }
        }
        return Ok(false);
    }
    if matches!(app.mode, Mode::Normal) && matches!(key, KeyCode::Char('c' | 'C')) {
        agent::begin(app, key == KeyCode::Char('C'));
        return Ok(false);
    }
    if key == KeyCode::Char('r') && matches!(app.mode, Mode::Normal) {
        if app.board.is_some() {
            app.sort_board();
        }
        if !app.fetches_link_titles() {
            return Ok(false);
        }
        let urls: Vec<_> = app
            .selected_task()
            .into_iter()
            .flat_map(|view| references::title_links(&view.task.work))
            .map(|reference| reference.url)
            .collect();
        app.pr_titles.refresh(urls);
        return Ok(false);
    }
    if key == KeyCode::Char('y') && matches!(app.mode, Mode::Normal) {
        app.clipboard = app
            .selected_task()
            .map(|view| view.task.text().into_owned());
        return Ok(false);
    }
    match app.mode {
        Mode::Templates | Mode::QuickAdd => {
            templates::handle_key(app, key)?;
            return Ok(false);
        }
        Mode::Form(id) => {
            if app.form.references.is_some() {
                handle_reference_key(&mut app.form, key);
                return Ok(false);
            }
            if app.form.active == LINKS_FIELD
                && (key == KeyCode::Enter || matches!(key, KeyCode::Char(ch) if ch != ':'))
            {
                open_reference_editor(&mut app.form);
                if key != KeyCode::Enter {
                    handle_reference_key(&mut app.form, key);
                }
                return Ok(false);
            }
            if app.form.active == LINKS_FIELD
                && !matches!(
                    key,
                    KeyCode::Esc | KeyCode::Tab | KeyCode::BackTab | KeyCode::Char(':')
                )
            {
                return Ok(false);
            }
            match key {
                KeyCode::Esc if app.form.is_text() && app.form.insert => {
                    app.form.insert = false;
                    app.form.cursor = previous(app.form.text(), app.form.cursor);
                }
                KeyCode::Esc if app.form.motions.pending.take().is_some() => {}
                KeyCode::Esc => {
                    app.mode =
                        if app.merge_ids.len() >= 2 || app.form.has_changes(&app.initial_form) {
                            Mode::ConfirmDiscard(id)
                        } else {
                            Mode::Normal
                        };
                }
                KeyCode::Enter if app.form.active == 0 && app.form.insert => {
                    app.form.edit_description(key);
                }
                KeyCode::Tab | KeyCode::Enter | KeyCode::BackTab => {
                    let count = TASK_FIELDS.len();
                    let active = (app.form.active
                        + if key == KeyCode::BackTab {
                            count - 1
                        } else {
                            1
                        })
                        % count;
                    app.form.focus(active);
                }
                KeyCode::Char(':')
                    if !app.form.is_text()
                        || (!app.form.insert && !app.form.motions.is_finding()) =>
                {
                    app.form.motions.pending = None;
                    app.input = ":".to_string();
                    app.mode = Mode::Command(id);
                }
                _ if app.form.is_text() => app.form.edit_description(key),
                _ => app.form.handle_choice_key(key),
            }
            return Ok(false);
        }
        Mode::Command(id) => {
            match key {
                KeyCode::Esc => app.mode = Mode::Form(id),
                KeyCode::Enter if app.input == ":wq" => save_form(app, id)?,
                KeyCode::Enter if app.input == ":q!" => cancel_form(app),
                KeyCode::Char(ch) => app.input.push(ch),
                KeyCode::Backspace if app.input.len() > 1 => {
                    app.input.pop();
                }
                _ => {}
            }
            return Ok(false);
        }
        Mode::ConfirmDiscard(id) => {
            match key {
                KeyCode::Char('y' | 'Y') => cancel_form(app),
                KeyCode::Char('n' | 'N') | KeyCode::Esc | KeyCode::Enter => {
                    app.mode = Mode::Form(id);
                }
                _ => {}
            }
            return Ok(false);
        }
        Mode::Search => {
            match key {
                KeyCode::Esc => {
                    app.mode = Mode::Normal;
                    app.reset_selection();
                }
                KeyCode::Enter => {
                    app.filter = app.input.trim().to_string();
                    app.mode = Mode::Normal;
                }
                KeyCode::Char(ch) => {
                    app.input.push(ch);
                    app.reset_selection();
                }
                KeyCode::Backspace => {
                    app.input.pop();
                    app.reset_selection();
                }
                _ => {}
            }
            return Ok(false);
        }
        Mode::Project => {
            match key {
                KeyCode::Esc => app.mode = Mode::Normal,
                KeyCode::Enter => {
                    let project = app
                        .project_selected
                        .checked_sub(1)
                        .map(|index| PROJECTS[index]);
                    if project == app.project {
                        app.mode = Mode::Normal;
                    } else {
                        app.select_project(project);
                    }
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    app.project_selected = (app.project_selected + 1) % (PROJECTS.len() + 1);
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    app.project_selected =
                        (app.project_selected + PROJECTS.len()) % (PROJECTS.len() + 1);
                }
                KeyCode::Char('a' | 'A') => app.select_project(None),
                KeyCode::Char('-') => app.select_project(Some("")),
                KeyCode::Char(ch) => {
                    if let Some(project) = PROJECTS
                        .iter()
                        .find(|project| project_shortcut(project).eq_ignore_ascii_case(&ch))
                    {
                        app.select_project(Some(project));
                    }
                }
                _ => {}
            }
            return Ok(false);
        }
        Mode::Notes(selected) => {
            match key {
                KeyCode::Esc => app.mode = Mode::Normal,
                KeyCode::Down | KeyCode::Char('j') if selected + 1 < app.note_files.len() => {
                    app.mode = Mode::Notes(selected + 1);
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    app.mode = Mode::Notes(selected.saturating_sub(1));
                }
                KeyCode::Enter => {
                    if let Some(path) = app.note_files.get(selected) {
                        return open_note_in_tmux(path);
                    }
                }
                _ => {}
            }
            return Ok(false);
        }
        Mode::State => {
            let count = DONE_CHOICE + 1;
            match key {
                KeyCode::Esc => app.mode = Mode::Normal,
                KeyCode::Down | KeyCode::Char('j') | KeyCode::Up | KeyCode::Char('k') => {
                    let step = if matches!(key, KeyCode::Down | KeyCode::Char('j')) {
                        1
                    } else {
                        count - 1
                    };
                    app.state_selected = (app.state_selected + step) % count;
                }
                KeyCode::Enter | KeyCode::Char(_) => {
                    let index = match key {
                        KeyCode::Char(ch) if DONE_SHORTCUT.eq_ignore_ascii_case(&ch) => {
                            Some(DONE_CHOICE)
                        }
                        KeyCode::Char(ch) => TaskState::ALL
                            .iter()
                            .position(|state| state_shortcut(*state).eq_ignore_ascii_case(&ch)),
                        _ => Some(app.state_selected),
                    };
                    if let Some(index) = index {
                        app.mode = Mode::Normal;
                        if let Some(state) = TaskState::ALL.get(index) {
                            set_selected_state(app, *state)?;
                        } else {
                            append_selected(app, Event::TaskCompleted)?;
                        }
                    }
                }
                _ => {}
            }
            return Ok(false);
        }
        Mode::Merge => match key {
            KeyCode::Esc | KeyCode::Char('q') => {
                app.merge_ids.clear();
                app.mode = Mode::Normal;
                return Ok(false);
            }
            KeyCode::Char('m') => {
                toggle_merge_task(app);
                return Ok(false);
            }
            KeyCode::Enter => {
                if app.merge_ids.len() >= 2 {
                    open_merge_form(app);
                }
                return Ok(false);
            }
            KeyCode::Down | KeyCode::Up | KeyCode::Char('j' | 'k' | 'g' | 'G' | 'z') => {}
            _ => return Ok(false),
        },
        Mode::ReadOnly { merging } => {
            if matches!(key, KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q')) {
                app.mode = if merging { Mode::Merge } else { Mode::Normal };
            }
            return Ok(false);
        }
        Mode::Agent
        | Mode::ConfirmDone(_)
        | Mode::ConfirmDelete(_)
        | Mode::ConfirmQuickReview(_) => {
            unreachable!()
        }
        Mode::Help(scroll) => {
            let len = app
                .shortcut_help(app.help_return)
                .map_or(1, |(_, keys, _)| keys.len());
            app.mode = match key {
                KeyCode::Esc | KeyCode::F(1) | KeyCode::Char('?' | 'q') => app.help_return,
                KeyCode::Down | KeyCode::Char('j') => Mode::Help((scroll + 1).min(len as u16 - 1)),
                KeyCode::Up | KeyCode::Char('k') => Mode::Help(scroll.saturating_sub(1)),
                _ => app.mode,
            };
            return Ok(false);
        }
        Mode::Normal => {}
    }

    if app.board.is_some() && app.board_key(key, move_count.max(1), list_prefix)? {
        return Ok(false);
    }
    let repeated = list_prefix.is_some_and(|prefix| key == KeyCode::Char(prefix));
    let step_task = matches!(key, KeyCode::Down | KeyCode::Up | KeyCode::Char('j' | 'k'));
    if step_task
        || (repeated && key == KeyCode::Char('g'))
        || (app.board.is_none() && matches!(key, KeyCode::Tab | KeyCode::BackTab))
    {
        app.selected_line = 0;
    }
    match key {
        KeyCode::Char('f') if matches!(app.project, Some("work" | "improve")) => {
            app.list_prefix = Some('f');
        }
        KeyCode::Char(ch @ '0'..='6')
            if list_prefix == Some('f') && app.project == Some("improve") =>
        {
            app.improve_category = ch
                .to_digit(10)
                .and_then(|index| index.checked_sub(1))
                .map(|index| ImproveCategory::ALL[index as usize]);
            app.reset_selection();
        }
        KeyCode::Char(ch @ '0'..='5')
            if list_prefix == Some('f') && app.project == Some("work") =>
        {
            app.work_category = (ch as usize - '0' as usize)
                .checked_sub(1)
                .map(|index| WorkCategory::ALL[index]);
            app.reset_selection();
        }
        KeyCode::Char('s') if app.selected_task().is_some() => open_state_picker(app),
        KeyCode::Char('S') => cycle_state(app)?,
        KeyCode::Char('*') => {
            if let Some(view) = app.selected_task().filter(|view| view.task.can_pin()) {
                append_selected(
                    app,
                    Event::TaskUpdated {
                        description: None,
                        title: None,
                        project: None,
                        priority: None,
                        estimate: None,
                        state: None,
                        blocked: None,
                        work: None,
                        improve_category: None,
                        pinned: Some(!view.task.pinned),
                    },
                )?;
            }
        }
        KeyCode::Char('g') if repeated => app.selected = 0,
        KeyCode::Char('z') if repeated => app.center_selected_task = true,
        KeyCode::Char('L') => {
            let id = app.selected_task().map(|view| view.task.id);
            let expanded = match &mut app.board {
                Some(board) => &mut board.expanded,
                None => &mut app.expanded_details,
            };
            *expanded = id.filter(|_| id != *expanded);
            app.selected_line = 0;
        }
        KeyCode::Char(prefix @ ('g' | 'z')) => app.list_prefix = Some(prefix),
        KeyCode::Char('G') => {
            app.selected = app.visible_tasks().len().saturating_sub(1);
            app.selected_line = app
                .row_heights
                .get(app.selected)
                .copied()
                .unwrap_or(1)
                .saturating_sub(1);
        }
        KeyCode::Esc if list_prefix == Some('f') => {}
        KeyCode::Esc if !app.filter.is_empty() => {
            app.filter.clear();
            app.reset_selection();
        }
        KeyCode::Esc if app.project.is_some() => app.select_project(None),
        KeyCode::Char('q') | KeyCode::Esc => return Ok(true),
        KeyCode::Char(' ') => app.toggle_board(),
        KeyCode::Tab | KeyCode::BackTab if app.board.is_none() => {
            app.view = app.view.cycle(key == KeyCode::BackTab);
            app.focus_dashboard_start();
            app.row_heights.clear();
        }
        KeyCode::Down | KeyCode::Char('j') => {
            let step = if key == KeyCode::Down {
                1
            } else {
                move_count.max(1)
            };
            app.selected = app
                .selected
                .saturating_add(step)
                .min(app.visible_tasks().len().saturating_sub(1));
        }
        KeyCode::Up | KeyCode::Char('k') => {
            let step = if key == KeyCode::Up {
                1
            } else {
                move_count.max(1)
            };
            app.selected = app.selected.saturating_sub(step);
        }
        KeyCode::Char('A') => {
            app.template_selected = 0;
            app.mode = Mode::Templates;
        }
        KeyCode::Char('a') => {
            app.form = Form {
                active: TITLE_FIELD,
                insert: true,
                ..Form::default()
            };
            app.form.values[1] = app.project.unwrap_or_default().to_string();
            if app.board.is_some() {
                app.form.state = app.board_state();
                if let Some(category) = app.work_category {
                    app.form.work.category = category;
                }
                if let Some(category) = app.improve_category {
                    app.form.improve_category = category;
                }
            }
            app.initial_form = app.form.clone();
            app.mode = Mode::Form(None);
        }
        KeyCode::Char('m') if app.view != DashboardView::Done => {
            app.merge_ids.clear();
            toggle_merge_task(app);
            app.mode = Mode::Merge;
        }
        KeyCode::Char('e') => open_edit_form(app),
        KeyCode::Char('p') => {
            app.project_selected = app
                .project
                .and_then(|project| PROJECTS.iter().position(|p| *p == project))
                .map_or(0, |i| i + 1);
            app.mode = Mode::Project;
        }
        KeyCode::Char('/') => {
            app.input = app.filter.clone();
            app.mode = Mode::Search;
        }
        KeyCode::Char('x') => append_selected(app, Event::TaskDeleted)?,
        _ => {}
    }
    Ok(false)
}

fn toggle_merge_task(app: &mut App) {
    if let Some(view) = app.selected_task() {
        if view.task.status != TaskStatus::Pending {
            return;
        }
        let id = view.task.id;
        if let Some(index) = app.merge_ids.iter().position(|marked| *marked == id) {
            app.merge_ids.remove(index);
        } else {
            app.merge_ids.push(id);
        }
    }
}

fn open_merge_form(app: &mut App) {
    let id = app.merge_ids[0];
    let description = app
        .merge_ids
        .iter()
        .filter_map(|id| app.tasks.iter().find(|view| view.task.id == *id))
        .enumerate()
        .map(|(index, view)| {
            if index == 0 {
                std::borrow::Cow::Borrowed(view.task.description.as_str())
            } else {
                view.task.text()
            }
        })
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    open_task_form(app, id);
    app.form.values[0] = description;
}

fn cancel_form(app: &mut App) {
    app.merge_ids.clear();
    app.mode = Mode::Normal;
}

fn open_edit_form(app: &mut App) {
    if let Some(view) = app.selected_task() {
        open_task_form(app, view.task.id);
    }
}

fn open_task_form(app: &mut App, id: Uuid) {
    if let Some(view) = app.tasks.iter().find(|view| view.task.id == id) {
        let task = &view.task;
        app.form = Form {
            values: [
                task.description.clone(),
                task.project.clone().unwrap_or_default(),
            ],
            title: task.title.clone().unwrap_or_default(),
            state: task.state,
            cadence: task.cadence,
            work: task.work.clone(),
            improve_category: task.improve_category,
            ..Form::default()
        };
        app.initial_form = app.form.clone();
        app.mode = Mode::Form(Some(id));
    }
}

fn work_update(work: WorkDetails) -> Event {
    Event::TaskUpdated {
        description: None,
        title: None,
        project: None,
        priority: None,
        estimate: None,
        state: None,
        blocked: None,
        work: Some(work),
        improve_category: None,
        pinned: None,
    }
}

fn save_form(app: &mut App, id: Option<Uuid>) -> Result<()> {
    let [description, project] = app
        .form
        .values
        .clone()
        .map(|value| value.trim().to_string());
    let title = app.form.title.trim();
    if description.is_empty() && title.is_empty() {
        app.mode = Mode::Form(id);
        app.form.active = 0;
        app.form.cursor = 0;
        app.form.insert = true;
        return Ok(());
    }
    let is_work = project == "work";
    let is_improve = project == "improve";
    let mut work = app.form.work.clone();
    for value in [&mut work.jira, &mut work.prs, &mut work.design_docs] {
        *value = value.trim().to_string();
    }
    work.jira = hyperlinks::normalize_jira(&work.jira);
    work.prs = hyperlinks::normalize_prs(&work.prs);
    let save_details = is_work || work != app.initial_form.work;
    let event = if id.is_some() {
        Event::TaskUpdated {
            description: Some(description),
            title: (title != app.initial_form.title).then(|| title.to_owned()),
            project: Some(project),
            priority: None,
            estimate: None,
            state: (app.form.cadence.is_none() || app.form.state != app.initial_form.state)
                .then_some(app.form.state),
            blocked: None,
            work: save_details.then(|| work.clone()),
            improve_category: is_improve.then_some(app.form.improve_category),
            pinned: None,
        }
    } else {
        Event::TaskCreated {
            description,
            title: (!title.is_empty()).then(|| title.to_owned()),
            project: Some(project).filter(|value| !value.is_empty()),
            priority: None,
            estimate: None,
            state: Some(app.form.state),
            blocked: false,
            imported_uuid: None,
            cadence: app.form.cadence,
        }
    };
    let task_id = id.unwrap_or_else(Uuid::now_v7);
    let mut events = vec![new_envelope(task_id, "tui", event)?];
    if id.is_none() && (save_details || work != WorkDetails::default()) {
        events.push(new_envelope(task_id, "tui", work_update(work))?);
    }
    if id.is_none() && is_improve {
        events.push(new_envelope(
            task_id,
            "tui",
            Event::TaskUpdated {
                description: None,
                title: None,
                project: None,
                priority: None,
                estimate: None,
                state: None,
                blocked: None,
                work: None,
                improve_category: Some(app.form.improve_category),
                pinned: None,
            },
        )?);
    }
    if id == app.merge_ids.first().copied() {
        for source_id in app.merge_ids.iter().skip(1) {
            events.push(new_envelope(*source_id, "tui", Event::TaskDeleted)?);
        }
    }
    append_events(&app.path, &events)?;
    app.merge_ids.clear();
    let reveal_improve_category = id.is_none()
        && is_improve
        && app.project == Some("improve")
        && app.improve_category.is_some();
    if reveal_improve_category {
        app.improve_category = Some(app.form.improve_category);
        app.table_state = TableState::default();
    }
    let reveal_new_category = reveal_improve_category
        || (id.is_none() && is_work && app.project == Some("work") && app.work_category.is_some());
    if id.is_none() {
        app.view = DashboardView::Pending;
    }
    if reveal_new_category && is_work {
        app.work_category = Some(app.form.work.category);
        app.table_state = TableState::default();
    }
    app.reload()?;
    if let Some(board) = &mut app.board {
        board.empty = None;
    }
    if id.is_some() || reveal_new_category || app.board.is_some() {
        app.selected = app
            .visible_tasks()
            .iter()
            .position(|view| view.task.id == task_id)
            .unwrap_or(0);
    }
    app.mode = Mode::Normal;
    Ok(())
}

fn append_selected(app: &mut App, event: Event) -> Result<()> {
    if let Some(task) = app.selected_task() {
        if matches!(event, Event::TaskCompleted)
            && (task.task.status != TaskStatus::Pending || task.task.waiting_until.is_some())
            || matches!(event, Event::TaskDeleted) && task.task.status == TaskStatus::Deleted
        {
            return Ok(());
        }
        let id = task.task.id;
        if matches!(event, Event::TaskDeleted) {
            app.mode = Mode::ConfirmDelete(id);
            return Ok(());
        }
        if matches!(event, Event::TaskCompleted) {
            let target = crate::agent::close_target(&task.task)?;
            let cleanup = crate::agent::review_cleanup(&app.path, &task.task, target.as_ref())?;
            if app.board.is_some() || target.is_some() || cleanup.is_some() {
                app.close_target = target;
                app.review_cleanup = cleanup;
                app.mode = Mode::ConfirmDone(id);
                return Ok(());
            }
            crate::agent::complete(&app.path, &task.task, None, None, "tui")?;
        } else {
            append_event(&app.path, &new_envelope(id, "tui", event)?)?;
        }
        app.reload_and_follow(id)?;
    }
    Ok(())
}

fn set_selected_state(app: &mut App, state: TaskState) -> Result<()> {
    if let Some(view) = app
        .selected_task()
        .filter(|view| view.task.status != TaskStatus::Deleted)
    {
        let id = view.task.id;
        let event = Event::TaskUpdated {
            description: None,
            title: None,
            project: None,
            priority: None,
            estimate: None,
            state: Some(state),
            blocked: None,
            work: None,
            improve_category: None,
            pinned: None,
        };
        let mut events = Vec::new();
        if view.task.state != state {
            events.push(new_envelope(id, "tui", event)?);
        }
        if view.task.status == TaskStatus::Completed {
            events.push(new_envelope(id, "tui", Event::TaskRestored)?);
        }
        append_events(&app.path, &events)?;
        app.reload_and_follow(id)?;
    }
    Ok(())
}

fn cycle_state(app: &mut App) -> Result<()> {
    if let Some(view) = app.selected_task() {
        if view.task.status == TaskStatus::Pending {
            if let Some(&state) = TaskState::ALL.get(state_picker_index(&view.task) + 1) {
                set_selected_state(app, state)?;
            } else {
                append_selected(app, Event::TaskCompleted)?;
            }
        }
    }
    Ok(())
}

const DONE_CHOICE: usize = TaskState::ALL.len();
const DONE_SHORTCUT: char = 'd';

fn state_shortcut(state: TaskState) -> char {
    match state {
        TaskState::None => 's',
        TaskState::Next => 'n',
        TaskState::InProgress => 'i',
        TaskState::Waiting => 'w',
    }
}

fn state_picker_index(task: &crate::data::Task) -> usize {
    if task.status == TaskStatus::Completed {
        DONE_CHOICE
    } else {
        TaskState::ALL
            .iter()
            .position(|state| *state == task.state)
            .unwrap_or(0)
    }
}

fn open_state_picker(app: &mut App) {
    if let Some(view) = app.selected_task() {
        app.state_selected = state_picker_index(&view.task);
        app.mode = Mode::State;
    }
}

#[cfg(test)]
fn pick_task_state(app: &mut App, choice: char) {
    handle_key(app, KeyCode::Char('s')).unwrap();
    handle_key(app, KeyCode::Char(choice)).unwrap();
}

fn popup_panel(frame: &mut Frame, title: &str) -> Rect {
    sized_popup_panel(frame, title, 96, 24)
}

const FORM_WIDTH: u16 = 72;

fn form_content_width(frame: &Frame) -> usize {
    // Two borders and one cell of padding per side.
    frame.area().width.min(FORM_WIDTH).saturating_sub(4) as usize
}

fn sized_popup_panel(frame: &mut Frame, title: &str, width: u16, height: u16) -> Rect {
    draw_panel(frame, title, centered_popup(frame.area(), width, height))
}

fn form_panel(frame: &mut Frame, title: &str, base: usize, rows: usize) -> Rect {
    // Let choices grow downwards without moving the text fields.
    let area = frame.area();
    let mut popup = centered_popup(area, FORM_WIDTH, base as u16 + 2);
    let tallest = popup.height + PROJECTS.len() as u16;
    popup.y = popup
        .y
        .min(area.bottom().saturating_sub(tallest).max(area.y));
    popup.height = (rows as u16 + 2).min(area.bottom() - popup.y);
    draw_panel(frame, title, popup)
}

fn centered_popup(area: Rect, width: u16, height: u16) -> Rect {
    let width = area.width.min(width);
    let height = area.height.min(height);
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}

fn draw_panel(frame: &mut Frame, title: &str, popup: Rect) -> Rect {
    frame.render_widget(ratatui::widgets::Clear, popup);
    let border = Block::bordered()
        .border_type(ratatui::widgets::BorderType::Rounded)
        .title(format!("─{title}"))
        .style(
            Style::default()
                .fg(paper_color("ink", Color::Rgb(65, 70, 65)))
                .bg(paper_color("paper", Color::Rgb(253, 246, 227))),
        )
        .border_style(Style::default().fg(paper_color("border_strong", accent())))
        .padding(ratatui::widgets::Padding::horizontal(1));
    let inner = border.inner(popup);
    frame.render_widget(border, popup);
    inner
}

fn focus_marker(focused: bool) -> Span<'static> {
    if focused {
        Span::styled(
            format!("{} ", icon("navigation", "focused_field")),
            Style::default().fg(accent()).add_modifier(Modifier::BOLD),
        )
    } else {
        Span::raw("  ")
    }
}

fn focus_style() -> Style {
    Style::default()
        .fg(paper_color("ink", Color::Rgb(15, 23, 32)))
        .bg(paper_color("selection", Color::Rgb(225, 233, 204)))
        .add_modifier(Modifier::BOLD)
}

fn draw_popup_help(frame: &mut Frame, help: &str, area: Rect) {
    frame.render_widget(
        Paragraph::new(help)
            .style(Style::default().add_modifier(Modifier::DIM))
            .wrap(ratatui::widgets::Wrap { trim: true }),
        area,
    );
}

fn draw_picker_rows(frame: &mut Frame, lines: Vec<Line<'_>>, focus: Option<usize>, area: Rect) {
    let start = focus
        .unwrap_or_default()
        .saturating_sub(area.height.saturating_sub(1) as usize);
    for (row, (index, line)) in lines
        .into_iter()
        .enumerate()
        .skip(start)
        .take(area.height as usize)
        .enumerate()
    {
        let line = if Some(index) == focus {
            line.style(focus_style())
        } else {
            line
        };
        frame.render_widget(line, Rect::new(area.x, area.y + row as u16, area.width, 1));
    }
}

fn draw_project_picker(frame: &mut Frame, app: &App) {
    let help = "↑/↓ or j/k move · Enter apply · Esc cancel";
    let lines: Vec<_> = std::iter::once(None)
        .chain(PROJECTS.iter().copied().map(Some))
        .enumerate()
        .map(|(index, project)| {
            let focused = app.project_selected == index;
            let shortcut = project.map_or('a', project_shortcut);
            let icon = project.map_or(UiField::Project.icon(), project_entry);
            let mut spans = vec![
                Span::raw(if focused {
                    format!("{} ", crate::icons::icon("navigation", "selected"))
                } else {
                    "  ".into()
                }),
                Span::raw(format!("{icon} ")),
            ];
            spans.extend(choice_label(
                project.map_or("All projects", project_choice_name),
                shortcut,
                Style::default(),
            ));
            if project == app.project {
                spans.push(Span::raw(format!(
                    "  {}",
                    crate::icons::icon("navigation", "applied")
                )));
            }
            Line::from(spans)
        })
        .collect();
    let help_width = Line::from(help).width() as u16;
    let content_width = lines.iter().map(Line::width).max().unwrap_or(0) as u16;
    let width = help_width.max(content_width) + 4; // Borders and horizontal padding.
    let footer_rows = if frame.area().width < help_width + 4 {
        2
    } else {
        1
    };
    let panel = sized_popup_panel(
        frame,
        " Switch project ",
        width,
        lines.len() as u16 + footer_rows + 2,
    );
    let [body, footer] = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(footer_rows.min(panel.height.saturating_sub(1))),
    ])
    .areas(panel);
    draw_picker_rows(frame, lines, Some(app.project_selected), body);
    draw_popup_help(frame, help, footer);
}

fn draw_note_picker(frame: &mut Frame, paths: &[PathBuf], selected: usize) {
    let help = "↑/↓ or j/k move · Enter open · Esc cancel";
    let notes_dir = PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("notes");
    let mut lines: Vec<_> = paths
        .iter()
        .enumerate()
        .map(|(index, path)| {
            let label = path.strip_prefix(&notes_dir).unwrap_or(path).display();
            let marker = if index == selected { '›' } else { ' ' };
            Line::raw(format!("{marker} {label}"))
        })
        .collect();
    if lines.is_empty() {
        lines.push(Line::raw("No existing linked files for this item"));
    }
    let width = lines
        .iter()
        .map(Line::width)
        .max()
        .unwrap_or(0)
        .max(Line::from(help).width());
    let panel = sized_popup_panel(
        frame,
        " Open note in Neovim ",
        (width + 4) as u16,
        (lines.len() + 4) as u16,
    );
    let [body, footer] = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(panel);
    draw_picker_rows(frame, lines, (!paths.is_empty()).then_some(selected), body);
    draw_popup_help(frame, help, footer);
}

fn draw(frame: &mut Frame, app: &mut App) {
    app.hyperlinks.clear();

    if let Mode::Help(scroll) = app.mode {
        app.mode = app.help_return;
        draw(frame, app);
        app.mode = Mode::Help(scroll);
        app.hyperlinks.clear();
        if let Some((title, shortcuts, _)) = app.shortcut_help(app.help_return) {
            work_view::draw_shortcuts(frame, scroll, title, shortcuts);
        }
        return;
    }
    if matches!(
        app.mode,
        Mode::Project
            | Mode::Agent
            | Mode::Templates
            | Mode::QuickAdd
            | Mode::State
            | Mode::Notes(_)
            | Mode::Form(_)
            | Mode::Command(_)
            | Mode::ConfirmDone(_)
            | Mode::ConfirmDelete(_)
            | Mode::ReadOnly { .. }
            | Mode::ConfirmQuickReview(_)
            | Mode::ConfirmDiscard(_)
    ) {
        let mode = app.mode;
        app.mode = Mode::Normal;
        draw(frame, app);
        app.mode = mode;
        app.hyperlinks.clear();
        match mode {
            Mode::ConfirmDone(id) | Mode::ConfirmDelete(id) => {
                agent::draw_confirmation(frame, app, id)
            }
            Mode::ReadOnly { .. } => {
                if let Some(host) = app.selected_task().and_then(|v| v.task.remote_agent()) {
                    let area = sized_popup_panel(frame, " Read-only task ", 48, 5);
                    frame.render_widget(
                        Paragraph::new(format!(
                            "Open or change this task on {host}.\n\nEsc to close"
                        ))
                        .wrap(ratatui::widgets::Wrap { trim: true }),
                        area,
                    );
                }
            }
            Mode::ConfirmQuickReview(_) => agent::draw_quick_confirmation(frame),
            Mode::Agent => agent::draw(frame, app),
            Mode::Templates | Mode::QuickAdd => templates::draw(frame, app),
            Mode::State => work_view::draw_state_picker(frame, app),
            Mode::Notes(index) => draw_note_picker(frame, &app.note_files, index),
            Mode::Project => draw_project_picker(frame, app),
            Mode::Form(id) | Mode::Command(id) | Mode::ConfirmDiscard(id) => {
                let action = if app.merge_ids.len() >= 2 {
                    "MERGE TASKS"
                } else if id.is_some() {
                    "EDIT TASK"
                } else {
                    "ADD TASK"
                };
                match mode {
                    Mode::Command(_) => {
                        draw_form_command(frame, &format!(" {action} · COMMAND "), &app.input)
                    }
                    Mode::ConfirmDiscard(_) => {
                        draw_form(frame, &app.form, " DISCARD CHANGES? ", true)
                    }
                    _ => draw_form(
                        frame,
                        &app.form,
                        &format!(" {action} · {} ", app.form.editing_mode()),
                        false,
                    ),
                }
            }
            _ => unreachable!(),
        }
        return;
    }
    if let Some(background) = PAPER.get().and_then(|colors| colors.get("paper")) {
        let style = Style::default()
            .bg(*background)
            .fg(paper_color("ink", Color::Reset));
        frame.render_widget(Block::default().style(style), frame.area());
    }
    draw_dashboard(frame, app);
}

struct TaskBorders {
    selected: Range<usize>,
    pinned: Option<Range<usize>>,
}

impl TaskBorders {
    // A shared boundary belongs to the selection border, so it takes only one line.
    fn margins(&self) -> impl Iterator<Item = (usize, bool)> + '_ {
        let Range { start, end } = self.selected;
        [(start, true), (end, false)]
            .into_iter()
            .filter(move |_| start < end)
            .chain(self.pinned.iter().flat_map(move |pinned| {
                [(pinned.start, true), (pinned.end, false)]
                    .into_iter()
                    .filter(move |&(row, _)| row != start && row != end)
            }))
    }

    fn rows<'a>(&self, mut rows: Vec<Row<'a>>) -> Vec<Row<'a>> {
        for (boundary, top) in self.margins() {
            let index = boundary - usize::from(!top);
            let row = std::mem::take(&mut rows[index]);
            rows[index] = if top {
                row.top_margin(1)
            } else {
                row.bottom_margin(1)
            };
        }
        rows
    }

    fn row_offset(&self, row: usize, offset: usize) -> usize {
        row - offset
            + self
                .margins()
                .filter(|&(boundary, top)| {
                    boundary <= row && (boundary > offset || (top && boundary == offset))
                })
                .count()
    }

    fn row_y(&self, row: usize, offset: usize, area: Rect) -> Option<u16> {
        if row < offset {
            return None;
        }
        let relative = self.row_offset(row, offset);
        (relative < area.height as usize).then_some(area.y + relative as u16)
    }

    fn margin_y(&self, row: usize, offset: usize, area: Rect) -> Option<usize> {
        self.margins()
            .any(|(boundary, top)| boundary == row && (row > offset || (top && row == offset)))
            .then(|| area.y as usize + self.row_offset(row, offset) - 1)
    }

    fn draw_outline(
        &self,
        frame: &mut Frame,
        area: Rect,
        offset: usize,
        rows: &Range<usize>,
        style: Style,
    ) {
        let top = self.margin_y(rows.start, offset, area);
        let bottom = self.margin_y(rows.end, offset, area);
        let buffer = frame.buffer_mut();
        for y in area.y..area.bottom() {
            let horizontal = if top == Some(y as usize) {
                Some(("┏", "┓"))
            } else if bottom == Some(y as usize) {
                Some(("┗", "┛"))
            } else {
                None
            };
            if let Some((left, right)) = horizontal {
                for x in area.x + 1..area.right() - 1 {
                    buffer[(x, y)].set_symbol("━").set_style(style);
                }
                buffer[(area.x, y)].set_symbol(left).set_style(style);
                buffer[(area.right() - 1, y)]
                    .set_symbol(right)
                    .set_style(style);
            } else if top.is_none_or(|top| y as usize > top)
                && bottom.is_some_and(|bottom| (y as usize) < bottom)
            {
                for x in [area.x, area.right() - 1] {
                    buffer[(x, y)].set_symbol("┃").set_style(style);
                }
            }
        }
    }

    fn draw(&self, frame: &mut Frame, area: Rect, offset: usize, background: Color) {
        if self.selected.is_empty() || area.width < 2 {
            return;
        }
        let border_style = Style::default().remove_modifier(Modifier::DIM | Modifier::CROSSED_OUT);
        let pin_style = border_style.fg(paper_color("red", Color::Rgb(177, 62, 53)));
        if let Some(pinned) = &self.pinned {
            self.draw_outline(frame, area, offset, pinned, pin_style);
        }
        self.draw_outline(
            frame,
            area,
            offset,
            &self.selected,
            border_style
                .fg(paper_color("blue", Color::Rgb(0, 51, 153)))
                .bg(background),
        );

        if let Some(pinned) = &self.pinned {
            let buffer = frame.buffer_mut();
            let left = area.x + 1;
            let right = left.saturating_add(13).min(area.right() - 1);
            for row in [pinned.start, pinned.end] {
                let Some(y) = self
                    .margin_y(row, offset, area)
                    .filter(|&y| y < area.bottom() as usize)
                    .map(|y| y as u16)
                else {
                    continue;
                };
                for x in left..right {
                    let cell = &mut buffer[(x, y)];
                    if (x - left) % 2 == 0 {
                        cell.set_symbol(icon("actions", "pinned"))
                            .set_style(pin_style.add_modifier(Modifier::BOLD));
                    } else {
                        cell.set_symbol(" ");
                    }
                }
            }
        }
    }
}

fn task_description_style(style: Style, is_title: bool, no_state: bool, done: bool) -> Style {
    let style = if is_title {
        style.add_modifier(Modifier::BOLD)
    } else {
        style.remove_modifier(Modifier::BOLD)
    };
    if let Some(Color::Rgb(r, g, b)) = style.bg {
        let ink = paper_color("ink", Color::Rgb(15, 23, 32));
        let foreground = match ink {
            Color::Rgb(ir, ig, ib) if done || no_state => {
                Color::Rgb(ir.midpoint(r), ig.midpoint(g), ib.midpoint(b))
            }
            _ => ink,
        };
        let style = style.fg(foreground);
        if done {
            style.remove_modifier(Modifier::DIM)
        } else {
            style
        }
    } else if no_state {
        style.add_modifier(Modifier::DIM)
    } else {
        style
    }
}

fn wrap_description(description: &str, width: usize) -> Text<'static> {
    let width = width.max(1);
    let mut lines = Vec::new();
    for paragraph in description.split('\n') {
        let mut line = String::new();
        let mut used = 0;
        for word in paragraph.split_whitespace() {
            let word_line = Line::from(word);
            if !line.is_empty() && used + 1 + word_line.width() > width {
                lines.push(Line::from(std::mem::take(&mut line)));
                used = 0;
            }
            if !line.is_empty() {
                line.push(' ');
                used += 1;
            }
            for grapheme in word_line.styled_graphemes(Style::default()) {
                let grapheme_width = Line::from(grapheme.symbol).width();
                if !line.is_empty() && used + grapheme_width > width {
                    lines.push(Line::from(std::mem::take(&mut line)));
                    used = 0;
                }
                line.push_str(grapheme.symbol);
                used += grapheme_width;
            }
        }
        lines.push(Line::from(line));
    }
    Text::from(lines)
}

fn draw_form_command(frame: &mut Frame, title: &str, command: &str) {
    let inner = sized_popup_panel(frame, title, FORM_WIDTH, 5);
    let [input, help, _] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(2),
        Constraint::Min(0),
    ])
    .areas(inner);
    let label = format!("{} Command: ", icon("navigation", "focused_field"));
    draw_input(frame, &label, command, command.len(), input);
    draw_popup_help(frame, ":wq save · :q! discard · Esc back", help);
}

const FORM_TEXT_ROWS: usize = 5;

fn draw_form(frame: &mut Frame, form: &Form, title: &str, discard: bool) {
    if let Some(editor) = &form.references {
        editor.draw(frame);
        return;
    }
    let width = form_content_width(frame);
    let labels = TASK_FIELDS;
    let (description_lines, description_cursor) =
        form_text_lines(form, 0, width, UiField::Description.label(), FORM_TEXT_ROWS);
    let (title_lines, title_cursor) =
        form_text_lines(form, TITLE_FIELD, width, UiField::Title.label(), 1);
    let mut fields: Vec<_> = (0..title_lines.len())
        .map(|line| (TITLE_FIELD, Some(line)))
        .chain((0..description_lines.len()).map(|line| (0, Some(line))))
        .collect();
    fields.push((0, None));
    fields.extend((1..TITLE_FIELD).map(|index| (index, None)));

    let categories = form.categories();
    let (selected_choice, choice_count) = match form.active {
        PROJECT_FIELD => (
            PROJECTS
                .iter()
                .position(|project| *project == form.values[1]),
            PROJECTS.len(),
        ),
        CATEGORY_FIELD => (
            categories
                .iter()
                .position(|value| *value == form.category()),
            categories.len(),
        ),
        STATE_FIELD => (
            TaskState::ALL.iter().position(|value| *value == form.state),
            TaskState::ALL.len(),
        ),
        _ => (None, 0),
    };
    fields.extend((0..choice_count).map(|choice| (form.active, Some(choice))));
    let footer_height = if discard { 2 } else { 0 };
    let panel = form_panel(
        frame,
        title,
        fields.len() - choice_count,
        fields.len() + footer_height as usize,
    );
    let [inner, footer] = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(footer_height.min(panel.height.saturating_sub(2))),
    ])
    .areas(panel);
    if discard {
        draw_popup_help(
            frame,
            "Discard unsaved changes? y discard · n / Esc / Enter keep editing",
            footer,
        );
    }
    let focus = fields
        .iter()
        .rposition(|(index, choice)| {
            *index == form.active
                && if *index == 0 {
                    *choice == Some(description_cursor.1)
                } else if *index == TITLE_FIELD {
                    *choice == Some(title_cursor.1)
                } else {
                    choice.is_none()
                        || inner.height as usize > choice_count
                        || *choice == selected_choice
                }
        })
        .unwrap_or(0);
    let height = inner.height as usize;
    let mut start = focus.saturating_sub(height.saturating_sub(1));
    let header = fields
        .iter()
        .position(|(index, choice)| *index == form.active && (choice.is_none() || form.is_text()));
    let pinned = header.filter(|header| *header < start && height > 1);
    start += usize::from(pinned.is_some());
    let visible = pinned.into_iter().chain(start..fields.len()).take(height);
    for (line, field) in visible.enumerate() {
        let (index, choice) = fields[field];
        let row = Rect::new(inner.x, inner.y + line as u16, inner.width, 1);
        if index == 0 || index == TITLE_FIELD {
            let (text_lines, cursor) = if index == TITLE_FIELD {
                (&title_lines, title_cursor)
            } else {
                (&description_lines, description_cursor)
            };
            let Some(text_line) = choice else {
                frame.render_widget(Paragraph::new(form_divider(width)), row);
                continue;
            };
            frame.render_widget(Paragraph::new(text_lines[text_line].clone()), row);
            if !discard && form.active == index && text_line == cursor.1 && row.width > 0 {
                frame.set_cursor_position((
                    row.x + cursor.0.min(row.width as usize - 1) as u16,
                    row.y,
                ));
            }
            continue;
        }
        if let Some(choice) = choice {
            if index == PROJECT_FIELD {
                let project = PROJECTS[choice];
                frame.render_widget(
                    Paragraph::new(form_project_choice(project, project == form.values[1])),
                    row,
                );
                continue;
            }
            if index == STATE_FIELD {
                frame.render_widget(Paragraph::new(form_state_choice(choice, form.state)), row);
                continue;
            }
            frame.render_widget(
                Paragraph::new(form_category_choice(
                    choice,
                    categories[choice],
                    form.category(),
                )),
                row,
            );
            continue;
        }
        let label = labels[index];
        let reference_labels;
        let value = match index {
            STATE_FIELD => state_name(form.state),
            CATEGORY_FIELD => form.category().label(),
            LINKS_FIELD => {
                reference_labels = references::summary(&form.work);
                if reference_labels.is_empty() {
                    "-"
                } else {
                    &reference_labels
                }
            }
            _ => &form.values[index],
        };
        let line = form_field_line(label, value, index, index == form.active, width);
        frame.render_widget(Paragraph::new(line), row);
    }
}

fn project_choice_name(project: &str) -> &str {
    if project.is_empty() {
        "- No project"
    } else {
        project_name(project)
    }
}

fn form_project_choice(project: &str, selected: bool) -> Line<'static> {
    let icon = project_entry(project);
    let marker = if selected {
        crate::icons::icon("navigation", "chosen")
    } else {
        " "
    };
    let style = enum_style(PROJECT_FIELD, project);
    let shortcut = project_shortcut(project);
    let mut spans = vec![Span::styled(format!("    {marker} {icon} "), style)];
    spans.extend(choice_label(project_choice_name(project), shortcut, style));
    Line::from(spans)
}

fn form_state_choice(choice: usize, selected: TaskState) -> Line<'static> {
    let state = TaskState::ALL[choice];
    let description = match state {
        TaskState::None => "Not a current focus",
        TaskState::Next => "Plan to work on next",
        TaskState::InProgress => "Working on it",
        TaskState::Waiting => "Waiting on someone or something",
    };
    let marker = if state == selected {
        icon("navigation", "chosen")
    } else {
        " "
    };
    let icon = state_icon(state);
    let label = state_name(state);
    let style = form_option_style(state == selected);
    let mut spans = vec![Span::styled(format!("    {marker} {icon} "), style)];
    spans.extend(choice_label(
        &format!("{label:<12} "),
        state_shortcut(state),
        style,
    ));
    spans.push(Span::styled(
        description,
        Style::default().fg(paper_color("muted", Color::Rgb(140, 145, 145))),
    ));
    Line::from(spans)
}

fn choice_label(label: &str, key: char, style: Style) -> Vec<Span<'static>> {
    let hint_style = style
        .fg(accent())
        .add_modifier(Modifier::BOLD)
        .remove_modifier(Modifier::DIM);
    if let Some((offset, letter)) = label
        .char_indices()
        .find(|(_, letter)| letter.eq_ignore_ascii_case(&key))
    {
        vec![
            Span::styled(label[..offset].to_owned(), style),
            Span::styled(format!("[{letter}]"), hint_style),
            Span::styled(label[offset + letter.len_utf8()..].to_owned(), style),
        ]
    } else {
        vec![
            Span::styled(format!("[{key}] "), hint_style),
            Span::styled(label.to_owned(), style),
        ]
    }
}

fn form_divider_color() -> Color {
    paper_color("border_strong", Color::Rgb(160, 172, 178))
}

fn form_divider(width: usize) -> Line<'static> {
    Line::from(Span::styled("─".repeat(width), form_divider_color()))
}

fn form_field_line(
    field: UiField,
    value: &str,
    index: usize,
    focused: bool,
    width: usize,
) -> Line<'static> {
    let label = format!("{} {}:", field.icon(), field.label());
    let value = if value.is_empty() { "-" } else { value };
    let style = enum_style(index, value);
    let mut spans = vec![
        focus_marker(focused),
        Span::styled(
            if width >= 28 {
                format!("{label:<16}")
            } else {
                format!("{label} ")
            },
            if focused {
                focus_style()
            } else {
                Style::default()
            },
        ),
    ];
    if width >= 28 {
        spans.push(Span::styled("│ ", form_divider_color()));
    }
    spans.push(Span::styled(
        value.to_owned(),
        if focused {
            style.add_modifier(Modifier::BOLD)
        } else {
            style
        },
    ));
    Line::from(spans)
}

fn form_category_choice(index: usize, category: Category, selected: Category) -> Line<'static> {
    let marker = if category == selected {
        icon("navigation", "chosen")
    } else {
        " "
    };
    let style = form_option_style(category == selected);
    let label = category.label();
    let mut spans = vec![Span::styled(format!("    {marker} "), style)];
    spans.extend(choice_label(
        &format!("{label:<17} "),
        (b'1' + index as u8) as char,
        style,
    ));
    spans.push(Span::styled(
        category.description(),
        Style::default().fg(paper_color("muted", Color::Rgb(140, 145, 145))),
    ));
    Line::from(spans)
}

fn form_option_style(selected: bool) -> Style {
    Style::default().fg(if selected {
        paper_color("secondary", Color::Rgb(85, 100, 102))
    } else {
        paper_color("muted", Color::Rgb(125, 133, 135))
    })
}

fn form_text_lines(
    form: &Form,
    field: usize,
    width: usize,
    label: &str,
    rows: usize,
) -> (Vec<Line<'static>>, (usize, usize)) {
    let active = form.active == field;
    let text = if field == TITLE_FIELD {
        &form.title
    } else {
        &form.values[0]
    };
    let cursor = if active { form.cursor } else { 0 };
    let (lines, (x, y)) = wrapped_form_text(text, cursor, width.saturating_sub(2));
    let scroll = if active {
        y.saturating_sub(rows - 1)
    } else {
        0
    };
    // A trailing empty row can be reserved just for the cursor after an exact-width line.
    let cursor_row = cursor == text.len()
        && !text.is_empty()
        && !text.ends_with('\n')
        && lines.last().is_some_and(String::is_empty);
    let below = (lines.len() - usize::from(cursor_row)).saturating_sub(scroll + rows);
    let up = icon("navigation", "up");
    let down = icon("navigation", "down");
    let (badge, compact) = match (scroll, below) {
        (0, 0) => (String::new(), String::new()),
        (0, n) => (format!("[{down} {n} more]"), format!("[{down}{n}]")),
        (n, 0) => (format!("[{up} {n} above]"), format!("[{up}{n}]")),
        (a, b) => (
            format!("[{up} {a} above · {down} {b} below]"),
            format!("[{up}{a} {down}{b}]"),
        ),
    };
    let mut lines: Vec<_> = lines.into_iter().skip(scroll).take(rows).collect();
    lines.resize(rows, String::new());
    let mut heading = Line::from(vec![
        focus_marker(active),
        Span::styled(
            format!("{} {label}:", UiField::Description.icon()),
            if active {
                focus_style()
            } else {
                Style::default()
            },
        ),
    ]);
    let available = width.saturating_sub(heading.width() + 2);
    if !badge.is_empty() {
        let badge = if Line::from(badge.as_str()).width() <= available {
            badge
        } else {
            compact
        };
        if Line::from(badge.as_str()).width() <= available {
            heading.spans.extend([
                Span::raw("  "),
                Span::styled(
                    badge,
                    Style::default()
                        .fg(paper_color("ink", Color::Rgb(15, 23, 32)))
                        .bg(paper_color("selection", accent()))
                        .add_modifier(Modifier::BOLD),
                ),
            ]);
        }
    }
    let mut result = vec![heading];
    result.extend(lines.into_iter().map(|line| {
        let style = if field == TITLE_FIELD {
            Style::default().add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        };
        Line::styled(format!("  {line}"), style)
    }));
    (result, (x + 2, y - scroll + 1))
}

fn wrapped_form_text(text: &str, cursor: usize, width: usize) -> (Vec<String>, (usize, usize)) {
    let width = width.max(1);
    let mut lines = vec![String::new()];
    let mut column = 0;
    let mut offset = 0;
    let mut position = (0, 0);
    for (index, paragraph) in text.split('\n').enumerate() {
        if index > 0 {
            lines.push(String::new());
            column = 0;
            offset += 1;
        }
        let line = Line::from(paragraph);
        for grapheme in line.styled_graphemes(Style::default()) {
            let size = Line::from(grapheme.symbol).width();
            if column > 0 && column + size > width {
                lines.push(String::new());
                column = 0;
            }
            if (offset..offset + grapheme.symbol.len()).contains(&cursor) {
                position = (column, lines.len() - 1);
            }
            lines.last_mut().unwrap().push_str(grapheme.symbol);
            column += size;
            offset += grapheme.symbol.len();
        }
        if cursor == offset {
            if column >= width {
                lines.push(String::new());
                column = 0;
            }
            position = (column, lines.len() - 1);
        }
    }
    (lines, position)
}

fn draw_input(frame: &mut Frame, prefix: &str, value: &str, cursor: usize, area: Rect) {
    let line = Line::from(format!("{prefix}{value}"));
    let width = Line::from(format!("{prefix}{}", &value[..cursor])).width();
    let scroll = width.saturating_sub(area.width.saturating_sub(1) as usize) as u16;
    frame.render_widget(
        Paragraph::new(line)
            .scroll((0, scroll))
            .style(focus_style()),
        area,
    );
    if area.width > 0 && area.height > 0 {
        frame.set_cursor_position((
            area.x + (width - scroll as usize).min(area.width as usize - 1) as u16,
            area.y,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use std::fs;
    use tempfile::tempdir;

    fn write_and_quit(app: &mut App) {
        if app.form.is_text() && app.form.insert {
            handle_key(app, KeyCode::Esc).unwrap();
        }
        for ch in ":wq".chars() {
            handle_key(app, KeyCode::Char(ch)).unwrap();
        }
        handle_key(app, KeyCode::Enter).unwrap();
    }

    #[test]
    fn board_actions_follow_tasks_and_never_target_an_empty_column() {
        // SETUP: Only Next has a task, with a link to check after navigation.
        let dir = tempdir().unwrap();
        let path = dir.path().join("events.jsonl");
        let mut app = App::new(path.clone()).unwrap();
        app.select_project(Some("work"));
        let key = |app: &mut App, ch| {
            handle_key(app, KeyCode::Char(ch)).unwrap();
        };
        key(&mut app, ' ');
        key(&mut app, 'a');
        assert_eq!(app.form.state, TaskState::Next);
        app.form.title = "Check sync".into();
        app.form.values[0] = "Check the timing".into();
        app.form.work.prs = "12345".into();
        write_and_quit(&mut app);
        let id = app.selected_task().unwrap().task.id;
        let saved = fs::read(&path).unwrap();

        // TEST: Try deleting from the adjacent empty column.
        key(&mut app, 'l');
        assert!(app.selected_task().is_none());
        key(&mut app, 'x');
        // VERIFY: The task in Next is untouched.
        assert_eq!(fs::read(&path).unwrap(), saved);
        key(&mut app, 'a');
        assert_eq!(app.form.state, TaskState::InProgress);
        app.form.title = "Instrument tests".into();
        write_and_quit(&mut app);
        key(&mut app, 'h');
        assert_eq!(app.selected_task().unwrap().task.id, id);

        key(&mut app, 'L');
        for width in [120, 45] {
            let mut terminal = Terminal::new(TestBackend::new(width, 20)).unwrap();
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let screen = terminal.backend().to_string();
            assert!(screen.contains("Check the timing"));
            assert_eq!(screen.contains("Instrument tests"), width == 120);
            assert!(app
                .hyperlinks
                .iter()
                .any(|link| link.url.ends_with("/12345")));
        }
        key(&mut app, 'l');
        key(&mut app, 'h');
        assert_eq!(app.board.as_ref().unwrap().expanded, None);
        key(&mut app, 'L');
        key(&mut app, ' ');
        assert!(app.board.is_none());
        assert_eq!(app.expanded_details, None);
        key(&mut app, ' ');
        assert!(app.board.is_some());
        assert_eq!(app.selected_task().unwrap().task.id, id);
        key(&mut app, 'e');
        assert!(matches!(app.mode, Mode::Form(Some(task)) if task == id));
    }

    #[test]
    fn improve_categories_round_trip_filter_and_preserve_other_metadata() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        app.select_project(Some("improve"));
        for (index, category) in ImproveCategory::ALL.into_iter().enumerate() {
            handle_key(&mut app, KeyCode::Char('a')).unwrap();
            assert_eq!(app.form.improve_category, ImproveCategory::Uncategorized);
            app.form.values[0] = format!("Improve {}", category.label());
            app.form.active = CATEGORY_FIELD;
            app.form.insert = false;
            handle_key(&mut app, KeyCode::Char((b'1' + index as u8) as char)).unwrap();
            assert!(app.form.has_changes(&app.initial_form));
            write_and_quit(&mut app);
            handle_key(&mut app, KeyCode::Char('f')).unwrap();
            handle_key(&mut app, KeyCode::Char((b'1' + index as u8) as char)).unwrap();
            assert_eq!(app.visible_tasks().len(), 1);
            assert_eq!(app.selected_task().unwrap().task.improve_category, category);
        }
        let id = app.selected_task().unwrap().task.id;
        handle_key(&mut app, KeyCode::Char('e')).unwrap();
        app.form.improve_category = ImproveCategory::Td;
        write_and_quit(&mut app);
        handle_key(&mut app, KeyCode::Char('f')).unwrap();
        handle_key(&mut app, KeyCode::Char('1')).unwrap();
        assert_eq!(app.visible_tasks().len(), 2);
        app.selected = app
            .visible_tasks()
            .iter()
            .position(|view| view.task.id == id)
            .unwrap();
        assert_eq!(
            load_tasks(&app.path).unwrap()[&id].improve_category,
            ImproveCategory::Td
        );
        pick_task_state(&mut app, 'd');
        handle_key(&mut app, KeyCode::BackTab).unwrap();
        assert_eq!(app.visible_tasks().len(), 1);
        assert_eq!(app.selected_task().unwrap().task.id, id);
        pick_task_state(&mut app, 's');
        handle_key(&mut app, KeyCode::Tab).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let screen: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(!screen.contains("f: category"));
        assert!(!screen.contains("1 td"));
        assert!(terminal.backend().buffer().content.windows(2).any(|cells| {
            cells.iter().map(|cell| cell.symbol()).collect::<String>() == "td"
                && cells.iter().all(|cell| cell.bg == accent())
        }));
        assert!(!screen.contains("Proj"));
        app.select_project(Some("work"));
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        assert_eq!(app.form.categories().len(), WorkCategory::ALL.len());
        app.form.values[1] = "code".into();
        app.form.focus(CATEGORY_FIELD);
        for key in [KeyCode::Char('2'), KeyCode::Down, KeyCode::Char('1')] {
            handle_key(&mut app, key).unwrap();
            assert_eq!(app.form.category().label(), "Uncategorized");
        }
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let screen: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(screen.contains("[1] Uncategorized"));
    }

    #[test]
    fn improve_legacy_tasks_default_without_rewriting_history() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("events.jsonl");
        let id = Uuid::now_v7();
        append_event(
            &path,
            &new_envelope(
                id,
                "test",
                Event::TaskCreated {
                    description: "Existing improve task".into(),
                    title: None,
                    project: Some("improve".into()),
                    priority: None,
                    estimate: None,
                    state: None,
                    blocked: false,
                    imported_uuid: None,
                    cadence: None,
                },
            )
            .unwrap(),
        )
        .unwrap();
        let before = std::fs::read(&path).unwrap();
        let mut app = App::new(path.clone()).unwrap();
        app.select_project(Some("improve"));
        handle_key(&mut app, KeyCode::Char('f')).unwrap();
        handle_key(&mut app, KeyCode::Char('6')).unwrap();
        assert_eq!(
            app.selected_task().unwrap().task.improve_category,
            ImproveCategory::Uncategorized
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        handle_key(&mut app, KeyCode::Char('f')).unwrap();
        handle_key(&mut app, KeyCode::Char('1')).unwrap();
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        app.form.values[0] = "New uncategorized task".into();
        save_form(&mut app, None).unwrap();
        assert_eq!(app.improve_category, Some(ImproveCategory::Uncategorized));
        assert_eq!(app.visible_tasks().len(), 2);
        handle_key(&mut app, KeyCode::Char('e')).unwrap();
        app.form.active = CATEGORY_FIELD;
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let screen: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(!screen.contains("Category: number"));
        assert!(screen.contains("[6] Uncategorized"));
        handle_key(&mut app, KeyCode::Right).unwrap();
        assert_eq!(app.form.improve_category, ImproveCategory::Td);
        assert!(app.form.has_changes(&app.initial_form));
        handle_key(&mut app, KeyCode::Esc).unwrap();
        assert!(matches!(app.mode, Mode::ConfirmDiscard(_)));
        handle_key(&mut app, KeyCode::Char('y')).unwrap();
        handle_key(&mut app, KeyCode::Char('f')).unwrap();
        handle_key(&mut app, KeyCode::Char('0')).unwrap();
        assert_eq!(app.improve_category, None);
    }

    #[test]
    fn yank_copies_selected_description_without_editing_tasks() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        handle_key(&mut app, KeyCode::Char('y')).unwrap();
        assert!(app.clipboard.is_none());

        for description in ["First task", "Full description\n中文 🦀\nWith details"] {
            app.form.values = [description.into(), "work".into()];
            save_form(&mut app, None).unwrap();
        }
        let before = std::fs::read(&app.path).unwrap();
        app.selected = 1;
        let expected = app.selected_task().unwrap().task.description.clone();
        assert!(!handle_key(&mut app, KeyCode::Char('y')).unwrap());
        assert_eq!(app.clipboard.take().as_deref(), Some(expected.as_str()));
        app.select_project(Some("work"));
        app.selected = 1;
        handle_key(&mut app, KeyCode::Char('y')).unwrap();
        assert_eq!(app.clipboard.take().as_deref(), Some(expected.as_str()));

        handle_key(&mut app, KeyCode::Char('e')).unwrap();
        app.form.insert = true;
        handle_key(&mut app, KeyCode::Char('y')).unwrap();
        assert!(app.clipboard.is_none());
        assert!(app.form.values[0].contains('y'));
        assert_eq!(std::fs::read(&app.path).unwrap(), before);
    }

    #[test]
    fn merge_form_populates_edits_saves_and_cancels_without_losing_sources() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        for description in ["First 工作", "Second\nline"] {
            app.form.values = [description.into(), "work".into()];
            app.form.work.notes = description.into();
            save_form(&mut app, None).unwrap();
        }
        let original = app.tasks.clone();
        let before = std::fs::read(&app.path).unwrap();
        for attempt in 0..2 {
            app.selected = 1;
            let survivor = app.selected_task().unwrap().task.clone();
            for key in ['m', 'm', 'm', 'k', 'm'] {
                handle_key(&mut app, KeyCode::Char(key)).unwrap();
            }
            let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let rows: Vec<String> = terminal
                .backend()
                .buffer()
                .content
                .chunks(100)
                .map(|row| row.iter().map(|cell| cell.symbol()).collect())
                .collect();
            assert!(rows
                .iter()
                .any(|row| row.contains("[1]") && row.contains("Second")));
            assert!(rows
                .iter()
                .any(|row| row.contains("+2") && row.contains("First")));
            assert!(rows
                .iter()
                .any(|row| row.contains("Merge · 2 marked · [1] keeps metadata")));
            handle_key(&mut app, KeyCode::Enter).unwrap();
            assert!(matches!(app.mode, Mode::Form(Some(id)) if id == survivor.id));
            assert_eq!(app.form.values[0], "Second\nline\nFirst 工作");
            assert_eq!(app.form.values[1..], ["work"]);
            assert_eq!(app.form.work, survivor.work);
            assert_eq!(std::fs::read(&app.path).unwrap(), before);
            if attempt == 0 {
                handle_key(&mut app, KeyCode::Esc).unwrap();
                assert!(matches!(app.mode, Mode::ConfirmDiscard(_)));
                handle_key(&mut app, KeyCode::Char('y')).unwrap();
                assert!(app.merge_ids.is_empty());
                assert_eq!(std::fs::read(&app.path).unwrap(), before);
                continue;
            }
            let draft = std::mem::take(&mut app.form.values[0]);
            save_form(&mut app, Some(survivor.id)).unwrap();
            assert_eq!(std::fs::read(&app.path).unwrap(), before);
            app.form.values[0] = draft;
            for key in [
                KeyCode::Esc,
                KeyCode::Char('j'),
                KeyCode::Char('o'),
                KeyCode::Char('1'),
                KeyCode::Esc,
                KeyCode::Down,
                KeyCode::Char('o'),
                KeyCode::Char('2'),
            ] {
                handle_key(&mut app, key).unwrap();
            }
            write_and_quit(&mut app);
            let tasks = load_tasks(&app.path).unwrap();
            let merged = &tasks[&survivor.id];
            assert_eq!(merged.description, "Second\nline\n1\nFirst 工作\n2");
            assert!(merged.priority.is_none());
            assert_eq!(merged.work, survivor.work);
            assert_eq!(merged.created_at, survivor.created_at);
            assert_eq!(app.selected_task().unwrap().task.id, survivor.id);
            let source = original
                .iter()
                .find(|view| view.task.id != survivor.id)
                .unwrap();
            assert_eq!(tasks[&source.task.id].status, TaskStatus::Deleted);
            assert_eq!(tasks[&source.task.id].description, source.task.description);
            assert_eq!(tasks[&source.task.id].work, source.task.work);
            assert!(app.merge_ids.is_empty());
        }
    }

    #[test]
    fn form_description_deletes_words_and_lines_in_normal_mode() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        handle_key(&mut app, KeyCode::Tab).unwrap();
        handle_key(&mut app, KeyCode::Char('i')).unwrap();
        for ch in "dd dw".chars() {
            handle_key(&mut app, KeyCode::Char(ch)).unwrap();
        }
        assert_eq!(app.form.text(), "dd dw");
        handle_key(&mut app, KeyCode::Esc).unwrap();
        app.form.values[0] = "keep\n仕事 remove\nlast".into();
        app.form.cursor = "keep\n".len();

        for key in [KeyCode::Char('d'), KeyCode::Esc, KeyCode::Char('w')] {
            handle_key(&mut app, key).unwrap();
        }
        assert_eq!(app.form.text(), "keep\n仕事 remove\nlast");
        assert_eq!(&app.form.text()[app.form.cursor..], "remove\nlast");

        app.form.cursor = "keep\n".len();
        for (keys, expected) in [
            ("dw", "keep\nremove\nlast"),
            ("dw", "keep\n\nlast"),
            ("dd", "keep\nlast"),
            ("dd", "keep"),
            ("dd", ""),
        ] {
            for ch in keys.chars() {
                handle_key(&mut app, KeyCode::Char(ch)).unwrap();
            }
            assert_eq!(app.form.text(), expected);
        }
    }

    #[test]
    fn form_description_wraps_unicode_and_tracks_the_cursor() {
        let mut form = Form::default();
        form.values[0] = "abc工作👩‍💻\ntail".into();
        form.cursor = form.values[0].len();
        let (lines, cursor) = form_text_lines(&form, 0, 6, "Description", 3);
        assert_eq!(
            lines.iter().map(ToString::to_string).collect::<Vec<_>>(),
            [">  Description:", "  👩‍💻", "  tail", "  "]
        );
        assert_eq!(cursor, (2, 3));
        form.cursor = 3;
        assert_eq!(form_text_lines(&form, 0, 6, "Description", 3).1, (2, 2));
        form.cursor = 0;
        assert_eq!(form_text_lines(&form, 0, 6, "Description", 3).1, (2, 1));
    }

    #[test]
    fn form_description_marks_hidden_lines() {
        let mut form = Form::default();
        form.values[0] = "one\ntwo\nthree\nfour\nfive\nsix\nseven".into();
        for (cursor, marker) in [
            (0, "[↓ 2 more]"),
            (24, "[↑ 1 above · ↓ 1 below]"),
            (form.text().len(), "[↑ 2 above]"),
        ] {
            form.cursor = cursor;
            let (lines, _) = form_text_lines(&form, 0, 80, "Description", FORM_TEXT_ROWS);
            assert_eq!(lines.len(), 6); // Heading plus five description rows.
            assert_eq!(lines[0].to_string(), format!(">  Description:  {marker}"));
            assert_eq!(lines[0].spans.last().unwrap().style.bg, Some(accent()));
        }
    }

    #[test]
    fn long_form_description_scrolls_to_cursor_and_metadata_in_small_terminals() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        app.form.values[0] = format!("{}tail", "long description 工作 ".repeat(30));
        app.form.cursor = app.form.values[0].len();
        let before = app.form.values[0].clone();
        for (width, height) in [(80, 24), (40, 10), (20, 6)] {
            app.form.active = 0;
            app.form.cursor = app.form.values[0].len();
            app.form.insert = true;
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let ratatui::layout::Position { x, y } = terminal.get_cursor_position().unwrap();
            let buffer = terminal.backend().buffer();
            assert!(x < width && y > 0 && y < height - 1);
            let previous = if x > 1 {
                (x - 1, y)
            } else {
                (width - 2, y - 1)
            };
            assert_eq!(
                buffer[previous].symbol(),
                "l",
                "{width}x{height} cursor {x},{y}: {buffer:?}"
            );
            handle_key(&mut app, KeyCode::Tab).unwrap();
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let screen: String = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(screen.contains(">  Project:"));
            if height >= 24 {
                let rows: Vec<String> = terminal
                    .backend()
                    .buffer()
                    .content
                    .chunks(width as usize)
                    .map(|row| row.iter().map(|cell| cell.symbol()).collect())
                    .collect();
                let project = rows
                    .iter()
                    .position(|row| row.contains(">  Project:"))
                    .unwrap();
                assert!(rows[project - 2].contains("long description"));
                assert!(rows[project - 1].contains("────"));
                let separator = rows[project]
                    .chars()
                    .enumerate()
                    .find(|&(column, ch)| column > 2 && ch == '│')
                    .unwrap()
                    .0;
                for row in &rows[project + 1..=project + 3] {
                    assert_eq!(row.chars().nth(separator), Some('│'));
                }
            }
        }
        assert_eq!(app.form.values[0], before);
        assert!(!app.path.exists());
    }

    #[test]
    fn merge_ignores_completed_tasks_and_handles_empty_views() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        handle_key(&mut app, KeyCode::Char('m')).unwrap();
        handle_key(&mut app, KeyCode::Char('m')).unwrap();
        handle_key(&mut app, KeyCode::Enter).unwrap();
        assert!(app.merge_ids.is_empty());
        assert!(!app.path.exists());
        handle_key(&mut app, KeyCode::Esc).unwrap();
        app.form.values[0] = "Completed task".into();
        save_form(&mut app, None).unwrap();
        pick_task_state(&mut app, 'd');
        let before = std::fs::read(&app.path).unwrap();
        handle_key(&mut app, KeyCode::Char('m')).unwrap();
        handle_key(&mut app, KeyCode::Char('m')).unwrap();
        assert!(app.merge_ids.is_empty());
        handle_key(&mut app, KeyCode::Esc).unwrap();
        handle_key(&mut app, KeyCode::BackTab).unwrap();
        handle_key(&mut app, KeyCode::Char('m')).unwrap();
        assert!(matches!(app.mode, Mode::Normal));
        assert_eq!(std::fs::read(&app.path).unwrap(), before);
    }

    #[test]
    fn dashboard_jk_counts_move_by_tasks_and_stop_at_the_ends() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        app.select_project(Some("work"));
        for index in 0..15 {
            app.form.values = [format!("Task {index}"), "work".into()];
            save_form(&mut app, None).unwrap();
        }
        app.selected = 0;
        let press = |app: &mut App, keys: &str| {
            for key in keys.chars() {
                assert!(!handle_key(app, KeyCode::Char(key)).unwrap());
            }
        };
        for (keys, expected) in [("12j", 12), ("5k", 7), ("99j", 14), ("99k", 0), ("j", 1)] {
            press(&mut app, keys);
            assert_eq!(app.selected, expected);
        }
        press(&mut app, "5");
        assert!(!handle_key(&mut app, KeyCode::Esc).unwrap());
        press(&mut app, "mj2j");
        assert!(matches!(app.mode, Mode::Merge));
        assert_eq!(app.selected, 4);
    }

    #[test]
    fn dashboards_start_on_the_first_pending_task() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        for (project, description, state) in [
            ("work", "done work", None),
            ("work", "next work", Some(TaskState::Next)),
            ("work", "active work", Some(TaskState::InProgress)),
            ("improve", "done improvement", None),
            ("improve", "next improvement", Some(TaskState::Next)),
        ] {
            app.select_project(Some(project));
            app.form.values = [description.into(), project.into()];
            app.form.state = state.unwrap_or_default();
            save_form(&mut app, None).unwrap();
            if state.is_none() {
                pick_task_state(&mut app, 'd');
            }
        }

        let mut app = App::new(app.path).unwrap();
        assert_eq!(app.selected_task().unwrap().task.description, "active work");
        assert!(std::mem::take(&mut app.center_selected_task));
        for (key, expected) in [('w', "active work"), ('i', "next improvement")] {
            handle_key(&mut app, KeyCode::Char('p')).unwrap();
            handle_key(&mut app, KeyCode::Char(key)).unwrap();
            assert_eq!(app.visible_tasks()[0].task.status, TaskStatus::Completed);
            assert_eq!(app.selected_task().unwrap().task.description, expected);
            assert!(std::mem::take(&mut app.center_selected_task));
            handle_key(&mut app, KeyCode::BackTab).unwrap();
            assert_eq!(
                app.selected_task().unwrap().task.status,
                TaskStatus::Completed
            );
            assert!(!app.center_selected_task);
            handle_key(&mut app, KeyCode::Tab).unwrap();
            assert_eq!(app.selected_task().unwrap().task.description, expected);
            assert!(std::mem::take(&mut app.center_selected_task));
        }
    }

    #[test]
    fn recurring_tasks_rank_between_recent_done_and_pins() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        for (description, state) in [
            ("done", TaskState::None),
            ("pinned", TaskState::InProgress),
            ("active", TaskState::InProgress),
            ("recurring", TaskState::Next),
        ] {
            app.form.values[0] = description.into();
            app.form.state = state;
            app.form.cadence = (description == "recurring").then_some(crate::data::Cadence::Daily);
            save_form(&mut app, None).unwrap();
            app.selected = app
                .visible_tasks()
                .iter()
                .position(|view| view.task.description == description)
                .unwrap();
            match description {
                "done" => pick_task_state(&mut app, 'd'),
                "pinned" => {
                    handle_key(&mut app, KeyCode::Char('*')).unwrap();
                }
                _ => (),
            }
        }

        for state in [TaskState::Next, TaskState::Waiting] {
            let tasks = app.visible_tasks();
            assert_eq!(
                tasks
                    .iter()
                    .map(|view| view.task.description.as_str())
                    .collect::<Vec<_>>(),
                ["done", "recurring", "pinned", "active"]
            );
            assert_eq!(tasks[1].task.state, state);
            app.selected = 1;
            handle_key(&mut app, KeyCode::Char('*')).unwrap();
            assert!(!app.selected_task().unwrap().task.pinned);
            if state == TaskState::Next {
                pick_task_state(&mut app, 'd');
            }
        }
    }

    #[test]
    fn pinned_tasks_rank_below_recent_done_and_clear_on_completion() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        for (description, state) in [
            ("finished", TaskState::None),
            ("active", TaskState::InProgress),
            ("waiting", TaskState::Waiting),
        ] {
            app.form.values = [description.into(), "note".into()];
            app.form.state = state;
            save_form(&mut app, None).unwrap();
            if description == "finished" {
                pick_task_state(&mut app, 'd');
            }
        }
        handle_key(&mut app, KeyCode::Char('G')).unwrap();
        let id = app.selected_task().unwrap().task.id;
        handle_key(&mut app, KeyCode::Char('*')).unwrap();
        assert_eq!(app.selected, 1);
        assert_eq!(app.selected_task().unwrap().task.id, id);

        let mut app = App::new(app.path).unwrap();
        let tasks = app.visible_tasks();
        assert_eq!(tasks[0].task.status, TaskStatus::Completed);
        assert_eq!(tasks[1].task.id, id);
        assert_eq!(tasks[1].task.state, TaskState::Waiting);
        assert_eq!(tasks[2].task.state, TaskState::InProgress);
        let mut terminal = Terminal::new(TestBackend::new(80, 18)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let buffer = terminal.backend().buffer();
        let pin_rows: Vec<_> = (0..18)
            .filter(|&y| buffer[(1, y)].symbol() == "󰐃")
            .collect();
        let [top, bottom] = pin_rows[..] else {
            panic!("expected two pin borders: {pin_rows:?}");
        };
        assert_eq!(bottom, top + 2);
        assert_eq!(buffer[(0, top)].symbol(), "┏");
        assert_eq!(buffer[(0, bottom)].symbol(), "┗");
        let red = paper_color("red", Color::Rgb(177, 62, 53));
        let blue = paper_color("blue", Color::Rgb(0, 51, 153));
        for y in [top, bottom] {
            assert_eq!(buffer[(1, y)].fg, red);
            assert_eq!(buffer[(2, y)].symbol(), " ");
            assert_eq!(buffer[(13, y)].symbol(), "󰐃");
            assert_eq!(buffer[(14, y)].symbol(), "━");
            assert_eq!(buffer[(14, y)].fg, blue);
        }
        assert!((0..80).all(|x| buffer[(x, top + 1)].symbol() != "󰐃"));

        handle_key(&mut app, KeyCode::Char('k')).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(0, top + 1)].symbol(), "┗");
        assert_eq!(buffer[(1, top + 1)].symbol(), "󰐃");
        assert_eq!(buffer[(2, top + 1)].symbol(), " ");
        assert_eq!(buffer[(0, bottom)].symbol(), "┃");
        assert_eq!(buffer[(0, bottom)].fg, red);
        assert_eq!(buffer[(1, bottom + 1)].symbol(), "󰐃");
        assert_eq!(buffer[(2, bottom + 1)].symbol(), " ");
        assert_eq!(buffer[(14, bottom + 1)].symbol(), "━");
        assert_eq!(buffer[(14, bottom + 1)].fg, red);
        handle_key(&mut app, KeyCode::Char('j')).unwrap();

        handle_key(&mut app, KeyCode::Char('*')).unwrap();
        assert_eq!(app.selected_task().unwrap().task.id, id);
        assert_eq!(app.selected, 2);
        assert!(!app.selected_task().unwrap().task.pinned);
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert!(!terminal
            .backend()
            .buffer()
            .content
            .iter()
            .any(|cell| cell.symbol() == "󰐃"));

        handle_key(&mut app, KeyCode::Char('*')).unwrap();
        pick_task_state(&mut app, 'd');
        let task = &app.selected_task().unwrap().task;
        assert_eq!(task.id, id);
        assert_eq!(task.status, TaskStatus::Completed);
        assert!(!task.pinned);

        pick_task_state(&mut app, 'w');
        let task = &app.selected_task().unwrap().task;
        assert_eq!(task.id, id);
        assert_eq!(task.status, TaskStatus::Pending);
        assert_eq!(app.selected, 2);
        assert!(!task.pinned);
    }

    #[test]
    fn project_views_scope_tasks_search_and_status() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        for (description, project) in [
            ("work task", "work"),
            ("work in description only", "improve"),
            ("custom project", "workshop"),
            ("unassigned", ""),
        ] {
            app.form.values = [description.into(), project.into()];
            save_form(&mut app, None).unwrap();
        }
        let before = std::fs::read_to_string(&app.path).unwrap();
        app.selected = 3;
        app.selected_line = 2;
        handle_key(&mut app, KeyCode::Char('p')).unwrap();
        handle_key(&mut app, KeyCode::Char('w')).unwrap();
        assert_eq!(app.project, Some("work"));
        assert_eq!((app.selected, app.selected_line), (0, 0));
        assert_eq!(app.visible_tasks().len(), 1);
        assert_eq!(app.selected_task().unwrap().task.description, "work task");
        app.filter = "missing".into();
        assert!(app.visible_tasks().is_empty());
        app.filter.clear();
        handle_key(&mut app, KeyCode::BackTab).unwrap();
        assert_eq!(app.project, Some("work"));
        assert!(app.visible_tasks().is_empty());
        handle_key(&mut app, KeyCode::Tab).unwrap();
        assert_eq!(app.visible_tasks().len(), 1);
        pick_task_state(&mut app, 'd');
        handle_key(&mut app, KeyCode::BackTab).unwrap();
        assert_eq!(app.visible_tasks().len(), 1);
        assert_eq!(
            app.selected_task().unwrap().task.project.as_deref(),
            Some("work")
        );
        handle_key(&mut app, KeyCode::Tab).unwrap();
        let after_completion = std::fs::read_to_string(&app.path).unwrap();
        assert_ne!(before, after_completion);
        assert!(!handle_key(&mut app, KeyCode::Esc).unwrap());
        assert_eq!(app.project, None);
        assert_eq!(app.visible_tasks().len(), 4);
        handle_key(&mut app, KeyCode::Char('p')).unwrap();
        handle_key(&mut app, KeyCode::Char('-')).unwrap();
        assert_eq!(app.visible_tasks().len(), 1);
        assert_eq!(app.selected_task().unwrap().task.description, "unassigned");
        handle_key(&mut app, KeyCode::Char('p')).unwrap();
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        assert_eq!(app.project, None);
        assert_eq!(
            std::fs::read_to_string(&app.path).unwrap(),
            after_completion
        );
        assert!(handle_key(&mut app, KeyCode::Esc).unwrap());
    }

    #[test]
    fn leaving_a_board_project_keeps_the_selected_task() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        for (description, project) in [("first", "read"), ("keep selected", "work")] {
            app.form.values = [description.into(), project.into()];
            app.form.state = TaskState::Next;
            save_form(&mut app, None).unwrap();
        }
        app.toggle_board();
        let first = app.visible_tasks()[0].task.clone();
        let selected = app.visible_tasks()[1].task.clone();
        handle_key(&mut app, KeyCode::Char('p')).unwrap();
        handle_key(
            &mut app,
            KeyCode::Char(project_shortcut(selected.project.as_deref().unwrap())),
        )
        .unwrap();
        assert_eq!(app.selected_task().unwrap().task.id, selected.id);
        assert!(!handle_key(&mut app, KeyCode::Esc).unwrap());
        assert_eq!(app.project, None);
        assert_eq!(app.visible_tasks()[0].task.id, first.id);
        assert_eq!(app.selected_task().unwrap().task.id, selected.id);
    }

    #[test]
    fn project_picker_cancels_and_new_tasks_use_current_project() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        for project in PROJECTS.iter().filter(|project| !project.is_empty()) {
            handle_key(&mut app, KeyCode::Char('p')).unwrap();
            handle_key(&mut app, KeyCode::Char(project_shortcut(project))).unwrap();
            assert_eq!(app.project, Some(*project));
            handle_key(&mut app, KeyCode::Char('p')).unwrap();
            handle_key(&mut app, KeyCode::Char('z')).unwrap();
            assert!(matches!(app.mode, Mode::Project));
            assert!(!handle_key(&mut app, KeyCode::Esc).unwrap());
            assert_eq!(app.project, Some(*project));
            handle_key(&mut app, KeyCode::Char('a')).unwrap();
            assert_eq!(app.form.values[1], *project);
            app.form.values[0] = format!("new {project} task");
            save_form(&mut app, None).unwrap();
            assert_eq!(app.visible_tasks().len(), 1);
            assert_eq!(
                app.selected_task().unwrap().task.project.as_deref(),
                Some(*project)
            );
        }
        let mut terminal = Terminal::new(TestBackend::new(120, 12)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let screen = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(screen.contains("new recurring task"));
        handle_key(&mut app, KeyCode::Char('p')).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let screen = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(screen.contains("󰃖 [W]ork"));
        assert!(screen.contains(" [A]ll projects"));
        assert!(screen.contains("❯ ↻ Rec[u]rring  ✓"));
        let buffer = terminal.backend().buffer();
        let (x, y) = (0..12)
            .find_map(|y| {
                (0..120)
                    .find(|&x| buffer[(x, y)].symbol() == "╭")
                    .map(|x| (x, y))
            })
            .unwrap();
        let height = PROJECTS.len() as u16 + 4;
        assert!(x > 20);
        assert_eq!(y, (12 - height) / 2);
        assert_eq!(buffer[(x, y + height - 1)].symbol(), "╰");
        let mut small = Terminal::new(TestBackend::new(30, 6)).unwrap();
        small.draw(|frame| draw(frame, &mut app)).unwrap();
        let screen: String = small
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(screen.contains("❯ ↻ Rec[u]rring  ✓"));
        handle_key(&mut app, KeyCode::Up).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let screen: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(screen.contains("❯ 󰘬 [O]pen source"));
        assert!(screen.contains("  ↻ Rec[u]rring  ✓"));
        assert_eq!(app.project, Some("recurring"));
        handle_key(&mut app, KeyCode::Enter).unwrap();
        assert_eq!(app.project, Some("opensource"));
    }

    #[test]
    fn search_keeps_the_table_visible_and_only_commits_on_enter() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        for (description, state) in [
            ("apple task", TaskState::Next),
            ("apricot task", TaskState::InProgress),
            ("banana task", TaskState::Waiting),
        ] {
            app.form.values[0] = description.into();
            app.form.state = state;
            save_form(&mut app, None).unwrap();
        }
        let before = fs::read(&app.path).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(46, 15)).unwrap();
        app.filter = "a".into();
        for key in [KeyCode::Char('/'), KeyCode::Char('p'), KeyCode::Char('p')] {
            handle_key(&mut app, key).unwrap();
        }
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let screen: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        let header = |terminal: &Terminal<TestBackend>| -> String {
            let buffer = terminal.backend().buffer();
            buffer.content[..buffer.area.width as usize]
                .iter()
                .map(|cell| cell.symbol())
                .collect()
        };
        let filter_column = header(&terminal).find(" app").unwrap();
        assert_eq!(terminal.get_cursor_position().unwrap().y, 0);
        assert!(screen.contains("apple task"));
        assert!(!screen.contains("apricot task"));
        assert_eq!(app.filter, "a");
        handle_key(&mut app, KeyCode::Esc).unwrap();
        assert_eq!(app.visible_tasks().len(), 3);
        for key in [KeyCode::Char('/'), KeyCode::Char('p'), KeyCode::Enter] {
            handle_key(&mut app, key).unwrap();
        }
        assert_eq!(app.visible_tasks().len(), 2);
        assert_eq!(app.filter, "ap");
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert_eq!(header(&terminal).find(" ap"), Some(filter_column));
        assert_eq!(fs::read(&app.path).unwrap(), before);
        app.selected = app
            .visible_tasks()
            .iter()
            .position(|view| view.task.state == TaskState::Next)
            .unwrap();
        pick_task_state(&mut app, 'd');
        let mut wide = Terminal::new(TestBackend::new(80, 15)).unwrap();
        wide.draw(|frame| draw(frame, &mut app)).unwrap();
        let screen: String = wide
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(screen.contains("󰔟 1   󰓦 0   󰏤 0    1   (24h)"));
        assert!(header(&wide).contains(" ap"));
        assert!(!handle_key(&mut app, KeyCode::Esc).unwrap());
        assert!(app.filter.is_empty());
        wide.draw(|frame| draw(frame, &mut app)).unwrap();
        let header: String = wide.backend().buffer().content[..80]
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(header.contains("󰔟 1   󰓦 0   󰏤 1    1   (24h)"));
    }

    #[test]
    fn form_adds_edits_and_clears_task_fields() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        assert_eq!(app.form.active, TITLE_FIELD);
        handle_key(&mut app, KeyCode::Char('T')).unwrap();
        handle_key(&mut app, KeyCode::Enter).unwrap();
        handle_key(&mut app, KeyCode::Char('i')).unwrap();
        for value in ["test", "w"] {
            for ch in value.chars() {
                handle_key(&mut app, KeyCode::Char(ch)).unwrap();
            }
            handle_key(&mut app, KeyCode::Tab).unwrap();
        }
        handle_key(&mut app, KeyCode::Char(' ')).unwrap();
        write_and_quit(&mut app);
        let task = &app.tasks[0].task;
        let id = task.id;
        assert_eq!(task.description, "test");
        assert_eq!(task.title.as_deref(), Some("T"));
        assert_eq!(task.project.as_deref(), Some("work"));
        assert_eq!(task.state, TaskState::Next);

        handle_key(&mut app, KeyCode::Char('e')).unwrap();
        assert_eq!(app.form.values, ["test", "work"]);
        handle_key(&mut app, KeyCode::Tab).unwrap();
        handle_key(&mut app, KeyCode::Backspace).unwrap();
        handle_key(&mut app, KeyCode::Tab).unwrap();
        handle_key(&mut app, KeyCode::Char('s')).unwrap();
        write_and_quit(&mut app);
        let task = &app.tasks[0].task;
        assert_eq!(task.id, id);
        assert!(task.project.is_none());
        assert!(task.priority.is_none());
        assert!(task.estimate.is_none());
        assert_eq!(task.state, TaskState::None);
    }

    #[test]
    fn title_or_untitled_headline_is_bold() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        app.form.values[0] = "Legacy body\nSecond line".into();
        app.form.state = TaskState::Next;
        save_form(&mut app, None).unwrap();
        let id = app.tasks[0].task.id;
        let mut terminal = Terminal::new(TestBackend::new(100, 26)).unwrap();
        let bold = |buffer: &ratatui::buffer::Buffer, word: &str| {
            buffer
                .content
                .windows(word.len())
                .find(|cells| cells.iter().map(|cell| cell.symbol()).collect::<String>() == word)
                .unwrap()
                .iter()
                .all(|cell| cell.modifier.contains(Modifier::BOLD))
        };
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert!(bold(terminal.backend().buffer(), "Legacy body"));
        assert!(!bold(terminal.backend().buffer(), "Second line"));
        open_task_form(&mut app, id);
        assert!(app.form.title.is_empty());
        handle_key(&mut app, KeyCode::BackTab).unwrap();
        for ch in "iExplicit title".chars() {
            handle_key(&mut app, KeyCode::Char(ch)).unwrap();
        }
        handle_key(&mut app, KeyCode::Enter).unwrap();
        assert_eq!(app.form.active, 0);
        write_and_quit(&mut app);
        assert_eq!(app.tasks[0].task.title.as_deref(), Some("Explicit title"));
        assert_eq!(app.tasks[0].task.description, "Legacy body\nSecond line");
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert!(bold(terminal.backend().buffer(), "Explicit title"));
        assert!(!bold(terminal.backend().buffer(), "Legacy body"));
        app.filter = "explicit title".into();
        assert_eq!(app.visible_tasks().len(), 1);
        open_task_form(&mut app, id);
        app.form.title.clear();
        write_and_quit(&mut app);
        assert_eq!(app.tasks[0].task.title, None);
    }

    #[test]
    fn empty_description_and_cancel_do_not_write() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        assert_eq!(app.form.active, TITLE_FIELD);
        write_and_quit(&mut app);
        assert!(matches!(app.mode, Mode::Form(None)));
        assert_eq!(app.form.active, 0);
        handle_key(&mut app, KeyCode::Char('x')).unwrap();
        handle_key(&mut app, KeyCode::Esc).unwrap();
        assert!(!app.form.insert);
        handle_key(&mut app, KeyCode::Esc).unwrap();
        assert!(matches!(app.mode, Mode::ConfirmDiscard(None)));
        handle_key(&mut app, KeyCode::Char('y')).unwrap();
        assert!(matches!(app.mode, Mode::Normal));
        assert!(!app.path.exists());
    }

    #[test]
    fn discard_confirmation_keeps_drafts_unless_explicitly_confirmed() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        for ch in "draft".chars() {
            handle_key(&mut app, KeyCode::Char(ch)).unwrap();
        }
        handle_key(&mut app, KeyCode::Esc).unwrap();
        assert!(matches!(app.mode, Mode::Form(None)));
        for cancel in [KeyCode::Char('n'), KeyCode::Esc, KeyCode::Enter] {
            handle_key(&mut app, KeyCode::Esc).unwrap();
            assert!(matches!(app.mode, Mode::ConfirmDiscard(None)));
            let mut terminal = Terminal::new(TestBackend::new(80, 12)).unwrap();
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let screen = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>();
            assert!(screen.contains("Discard unsaved changes?"));
            handle_key(&mut app, KeyCode::Char('x')).unwrap();
            assert!(matches!(app.mode, Mode::ConfirmDiscard(None)));
            handle_key(&mut app, cancel).unwrap();
            assert!(matches!(app.mode, Mode::Form(None)));
            assert_eq!(app.form.title, "draft");
            assert!(!app.path.exists());
        }
        handle_key(&mut app, KeyCode::Esc).unwrap();
        handle_key(&mut app, KeyCode::Char('y')).unwrap();
        assert!(matches!(app.mode, Mode::Normal));
        assert!(!app.path.exists());
    }

    #[test]
    fn force_quit_discards_new_and_edited_forms_without_writing() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        for ch in "new".chars() {
            handle_key(&mut app, KeyCode::Char(ch)).unwrap();
        }
        handle_key(&mut app, KeyCode::Esc).unwrap();
        for ch in ":q!".chars() {
            handle_key(&mut app, KeyCode::Char(ch)).unwrap();
        }
        handle_key(&mut app, KeyCode::Enter).unwrap();
        assert!(matches!(app.mode, Mode::Normal));
        assert!(!app.path.exists());
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        handle_key(&mut app, KeyCode::Tab).unwrap();
        handle_key(&mut app, KeyCode::Char('i')).unwrap();
        for ch in "saved".chars() {
            handle_key(&mut app, KeyCode::Char(ch)).unwrap();
        }
        write_and_quit(&mut app);
        let before = std::fs::read_to_string(&app.path).unwrap();
        handle_key(&mut app, KeyCode::Char('e')).unwrap();
        handle_key(&mut app, KeyCode::Char('x')).unwrap();
        handle_key(&mut app, KeyCode::Esc).unwrap();
        assert!(matches!(app.mode, Mode::ConfirmDiscard(Some(_))));
        handle_key(&mut app, KeyCode::Char('n')).unwrap();
        for ch in ":q!".chars() {
            handle_key(&mut app, KeyCode::Char(ch)).unwrap();
        }
        handle_key(&mut app, KeyCode::Enter).unwrap();
        assert!(matches!(app.mode, Mode::Normal));
        assert_eq!(std::fs::read_to_string(&app.path).unwrap(), before);
        handle_key(&mut app, KeyCode::Char('e')).unwrap();
        assert_eq!(app.form.values[0], "saved");
        handle_key(&mut app, KeyCode::Esc).unwrap();
        assert!(matches!(app.mode, Mode::Normal));
    }

    #[test]
    fn discard_detection_ignores_focus_but_includes_work_details() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        app.select_project(Some("work"));
        handle_key(&mut app, KeyCode::Char('f')).unwrap();
        handle_key(&mut app, KeyCode::Char('2')).unwrap();
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        handle_key(&mut app, KeyCode::BackTab).unwrap();
        handle_key(&mut app, KeyCode::Esc).unwrap();
        assert!(matches!(app.mode, Mode::Normal));
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        app.form.focus(CATEGORY_FIELD);
        handle_key(&mut app, KeyCode::Char('2')).unwrap();
        handle_key(&mut app, KeyCode::Esc).unwrap();
        assert!(matches!(app.mode, Mode::ConfirmDiscard(None)));
        handle_key(&mut app, KeyCode::Char('n')).unwrap();
        assert_eq!(app.form.work.category, WorkCategory::Review);
        handle_key(&mut app, KeyCode::Char('5')).unwrap();
        handle_key(&mut app, KeyCode::Esc).unwrap();
        assert!(matches!(app.mode, Mode::Normal));
        assert!(!app.path.exists());
    }

    #[test]
    fn vim_edits_description_in_place() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        handle_key(&mut app, KeyCode::Tab).unwrap();
        handle_key(&mut app, KeyCode::Char('i')).unwrap();
        for ch in "fix tests".chars() {
            handle_key(&mut app, KeyCode::Char(ch)).unwrap();
        }
        for key in [
            KeyCode::Esc,
            KeyCode::Char('0'),
            KeyCode::Char('w'),
            KeyCode::Char('i'),
        ] {
            handle_key(&mut app, key).unwrap();
        }
        for ch in "unit ".chars() {
            handle_key(&mut app, KeyCode::Char(ch)).unwrap();
        }
        for key in [
            KeyCode::Esc,
            KeyCode::Char('b'),
            KeyCode::Char('x'),
            KeyCode::Char('A'),
            KeyCode::Char('!'),
            KeyCode::Esc,
        ] {
            handle_key(&mut app, key).unwrap();
        }
        write_and_quit(&mut app);
        assert_eq!(app.tasks[0].task.description, "fix nit tests!");
    }

    #[test]
    fn normal_e_moves_to_word_ends() {
        let mut form = Form {
            values: ["你好... test".into(), String::new()],
            ..Form::default()
        };
        for prefix in ["你", "你好..", "你好... tes", "你好... tes"] {
            form.edit_description(KeyCode::Char('e'));
            assert_eq!(form.cursor, prefix.len());
        }
    }

    #[test]
    fn description_find_respects_line_boundaries_and_repeats_in_both_directions() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("tasks.jsonl")).unwrap();
        app.mode = Mode::Form(None);
        app.form.values[0] = "é?é?é:\n?é".into();

        for (keys, prefix) in [
            ("f?", "é"),
            (";", "é?é"),
            (";", "é?é"),
            ("f:", "é?é?é"),
            ("Fé", "é?é?"),
            (";", "é?"),
            (";", ""),
            (";", ""),
        ] {
            for ch in keys.chars() {
                handle_key(&mut app, KeyCode::Char(ch)).unwrap();
            }
            assert_eq!(app.form.cursor, prefix.len(), "{keys}");
        }
        handle_key(&mut app, KeyCode::Char('f')).unwrap();
        handle_key(&mut app, KeyCode::Esc).unwrap();
        assert!(matches!(app.mode, Mode::Form(None)));
        assert!(!app.form.motions.is_finding());
    }

    #[test]
    fn text_cursor_respects_unicode_boundaries() {
        let mut form = Form {
            values: ["你好".to_string(), String::new()],
            ..Form::default()
        };
        for key in [
            KeyCode::Char('l'),
            KeyCode::Char('x'),
            KeyCode::Char('a'),
            KeyCode::Char('🙂'),
            KeyCode::Left,
            KeyCode::Backspace,
            KeyCode::Char('好'),
        ] {
            form.edit_description(key);
        }
        assert_eq!(form.values[0], "好🙂");
        assert_eq!(form.cursor, "好".len());
    }

    #[test]
    fn description_newlines_and_field_navigation_only_save_on_wq() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        handle_key(&mut app, KeyCode::Tab).unwrap();
        handle_key(&mut app, KeyCode::Char('i')).unwrap();
        for ch in "test".chars() {
            handle_key(&mut app, KeyCode::Char(ch)).unwrap();
        }
        for key in [
            KeyCode::Enter,
            KeyCode::Char('a'),
            KeyCode::Esc,
            KeyCode::Char('o'),
            KeyCode::Char('b'),
            KeyCode::Esc,
            KeyCode::Char('O'),
            KeyCode::Char('-'),
        ] {
            handle_key(&mut app, key).unwrap();
            assert_eq!(app.form.active, 0);
        }
        assert_eq!(app.form.text(), "test\na\n-\nb");
        for (key, active) in [
            (KeyCode::Tab, PROJECT_FIELD),
            (KeyCode::Enter, STATE_FIELD),
            (KeyCode::Enter, LINKS_FIELD),
            (KeyCode::Tab, CATEGORY_FIELD),
            (KeyCode::Tab, TITLE_FIELD),
            (KeyCode::Enter, 0),
        ] {
            handle_key(&mut app, key).unwrap();
            assert_eq!(app.form.active, active);
            assert!(!app.path.exists());
        }
        for ch in ":bad".chars() {
            handle_key(&mut app, KeyCode::Char(ch)).unwrap();
        }
        handle_key(&mut app, KeyCode::Enter).unwrap();
        assert!(matches!(app.mode, Mode::Command(None)));
        assert!(!app.path.exists());
        handle_key(&mut app, KeyCode::Esc).unwrap();
        write_and_quit(&mut app);
        assert!(matches!(app.mode, Mode::Normal));
        assert_eq!(app.tasks[0].task.description, "test\na\n-\nb");
    }

    #[test]
    fn vim_list_navigation_clamps_to_the_visible_view_and_never_writes() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        for index in 0..12 {
            app.form.values[0] = format!("task {index}");
            save_form(&mut app, None).unwrap();
        }
        let before = std::fs::read_to_string(&app.path).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(80, 12)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert_eq!(app.half_page, 3);
        handle_key(&mut app, KeyCode::Char('G')).unwrap();
        assert_eq!(app.selected, 11);
        handle_key_event(
            &mut app,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        )
        .unwrap();
        assert_eq!(app.selected, 8);
        handle_key_event(
            &mut app,
            KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL),
        )
        .unwrap();
        assert_eq!(app.selected, 11);
        handle_key(&mut app, KeyCode::Char('g')).unwrap();
        assert_eq!(app.selected, 11);
        handle_key(&mut app, KeyCode::Char('k')).unwrap();
        handle_key(&mut app, KeyCode::Char('g')).unwrap();
        assert_eq!(app.selected, 10);
        handle_key(&mut app, KeyCode::Char('g')).unwrap();
        assert_eq!(app.selected, 0);
        handle_key_event(
            &mut app,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        )
        .unwrap();
        assert_eq!(app.selected, 0);

        app.filter = "task 1".to_string();
        handle_key(&mut app, KeyCode::Char('G')).unwrap();
        assert_eq!(app.selected, 2);
        let mut terminal = Terminal::new(TestBackend::new(80, 8)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert_eq!(app.half_page, 1);
        handle_key_event(
            &mut app,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        )
        .unwrap();
        assert_eq!(app.selected, 1);
        app.filter = "no matches".to_string();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        handle_key(&mut app, KeyCode::Char('G')).unwrap();
        handle_key_event(
            &mut app,
            KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL),
        )
        .unwrap();
        assert_eq!(app.selected, 0);
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        for ch in ['u', 'd'] {
            handle_key_event(
                &mut app,
                KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL),
            )
            .unwrap();
        }
        assert!(app.form.values[0].is_empty());
        assert_eq!(std::fs::read_to_string(&app.path).unwrap(), before);
    }

    #[test]
    fn viewing_done_does_not_recomplete_tasks() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        app.form.values[0] = "done task".to_string();
        save_form(&mut app, None).unwrap();
        pick_task_state(&mut app, 'd');
        assert_eq!(app.visible_tasks()[0].task.status, TaskStatus::Completed);
        let before = std::fs::read_to_string(&app.path).unwrap();
        pick_task_state(&mut app, 'd');
        assert!(matches!(app.mode, Mode::Normal));
        handle_key(&mut app, KeyCode::BackTab).unwrap();
        assert_eq!(app.status_name(), "Done");
        assert_eq!(app.visible_tasks()[0].task.status, TaskStatus::Completed);
        handle_key(&mut app, KeyCode::Char('s')).unwrap();
        assert_eq!(app.state_selected, DONE_CHOICE);
        handle_key(&mut app, KeyCode::Enter).unwrap();
        assert!(matches!(app.mode, Mode::Normal));
        assert_eq!(std::fs::read_to_string(&app.path).unwrap(), before);
        handle_key(&mut app, KeyCode::Tab).unwrap();
        assert_eq!(app.status_name(), "Pending");
        assert_eq!(app.visible_tasks()[0].task.status, TaskStatus::Completed);
        handle_key(&mut app, KeyCode::BackTab).unwrap();
        assert_eq!(app.status_name(), "Done");
        assert_eq!(app.visible_tasks().len(), 1);
        handle_key(&mut app, KeyCode::Char('x')).unwrap();
        assert!(matches!(app.mode, Mode::ConfirmDelete(_)));
        handle_key(&mut app, KeyCode::Char('y')).unwrap();
        for key in [KeyCode::Tab, KeyCode::BackTab] {
            handle_key(&mut app, key).unwrap();
            assert!(app.visible_tasks().is_empty());
        }
    }

    #[test]
    fn tab_cycles_workflow_views_without_changing_tasks_or_filters() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        for (description, project, state) in [
            ("match backlog", "work", TaskState::None),
            ("match next", "work", TaskState::Next),
            ("match doing", "work", TaskState::InProgress),
            ("match on hold", "work", TaskState::Waiting),
            ("excluded by search", "work", TaskState::None),
            ("match other project", "note", TaskState::None),
            ("match done", "work", TaskState::Waiting),
        ] {
            app.form.values = [description.into(), project.into()];
            app.form.state = state;
            save_form(&mut app, None).unwrap();
        }
        app.select_project(Some("work"));
        app.filter = "match done".into();
        pick_task_state(&mut app, 'd');
        app.filter = "match".into();
        let before = std::fs::read(&app.path).unwrap();
        let check_view = |app: &App, name: &str| {
            assert_eq!(app.status_name(), name);
            let tasks = app.visible_tasks();
            assert_eq!(tasks.len(), 1);
            assert_eq!(
                tasks[0].task.description,
                format!("match {}", name.to_lowercase())
            );
        };
        for state in TaskState::ALL {
            handle_key(&mut app, KeyCode::Tab).unwrap();
            check_view(&app, state_name(state));
        }
        handle_key(&mut app, KeyCode::Tab).unwrap();
        check_view(&app, "Done");
        for state in TaskState::ALL.into_iter().rev() {
            handle_key(&mut app, KeyCode::BackTab).unwrap();
            check_view(&app, state_name(state));
        }
        handle_key(&mut app, KeyCode::BackTab).unwrap();
        assert_eq!(app.status_name(), "Pending");
        assert_eq!(app.visible_tasks().len(), 5);
        assert_eq!(std::fs::read(&app.path).unwrap(), before);
    }

    #[test]
    fn completion_and_reopening_keep_the_same_task_selected() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        for description in ["first task", "second task"] {
            app.form.values[0] = description.to_string();
            save_form(&mut app, None).unwrap();
        }
        app.selected = 1;
        let id = app.selected_task().unwrap().task.id;
        pick_task_state(&mut app, 'd');
        assert_eq!(app.selected, 0);
        assert_eq!(app.selected_task().unwrap().task.id, id);
        assert_eq!(
            app.selected_task().unwrap().task.status,
            TaskStatus::Completed
        );
        pick_task_state(&mut app, 's');
        assert_eq!(app.selected, 1);
        assert_eq!(app.selected_task().unwrap().task.id, id);
        assert_eq!(
            app.selected_task().unwrap().task.status,
            TaskStatus::Pending
        );
    }

    #[test]
    fn pending_view_includes_only_recent_completions_and_honors_filter() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        app.form.values[0] = "recent work".to_string();
        save_form(&mut app, None).unwrap();
        let now = OffsetDateTime::now_utc();
        app.tasks[0].task.status = TaskStatus::Completed;
        for (at, visible) in [
            (
                Some((now - time::Duration::hours(23)).format(&Rfc3339).unwrap()),
                true,
            ),
            (
                Some((now - time::Duration::hours(25)).format(&Rfc3339).unwrap()),
                false,
            ),
            (
                Some((now + time::Duration::hours(1)).format(&Rfc3339).unwrap()),
                false,
            ),
            (Some("invalid".to_string()), false),
            (None, false),
        ] {
            app.tasks[0].task.completed_at = at;
            assert_eq!(!app.visible_tasks().is_empty(), visible);
        }
        app.tasks[0].task.completed_at = Some(now.format(&Rfc3339).unwrap());
        app.filter = "missing".to_string();
        assert!(app.visible_tasks().is_empty());
        app.filter = "recent".to_string();
        assert_eq!(app.visible_tasks().len(), 1);
        app.tasks[0].task.status = TaskStatus::Deleted;
        assert!(app.visible_tasks().is_empty());
    }

    #[test]
    fn board_completion_requires_confirmation() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        app.form.values[0] = "Check the draft".into();
        app.form.state = TaskState::Waiting;
        save_form(&mut app, None).unwrap();
        app.toggle_board();
        let id = app.selected_task().unwrap().task.id;
        let before = fs::read(&app.path).unwrap();

        handle_key(&mut app, KeyCode::Char('x')).unwrap();
        assert!(matches!(app.mode, Mode::ConfirmDelete(task) if task == id));
        handle_key(&mut app, KeyCode::Enter).unwrap();
        assert!(matches!(app.mode, Mode::Normal));
        assert_eq!(fs::read(&app.path).unwrap(), before);

        for key in ['S', 'S'] {
            handle_key(&mut app, KeyCode::Char(key)).unwrap();
        }
        assert!(matches!(app.mode, Mode::ConfirmDone(task) if task == id));
        handle_key(&mut app, KeyCode::Esc).unwrap();
        assert_eq!(fs::read(&app.path).unwrap(), before);

        pick_task_state(&mut app, 'd');
        assert!(matches!(app.mode, Mode::ConfirmDone(task) if task == id));
        handle_key(&mut app, KeyCode::Char('y')).unwrap();
        assert_eq!(
            load_tasks(&app.path).unwrap()[&id].status,
            TaskStatus::Completed
        );
    }

    #[test]
    fn selection_follows_task_after_confirming_done() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        for description in ["first task", "second task"] {
            app.form.values[0] = description.into();
            save_form(&mut app, None).unwrap();
        }
        app.selected = 1;
        let id = app.selected_task().unwrap().task.id;
        app.mode = Mode::ConfirmDone(id);
        handle_key(&mut app, KeyCode::Char('y')).unwrap();
        assert_eq!(app.selected, 0);
        assert_eq!(app.selected_task().unwrap().task.id, id);
        assert_eq!(
            app.selected_task().unwrap().task.status,
            TaskStatus::Completed
        );
    }

    #[test]
    fn completed_rows_are_crossed_out_and_can_be_reopened() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        app.form.values = ["wrapped description ".repeat(6), "work".to_string()];
        save_form(&mut app, None).unwrap();
        let id = app.selected_task().unwrap().task.id;
        pick_task_state(&mut app, 'd');
        handle_key(&mut app, KeyCode::Char('L')).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(80, 20)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let background = project_row_style("work").bg;
        let buffer = terminal.backend().buffer();
        let rows: Vec<_> = buffer
            .content
            .chunks(80)
            .filter(|row| Some(row[1].bg) == background && !matches!(row[0].symbol(), "┏" | "┗"))
            .collect();
        assert!(rows.len() > 1);
        let description_start = rows[0]
            .iter()
            .position(|cell| cell.symbol() == "w")
            .unwrap();
        assert!(rows[0][..description_start]
            .iter()
            .any(|cell| cell.symbol() == ""));
        for row in &rows {
            assert!(row[..description_start]
                .iter()
                .all(|cell| !cell.modifier.contains(Modifier::CROSSED_OUT)));
            assert!(row[description_start..79]
                .iter()
                .any(|cell| cell.symbol() != " "));
            let description_end = row
                .iter()
                .position(|cell| cell.symbol() == "│" && cell.fg == Color::Rgb(157, 169, 178))
                .unwrap();
            assert!(row[description_start..description_end]
                .iter()
                .filter(|cell| cell.symbol() != " ")
                .all(|cell| cell.modifier.contains(Modifier::CROSSED_OUT)
                    && cell.fg == Color::Rgb(120, 128, 136)
                    && !cell.modifier.contains(Modifier::DIM)));
        }
        assert_eq!(
            buffer
                .content
                .iter()
                .skip(80)
                .filter(|cell| cell.symbol() == "")
                .count(),
            1
        );
        for view in [DashboardView::Pending, DashboardView::Done] {
            app.view = view;
            pick_task_state(&mut app, 's');
            let task = &app.tasks[0].task;
            assert_eq!(task.id, id);
            assert_eq!(task.status, TaskStatus::Pending);
            assert!(task.completed_at.is_none());
            app.view = DashboardView::Pending;
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            assert!(terminal
                .backend()
                .buffer()
                .content
                .chunks(80)
                .filter(|row| Some(row[1].bg) == background)
                .all(|row| row[1..79].iter().all(|cell| !cell
                    .modifier
                    .intersects(Modifier::DIM | Modifier::CROSSED_OUT))));
            pick_task_state(&mut app, 'd');
        }
    }

    #[test]
    fn view_labels_have_distinct_backgrounds_and_bold_foregrounds() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        let pending = app.status_label().style;
        let mut terminal = Terminal::new(TestBackend::new(80, 12)).unwrap();
        for name in ["Pending", "Done", "On hold", "Doing", "Next", "Backlog"] {
            let style = app.status_label().style;
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let title = &terminal.backend().buffer().content[..80];
            assert!(title.iter().any(|cell| cell.symbol() == &name[..1]
                && Some(cell.fg) == style.fg
                && Some(cell.bg) == style.bg
                && cell.modifier.contains(Modifier::BOLD)));
            if name == "Done" {
                assert_ne!(pending.bg, style.bg);
                assert_ne!(pending.fg, style.fg);
            }
            handle_key(&mut app, KeyCode::BackTab).unwrap();
        }
    }

    #[test]
    fn done_view_sorts_by_completion_time_not_urgency() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        for description in ["older", "recent", "pending"] {
            app.form.values[0] = description.to_string();
            save_form(&mut app, None).unwrap();
        }
        for (description, at) in [
            ("older", "2030-01-01T10:00:00Z"),
            ("recent", "2030-01-01T05:00:00-07:00"),
        ] {
            let id = app
                .tasks
                .iter()
                .find(|view| view.task.description == description)
                .unwrap()
                .task
                .id;
            append_event(
                &app.path,
                &crate::data::envelope_at(id, "test", at.to_string(), Event::TaskCompleted)
                    .unwrap(),
            )
            .unwrap();
        }
        app.reload().unwrap();
        assert_eq!(app.visible_tasks()[0].task.description, "pending");
        handle_key(&mut app, KeyCode::BackTab).unwrap();
        assert_eq!(
            app.visible_tasks()
                .iter()
                .map(|view| view.task.description.as_str())
                .collect::<Vec<_>>(),
            ["recent", "older"]
        );
        app.filter = "old".to_string();
        assert_eq!(app.visible_tasks()[0].task.description, "older");
        app.filter.clear();
        for completed in [None, Some("invalid".to_string())] {
            app.tasks
                .iter_mut()
                .find(|view| view.task.description == "recent")
                .unwrap()
                .task
                .completed_at = completed;
            assert_eq!(
                app.visible_tasks()
                    .iter()
                    .map(|view| view.task.description.as_str())
                    .collect::<Vec<_>>(),
                ["older", "recent"]
            );
        }
        handle_key(&mut app, KeyCode::Tab).unwrap();
        assert_eq!(
            app.visible_tasks()
                .iter()
                .map(|view| view.task.description.as_str())
                .collect::<Vec<_>>(),
            ["pending"]
        );
    }

    #[test]
    fn every_project_supports_state_controls_sorting_and_reopening() {
        let dir = tempdir().unwrap();
        for (case, scope) in std::iter::once(None)
            .chain(PROJECTS.iter().copied().map(Some))
            .enumerate()
        {
            let project = scope.unwrap_or("");
            let mut app = App::new(dir.path().join(format!("{case}.jsonl"))).unwrap();
            app.select_project(scope);
            for state in TaskState::ALL.into_iter().rev() {
                for _ in 0..2 {
                    app.form = Form::default();
                    app.form.values = [state.label().into(), project.to_string()];
                    app.form.state = state;
                    save_form(&mut app, None).unwrap();
                }
            }
            let visible = app.visible_tasks();
            assert!(visible.windows(2).all(|pair| {
                pair[0].task.state.sort_order() < pair[1].task.state.sort_order()
                    || (pair[0].task.state == pair[1].task.state
                        && pair[0].task.created_at <= pair[1].task.created_at)
            }));
            app.selected = 0;
            let id = app.selected_task().unwrap().task.id;
            let work = app.selected_task().unwrap().task.work.clone();
            let before = fs::read(&app.path).unwrap();
            handle_key(&mut app, KeyCode::Char(' ')).unwrap();
            handle_key(&mut app, KeyCode::Char('s')).unwrap();
            let mut terminal = Terminal::new(TestBackend::new(80, 20)).unwrap();
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
            let text: String = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(text.contains("Set state"));
            handle_key(&mut app, KeyCode::Down).unwrap();
            handle_key(&mut app, KeyCode::Esc).unwrap();
            assert_eq!(fs::read(&app.path).unwrap(), before);
            handle_key(&mut app, KeyCode::Char('s')).unwrap();
            handle_key(&mut app, KeyCode::Char('w')).unwrap();
            assert_eq!(app.selected_task().unwrap().task.id, id);
            assert_eq!(app.selected_task().unwrap().task.state, TaskState::Waiting);
            handle_key(&mut app, KeyCode::Char(' ')).unwrap();
            handle_key(&mut app, KeyCode::Char('S')).unwrap();
            assert_eq!(app.selected_task().unwrap().task.id, id);
            assert_eq!(
                app.selected_task().unwrap().task.status,
                TaskStatus::Completed
            );
            pick_task_state(&mut app, 's');
            assert_eq!(app.selected_task().unwrap().task.id, id);
            assert_eq!(app.selected_task().unwrap().task.state, TaskState::None);
            assert_eq!(app.selected_task().unwrap().task.work, work);
            handle_key(&mut app, KeyCode::Char('e')).unwrap();
            app.form.focus(STATE_FIELD);
            handle_key(&mut app, KeyCode::Char('n')).unwrap();
            write_and_quit(&mut app);
            assert_eq!(app.selected_task().unwrap().task.state, TaskState::Next);
            pick_task_state(&mut app, 'd');
            app.selected = app
                .visible_tasks()
                .iter()
                .position(|view| view.task.id == id)
                .unwrap();
            let before = fs::read(&app.path).unwrap();
            handle_key(&mut app, KeyCode::Char('S')).unwrap();
            assert_eq!(fs::read(&app.path).unwrap(), before);
            pick_task_state(&mut app, 'w');
            let restored = app.tasks.iter().find(|view| view.task.id == id).unwrap();
            assert_eq!(restored.task.status, TaskStatus::Pending);
            assert_eq!(restored.task.state, TaskState::Waiting);
            assert_eq!(restored.task.work, work);
        }
    }

    #[test]
    fn lowercase_choice_letters_select_values() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        app.mode = Mode::Form(None);
        app.form.active = STATE_FIELD;
        for (key, expected) in [
            ('n', TaskState::Next),
            ('I', TaskState::InProgress),
            ('w', TaskState::Waiting),
            ('s', TaskState::None),
        ] {
            handle_key(&mut app, KeyCode::Char(key)).unwrap();
            assert_eq!(app.form.state, expected);
        }
    }

    #[test]
    fn project_backgrounds_are_subtle_distinct_and_cover_wrapped_rows() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        let mut backgrounds = Vec::new();
        for project in &PROJECTS[1..] {
            let style = project_row_style(project);
            let Some(Color::Rgb(r, g, b)) = style.bg else {
                panic!("expected project background");
            };
            assert_eq!(task_row_style(project, 0), style);
            assert_eq!(task_row_style(project, 2), style);
            assert_eq!(
                task_row_style(project, 1).bg,
                Some(Color::Rgb(r - 8, g - 8, b - 8))
            );
            assert!(r.min(g).min(b) > 210);
            assert!(r.max(g).max(b) - r.min(g).min(b) < 40);
            assert!(!backgrounds.contains(&style.bg));
            backgrounds.push(style.bg);
            app.form.values = [
                format!("{project}\nDescription preview\nLast line"),
                project.to_string(),
            ];
            save_form(&mut app, None).unwrap();
        }
        assert_eq!(project_row_style(""), Style::default());
        assert_eq!(project_row_style("custom"), Style::default());
        let mut terminal = Terminal::new(TestBackend::new(80, 90)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let buffer = terminal.backend().buffer();
        let state_background = work_view::task_state_style(&app.tasks[0].task).bg;
        for (index, view) in app.visible_tasks().iter().enumerate() {
            let background = task_row_style(view.task.project.as_deref().unwrap_or(""), index).bg;
            let rows: Vec<_> = buffer
                .content
                .chunks(80)
                .filter(|row| Some(row[1].bg) == background)
                .collect();
            assert!(rows.len() >= 2, "background missing on continuation rows");
            assert!(rows
                .iter()
                .all(
                    |row| row[1..79].iter().all(|cell| (Some(cell.bg) == background
                        || Some(cell.bg) == state_background)
                        && !cell.modifier.contains(Modifier::REVERSED))
                ));
        }
        assert!(buffer
            .content
            .iter()
            .any(|cell| cell.symbol() == "❯" && Some(cell.bg) == project_row_style("improve").bg));
    }

    #[test]
    fn selected_task_border_follows_selection_and_encloses_wrapped_lines() {
        for project in ["code", "work"] {
            for width in [45, 80, 100] {
                let dir = tempdir().unwrap();
                let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
                for description in ["first task", "second task\nwith wrapped text"] {
                    app.form.values = [description.into(), project.into()];
                    if project == "work" {
                        app.form.work.jira = "FSW-12345".into();
                        app.form.work.prs = "#64310".into();
                    }
                    save_form(&mut app, None).unwrap();
                }
                app.select_project(Some(project));
                let second_index = app
                    .visible_tasks()
                    .iter()
                    .position(|view| view.task.description.starts_with("second task"))
                    .unwrap();
                let mut terminal = Terminal::new(TestBackend::new(width, 30)).unwrap();
                for selected in [0, 1, 0] {
                    app.selected = selected;
                    app.selected_line = 0;
                    terminal.draw(|frame| draw(frame, &mut app)).unwrap();
                    let buffer = terminal.backend().buffer();
                    let corner_y = |symbol| {
                        (0..30)
                            .filter(|&y| {
                                let cell = &buffer[(0, y)];
                                cell.symbol() == symbol && cell.fg == Color::Rgb(0, 51, 153)
                            })
                            .collect::<Vec<_>>()
                    };
                    let top = corner_y("┏");
                    let bottom = corner_y("┗");
                    assert_eq!(top.len(), 1);
                    assert_eq!(bottom.len(), 1);
                    assert_eq!(bottom[0] - top[0] - 1, app.row_heights[selected] as u16);
                    for y in [top[0], bottom[0]] {
                        for x in 0..width {
                            assert_eq!(
                                Some(buffer[(x, y)].bg),
                                task_row_style(project, selected).bg
                            );
                        }
                    }
                    for y in top[0] + 1..bottom[0] {
                        for x in [0, width - 1] {
                            assert_eq!(buffer[(x, y)].symbol(), "┃");
                            assert_eq!(buffer[(x, y)].fg, Color::Rgb(0, 51, 153));
                            assert_eq!(
                                Some(buffer[(x, y)].bg),
                                task_row_style(project, selected).bg
                            );
                        }
                    }
                    let marker_y = (0..30).find(|&y| buffer[(2, y)].symbol() == "❯").unwrap();
                    assert!(top[0] < marker_y && marker_y < bottom[0]);
                    if width >= 80 {
                        for (label, headline) in [("second task", true), ("  with wrapped", false)]
                        {
                            let cells = buffer
                                .content
                                .windows(label.len())
                                .find(|cells| {
                                    cells.iter().map(|cell| cell.symbol()).collect::<String>()
                                        == label
                                })
                                .unwrap();
                            assert!(cells.iter().all(|cell| {
                                let matches_fg = if headline {
                                    matches!((cell.fg, cell.bg), (Color::Rgb(r, g, b), Color::Rgb(br, bg, bb))
                                        if (r, g, b) == (15u8.midpoint(br), 23u8.midpoint(bg), 32u8.midpoint(bb)))
                                } else {
                                    cell.fg == Color::Rgb(114, 125, 134)
                                };
                                matches_fg
                                    && Some(cell.bg) == task_row_style(project, second_index).bg
                                    && cell.modifier.contains(Modifier::BOLD) == headline
                                    && !cell.modifier.contains(Modifier::DIM)
                            }));
                        }
                    }
                    assert!(app.hyperlinks.is_empty());
                }
            }
        }
    }

    #[test]
    fn add_form_shows_dashboard_project_icons_and_letter_shortcuts() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        handle_key(&mut app, KeyCode::Tab).unwrap();
        handle_key(&mut app, KeyCode::Tab).unwrap();
        handle_key(&mut app, KeyCode::Char('I')).unwrap();
        assert_eq!(app.form.values[1], "improve");
        let mut terminal = Terminal::new(TestBackend::new(45, 16)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let buffer = terminal.backend().buffer();
        let improve = buffer
            .content
            .chunks(45)
            .find(|row| row.iter().any(|cell| cell.symbol() == "󰖷"))
            .unwrap();
        let text: String = improve.iter().map(|cell| cell.symbol()).collect();
        assert!(text.contains("[I]mprove"));
        assert!(improve.iter().any(|cell| cell.symbol() == "I"
            && cell.fg == accent()
            && cell.modifier.contains(Modifier::BOLD)));
        handle_key(&mut app, KeyCode::Down).unwrap();
        assert_eq!(app.form.values[1], "work");
        handle_key(&mut app, KeyCode::Char('-')).unwrap();
        assert!(app.form.values[1].is_empty());
    }

    #[test]
    fn choices_wrap_for_all_fields() {
        let mut form = Form {
            active: 1,
            ..Form::default()
        };
        form.choose(false);
        assert_eq!(form.values[1], *PROJECTS.last().unwrap());
        form.choose(true);
        assert!(form.values[1].is_empty());
        for (field, options) in [(1, PROJECTS)] {
            form.active = field;
            for expected in options.iter().skip(1).chain(options.iter().take(1)) {
                form.choose(true);
                assert_eq!(form.values[field], *expected);
            }
        }
    }

    #[test]
    fn task_table_has_headers_and_preserves_selected_row_colors() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        app.form.values = ["test task".to_string(), "work".to_string()];
        app.form.state = TaskState::Waiting;
        save_form(&mut app, None).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(80, 12)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let buffer = terminal.backend().buffer();
        let text: String = buffer.content.iter().map(|cell| cell.symbol()).collect();
        for header in ["", "", "", "", "Links", "State", "Proj", "Description"] {
            assert!(text.contains(header), "missing {header}");
        }
        assert!(!text.contains("TASK LIST"));
        assert!(!text.contains("td |"));
        assert!(!text.contains("Urgency"));
        assert!(!text.contains("Status"));
        assert!(text.contains("test task"));
        assert!(text.contains("󰏤"));
        assert!(buffer.content.iter().any(|cell| cell.symbol() == "󰃖"
            && Some(cell.fg) == enum_style(1, "work").fg
            && !cell.modifier.contains(Modifier::BOLD)));
        let marker = buffer
            .content
            .iter()
            .skip(buffer.area.width as usize)
            .find(|cell| cell.symbol() == "❯")
            .unwrap();
        assert_eq!(marker.fg, Color::Rgb(0, 51, 153));
        assert!(marker.modifier.contains(Modifier::BOLD));
        assert!(!marker.modifier.contains(Modifier::DIM));
        assert_eq!(app.table_state.selected(), Some(0));
    }

    #[test]
    fn description_wraps_words_long_tokens_and_unicode() {
        for (text, width, expected) in [
            ("alpha beta gamma", 10, vec!["alpha beta", "gamma"]),
            ("abcdefghijk", 4, vec!["abcd", "efgh", "ijk"]),
            ("你好世界", 4, vec!["你好", "世界"]),
            (
                "e\u{301}e\u{301}e\u{301}",
                2,
                vec!["e\u{301}e\u{301}", "e\u{301}"],
            ),
            ("one\n\ntwo", 10, vec!["one", "", "two"]),
        ] {
            let wrapped = wrap_description(text, width);
            assert_eq!(
                wrapped
                    .lines
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>(),
                expected
            );
            assert!(wrapped.lines.iter().all(|line| line.width() <= width));
        }
    }

    #[test]
    fn wrapped_description_taller_than_viewport_stays_readable_and_selectable() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        let description = format!(
            "{} endmarker",
            (0..100)
                .map(|index| format!("part{index:02}"))
                .collect::<Vec<_>>()
                .join(" ")
        );
        app.form.values[0] = description.clone();
        save_form(&mut app, None).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(80, 12)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert_eq!(app.row_heights, [1]);
        assert!(terminal
            .backend()
            .buffer()
            .content
            .iter()
            .any(|cell| cell.symbol() == "…"));
        handle_key(&mut app, KeyCode::Char('L')).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert!(app.row_heights[0] > 7);
        handle_key_event(
            &mut app,
            KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL),
        )
        .unwrap();
        assert_eq!(app.selected, 0);
        assert_eq!(app.selected_line, app.half_page);
        for _ in 0..app.row_heights[0] {
            handle_key_event(
                &mut app,
                KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL),
            )
            .unwrap();
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        }
        let text: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(text.contains("endmarker"));
        handle_key(&mut app, KeyCode::Char('L')).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        assert_eq!(app.row_heights, [1]);
        assert_eq!(app.selected_task().unwrap().task.description, description);
        handle_key(&mut app, KeyCode::Char('g')).unwrap();
        handle_key(&mut app, KeyCode::Char('g')).unwrap();
        assert_eq!(app.selected_line, 0);
        handle_key(&mut app, KeyCode::Char('e')).unwrap();
        assert_eq!(app.form.values[0], description);
    }

    #[test]
    fn form_and_link_help_return_without_losing_the_draft() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        handle_key(&mut app, KeyCode::Char('?')).unwrap();
        assert_eq!(app.form.text(), "?");
        handle_key(&mut app, KeyCode::F(1)).unwrap();
        assert!(matches!(app.mode, Mode::Help(0)));
        handle_key(&mut app, KeyCode::Esc).unwrap();
        assert!(matches!(app.mode, Mode::Form(None)));
        app.form.focus(LINKS_FIELD);
        open_reference_editor(&mut app.form);
        handle_key(&mut app, KeyCode::Char('?')).unwrap();
        assert!(matches!(app.mode, Mode::Help(0)));
        handle_key(&mut app, KeyCode::Esc).unwrap();
        handle_key(&mut app, KeyCode::Enter).unwrap();
        app.form
            .references
            .as_mut()
            .unwrap()
            .paste("https://example.com/path");
        handle_key(&mut app, KeyCode::Char('?')).unwrap();
        handle_key(&mut app, KeyCode::F(1)).unwrap();
        assert!(matches!(app.mode, Mode::Help(0)));
        handle_key(&mut app, KeyCode::Esc).unwrap();
        handle_key(&mut app, KeyCode::Esc).unwrap();
        for ch in "$xA?ok".chars() {
            handle_key(&mut app, KeyCode::Char(ch)).unwrap();
        }
        handle_key(&mut app, KeyCode::Tab).unwrap();
        assert_eq!(app.form.work.design_docs, "https://example.com/path?ok");
    }

    #[test]
    fn form_shows_mode_focus_and_cursor_even_in_a_short_terminal() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        handle_key(&mut app, KeyCode::Char('a')).unwrap();
        app.form.title = "你好".to_string();
        app.form.cursor = app.form.title.len();
        let mut terminal = Terminal::new(TestBackend::new(80, 12)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let cursor = terminal.get_cursor_position().unwrap();
        let buffer = terminal.backend().buffer();
        let text: String = buffer.content.iter().map(|cell| cell.symbol()).collect();
        assert!(text.contains("ADD TASK"));
        assert!(text.contains(">  Title:"));
        assert!(text.contains("INSERT"));
        let label = &buffer[(cursor.x - 6, cursor.y - 1)];
        assert_eq!(label.symbol(), ">");
        assert_eq!(label.fg, accent());
        assert!(label.modifier.contains(Modifier::BOLD));
        assert_eq!(
            buffer[(cursor.x - 4, cursor.y - 1)].bg,
            focus_style().bg.unwrap()
        );
        let title = &buffer[(cursor.x - 4, cursor.y)];
        assert_eq!(title.symbol(), "你");
        assert_eq!(title.bg, label.bg);
        assert_eq!(buffer[(cursor.x - 2, cursor.y)].symbol(), "好");
        app.form.focus(STATE_FIELD);
        let mut terminal = Terminal::new(TestBackend::new(80, 5)).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(!text.contains("State: letter"));
        assert!(text.contains("Backlog"));
    }
}
