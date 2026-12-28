use std::sync::mpsc::{Receiver, TryRecvError};

use super::*;
use crate::data::Cadence;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Template {
    PrReview,
    Improvement,
    Feature,
    DocumentReview,
    CodeIdea,
    Reading,
    Recurring,
}

impl Template {
    const ALL: [Self; 7] = [
        Self::PrReview,
        Self::Improvement,
        Self::Feature,
        Self::DocumentReview,
        Self::CodeIdea,
        Self::Reading,
        Self::Recurring,
    ];

    fn project(self) -> &'static str {
        match self {
            Self::PrReview | Self::Feature | Self::DocumentReview => "work",
            Self::Improvement => "improve",
            Self::CodeIdea => "code",
            Self::Reading => "read",
            Self::Recurring => "recurring",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::PrReview => "PR review",
            Self::Improvement => "Improvement",
            Self::Feature => "Feature work",
            Self::DocumentReview => "Design doc review",
            Self::CodeIdea => "Code idea",
            Self::Reading => "Reading",
            Self::Recurring => "Recurring",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::PrReview => references::Kind::Pr.icon(),
            Self::Improvement | Self::CodeIdea | Self::Reading | Self::Recurring => {
                project_entry(self.project())
            }
            Self::Feature => references::Kind::Jira.icon(),
            Self::DocumentReview => icon("links", "document"),
        }
    }

    fn input_hint(self) -> &'static str {
        match self {
            Self::PrReview => "PR link",
            Self::Improvement | Self::CodeIdea => "Description",
            Self::Reading => "Web link | optional tag",
            Self::Recurring => "Description + cadence",
            Self::Feature => "Jira key",
            Self::DocumentReview => "Description + doc link",
        }
    }

    fn shortcut(self) -> char {
        match self {
            Self::PrReview => 'p',
            Self::Improvement => 'i',
            Self::Feature => 'f',
            Self::DocumentReview => 'd',
            Self::CodeIdea => 'c',
            Self::Reading => 'r',
            Self::Recurring => project_shortcut(self.project()),
        }
    }

    fn lookup_source(self) -> Option<title_lookup::Source> {
        match self {
            Self::PrReview => Some(title_lookup::Source::Pr),
            Self::Feature => Some(title_lookup::Source::Jira),
            _ => None,
        }
    }

    fn input_label(self) -> &'static str {
        match self {
            Self::PrReview => "PR",
            Self::Feature => "Jira",
            _ => UiField::Description.label(),
        }
    }

    fn multiline(self) -> bool {
        matches!(
            self,
            Self::Improvement | Self::DocumentReview | Self::CodeIdea | Self::Recurring
        )
    }
}

pub(super) struct QuickAdd {
    template: Template,
    form: Form,
    initial_form: Form,
    active: usize,
    command: Option<String>,
    error: String,
    confirm_discard: bool,
    pending_save: Option<PendingSave>,
}

struct PendingSave {
    form: Form,
    title: Receiver<Option<String>>,
}

impl QuickAdd {
    fn new(template: Template) -> Self {
        let mut form = Form::default();
        form.values[PROJECT_FIELD] = template.project().into();
        if template.project() == "work" {
            form.work.category = if template == Template::Feature {
                WorkCategory::Feature
            } else {
                WorkCategory::Review
            };
        }
        if template == Template::Recurring {
            form.cadence = Some(Cadence::Daily);
        }
        let mut quick = Self {
            template,
            initial_form: form.clone(),
            form,
            active: 0,
            command: None,
            error: String::new(),
            confirm_discard: false,
            pending_save: None,
        };
        quick.focus(0);
        if template == Template::Reading {
            quick.open_links();
            handle_reference_key(&mut quick.form, KeyCode::Enter);
        } else {
            quick.form.insert = true;
        }
        quick
    }

    fn open_links(&mut self) {
        if self.template == Template::Reading {
            self.form
                .references
                .get_or_insert_with(|| references::ReferenceEditor::for_reading(&self.form.work));
        } else {
            open_reference_editor(&mut self.form);
        }
    }

    pub(super) fn help_form(&self) -> Option<&Form> {
        (!self.is_saving() && !self.confirm_discard && self.command.is_none()).then_some(&self.form)
    }

    pub(super) fn is_saving(&self) -> bool {
        self.pending_save.is_some()
    }

    fn fields(&self) -> &[usize] {
        match self.template {
            Template::DocumentReview => &[TITLE_FIELD, 0, LINKS_FIELD, STATE_FIELD, CATEGORY_FIELD],
            Template::CodeIdea => &[TITLE_FIELD, 0, STATE_FIELD],
            Template::Reading => &[LINKS_FIELD, STATE_FIELD],
            Template::Recurring => &[TITLE_FIELD, 0, CADENCE_FIELD],
            Template::Improvement => &[TITLE_FIELD, 0, STATE_FIELD, CATEGORY_FIELD],
            _ => &[0, STATE_FIELD, CATEGORY_FIELD],
        }
    }

    fn focus(&mut self, active: usize) {
        self.active = active;
        self.form.focus(self.fields()[active]);
    }

    fn choose_cadence(&mut self, key: KeyCode) {
        let options = Cadence::ALL;
        let index = options
            .iter()
            .position(|&cadence| Some(cadence) == self.form.cadence)
            .unwrap();
        self.form.cadence = match key {
            KeyCode::Down | KeyCode::Right | KeyCode::Char('j' | ' ') => {
                Some(options[(index + 1) % options.len()])
            }
            KeyCode::Up | KeyCode::Left | KeyCode::Char('k') => {
                Some(options[(index + options.len() - 1) % options.len()])
            }
            KeyCode::Char(ch) => options
                .into_iter()
                .find(|&cadence| cadence_shortcut(cadence).eq_ignore_ascii_case(&ch))
                .or(self.form.cadence),
            _ => self.form.cadence,
        };
    }

    fn prepare(&self) -> std::result::Result<(Form, String), &'static str> {
        let mut form = self.form.clone();
        if self.template == Template::Reading {
            if !references::web_url(&form.work.design_docs) {
                return Err("Enter one HTTP or HTTPS link in Useful links.");
            }
            form.values[0] = form.work.design_docs.clone();
            return Ok((form, String::new()));
        }
        let input = form.values[0].trim().to_string();
        if input.is_empty() && !(self.template.multiline() && !form.title.trim().is_empty()) {
            return Err("Enter the required text or reference.");
        }
        let reference = match self.template {
            Template::PrReview => {
                let reference =
                    single_reference(&input, true).ok_or("Enter one PR link or number.")?;
                form.work.prs = reference.url.clone();
                form.values[0] = format!("Review {}", reference.label);
                reference.url
            }
            Template::Feature => {
                let reference =
                    single_reference(&input, false).ok_or("Enter one Jira ticket link or key.")?;
                form.work.jira = reference.url.clone();
                form.values[0] = reference.label;
                reference.url
            }
            template => {
                if template == Template::DocumentReview
                    && !references::has_document_link(&form.work)
                {
                    return Err("Add at least one design document link.");
                }
                form.values[0] = input;
                String::new()
            }
        };
        Ok((form, reference))
    }
}

fn single_reference(input: &str, pr: bool) -> Option<Reference> {
    if input.chars().any(char::is_whitespace) || input.contains([';', '>', ',']) {
        return None;
    }
    if input.contains("://") && !references::web_url(input) {
        return None;
    }
    let normalized = if pr {
        hyperlinks::normalize_prs(input)
    } else {
        hyperlinks::normalize_jira(input)
    };
    let mut links = if pr {
        pr_links(&normalized)
    } else {
        jira_links(&normalized)
    };
    (links.len() == 1).then(|| links.remove(0))
}

pub(super) fn paste(app: &mut App, value: &str) {
    if let Some(quick) = app.quick_add.as_mut() {
        if !quick.confirm_discard && !quick.is_saving() {
            if let Some(command) = quick.command.as_mut() {
                command.push_str(value);
            } else if quick.form.active == LINKS_FIELD {
                quick.open_links();
                quick.form.references.as_mut().unwrap().paste(value);
                quick.error.clear();
            } else if quick.form.is_text() {
                for ch in value.chars() {
                    quick.form.edit_description(KeyCode::Char(ch));
                }
                quick.error.clear();
            }
        }
    }
}

pub(super) fn handle_key(app: &mut App, key: KeyCode) -> Result<()> {
    if matches!(app.mode, Mode::Templates) {
        let count = Template::ALL.len();
        let selected = match key {
            KeyCode::Esc => {
                app.mode = Mode::Normal;
                None
            }
            KeyCode::Down | KeyCode::Char('j') => {
                app.template_selected = (app.template_selected + 1) % count;
                None
            }
            KeyCode::Up | KeyCode::Char('k') => {
                app.template_selected = (app.template_selected + count - 1) % count;
                None
            }
            KeyCode::Enter => Some(app.template_selected),
            KeyCode::Char(ch) => Template::ALL
                .iter()
                .enumerate()
                .position(|(index, template)| {
                    template.shortcut().eq_ignore_ascii_case(&ch)
                        || ch.to_digit(10) == Some(index as u32 + 1)
                }),
            _ => None,
        };
        if let Some(index) = selected {
            let mut quick = QuickAdd::new(Template::ALL[index]);
            if app.board.is_some() && quick.form.cadence.is_none() {
                quick.form.state = app.board_state();
                quick.initial_form.state = quick.form.state;
            }
            app.quick_add = Some(quick);
            app.mode = Mode::QuickAdd;
        }
        return Ok(());
    }
    let Some(quick) = app.quick_add.as_mut() else {
        return Ok(());
    };
    if quick.is_saving() {
        if key == KeyCode::Esc {
            quick.pending_save = None;
        }
        return Ok(());
    }
    if let Some(command) = quick.command.as_mut() {
        match key {
            KeyCode::Esc => quick.command = None,
            KeyCode::Enter if command == ":wq" => {
                quick.command = None;
                submit(app)?;
            }
            KeyCode::Enter if command == ":q!" => {
                app.quick_add = None;
                app.mode = Mode::Normal;
            }
            KeyCode::Char(ch) => command.push(ch),
            KeyCode::Backspace if command.len() > 1 => {
                command.pop();
            }
            _ => {}
        }
        return Ok(());
    }
    if quick.confirm_discard {
        match key {
            KeyCode::Char('y' | 'Y') => {
                app.quick_add = None;
                app.mode = Mode::Normal;
            }
            KeyCode::Char('n' | 'N') | KeyCode::Esc | KeyCode::Enter => {
                quick.confirm_discard = false
            }
            _ => {}
        }
        return Ok(());
    }
    if quick.form.references.is_some() {
        handle_reference_key(&mut quick.form, key);
        if quick.form.references.is_none() && matches!(key, KeyCode::Tab | KeyCode::BackTab) {
            let count = quick.fields().len();
            let step = if key == KeyCode::BackTab {
                count - 1
            } else {
                1
            };
            quick.focus((quick.active + step) % count);
        }
        return Ok(());
    }
    if quick.form.active == LINKS_FIELD
        && (key == KeyCode::Enter || matches!(key, KeyCode::Char(ch) if ch != ':'))
    {
        quick.open_links();
        quick.error.clear();
        if key != KeyCode::Enter {
            handle_reference_key(&mut quick.form, key);
        }
        return Ok(());
    }
    if quick.form.active == LINKS_FIELD
        && !matches!(
            key,
            KeyCode::Esc | KeyCode::Tab | KeyCode::BackTab | KeyCode::Char(':')
        )
    {
        return Ok(());
    }
    match key {
        KeyCode::Esc if quick.form.is_text() && quick.form.insert => {
            quick.form.insert = false;
            quick.form.cursor = previous(quick.form.text(), quick.form.cursor);
        }
        KeyCode::Esc if quick.form.motions.pending.take().is_some() => {}
        KeyCode::Esc if !quick.form.has_changes(&quick.initial_form) => {
            app.quick_add = None;
            app.mode = Mode::Normal;
        }
        KeyCode::Esc => quick.confirm_discard = true,
        KeyCode::Enter
            if quick.form.active == 0 && quick.form.insert && quick.template.multiline() =>
        {
            quick.form.edit_description(key);
            quick.error.clear();
        }
        KeyCode::Char('o' | 'O')
            if quick.form.is_text()
                && !quick.form.insert
                && !quick.form.motions.is_finding()
                && !quick.template.multiline() => {}
        KeyCode::Tab | KeyCode::Enter | KeyCode::BackTab => {
            let count = quick.fields().len();
            let step = if key == KeyCode::BackTab {
                count - 1
            } else {
                1
            };
            quick.focus((quick.active + step) % count);
        }
        KeyCode::Char(':')
            if !quick.form.is_text()
                || (!quick.form.insert && !quick.form.motions.is_finding()) =>
        {
            quick.form.motions.pending = None;
            quick.command = Some(":".into());
        }
        _ if quick.form.is_text() => {
            quick.form.edit_description(key);
            quick.error.clear();
        }
        _ if quick.form.active == CADENCE_FIELD => quick.choose_cadence(key),
        _ => quick.form.handle_choice_key(key),
    }
    Ok(())
}

fn submit(app: &mut App) -> Result<()> {
    let Some(quick) = app.quick_add.as_mut() else {
        return Ok(());
    };
    if quick.confirm_discard || quick.is_saving() {
        return Ok(());
    }
    let (form, reference) = match quick.prepare() {
        Ok(value) => value,
        Err(error) => {
            quick.error = error.into();
            quick.focus(
                if quick.template == Template::DocumentReview
                    && (!quick.form.values[0].trim().is_empty()
                        || !quick.form.title.trim().is_empty())
                {
                    1
                } else {
                    0
                },
            );
            quick.form.insert = quick.form.is_text();
            return Ok(());
        }
    };
    if let Some(source) = quick.template.lookup_source() {
        quick.pending_save = Some(PendingSave {
            form,
            title: title_lookup::start(source, reference),
        });
        Ok(())
    } else {
        let template = quick.template;
        finish(app, template, form, None)
    }
}

pub(super) fn poll(app: &mut App) -> Result<()> {
    let Some(quick) = app.quick_add.as_mut() else {
        return Ok(());
    };
    let Some(pending) = quick.pending_save.take() else {
        return Ok(());
    };
    let title = match pending.title.try_recv() {
        Ok(title) => title,
        Err(TryRecvError::Disconnected) => None,
        Err(TryRecvError::Empty) => {
            quick.pending_save = Some(pending);
            return Ok(());
        }
    };
    let template = quick.template;
    finish(app, template, pending.form, title)
}

fn finish(app: &mut App, template: Template, mut form: Form, title: Option<String>) -> Result<()> {
    if let Some(title) = title {
        form.values[0] = if template == Template::Feature {
            title
        } else {
            format!("Review {title}")
        };
    }
    let project = template.project();
    app.select_project(Some(project));
    app.filter.clear();
    match project {
        "improve" => app.improve_category = Some(form.improve_category),
        "work" => app.work_category = Some(form.work.category),
        _ => {}
    }
    app.form = form;
    save_form(app, None)?;
    app.quick_add = None;
    Ok(())
}

fn draw_picker(frame: &mut Frame, selected: usize) {
    const WIDTH: u16 = 56;
    let grid = frame.area().width >= WIDTH;
    let columns = if grid { 2 } else { 1 };
    let row_height = if grid { 3 } else { 2 };
    let height = Template::ALL.len().div_ceil(columns) * row_height + if grid { 1 } else { 2 };
    let body = sized_popup_panel(frame, " Quick add ", WIDTH, height as u16);
    let cell_width = body.width / columns as u16;
    let focus = selected / columns * row_height;
    let scroll = focus.saturating_sub(body.height.saturating_sub(2) as usize);
    for (index, template) in Template::ALL.into_iter().enumerate() {
        let row = index / columns * row_height;
        let x = body.x + (index % columns) as u16 * cell_width;
        let style = if index == selected {
            Style::default()
                .fg(paper_color("ink", Color::Rgb(15, 23, 32)))
                .bg(paper_color("selection", accent()))
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        };
        let mut label = vec![Span::styled(format!("{} ", template.icon()), style)];
        let mut shortcut = choice_label(template.label(), template.shortcut(), style);
        if index == selected {
            for span in &mut shortcut {
                span.style = style;
            }
        }
        label.extend(shortcut);
        for (line, text) in [
            Line::from(label),
            Line::from(Span::styled(
                format!("  {}", template.input_hint()),
                Style::default().add_modifier(Modifier::DIM),
            )),
        ]
        .into_iter()
        .enumerate()
        {
            if let Some(y) = (row + line)
                .checked_sub(scroll)
                .filter(|&y| y < body.height as usize)
            {
                frame.render_widget(
                    Paragraph::new(text),
                    Rect::new(x, body.y + y as u16, cell_width, 1),
                );
            }
        }
    }
}

pub(super) fn draw(frame: &mut Frame, app: &App) {
    if matches!(app.mode, Mode::Templates) {
        draw_picker(frame, app.template_selected);
        return;
    }
    let Some(quick) = app.quick_add.as_ref() else {
        return;
    };
    let editing = if quick.command.is_some() {
        "COMMAND"
    } else {
        quick.form.editing_mode()
    };
    let title = if quick.confirm_discard {
        "DISCARD CHANGES?".into()
    } else {
        format!("ADD {} · {editing}", quick.template.label().to_uppercase())
    };
    let title = format!(" {title} ");
    if let Some(command) = &quick.command {
        draw_form_command(frame, &title, command);
        return;
    }
    if let Some(editor) = &quick.form.references {
        editor.draw(frame);
        return;
    }
    let width = form_content_width(frame);
    let mut lines = Vec::new();
    let mut cursor = None;
    let has_title = quick.template.multiline();
    let has_text = quick.template != Template::Reading;
    if has_title {
        let (title, position) =
            form_text_lines(&quick.form, TITLE_FIELD, width, UiField::Title.label(), 1);
        lines.extend(title);
        if quick.form.active == TITLE_FIELD {
            cursor = Some(position);
        }
    }
    if has_text {
        let (description, (x, y)) = form_text_lines(
            &quick.form,
            0,
            width,
            quick.template.input_label(),
            FORM_TEXT_ROWS,
        );
        if quick.form.active == 0 {
            cursor = Some((x, lines.len() + y));
        }
        lines.extend(description);
        lines.push(form_divider(width));
    }
    let field_start = lines.len();
    let state = quick.form.state;
    for &field in quick
        .fields()
        .iter()
        .filter(|&&field| field != 0 && field != TITLE_FIELD)
    {
        let (label, value) = match field {
            LINKS_FIELD => (UiField::Links, "Enter to manage"),
            STATE_FIELD => (UiField::State, state_name(state)),
            CATEGORY_FIELD => (UiField::Category, quick.form.category().label()),
            CADENCE_FIELD => (UiField::Cadence, quick.form.cadence.unwrap().label()),
            _ => unreachable!(),
        };
        lines.push(form_field_line(
            label,
            value,
            field,
            quick.form.active == field,
            width,
        ));
    }
    let options_start = lines.len();
    let selected = match quick.form.active {
        CADENCE_FIELD => {
            let selected = quick.form.cadence.unwrap();
            lines.extend(
                Cadence::ALL
                    .into_iter()
                    .map(|cadence| cadence_choice(cadence, selected)),
            );
            Cadence::ALL.iter().position(|&cadence| cadence == selected)
        }
        STATE_FIELD => {
            lines.extend((0..TaskState::ALL.len()).map(|choice| form_state_choice(choice, state)));
            TaskState::ALL.iter().position(|value| *value == state)
        }
        CATEGORY_FIELD => {
            let selected = quick.form.category();
            let categories = quick.form.categories();
            lines.extend(
                categories
                    .iter()
                    .enumerate()
                    .map(|(index, &category)| form_category_choice(index, category, selected)),
            );
            categories.iter().position(|&category| category == selected)
        }
        _ => None,
    };
    let message = if quick.is_saving() {
        "Looking up title… · Esc back"
    } else if quick.confirm_discard {
        "Discard changes? y discard · Esc keep editing"
    } else {
        ""
    };
    let footer_height = u16::from(!quick.error.is_empty()) + u16::from(!message.is_empty()) * 2;
    let inner = form_panel(
        frame,
        &title,
        options_start,
        lines.len() + footer_height as usize,
    );
    let [body, footer] = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(footer_height.min(inner.height.saturating_sub(1))),
    ])
    .areas(inner);
    let focus = if let Some((_, y)) = cursor {
        y
    } else if let Some(choice) = selected {
        if lines.len() <= body.height as usize {
            lines.len() - 1
        } else {
            options_start + choice
        }
    } else {
        field_start + quick.active - usize::from(has_text) - usize::from(has_title)
    };
    let scroll = focus.saturating_sub(body.height.saturating_sub(1) as usize);
    frame.render_widget(Paragraph::new(lines).scroll((scroll as u16, 0)), body);
    if let Some((x, y)) = cursor {
        if !quick.confirm_discard && !quick.is_saving() && body.width > 0 && body.height > 0 {
            frame.set_cursor_position((
                body.x + (x as u16).min(body.width - 1),
                body.y + (y - scroll) as u16,
            ));
        }
    }
    let [error, help_area] = Layout::vertical([
        Constraint::Length(u16::from(!quick.error.is_empty()).min(footer.height)),
        Constraint::Min(0),
    ])
    .areas(footer);
    frame.render_widget(
        Paragraph::new(quick.error.as_str())
            .style(Style::default().fg(paper_color("red", Color::Red))),
        error,
    );
    draw_popup_help(frame, message, help_area);
}

fn cadence_shortcut(cadence: Cadence) -> char {
    match cadence {
        Cadence::Daily => 'd',
        Cadence::Weekly => 'w',
        Cadence::Monthly => 'm',
    }
}

fn cadence_choice(cadence: Cadence, selected: Cadence) -> Line<'static> {
    let marker = if cadence == selected {
        icon("navigation", "chosen")
    } else {
        " "
    };
    let style = form_option_style(cadence == selected);
    let mut spans = vec![Span::styled(format!("    {marker} "), style)];
    spans.extend(choice_label(
        cadence.label(),
        cadence_shortcut(cadence),
        style,
    ));
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use std::sync::mpsc;
    use tempfile::tempdir;

    fn enter(app: &mut App, choice: char, input: &str) {
        super::super::handle_key(app, KeyCode::Char('A')).unwrap();
        super::super::handle_key(app, KeyCode::Char(choice)).unwrap();
        if app.quick_add.as_ref().unwrap().template.multiline() {
            assert_eq!(app.quick_add.as_ref().unwrap().form.active, TITLE_FIELD);
            assert!(app.quick_add.as_ref().unwrap().form.insert);
            super::super::handle_key(app, KeyCode::Tab).unwrap();
            super::super::handle_key(app, KeyCode::Char('i')).unwrap();
        }
        paste(app, input);
    }

    fn run_command(app: &mut App, command: &str) {
        let quick = app.quick_add.as_ref().unwrap();
        if quick.form.is_text() && quick.form.insert {
            super::super::handle_key(app, KeyCode::Esc).unwrap();
        }
        for ch in command.chars() {
            super::super::handle_key(app, KeyCode::Char(ch)).unwrap();
        }
        super::super::handle_key(app, KeyCode::Enter).unwrap();
    }

    #[test]
    fn recurring_template_saves_cadence_and_done_starts_one_countdown() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        enter(&mut app, 'u', "Water plants");
        let key = |app: &mut App, key| super::super::handle_key(app, key).unwrap();
        key(&mut app, KeyCode::Tab);
        key(&mut app, KeyCode::Char('w'));
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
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
        for option in ["[D]aily", "[W]eekly", "[M]onthly"] {
            assert!(screen.contains(option));
        }

        run_command(&mut app, ":wq");
        assert_eq!(app.project, Some("recurring"));
        let task = &app.selected_task().unwrap().task;
        assert_eq!(task.cadence, Some(Cadence::Weekly));
        assert_eq!(task.state, TaskState::Next);
        let id = task.id;
        app.toggle_board();
        assert_eq!(app.selected_task().unwrap().task.id, id);
        for ch in ['s', 'c', 'y'] {
            key(&mut app, KeyCode::Char(ch));
        }
        assert!(app.visible_tasks().is_empty());

        app.toggle_board();
        key(&mut app, KeyCode::Char('s'));
        key(&mut app, KeyCode::Char('c'));
        let task = &app.selected_task().unwrap().task;
        assert_eq!(task.id, id);
        assert_eq!(task.state, TaskState::Waiting);
        assert!(task.waiting_until.is_some());
        assert_eq!(task.event_count, 2);
    }

    #[test]
    fn template_letter_shortcuts_are_visible_and_open_the_matching_form() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        for template in Template::ALL {
            super::super::handle_key(&mut app, KeyCode::Char('A')).unwrap();
            terminal
                .draw(|frame| super::super::draw(frame, &mut app))
                .unwrap();
            let text: String = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            let label = match template {
                Template::PrReview => "[P]R review",
                Template::Improvement => "[I]mprovement",
                Template::Feature => "[F]eature work",
                Template::DocumentReview => "[D]esign doc review",
                Template::CodeIdea => "[C]ode idea",
                Template::Reading => "[R]eading",
                Template::Recurring => "Rec[u]rring",
            };
            assert!(text.contains(&format!("{} {label}", template.icon())));
            assert!(text.contains(template.input_hint()));
            assert!(!text.contains("Enter choose"));
            super::super::handle_key(
                &mut app,
                KeyCode::Char(template.shortcut().to_ascii_uppercase()),
            )
            .unwrap();
            assert_eq!(app.quick_add.as_ref().unwrap().template, template);
            assert!(matches!(app.mode, Mode::QuickAdd));
            if template == Template::Reading {
                handle_key(&mut app, KeyCode::Tab).unwrap();
            }
            super::super::handle_key(&mut app, KeyCode::Esc).unwrap();
            super::super::handle_key(&mut app, KeyCode::Esc).unwrap();
        }
        assert!(load_tasks(&app.path).unwrap().is_empty());
    }

    #[test]
    fn templates_validate_and_normalize_only_one_reference() {
        for (template, input, expected) in [
            (
                Template::PrReview,
                "73970",
                "https://github.com/ZiplineTeam/FlightSystems/pull/73970",
            ),
            (
                Template::PrReview,
                "https://github.com/example/repo/pull/42/files?x=1#diff",
                "https://github.com/example/repo/pull/42",
            ),
            (
                Template::Feature,
                "66561",
                "https://flyzipline.atlassian.net/browse/FSW-66561",
            ),
        ] {
            let mut quick = QuickAdd::new(template);
            quick.form.values[0] = input.into();
            let (form, reference) = quick.prepare().unwrap();
            assert_eq!(reference, expected);
            assert_eq!(form.state, TaskState::None);
            assert_eq!(form.state, TaskState::None);
        }
        for (template, input) in [
            (Template::PrReview, ""),
            (Template::PrReview, "not a PR"),
            (Template::PrReview, "42 43"),
            (Template::PrReview, "42>43"),
            (Template::Feature, "not-a-ticket"),
            (Template::DocumentReview, "file:///etc/passwd"),
            (Template::DocumentReview, "https://"),
        ] {
            let mut quick = QuickAdd::new(template);
            quick.form.values[0] = input.into();
            assert!(quick.prepare().is_err(), "{input}");
        }
    }

    #[test]
    fn document_template_saves_description_and_multiple_links_without_title_lookup() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        enter(&mut app, 'd', "Review the API and rollout plan");
        assert!(
            app.quick_add.as_ref().unwrap().prepare().is_err(),
            "document links are required"
        );
        handle_key(&mut app, KeyCode::Tab).unwrap();
        assert_eq!(app.quick_add.as_ref().unwrap().form.active, LINKS_FIELD);
        handle_key(&mut app, KeyCode::Enter).unwrap();
        paste(
            &mut app,
            "https://example.com/design\nhttps://example.com/review#notes\nhttps://example.com/design",
        );
        handle_key(&mut app, KeyCode::Tab).unwrap();
        assert_eq!(app.quick_add.as_ref().unwrap().form.active, STATE_FIELD);
        assert!(app.quick_add.as_ref().unwrap().form.references.is_none());
        handle_key(&mut app, KeyCode::Char('n')).unwrap();
        handle_key(&mut app, KeyCode::BackTab).unwrap();
        handle_key(&mut app, KeyCode::Enter).unwrap();
        paste(&mut app, "file:///invalid");
        assert!(app.quick_add.as_ref().unwrap().form.references.is_some());
        handle_key(&mut app, KeyCode::Esc).unwrap();
        handle_key(&mut app, KeyCode::Esc).unwrap();
        handle_key(&mut app, KeyCode::Tab).unwrap();
        run_command(&mut app, ":wq");
        assert!(
            app.quick_add.is_none(),
            "saving does not wait for document title lookup"
        );
        let tasks = load_tasks(&app.path).unwrap();
        let task = tasks.values().next().unwrap();
        assert_eq!(task.description, "Review the API and rollout plan");
        assert_eq!(
            task.work.design_docs,
            "https://example.com/design https://example.com/review#notes"
        );
        assert_eq!(task.state, TaskState::Next);
        assert!(task.work.notes.is_empty());
    }

    #[test]
    fn board_template_saves_in_the_focused_empty_column() {
        // SETUP: Focus Doing before any task exists.
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        app.toggle_board();
        super::super::handle_key(&mut app, KeyCode::Right).unwrap();
        // TEST: Save the template without choosing a state.
        enter(&mut app, 'c', "Test the command palette");
        run_command(&mut app, ":wq");
        // VERIFY: The new task inherits the focused column.
        assert_eq!(
            app.selected_task().unwrap().task.state,
            TaskState::InProgress
        );
    }

    #[test]
    fn code_and_reading_templates_save_to_their_projects() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        let url = "https://example.com/article?q=1#notes";
        for (shortcut, project, input, link) in [
            (
                'c',
                "code",
                "Build a small Markdown editor\nTry it on mobile",
                "",
            ),
            ('r', "read", url, url),
        ] {
            if shortcut == 'r' {
                enter(&mut app, shortcut, "file:///tmp/article");
                handle_key(&mut app, KeyCode::Tab).unwrap();
                assert!(app.quick_add.as_ref().unwrap().form.references.is_some());
                handle_key(&mut app, KeyCode::Esc).unwrap();
                handle_key(&mut app, KeyCode::Esc).unwrap();
                paste(&mut app, &format!("{url} | Research"));
            } else {
                enter(&mut app, shortcut, input);
            }
            handle_key(&mut app, KeyCode::Tab).unwrap();
            assert_eq!(app.quick_add.as_ref().unwrap().form.active, STATE_FIELD);
            run_command(&mut app, ":wq");
            assert!(app.quick_add.is_none());
            assert_eq!(app.project, Some(project));
            let tasks = load_tasks(&app.path).unwrap();
            let task = tasks
                .values()
                .find(|task| task.project.as_deref() == Some(project))
                .unwrap();
            assert_eq!(task.description, input);
            assert_eq!(task.work.design_docs, link);
            if shortcut == 'r' {
                assert_eq!(task.work.link_tags[url], "Research");
            }
        }
    }

    #[test]
    fn improvement_minimal_form_saves_multiline_text_state_and_category() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        enter(&mut app, '2', "Make input easier");
        super::super::handle_key(&mut app, KeyCode::Enter).unwrap();
        paste(&mut app, "Keep Unicode: 改善");
        super::super::handle_key(&mut app, KeyCode::Tab).unwrap();
        super::super::handle_key(&mut app, KeyCode::Char('n')).unwrap();
        super::super::handle_key(&mut app, KeyCode::Enter).unwrap();
        super::super::handle_key(&mut app, KeyCode::Char('1')).unwrap();
        super::super::handle_key(&mut app, KeyCode::Enter).unwrap();
        assert!(load_tasks(&app.path).unwrap().is_empty());
        run_command(&mut app, ":wq");
        let tasks = load_tasks(&app.path).unwrap();
        let task = tasks.values().next().unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(task.description, "Make input easier\nKeep Unicode: 改善");
        assert_eq!(task.project.as_deref(), Some("improve"));
        assert_eq!(task.state, TaskState::Next);
        assert_eq!(task.improve_category, ImproveCategory::Td);
        assert_eq!(app.visible_tasks().len(), 1);
        assert!(matches!(app.mode, Mode::Normal));
    }

    #[test]
    fn enter_only_navigates_and_ctrl_s_never_saves_templates() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        for choice in ['p', 'i', 'f', 'd'] {
            enter(&mut app, choice, "https://example.com/pull/42");
            let quick = app.quick_add.as_ref().unwrap();
            let count = quick.fields().len();
            let active = quick.active;
            for _ in 0..count * 2 {
                super::super::handle_key_event(
                    &mut app,
                    KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL),
                )
                .unwrap();
                let quick = app.quick_add.as_ref().unwrap();
                let key = if quick.form.is_text()
                    && quick.form.insert
                    && quick.template.lookup_source().is_none()
                {
                    KeyCode::Tab
                } else {
                    KeyCode::Enter
                };
                super::super::handle_key(&mut app, key).unwrap();
                if app.quick_add.as_ref().unwrap().form.references.is_some() {
                    super::super::handle_key(&mut app, KeyCode::Tab).unwrap();
                }
                assert!(!app.quick_add.as_ref().unwrap().is_saving());
                assert!(load_tasks(&app.path).unwrap().is_empty());
            }
            assert_eq!(app.quick_add.as_ref().unwrap().active, active);
            assert!(!app.quick_add.as_ref().unwrap().form.insert);
            run_command(&mut app, ":q!");
        }
    }

    #[test]
    fn template_text_and_command_modes_match_ordinary_add() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        enter(&mut app, 'i', "Draft: 改善");
        super::super::handle_key(&mut app, KeyCode::Esc).unwrap();
        assert!(!app.quick_add.as_ref().unwrap().form.insert);
        assert!(!app.quick_add.as_ref().unwrap().confirm_discard);
        for ch in ['0', 'x', 'i', 'C'] {
            super::super::handle_key(&mut app, KeyCode::Char(ch)).unwrap();
        }
        assert_eq!(
            app.quick_add.as_ref().unwrap().form.values[0],
            "Craft: 改善"
        );
        super::super::handle_key(&mut app, KeyCode::Esc).unwrap();
        super::super::handle_key(&mut app, KeyCode::Char(':')).unwrap();
        paste(&mut app, "wq");
        let mut terminal = Terminal::new(TestBackend::new(80, 12)).unwrap();
        terminal
            .draw(|frame| super::super::draw(frame, &mut app))
            .unwrap();
        let rendered: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(rendered.contains("COMMAND"));
        assert!(rendered.contains(":wq"));
        assert!(!rendered.contains("Ctrl-S"));
        super::super::handle_key(&mut app, KeyCode::Esc).unwrap();
        assert!(app.quick_add.as_ref().unwrap().command.is_none());
        assert!(load_tasks(&app.path).unwrap().is_empty());
        run_command(&mut app, ":wq");
        assert_eq!(
            load_tasks(&app.path)
                .unwrap()
                .values()
                .next()
                .unwrap()
                .description,
            "Craft: 改善"
        );
    }

    #[test]
    fn template_cancel_detects_metadata_changes_and_force_quit_never_writes() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        enter(&mut app, 'i', "");
        super::super::handle_key(&mut app, KeyCode::Tab).unwrap();
        super::super::handle_key(&mut app, KeyCode::Char('n')).unwrap();
        super::super::handle_key(&mut app, KeyCode::Esc).unwrap();
        assert!(app.quick_add.as_ref().unwrap().confirm_discard);
        super::super::handle_key(&mut app, KeyCode::Char('n')).unwrap();
        assert_eq!(app.quick_add.as_ref().unwrap().form.state, TaskState::Next);
        run_command(&mut app, ":q!");
        assert!(app.quick_add.is_none());
        assert!(load_tasks(&app.path).unwrap().is_empty());
    }

    #[test]
    fn linked_templates_save_lookup_results_and_offline_fallbacks() {
        for (choice, input, title, expected) in [
            ('1', "42", Some("PR title"), "Review PR title"),
            ('1', "42", None, "Review #42"),
            ('3', "FSW-123", Some("Feature summary"), "Feature summary"),
            ('3', "FSW-123", None, "FSW-123"),
        ] {
            let dir = tempdir().unwrap();
            let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
            app.filter = "unrelated".into();
            enter(&mut app, choice, input);
            let quick = app.quick_add.as_mut().unwrap();
            let form = quick.prepare().unwrap().0;
            let (sender, receiver) = mpsc::channel();
            quick.pending_save = Some(PendingSave {
                form,
                title: receiver,
            });
            poll(&mut app).unwrap();
            assert!(app.quick_add.as_ref().unwrap().is_saving());
            assert!(app.form.values[0].is_empty());
            sender.send(title.map(str::to_string)).unwrap();
            poll(&mut app).unwrap();
            poll(&mut app).unwrap();
            let tasks = load_tasks(&app.path).unwrap();
            assert_eq!(tasks.len(), 1);
            let task = tasks.values().next().unwrap();
            assert_eq!(task.description, expected);
            assert_eq!(task.state, TaskState::None);
            assert_eq!(task.project.as_deref(), Some("work"));
            assert_eq!(app.visible_tasks().len(), 1);
            match choice {
                '1' => assert!(task.work.prs.ends_with("/pull/42")),
                '3' => {
                    assert!(task.work.jira.ends_with("/browse/FSW-123"));
                    assert_eq!(task.work.category, WorkCategory::Feature);
                }
                _ => unreachable!(),
            }
        }
    }

    #[test]
    fn invalid_input_cancel_and_cancelled_lookup_never_write() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        enter(&mut app, '1', "not a PR");
        submit(&mut app).unwrap();
        assert!(!app.quick_add.as_ref().unwrap().error.is_empty());
        assert!(matches!(app.mode, Mode::QuickAdd));
        super::super::handle_key(&mut app, KeyCode::Esc).unwrap();
        super::super::handle_key(&mut app, KeyCode::Esc).unwrap();
        super::super::handle_key(&mut app, KeyCode::Char('n')).unwrap();
        assert_eq!(app.quick_add.as_ref().unwrap().form.values[0], "not a PR");
        super::super::handle_key(&mut app, KeyCode::Esc).unwrap();
        super::super::handle_key(&mut app, KeyCode::Char('y')).unwrap();
        enter(&mut app, '1', "42");
        let (sender, receiver) = mpsc::channel();
        app.form.values[0] = "Ordinary draft".into();
        let quick = app.quick_add.as_mut().unwrap();
        quick.pending_save = Some(PendingSave {
            form: quick.prepare().unwrap().0,
            title: receiver,
        });
        submit(&mut app).unwrap();
        super::super::handle_key(&mut app, KeyCode::Esc).unwrap();
        assert!(!app.quick_add.as_ref().unwrap().is_saving());
        assert_eq!(app.form.values[0], "Ordinary draft");
        assert!(sender.send(Some("Late result".into())).is_err());
        poll(&mut app).unwrap();
        assert!(load_tasks(&app.path).unwrap().is_empty());
    }

    #[test]
    fn template_forms_render_required_fields_and_keep_focus_visible() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        for (width, height) in [(80, 24), (40, 8), (30, 5)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            super::super::handle_key(&mut app, KeyCode::Char('A')).unwrap();
            app.template_selected = 3;
            terminal
                .draw(|frame| super::super::draw(frame, &mut app))
                .unwrap();
            let text: String = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(text.contains("[D]esign doc review"));
            for choice in ['1', '2', '3', '4'] {
                app.mode = Mode::Templates;
                super::super::handle_key(&mut app, KeyCode::Char(choice)).unwrap();
                paste(
                    &mut app,
                    "Long Unicode 改善 description ".repeat(12).as_str(),
                );
                let fields = app.quick_add.as_ref().unwrap().fields().len();
                for active in 0..fields {
                    app.quick_add.as_mut().unwrap().focus(active);
                    terminal
                        .draw(|frame| super::super::draw(frame, &mut app))
                        .unwrap();
                    let text: String = terminal
                        .backend()
                        .buffer()
                        .content
                        .iter()
                        .map(|cell| cell.symbol())
                        .collect();
                    match app.quick_add.as_ref().unwrap().form.active {
                        STATE_FIELD => assert!(text.contains("● 󰉢 [B]acklog")),
                        LINKS_FIELD => assert!(text.contains("Useful links:")),
                        CATEGORY_FIELD => {
                            let form = &app.quick_add.as_ref().unwrap().form;
                            let category = form.category();
                            let choice = form
                                .categories()
                                .iter()
                                .position(|&value| value == category)
                                .unwrap()
                                + 1;
                            assert!(text.contains(&format!("● [{choice}] {}", category.label())));
                        }
                        _ => {}
                    }
                }
            }
            app.mode = Mode::Normal;
        }
    }

    #[test]
    fn state_and_category_use_standard_form_choices() {
        let dir = tempdir().unwrap();
        let mut app = App::new(dir.path().join("events.jsonl")).unwrap();
        enter(&mut app, '2', "Improve forms");
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let text = |terminal: &Terminal<TestBackend>| -> String {
            terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect()
        };
        super::super::handle_key(&mut app, KeyCode::Tab).unwrap();
        terminal
            .draw(|frame| super::super::draw(frame, &mut app))
            .unwrap();
        assert!(text(&terminal).contains(">  State:"));
        let mut ordinary = app.quick_add.as_ref().unwrap().form.clone();
        ordinary.active = STATE_FIELD;
        for key in [
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Char('d'),
            KeyCode::Char('n'),
        ] {
            ordinary.handle_choice_key(key);
            super::super::handle_key(&mut app, key).unwrap();
            assert_eq!(app.quick_add.as_ref().unwrap().form.state, ordinary.state);
        }
        terminal
            .draw(|frame| super::super::draw(frame, &mut app))
            .unwrap();
        let rendered = text(&terminal);
        assert!(rendered.contains("────"));
        assert!(rendered.contains(">  State:        │ Next"));
        assert!(rendered.contains("● 󰓦 [N]ext"));
        for label in ["[B]acklog", "[N]ext", "[D]oing", "[O]n hold"] {
            assert!(rendered.contains(label));
        }
        let mut small = Terminal::new(TestBackend::new(30, 5)).unwrap();
        for (key, marker) in [('b', "● 󰉢 [B]acklog"), ('o', "● 󰏤 [O]n hold")] {
            super::super::handle_key(&mut app, KeyCode::Char(key)).unwrap();
            small
                .draw(|frame| super::super::draw(frame, &mut app))
                .unwrap();
            assert!(text(&small).contains(marker));
        }
        super::super::handle_key(&mut app, KeyCode::Enter).unwrap();
        ordinary.active = CATEGORY_FIELD;
        for key in [KeyCode::Right, KeyCode::Char(' '), KeyCode::Char('1')] {
            ordinary.handle_choice_key(key);
            super::super::handle_key(&mut app, key).unwrap();
            assert_eq!(
                app.quick_add.as_ref().unwrap().form.improve_category,
                ordinary.improve_category
            );
        }
        terminal
            .draw(|frame| super::super::draw(frame, &mut app))
            .unwrap();
        let rendered = text(&terminal);
        assert!(rendered.contains(">   Category:     │ td"));
        assert!(rendered.contains("● [1] td"));
        for category in ImproveCategory::ALL {
            assert!(rendered.contains(category.label()));
        }
        assert!(load_tasks(&app.path).unwrap().is_empty());
    }
}
