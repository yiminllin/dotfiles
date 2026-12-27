use super::*;
use std::process::{Command, Stdio};

#[derive(Default)]
pub(super) struct Sessions {
    running: Vec<crate::agent::RunningSession>,
    checked_at: Option<std::time::Instant>,
}

pub(super) fn host_icon(host: &str) -> &'static str {
    match host.split('-').next() {
        Some("work") => icon("td_projects", "work"),
        Some("home") => "󰋜",
        _ => "·",
    }
}

impl Sessions {
    pub(super) fn refresh(&mut self, has_links: bool) -> bool {
        if !has_links {
            self.checked_at = None;
            return !std::mem::take(&mut self.running).is_empty();
        }
        if self
            .checked_at
            .is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(1))
        {
            return false;
        }
        let running = crate::agent::live_sessions().unwrap_or_default();
        let changed = running != self.running;
        self.running = running;
        self.checked_at = Some(std::time::Instant::now());
        changed
    }

    pub(super) fn cell(&self, task: &crate::data::Task) -> Cell<'static> {
        if let Some(host) = task.remote_agent() {
            return Cell::from(format!("{} ·", host_icon(host)))
                .style(Style::default().fg(paper_color("muted", Color::DarkGray)));
        }
        let (label, color) = match &task.agent {
            None => return Cell::default(),
            Some(agent)
                if crate::agent::find_live_session(&self.running, &agent.session_id)
                    .is_ok_and(|session| session.is_some()) =>
            {
                (
                    icon("status", "online"),
                    paper_color("green", Color::Rgb(75, 105, 77)),
                )
            }
            Some(_) => (
                icon("status", "offline"),
                paper_color("amber", Color::Rgb(150, 105, 40)),
            ),
        };
        let mut line = Line::default();
        if let Some(host) = &task.agent_host {
            line.push_span(format!("{} ", host_icon(host)));
        }
        line.push_span(Span::styled(
            label,
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ));
        Cell::from(line)
    }
}

#[derive(Default)]
pub(super) struct AgentForm {
    pub(super) create: bool,
    values: [String; 3],
    active: usize,
    cursor: usize,
    insert: bool,
    motions: TextMotions,
    error: String,
    pub(super) launch_requested: bool,
    pub(super) pick_requested: bool,
    pub(super) link_requested: bool,
    pub(super) unlink_pending: bool,
}

impl AgentForm {
    fn focus(&mut self, active: usize) {
        self.active = active;
        self.insert = active < self.values.len();
        self.cursor = self.values.get(active).map_or(0, String::len);
        self.motions.pending = None;
    }

    pub(super) fn expects_character(&self) -> bool {
        self.insert || self.motions.is_finding()
    }
}

pub(super) fn begin(app: &mut App, configure: bool) {
    let Some(task) = app.selected_task().map(|view| view.task.clone()) else {
        return;
    };
    app.agent_form = AgentForm::default();
    app.agent_form.values[1] = crate::agent::default_name(&task);
    if let Some(agent) = &task.agent {
        app.agent_form.values = [
            agent.worktree.display().to_string(),
            if agent.name.is_empty() {
                app.agent_form.values[1].clone()
            } else {
                agent.name.clone()
            },
            agent.session_id.clone(),
        ];
    }
    if let Some(host) = task.remote_agent() {
        app.agent_form.error = format!("Pi agent belongs to {host}; open it there. Esc to close.");
        app.mode = Mode::Agent;
        return;
    }
    if !configure && task.agent.is_none() && crate::agent::review_pr(&task).is_none() {
        app.agent_form.create = true;
        app.agent_form.values[1].clear();
    }
    app.agent_form.focus(0);
    if !configure && (task.agent.is_some() || crate::agent::review_pr(&task).is_some()) {
        app.agent_form.launch_requested = true;
    } else {
        app.mode = Mode::Agent;
    }
}

pub(super) fn launch(
    app: &mut App,
    preparing: impl FnOnce(&mut App) -> Result<()>,
) -> Result<bool> {
    let Some(task) = app.selected_task().map(|view| view.task.clone()) else {
        return Ok(false);
    };
    let path = app.path.clone();
    match crate::agent::open_with_status(&path, &task, None, None, None, || preparing(app)) {
        Ok(created_window) => {
            if task.status == TaskStatus::Pending
                && task.state != TaskState::InProgress
                && (created_window || task.state == TaskState::Next)
            {
                set_selected_state(app, TaskState::InProgress)?;
                if matches!(app.view, DashboardView::State(_)) {
                    app.view = DashboardView::State(TaskState::InProgress);
                    app.focus_dashboard_start();
                    app.follow_selection(Some(task.id));
                }
            } else {
                app.reload_and_follow(task.id)?;
            }
            Ok(true)
        }
        Err(error) => {
            app.agent_form.error = error.to_string();
            app.mode = Mode::Agent;
            Ok(false)
        }
    }
}

pub(super) fn draw_preparing(frame: &mut Frame) {
    let inner = sized_popup_panel(frame, " Preparing PR worktree ", 48, 5);
    frame.render_widget(
        Paragraph::new("Pi opens when the worktree is ready."),
        inner,
    );
}

pub(super) fn pick_worktree(app: &mut App) {
    app.agent_form.unlink_pending = false;
    let result = std::env::var_os("HOME")
        .ok_or_else(|| "HOME is not set".to_owned())
        .and_then(|home| {
            Command::new(PathBuf::from(home).join(".tmux/tmux-session-finder"))
                .arg("--print")
                .stdin(Stdio::inherit())
                .stderr(Stdio::inherit())
                .output()
                .map_err(|error| {
                    format!("Could not open worktree picker: {error}. Enter a path instead.")
                })
        });
    match result {
        Ok(output) if output.status.success() => {
            let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            if !path.is_empty() {
                app.agent_form.values[0] = path;
                app.agent_form.focus(1);
            }
            app.agent_form.error.clear();
        }
        Ok(_) => app.agent_form.error = "Worktree picker failed. Enter a path instead.".into(),
        Err(error) => app.agent_form.error = error,
    }
}

pub(super) fn pick_session(app: &mut App) -> Result<()> {
    let Some(id) = app.selected_task().map(|view| view.task.id) else {
        return Ok(());
    };
    let result = (|| -> Result<Option<crate::agent::AgentSession>> {
        let Some(agent) = crate::agent::sessions::select()? else {
            return Ok(None);
        };
        crate::agent::link_running(&app.path, id, agent.clone())?;
        Ok(Some(agent))
    })();
    match result {
        Ok(Some(agent)) => {
            app.reload_and_follow(id)?;
            app.agent_form.values = [
                agent.worktree.display().to_string(),
                agent.name,
                agent.session_id,
            ];
            app.agent_form.focus(app.agent_form.active);
            app.agent_form.error.clear();
            app.agents.checked_at = None;
            app.agents.refresh(true);
        }
        Ok(None) => {}
        Err(error) => app.agent_form.error = error.to_string(),
    }
    Ok(())
}

pub(super) fn clear_field(app: &mut App) {
    app.agent_form.unlink_pending = false;
    if let Some(value) = app.agent_form.values.get_mut(app.agent_form.active) {
        value.clear();
        app.agent_form.cursor = 0;
        app.agent_form.motions.pending = None;
    }
}

pub(super) fn paste(app: &mut App, value: &str) {
    let form = &mut app.agent_form;
    form.unlink_pending = false;
    if let Some(field) = form.values.get_mut(form.active) {
        let value = value.replace(['\n', '\r'], "");
        field.insert_str(form.cursor, &value);
        form.cursor += value.len();
        form.insert = true;
        form.motions.pending = None;
    }
}

pub(super) fn handle_key(app: &mut App, key: KeyCode) -> Result<()> {
    if app
        .selected_task()
        .is_some_and(|view| view.task.remote_agent().is_some())
    {
        if key == KeyCode::Esc {
            app.mode = Mode::Normal;
        }
        return Ok(());
    }
    let linked = app
        .selected_task()
        .filter(|view| view.task.agent.is_some())
        .map(|view| view.task.id);
    if let (2, KeyCode::Char('d'), Some(id), false) = (
        app.agent_form.active,
        key,
        linked,
        app.agent_form.expects_character(),
    ) {
        if std::mem::replace(&mut app.agent_form.unlink_pending, true) {
            app.agent_form.unlink_pending = false;
            match crate::agent::save_link(&app.path, id, None) {
                Ok(()) => {
                    app.reload_and_follow(id)?;
                    clear_field(app);
                    app.agent_form.error.clear();
                }
                Err(error) => app.agent_form.error = error.to_string(),
            }
        }
        return Ok(());
    }
    app.agent_form.unlink_pending = false;
    match key {
        KeyCode::Esc if app.agent_form.insert => {
            let form = &mut app.agent_form;
            form.insert = false;
            form.cursor = previous(&form.values[form.active], form.cursor);
        }
        KeyCode::Esc if app.agent_form.motions.pending.take().is_some() => {}
        KeyCode::Esc => app.mode = Mode::Normal,
        KeyCode::Tab | KeyCode::Down => {
            let next = (app.agent_form.active + 1) % 4;
            app.agent_form.focus(if app.agent_form.create && next == 2 {
                3
            } else {
                next
            });
        }
        KeyCode::BackTab | KeyCode::Up => {
            let next = (app.agent_form.active + 3) % 4;
            app.agent_form.focus(if app.agent_form.create && next == 2 {
                1
            } else {
                next
            });
        }
        KeyCode::F(2) => {
            app.agent_form.motions.pending = None;
            app.agent_form.pick_requested = true;
        }
        KeyCode::Enter => {
            app.agent_form.motions.pending = None;
            if app.agent_form.active == 0 {
                app.agent_form.pick_requested = true;
                return Ok(());
            }
            if app.agent_form.active == 2 {
                app.agent_form.link_requested = true;
                return Ok(());
            }
            if app.agent_form.active != 3 {
                app.agent_form.focus(3);
                return Ok(());
            }
            let Some(task) = app.selected_task().map(|view| view.task.clone()) else {
                return Ok(());
            };
            let worktree = PathBuf::from(app.agent_form.values[0].trim());
            let name = app.agent_form.values[1].clone();
            let result = if app.agent_form.create {
                crate::agent::development::create(worktree, name, task.id)
            } else {
                let id = app.agent_form.values[2].trim();
                crate::agent::AgentSession::new(
                    worktree,
                    (!id.is_empty()).then(|| id.to_owned()),
                    name,
                )
            }
            .and_then(|agent| crate::agent::save_settings(&app.path, &task, agent));
            match result {
                Ok(()) => {
                    app.reload_and_follow(task.id)?;
                    app.mode = Mode::Normal;
                    if app.agent_form.create {
                        begin(app, false);
                    }
                }
                Err(error) => app.agent_form.error = error.to_string(),
            }
        }
        _ => {
            let form = &mut app.agent_form;
            if let Some(value) = form.values.get_mut(form.active) {
                edit_text(
                    value,
                    &mut form.cursor,
                    &mut form.insert,
                    &mut form.motions,
                    key,
                    false,
                );
            }
        }
    }
    Ok(())
}

pub(super) const CREATE_SHORTCUTS: &[(&str, &str)] = &[
    ("Enter / F2", "Browse repositories from Repository"),
    ("Tab / Shift-Tab", "Change fields"),
    ("Enter on Agent name", "Focus Create workspace and open"),
    (
        "Enter on Create",
        "Create a branch and worktree, then launch",
    ),
    (
        "Esc in Normal mode",
        "Cancel; use C to attach an existing worktree",
    ),
];

pub(super) const SHORTCUTS: &[(&str, &str)] = &[
    ("Tab / Shift-Tab / ↑ / ↓", "Move between fields"),
    (
        "Enter / F2",
        "Browse worktrees (Enter on Worktree; F2 anywhere)",
    ),
    (
        "Enter",
        "Pick a running Pi session on Session ID; advance from Agent name",
    ),
    ("Enter on Save settings", "Save without launching Pi"),
    ("Ctrl-U", "Clear the focused field"),
    (
        "dd on Session ID",
        "Unlink the saved session in Normal mode",
    ),
    ("i / Esc", "Insert text / return to Normal mode"),
    FIND_SHORTCUT,
    (
        "Esc in Normal mode",
        "Close settings without saving draft edits",
    ),
    ("F1", "Show shortcuts while typing"),
];

pub(super) fn draw(frame: &mut Frame, app: &App) {
    let form = &app.agent_form;
    let mode = if form.insert {
        " [INSERT]"
    } else if form.active < form.values.len() {
        " [NORMAL]"
    } else {
        ""
    };
    let title = if form.create {
        format!(" New task workspace{mode} ")
    } else {
        format!(" {} Pi agent settings{mode} ", UiField::Agent.icon())
    };
    let inner = sized_popup_panel(frame, &title, 72, 12);
    let [fields, divider, save, error] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .areas(inner);
    for (index, (label, placeholder)) in [
        if form.create {
            ("Repository", "Choose a repository (Esc, then C to attach)")
        } else {
            ("Worktree", "Choose an existing worktree")
        },
        ("Agent name", "-"),
        ("Session ID", "New session (leave blank)"),
    ]
    .into_iter()
    .enumerate()
    .take((fields.height as usize).min(if form.create { 2 } else { 3 }))
    {
        let value = &form.values[index];
        let focused = index == form.active;
        let style = if focused {
            focus_style()
        } else {
            Style::default()
        };
        let mut spans = vec![
            focus_marker(focused),
            Span::styled(format!("{label:<12}"), style),
        ];
        if fields.width >= 28 {
            spans.push(Span::styled("│ ", form_divider_color()));
        }
        let label = Line::from(spans);
        let row = Rect::new(fields.x, fields.y + index as u16, fields.width, 1);
        let offset = (label.width() as u16).min(row.width);
        let input = Rect::new(row.x + offset, row.y, row.width - offset, 1);
        frame.render_widget(Paragraph::new(label), row);
        if focused && !value.is_empty() {
            draw_input(frame, "", value, form.cursor, input);
        } else {
            let text = if value.is_empty() { placeholder } else { value };
            let style = if value.is_empty() {
                Style::default().add_modifier(Modifier::DIM)
            } else {
                Style::default()
            };
            frame.render_widget(Paragraph::new(text).style(style), input);
            if focused && input.width > 0 {
                frame.set_cursor_position((input.x, input.y));
            }
        }
    }
    frame.render_widget(Paragraph::new(form_divider(inner.width as usize)), divider);
    let save_style = if form.active == 3 {
        focus_style()
    } else {
        Style::default().add_modifier(Modifier::DIM)
    };
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            focus_marker(form.active == 3),
            Span::styled(
                if form.create {
                    "[ Create workspace and open ]"
                } else {
                    "[ Save settings ]"
                },
                save_style,
            ),
        ])),
        save,
    );
    frame.render_widget(
        Paragraph::new(form.error.as_str())
            .style(Style::default().fg(paper_color("red", Color::Red)))
            .wrap(ratatui::widgets::Wrap { trim: true }),
        error,
    );
}

pub(super) fn draw_confirmation(frame: &mut Frame, app: &App, id: Uuid) {
    use crate::agent::CloseTarget;

    let title = match &app.close_target {
        _ if matches!(app.mode, Mode::ConfirmDelete(_)) => " Delete task? ",
        Some(CloseTarget::Window(_)) => " Done + close window? ",
        Some(CloseTarget::Review { .. }) => " Done + close review and Pi windows? ",
        Some(CloseTarget::Pane(_)) => " Done + close Pi pane? ",
        None if app.review_cleanup.is_some() => " Done + remove worktree? ",
        None => " Mark Done? ",
    };
    let key = Style::default().fg(accent()).add_modifier(Modifier::BOLD);
    if let Some(cleanup) = &app.review_cleanup {
        let detail = if cleanup.untracked == 0 {
            "Remove the worktree. Keep branches and history.".to_owned()
        } else {
            format!(
                "Remove worktree and {} untracked or ignored item(s).",
                cleanup.untracked
            )
        };
        let mut lines = vec![Line::from(detail)];
        if cleanup.bazel_output.is_some() {
            lines.push(Line::from("Also remove this worktree's Bazel outputs."));
        }
        lines.push(Line::from(vec![
            Span::styled("y", key),
            Span::raw(" Remove · "),
            Span::styled("k", key),
            Span::raw(" Keep worktree · "),
            Span::styled("Esc", key),
            Span::raw(" Cancel"),
        ]));
        let width = 58;
        let height = lines.len() as u16 + if frame.area().width < width { 4 } else { 2 };
        let inner = sized_popup_panel(frame, title, width, height);
        frame.render_widget(
            Paragraph::new(lines).wrap(ratatui::widgets::Wrap { trim: true }),
            inner,
        );
        return;
    }
    let name = app
        .tasks
        .iter()
        .find(|view| view.task.id == id)
        .map(|view| work_view::title_body(view.task.title.as_deref(), &view.task.description).0)
        .unwrap_or("Task no longer available");
    let width = (Line::from(name).width() + 4).clamp(32, FORM_WIDTH as usize) as u16;
    let height = if frame.area().width < 28 { 5 } else { 4 };
    let inner = sized_popup_panel(frame, title, width, height);
    let lines = vec![
        work_view::compact_line(name, inner.width.into()),
        Line::from(vec![
            Span::styled("y", key),
            Span::raw(" Confirm · "),
            Span::styled("Esc", key),
            Span::raw(" Cancel"),
        ]),
    ];
    frame.render_widget(
        Paragraph::new(lines).wrap(ratatui::widgets::Wrap { trim: true }),
        inner,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;

    #[test]
    fn agent_name_can_find_characters_and_resume_inserting() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(dir.path().join("tasks.jsonl")).unwrap();
        app.mode = Mode::Agent;
        app.agent_form.values[1] = "one-two-three".into();
        app.agent_form.focus(1);

        handle_key(&mut app, KeyCode::Esc).unwrap();
        for ch in "F-;iX".chars() {
            handle_key(&mut app, KeyCode::Char(ch)).unwrap();
        }
        assert_eq!(app.agent_form.values[1], "oneX-two-three");
        assert!(app.agent_form.insert);
        assert!(matches!(app.mode, Mode::Agent));
    }

    #[test]
    fn saving_agent_settings_keeps_the_selected_next_task() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        for description in ["First task", "Second task"] {
            app.form.values[0] = description.into();
            app.form.state = TaskState::Next;
            save_form(&mut app, None).unwrap();
        }
        app.toggle_board();
        app.selected = 1;
        let id = app.selected_task().unwrap().task.id;
        super::super::handle_key(&mut app, KeyCode::Char('C')).unwrap();
        app.agent_form.values[0] = dir.path().display().to_string();
        app.agent_form.focus(3);
        super::super::handle_key(&mut app, KeyCode::Enter).unwrap();

        assert!(matches!(app.mode, Mode::Normal));
        assert_eq!(app.visible_tasks()[0].task.id, id);
        let task = &app.selected_task().unwrap().task;
        assert_eq!(task.id, id);
        assert_eq!(task.state, TaskState::Next);
        assert!(task.agent.is_some());
    }

    #[test]
    fn every_dashboard_shows_colored_agent_letters_after_state() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("events.jsonl");
        for description in ["one", "two", "na"] {
            append_event(
                &path,
                &new_envelope(
                    Uuid::now_v7(),
                    "test",
                    Event::TaskCreated {
                        description: description.into(),
                        title: None,
                        project: None,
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
        }
        let mut app = App::new(path).unwrap();
        let worktree = dir.path().canonicalize().unwrap();
        for (index, view) in app.tasks.iter_mut().enumerate() {
            if index < 2 {
                view.task.agent = Some(crate::agent::AgentSession {
                    session_id: format!("session-{index}"),
                    worktree: worktree.clone(),
                    name: "agent".into(),
                });
            }
        }
        app.agents.running = vec![crate::agent::RunningSession {
            session_id: "session-0".into(),
            worktree,
            pane: "%1".into(),
            window: "@1".into(),
            window_owner: String::new(),
        }];
        let expected = [
            ("●", Color::Rgb(75, 105, 77)),
            ("󰖪", Color::Rgb(150, 105, 40)),
        ];
        for project in [
            None,
            Some("work"),
            Some("improve"),
            Some("code"),
            Some("note"),
            Some("read"),
            Some("opensource"),
            Some(""),
        ] {
            app.project = project;
            for status in [TaskStatus::Pending, TaskStatus::Completed] {
                app.view = DashboardView::from_status(status);
                for view in &mut app.tasks {
                    view.task.project =
                        project.filter(|value| !value.is_empty()).map(str::to_owned);
                    view.task.status = status;
                }
                for width in [45, 70, 120] {
                    let mut terminal = Terminal::new(TestBackend::new(width, 24)).unwrap();
                    terminal
                        .draw(|frame| super::super::draw(frame, &mut app))
                        .unwrap();
                    let buffer = terminal.backend().buffer();
                    let (header_y, header) = (0..24)
                        .map(|y| {
                            (
                                y,
                                (0..width)
                                    .map(|x| buffer[(x, y)].symbol())
                                    .collect::<String>(),
                            )
                        })
                        .find(|(_, line)| line.contains("State") && line.contains("Agent"))
                        .unwrap();
                    let state = header.find("State").unwrap();
                    let agent = header.find("Agent").unwrap();
                    assert_eq!(header.find("Proj"), project.is_none().then_some(state + 6));
                    assert_eq!(agent, state + if project.is_none() { 12 } else { 6 });
                    let agent_x = header[..agent].chars().count() as u16;
                    let cells: Vec<_> = (header_y + 1..24)
                        .map(|y| &buffer[(agent_x, y)])
                        .filter(|cell| expected.contains(&(cell.symbol(), cell.fg)))
                        .collect();
                    assert_eq!(cells.len(), 2, "{project:?} {status:?} width {width}");
                    let unlinked = &app.tasks[2].task.description;
                    let unlinked_y = (header_y + 1..24)
                        .find(|&y| {
                            (0..width)
                                .map(|x| buffer[(x, y)].symbol())
                                .collect::<String>()
                                .contains(unlinked)
                        })
                        .unwrap();
                    assert_eq!(buffer[(agent_x, unlinked_y)].symbol(), " ");
                    for (label, color) in expected {
                        assert_eq!(
                            cells
                                .iter()
                                .filter(|cell| cell.symbol() == label && cell.fg == color)
                                .count(),
                            1
                        );
                    }
                    assert!(cells
                        .iter()
                        .all(|cell| cell.modifier.contains(Modifier::DIM)
                            == (status == TaskStatus::Completed)));
                }
            }
        }
    }

    #[test]
    fn configure_paste_render_and_cancel_preserve_the_saved_link() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("events.jsonl");
        let id = Uuid::now_v7();
        append_event(
            &path,
            &new_envelope(
                id,
                "test",
                Event::TaskCreated {
                    description: "Review".into(),
                    title: None,
                    project: Some("work".into()),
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
        crate::agent::save_link(
            &path,
            id,
            Some(
                crate::agent::AgentSession::new(
                    dir.path().to_path_buf(),
                    Some("saved-session".into()),
                    "Saved name".into(),
                )
                .unwrap(),
            ),
        )
        .unwrap();
        let before = std::fs::read(&path).unwrap();
        let mut app = App::new(path.clone()).unwrap();
        for project in [None, Some("work")] {
            app.project = project;
            let mut terminal = Terminal::new(TestBackend::new(70, 16)).unwrap();
            terminal
                .draw(|frame| super::super::draw(frame, &mut app))
                .unwrap();
            let screen: String = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(!screen.contains("[P]roject"));
            assert!(!screen.contains("[?] More"));
            super::super::handle_key(&mut app, KeyCode::Char('?')).unwrap();
            terminal
                .draw(|frame| super::super::draw(frame, &mut app))
                .unwrap();
            let screen: String = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(screen.contains("Dashboard shortcuts"));
            assert!(screen.contains("[c / C] Open workspace / Agent settings"));
            super::super::handle_key(&mut app, KeyCode::Esc).unwrap();
            assert!(matches!(app.mode, Mode::Normal));
        }
        super::super::handle_key(&mut app, KeyCode::Char('C')).unwrap();
        assert!(!app.agent_form.link_requested);
        assert!(!app.agent_form.pick_requested);
        assert!(matches!(app.mode, Mode::Agent));
        assert_eq!(app.agent_form.values[1], "Saved name");
        assert_eq!(app.agent_form.values[2], "saved-session");
        for name in [
            "",
            "review",
            "审查",
            "a-long-agent-name-that-scrolls-to-the-tail",
        ] {
            app.agent_form.values[1] = name.into();
            app.agent_form.focus(1);
            let mut terminal = Terminal::new(TestBackend::new(36, 16)).unwrap();
            terminal
                .draw(|frame| super::super::draw(frame, &mut app))
                .unwrap();
            assert_eq!(
                terminal.get_cursor_position().unwrap(),
                ratatui::layout::Position::new(18 + Line::from(name).width().min(15) as u16, 4)
            );
        }
        app.agent_form.values[1] = "Saved name".into();
        app.agent_form.active = 0;
        handle_key(&mut app, KeyCode::Tab).unwrap();
        handle_key(&mut app, KeyCode::Tab).unwrap();
        super::super::handle_key_event(
            &mut app,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        )
        .unwrap();
        paste(&mut app, "replacement\r\n-session");
        assert_eq!(app.agent_form.values[2], "replacement-session");
        let mut terminal = Terminal::new(TestBackend::new(90, 16)).unwrap();
        terminal
            .draw(|frame| super::super::draw(frame, &mut app))
            .unwrap();
        let screen: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(screen.contains("Pi agent"));
        assert!(screen.contains("Session ID  │ replacement-session"));
        assert!(screen.contains("Save settings"));
        assert!(!screen.contains("Ctrl-U"));
        super::super::handle_key(&mut app, KeyCode::F(1)).unwrap();
        terminal
            .draw(|frame| super::super::draw(frame, &mut app))
            .unwrap();
        let help: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(help.contains("[dd on Session ID]"));
        super::super::handle_key(&mut app, KeyCode::Esc).unwrap();
        assert!(matches!(app.mode, Mode::Agent));
        assert_eq!(app.agent_form.values[2], "replacement-session");
        assert!(app.hyperlinks.is_empty());
        handle_key(&mut app, KeyCode::Enter).unwrap();
        assert!(app.agent_form.link_requested);
        assert_eq!(app.agent_form.active, 2);
        app.agent_form.link_requested = false;
        app.agent_form.active = 1;
        handle_key(&mut app, KeyCode::Enter).unwrap();
        assert_eq!(app.agent_form.active, 3);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        clear_field(&mut app);
        paste(&mut app, "ignore button text");
        app.agent_form.focus(0);
        handle_key(&mut app, KeyCode::Enter).unwrap();
        assert!(app.agent_form.pick_requested);
        handle_key(&mut app, KeyCode::Esc).unwrap();
        handle_key(&mut app, KeyCode::Esc).unwrap();
        assert!(matches!(app.mode, Mode::Normal));
        assert_eq!(std::fs::read(&path).unwrap(), before);
        begin(&mut app, true);
        handle_key(&mut app, KeyCode::Tab).unwrap();
        handle_key(&mut app, KeyCode::Tab).unwrap();
        handle_key(&mut app, KeyCode::Esc).unwrap();
        handle_key(&mut app, KeyCode::Char('d')).unwrap();
        assert_eq!(app.agent_form.values[2], "saved-session");
        assert_eq!(std::fs::read(&path).unwrap(), before);
        handle_key(&mut app, KeyCode::Tab).unwrap();
        handle_key(&mut app, KeyCode::BackTab).unwrap();
        handle_key(&mut app, KeyCode::Esc).unwrap();
        handle_key(&mut app, KeyCode::Char('d')).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), before);
        handle_key(&mut app, KeyCode::Char('d')).unwrap();
        assert!(matches!(app.mode, Mode::Agent));
        assert!(app.agent_form.values[2].is_empty());
        assert!(app.tasks[0].task.agent.is_none());
        let unlinked = std::fs::read(&path).unwrap();
        assert_ne!(unlinked, before);
        handle_key(&mut app, KeyCode::Esc).unwrap();
        super::super::handle_key(&mut app, KeyCode::Char('c')).unwrap();
        assert!(!app.agent_form.pick_requested);
        assert!(app.agent_form.create && app.agent_form.values[1].is_empty());
        begin(&mut app, true);
        assert_eq!(app.agent_form.values[1], "review");
        assert!(app.agent_form.values[2].is_empty());
        assert_eq!(std::fs::read(path).unwrap(), unlinked);
        handle_key(&mut app, KeyCode::Enter).unwrap();
        assert!(app.agent_form.pick_requested);
        app.agent_form.pick_requested = false;
        app.agent_form.values[0] = dir.path().display().to_string();
        app.agent_form.active = 3;
        handle_key(&mut app, KeyCode::Enter).unwrap();
        assert!(matches!(app.mode, Mode::Normal));
        assert!(app.tasks[0].task.agent.is_some());
    }
}
