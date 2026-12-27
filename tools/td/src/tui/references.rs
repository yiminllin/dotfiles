use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Jira,
    Pr,
    Document,
}

impl Kind {
    pub(super) const DASHBOARD_ORDER: [Self; 3] = [Self::Pr, Self::Jira, Self::Document];

    pub(super) fn icon(self) -> &'static str {
        match self {
            Self::Pr => icon("links", "pull_request"),
            Self::Jira => icon("links", "jira"),
            Self::Document => icon("links", "document"),
        }
    }

    pub(super) fn heading(self) -> &'static str {
        match self {
            Self::Pr => "PRs",
            Self::Jira => "Jira",
            Self::Document => "Other",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Artifact {
    kind: Kind,
    urls: Vec<String>,
    tag: Option<String>,
}

impl Artifact {
    fn tag_key(&self) -> String {
        link_key(self.kind, &self.urls[0])
    }

    fn icon(&self) -> &'static str {
        match self.kind {
            Kind::Jira | Kind::Pr => self.kind.icon(),
            Kind::Document => self.urls[0]
                .strip_prefix("notes:")
                .map_or_else(|| hyperlinks::web_link_kind(&self.urls[0]).1, note_icon),
        }
    }

    fn references(&self) -> Vec<Reference> {
        let value = self.urls.join(" ");
        match self.kind {
            Kind::Jira => jira_links(&value),
            Kind::Pr => pr_links(&value),
            Kind::Document => match value.strip_prefix("notes:") {
                Some(path) => note_reference(path).into_iter().collect(),
                None => hyperlinks::document_links(&value),
            },
        }
    }
}

fn link_key(kind: Kind, url: &str) -> String {
    match kind {
        Kind::Jira => hyperlinks::normalize_jira(url),
        Kind::Pr => hyperlinks::normalize_prs(url),
        Kind::Document => url.into(),
    }
}

pub(super) fn link_label(icon: &str, label: &str) -> String {
    // Keep a real cell for wide Nerd Font glyphs after terminal redraws.
    format!("{icon}\u{2002}{label}")
}

fn note_path(token: &str) -> Option<&str> {
    let path = token
        .strip_prefix("notes:")
        .or_else(|| token.strip_prefix("~/notes/"))
        .or_else(|| note_extension(token).map(|_| token))?;
    (!path.contains([':', '\\'])
        && !path.chars().any(char::is_control)
        && path.split('/').all(|part| !matches!(part, "" | "." | "..")))
    .then_some(path)
}

fn note_extension(path: &str) -> Option<&str> {
    let extension = path.rsplit('/').next()?.rsplit_once('.')?.1;
    matches!(
        extension,
        "md" | "txt" | "pdf" | "html" | "csv" | "tsv" | "svg" | "png" | "jpg" | "jpeg"
    )
    .then_some(extension)
}

fn note_icon(path: &str) -> &'static str {
    if path
        .split('/')
        .any(|part| matches!(part, "pr-reviews" | "branch-reviews"))
    {
        return icon("links", "review_note");
    }
    match note_extension(path) {
        Some("csv" | "tsv") => icon("links", "spreadsheet"),
        Some("svg" | "png" | "jpg" | "jpeg") => icon("links", "image"),
        _ => icon("links", "document"),
    }
}

fn note_reference(path: &str) -> Option<Reference> {
    let home = std::path::PathBuf::from(std::env::var_os("HOME")?);
    home.is_absolute().then(|| Reference {
        label: path.into(),
        url: super::hyperlinks::file_url(&home.join("notes").join(path)),
    })
}

fn document_artifacts(value: &str) -> impl Iterator<Item = Artifact> + '_ {
    let mut seen = std::collections::HashSet::new();
    value
        .split(|ch: char| ch.is_whitespace() || matches!(ch, ';' | ',' | '>'))
        .filter_map(move |token| {
            let url = if token.starts_with("notes:") {
                format!("notes:{}", note_path(token)?)
            } else {
                hyperlinks::document_links(token).pop()?.url
            };
            seen.insert(url.clone()).then_some(Artifact {
                kind: Kind::Document,
                urls: vec![url],
                tag: None,
            })
        })
}

pub(super) fn has_document_link(work: &WorkDetails) -> bool {
    document_artifacts(&work.design_docs).next().is_some()
}

fn artifacts(work: &WorkDetails) -> Vec<Artifact> {
    let entries = |kind, links: Vec<Reference>| {
        links.into_iter().map(move |link| Artifact {
            kind,
            urls: vec![link.url],
            tag: None,
        })
    };
    entries(Kind::Jira, jira_links(&work.jira))
        .chain(work.prs.split(';').flat_map(|group| {
            let links = pr_links(group);
            if group.contains('>') && !links.is_empty() {
                vec![Artifact {
                    kind: Kind::Pr,
                    urls: links.into_iter().map(|link| link.url).collect(),
                    tag: None,
                }]
            } else {
                entries(Kind::Pr, links).collect()
            }
        }))
        .chain(document_artifacts(&work.design_docs))
        .map(|mut entry| {
            if !work.link_tags.is_empty() {
                entry.tag = work.link_tags.get(&entry.tag_key()).cloned();
            }
            entry
        })
        .collect()
}

pub(super) fn note_files(work: &WorkDetails) -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
    else {
        return Vec::new();
    };
    document_artifacts(&work.design_docs)
        .filter_map(|entry| {
            let note = entry.urls[0].strip_prefix("notes:")?;
            let path = home.join("notes").join(note);
            path.is_file().then_some(path)
        })
        .collect()
}

pub(super) fn title_links(work: &WorkDetails) -> impl Iterator<Item = Reference> + '_ {
    pr_links(&work.prs)
        .into_iter()
        .chain(jira_links(&work.jira))
        .chain(hyperlinks::document_links(&work.design_docs))
        .filter(|link| {
            !work.link_labels.contains_key(&link.url)
                && (hyperlinks::pdf_stem(&link.url).is_none()
                    || hyperlinks::arxiv_paper_id(&link.url).is_some())
        })
}

pub(super) fn summary(work: &WorkDetails) -> String {
    let links = display_links(work);
    Kind::DASHBOARD_ORDER
        .into_iter()
        .filter_map(|kind| {
            let count = links.iter().filter(|link| link.1 == kind).count();
            (count > 0).then(|| format!("{}: {count}", kind.heading()))
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

pub(super) fn display_links(
    work: &WorkDetails,
) -> Vec<(String, Kind, Option<Reference>, Option<String>)> {
    let entries = artifacts(work);
    let documents = hyperlinks::document_links(&work.design_docs);
    let mut links = Vec::new();
    for mut entry in entries {
        for (index, mut reference) in entry.references().into_iter().enumerate() {
            if entry.kind == Kind::Document {
                if let Some(document) = documents.iter().find(|doc| doc.url == reference.url) {
                    reference.label.clone_from(
                        work.link_labels
                            .get(&reference.url)
                            .unwrap_or(&document.label),
                    );
                }
            }
            let child = format!(" {}", icon("navigation", "child"));
            let icon = if index == 0 { entry.icon() } else { &child };
            links.push((icon.into(), entry.kind, Some(reference), entry.tag.take()));
        }
    }
    for (value, empty, kind) in [
        (&work.jira, jira_links(&work.jira).is_empty(), Kind::Jira),
        (&work.prs, pr_links(&work.prs).is_empty(), Kind::Pr),
    ] {
        if empty && !value.trim().is_empty() {
            links.push((link_label(kind.icon(), value.trim()), kind, None, None));
        }
    }
    links
}

fn parse_link(token: &str) -> Option<Artifact> {
    let (kind, url) = if let Some(path) = note_path(token) {
        (Kind::Document, format!("notes:{path}"))
    } else if token.starts_with("notes:") || token.starts_with("~/notes/") {
        return None;
    } else if !pr_links(token).is_empty() {
        (Kind::Pr, hyperlinks::normalize_prs(token))
    } else if !jira_links(token).is_empty() {
        (Kind::Jira, hyperlinks::normalize_jira(token))
    } else {
        let url = if token.starts_with("www.") {
            format!("https://{token}")
        } else {
            token.to_owned()
        };
        (Kind::Document, hyperlinks::document_links(&url).pop()?.url)
    };
    Some(Artifact {
        kind,
        urls: vec![url],
        tag: None,
    })
}

pub(super) fn web_url(value: &str) -> bool {
    value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
        .is_some_and(|rest| {
            !rest.is_empty() && !rest.starts_with('/') && !rest.chars().any(char::is_whitespace)
        })
}

fn parse_draft(draft: &str, reading: bool) -> Option<Vec<Artifact>> {
    let (links, tag) = draft.split_once(" |").unwrap_or((draft, ""));
    let tag = tag.trim();
    if reading {
        let url = links.trim();
        if url.is_empty() && tag.is_empty() {
            return Some(Vec::new());
        }
        return (web_url(url) && !tag.chars().any(char::is_control)).then(|| {
            vec![Artifact {
                kind: Kind::Document,
                urls: vec![url.into()],
                tag: (!tag.is_empty()).then(|| tag.into()),
            }]
        });
    }
    let mut entries: Vec<Artifact> = Vec::new();
    let mut pr_index: Option<usize> = None;
    for token in links.split(|ch: char| ch.is_whitespace() || matches!(ch, ',' | ';')) {
        if token.is_empty() {
            continue;
        }
        let entry = parse_link(token)?;
        if entry.kind == Kind::Pr {
            if let Some(index) = pr_index {
                entries[index].urls.extend(entry.urls);
                continue;
            }
            pr_index = Some(entries.len());
        }
        entries.push(entry);
    }
    if !tag.is_empty() {
        if entries.len() != 1 || tag.chars().any(char::is_control) {
            return None;
        }
        entries[0].tag = Some(tag.into());
    }
    Some(entries)
}

#[derive(Clone)]
pub(super) struct ReferenceEditor {
    entries: Vec<Artifact>,
    reading: bool,
    selected: usize,
    draft: String,
    cursor: usize,
    editing: bool,
    insert: bool,
    motions: TextMotions,
    error: bool,
}

pub(super) const SHORTCUTS: &[(&str, &str)] = &[
    (
        "Enter",
        "Add a link, edit the selected link, or accept pasted links",
    ),
    (" | tag", "Add an optional tag to one link or PR stack"),
    ("↑ / ↓ / j / k", "Select a link"),
    (
        "x / J / K",
        "Remove / move down or up within the same link type",
    ),
    ("Tab", "Accept links and return to the form"),
    ("Esc", "Leave Insert mode, cancel draft, or return to form"),
    ("i / a / I / A", "Start inserting in the draft"),
    ("h / l / w / b / e / 0 / $", "Move in Normal mode"),
    FIND_SHORTCUT,
    ("x / dw / dd", "Delete a character, word, or draft"),
    ("F1", "Show shortcuts while typing"),
];

impl ReferenceEditor {
    pub(super) fn expects_character(&self) -> bool {
        self.insert || self.motions.is_finding()
    }

    pub(super) fn new(work: &WorkDetails) -> Self {
        let entries = artifacts(work);
        Self {
            selected: entries.len(),
            entries,
            reading: false,
            draft: String::new(),
            cursor: 0,
            editing: false,
            insert: false,
            motions: TextMotions::default(),
            error: false,
        }
    }

    pub(super) fn for_reading(work: &WorkDetails) -> Self {
        Self {
            reading: true,
            selected: 0,
            ..Self::new(work)
        }
    }

    pub(super) fn apply(self, work: &mut WorkDetails) {
        let before = artifacts(work);
        for (kind, field, separator) in [
            (Kind::Jira, &mut work.jira, " "),
            (Kind::Pr, &mut work.prs, "; "),
            (Kind::Document, &mut work.design_docs, " "),
        ] {
            let old = before.iter().filter(|entry| entry.kind == kind);
            let new = self.entries.iter().filter(|entry| entry.kind == kind);
            if !old
                .map(|entry| &entry.urls)
                .eq(new.clone().map(|entry| &entry.urls))
            {
                *field = new
                    .map(|entry| entry.urls.join(" > "))
                    .collect::<Vec<_>>()
                    .join(separator);
            }
        }
        work.link_tags = self
            .entries
            .into_iter()
            .filter_map(|mut entry| {
                let tag = entry.tag.take()?;
                Some((entry.tag_key(), tag))
            })
            .collect();
    }

    fn last_index(&self) -> usize {
        if self.reading {
            0
        } else {
            self.entries.len()
        }
    }

    fn accept(&mut self) -> bool {
        let Some(mut entries) = parse_draft(&self.draft, self.reading) else {
            self.error = true;
            return false;
        };
        if !entries.is_empty() {
            let end = (self.selected + 1).min(self.entries.len());
            let mut seen = std::collections::HashSet::new();
            for entry in self.entries[..self.selected]
                .iter()
                .chain(&self.entries[end..])
            {
                for url in &entry.urls {
                    seen.insert(link_key(entry.kind, url));
                }
            }
            for entry in &mut entries {
                if seen.contains(&entry.urls[0]) {
                    entry.tag = None;
                }
                entry.urls.retain(|url| seen.insert(url.clone()));
            }
            entries.retain(|entry| !entry.urls.is_empty());
            self.entries.splice(self.selected..end, entries);
            self.selected = self.last_index();
        }
        self.clear_draft();
        true
    }

    fn clear_draft(&mut self) {
        self.draft.clear();
        self.cursor = 0;
        self.editing = false;
        self.insert = false;
        self.motions = TextMotions::default();
        self.error = false;
    }

    // Changes remain a draft until the parent form saves.
    pub(super) fn key(&mut self, key: KeyCode) -> bool {
        if matches!(key, KeyCode::Tab | KeyCode::BackTab) {
            return self.accept();
        }
        if self.editing {
            match key {
                KeyCode::Esc if self.insert => {
                    self.insert = false;
                    self.cursor = previous(&self.draft, self.cursor);
                }
                KeyCode::Esc if self.motions.pending.take().is_some() => {}
                KeyCode::Esc => self.clear_draft(),
                KeyCode::Enter => {
                    self.accept();
                }
                _ => edit_text(
                    &mut self.draft,
                    &mut self.cursor,
                    &mut self.insert,
                    &mut self.motions,
                    key,
                    false,
                ),
            }
            return false;
        }
        let index = self.selected;
        match key {
            KeyCode::Esc => return true,
            KeyCode::Down | KeyCode::Char('j') => {
                self.selected = (index + 1).min(self.last_index())
            }
            KeyCode::Up | KeyCode::Char('k') => self.selected = index.saturating_sub(1),
            KeyCode::Char('J' | 'K') if index < self.entries.len() => {
                let direction = key == KeyCode::Char('J');
                let kind = self.entries[index].kind;
                let other = if direction {
                    (index + 1..self.entries.len()).find(|&i| self.entries[i].kind == kind)
                } else {
                    (0..index).rev().find(|&i| self.entries[i].kind == kind)
                };
                if let Some(other) = other {
                    self.entries.swap(index, other);
                    self.selected = other;
                }
            }
            KeyCode::Delete | KeyCode::Char('x') if index < self.entries.len() => {
                self.entries.remove(index);
            }
            KeyCode::Enter | KeyCode::Char('e') => {
                if let Some(entry) = self.entries.get(index) {
                    self.draft = entry.urls.join(" ");
                    if let Some(tag) = &entry.tag {
                        self.draft.push_str(" | ");
                        self.draft.push_str(tag);
                    }
                }
                self.cursor = self.draft.len();
                self.editing = true;
                self.insert = true;
            }
            KeyCode::Char(ch) if index == self.entries.len() => {
                self.editing = true;
                self.insert = true;
                self.draft.push(ch);
                self.cursor = self.draft.len();
            }
            _ => {}
        }
        false
    }

    pub(super) fn paste(&mut self, value: &str) {
        self.editing = true;
        self.insert = true;
        self.motions.pending = None;
        let value = value.trim().replace(['\n', '\r'], " ");
        if !value.is_empty() {
            if self.cursor == self.draft.len()
                && self
                    .draft
                    .chars()
                    .next_back()
                    .is_some_and(|ch| !ch.is_whitespace())
            {
                self.draft.push(' ');
                self.cursor += 1;
            }
            self.draft.insert_str(self.cursor, &value);
            self.cursor += value.len();
            self.error = false;
        }
    }

    pub(super) fn draw(&self, frame: &mut Frame) {
        let area = popup_panel(
            frame,
            &format!(" {} {} ", UiField::Links.icon(), UiField::Links.label()),
        );
        let [inner, divider, label, input] = Layout::vertical([
            Constraint::Min(1),
            Constraint::Length(u16::from(area.height >= 4)),
            Constraint::Length(u16::from(area.height >= 3)),
            Constraint::Length(1),
        ])
        .areas(area);
        let start = self
            .selected
            .saturating_sub(inner.height.saturating_sub(1) as usize);
        for index in (start..=self.last_index()).take(inner.height as usize) {
            let text = self.entries.get(index).map_or_else(
                || "+ Add link".into(),
                |entry| {
                    let label = if entry.kind == Kind::Document {
                        entry.urls.join(" ")
                    } else {
                        entry
                            .references()
                            .into_iter()
                            .map(|link| link.label)
                            .collect::<Vec<_>>()
                            .join(&format!(" {} ", icon("navigation", "next")))
                    };
                    let label = match &entry.tag {
                        Some(tag) => format!("[{tag}] {label}"),
                        None => label,
                    };
                    link_label(entry.icon(), &label)
                },
            );
            let selected = index == self.selected;
            frame.render_widget(
                Paragraph::new(format!("{} {text}", if selected { ">" } else { " " })).style(
                    if selected && !self.editing {
                        focus_style()
                    } else {
                        Style::default()
                    },
                ),
                Rect::new(inner.x, inner.y + (index - start) as u16, inner.width, 1),
            );
        }
        frame.render_widget(Paragraph::new(form_divider(area.width as usize)), divider);
        if self.editing {
            let mode = if self.insert { "INSERT" } else { "NORMAL" };
            let message = if self.error && self.reading {
                format!("{mode}  Enter one HTTP or HTTPS link, with an optional | tag")
            } else if self.error {
                format!("{mode}  Check links and use only one entry per tag")
            } else {
                mode.to_owned()
            };
            frame.render_widget(
                Paragraph::new(message).style(Style::default().fg(if self.error {
                    paper_color("red", Color::Red)
                } else {
                    accent()
                })),
                label,
            );
            draw_input(frame, "> ", &self.draft, self.cursor, input);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_paste_preserves_chains_and_document_targets() {
        let mut work = WorkDetails::default();
        let mut editor = ReferenceEditor::new(&work);
        editor.paste("FSW-42\n#123");
        editor.paste("#124\n#125\nwww.google.com\n#123");
        assert!(editor.editing);
        assert!(editor.entries.is_empty());
        editor.key(KeyCode::Enter);
        assert_eq!(editor.entries.len(), 3);
        editor.apply(&mut work);
        assert_eq!(work.jira, "https://flyzipline.atlassian.net/browse/FSW-42");
        assert_eq!(
            work.prs,
            "https://github.com/ZiplineTeam/FlightSystems/pull/123 > https://github.com/ZiplineTeam/FlightSystems/pull/124 > https://github.com/ZiplineTeam/FlightSystems/pull/125"
        );
        assert_eq!(work.design_docs, "https://www.google.com");
        let icons: Vec<_> = display_links(&work)
            .into_iter()
            .map(|(icon, ..)| icon)
            .collect();
        assert_eq!(icons, ["", "", " ↳", " ↳", ""]);
    }

    #[test]
    fn web_links_use_artifact_icons_without_changing_targets() {
        let work = WorkDetails {
            design_docs: "https://docs.google.com/spreadsheets/d/1/edit#gid=0 https://youtu.be/demo?t=10 https://github.com/org/repo/issues/42 https://example.com".into(),
            ..Default::default()
        };
        let links = display_links(&work);
        let icons: Vec<_> = links.iter().map(|(icon, ..)| icon.as_str()).collect();
        assert_eq!(icons, ["", "", "", ""]);
        let urls: Vec<_> = links
            .iter()
            .map(|(_, _, link, _)| link.as_ref().unwrap().url.as_str())
            .collect();
        assert_eq!(
            urls,
            work.design_docs.split_whitespace().collect::<Vec<_>>()
        );
    }

    #[test]
    fn notes_paths_round_trip_with_icons_and_file_targets() {
        let mut work = WorkDetails::default();
        let mut editor = ReferenceEditor::new(&work);
        editor.paste("projects/repo/docs/plan.md https://example.com ~/notes/projects/repo/pr-reviews/42/guide.md notes:docs/data#1.csv notes:projects/repo/docs/plan.md");
        assert!(editor.key(KeyCode::Tab));
        editor.apply(&mut work);
        assert_eq!(
            work.design_docs,
            "notes:projects/repo/docs/plan.md https://example.com notes:projects/repo/pr-reviews/42/guide.md notes:docs/data#1.csv"
        );
        let links = display_links(&work);
        assert_eq!(
            links
                .iter()
                .map(|(icon, ..)| icon.as_str())
                .collect::<Vec<_>>(),
            ["", "", "", ""]
        );
        let data = links[3].2.as_ref().unwrap();
        assert_eq!(data.label, "docs/data#1.csv");
        assert!(data.url.starts_with("file:///"));
        assert!(data.url.ends_with("/notes/docs/data%231.csv"));
        assert_eq!(title_links(&work).count(), 1);
        for invalid in [
            "../private.md",
            "notes:../private.md",
            "notes:/private.md",
            "file:///private.md",
        ] {
            assert!(parse_link(invalid).is_none());
        }
    }

    #[test]
    fn invalid_draft_does_not_change_saved_links() {
        let mut work = WorkDetails {
            prs: "#42 > #43".into(),
            ..Default::default()
        };
        let mut editor = ReferenceEditor::new(&work);
        editor.paste("#1 not-a-link");
        assert!(!editor.key(KeyCode::Tab));
        editor.key(KeyCode::Esc);
        assert_eq!(editor.draft, "#1 not-a-link");
        editor.key(KeyCode::Esc);
        assert!(editor.draft.is_empty());
        editor.apply(&mut work);
        assert_eq!(work.prs, "#42 > #43");

        let mut editor = ReferenceEditor::new(&work);
        editor.paste("#44");
        editor.key(KeyCode::Enter);
        editor.apply(&mut work);
        let links = display_links(&work);
        assert_eq!(links[0].0, "");
        assert_eq!(links[1].0, " ↳");
        assert_eq!(links[2].0, "");
    }
}
