use std::{
    collections::{BTreeMap, HashSet},
    env,
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
};

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use time::{
    format_description::well_known::Rfc3339, util::days_in_year_month, Date, Duration, Month,
    OffsetDateTime,
};
use uuid::Uuid;

use crate::state::TaskState;

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventEnvelope {
    pub schema_version: u32,
    pub event_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock: Option<u64>,
    #[serde(skip)]
    pub host: Option<String>,
    pub task_id: Uuid,
    pub at: String,
    pub source: String,
    pub event: Event,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    TaskCreated {
        description: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        project: Option<String>,
        priority: Option<String>,
        estimate: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<TaskState>,
        #[serde(default, skip_serializing)]
        blocked: bool,
        imported_uuid: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cadence: Option<Cadence>,
    },
    TaskUpdated {
        description: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        project: Option<String>,
        priority: Option<String>,
        estimate: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<TaskState>,
        #[serde(default, skip_serializing)]
        blocked: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        work: Option<crate::work::WorkDetails>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        improve_category: Option<crate::improve::ImproveCategory>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        category: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pinned: Option<bool>,
    },
    TaskAgentLinked {
        agent: Option<crate::agent::AgentSession>,
    },
    TaskCompleted,
    TaskDeleted,
    TaskRestored,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Pending,
    Completed,
    Deleted,
}

impl TaskStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            TaskStatus::Pending => "pending",
            TaskStatus::Completed => "completed",
            TaskStatus::Deleted => "deleted",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cadence {
    Daily,
    Weekly,
    Monthly,
}

impl Cadence {
    pub const ALL: [Self; 3] = [Self::Daily, Self::Weekly, Self::Monthly];

    pub fn label(self) -> &'static str {
        match self {
            Self::Daily => "Daily",
            Self::Weekly => "Weekly",
            Self::Monthly => "Monthly",
        }
    }

    fn after(self, date: Date) -> Option<Date> {
        match self {
            Self::Daily => date.next_day(),
            Self::Weekly => date.checked_add(Duration::weeks(1)),
            Self::Monthly => {
                let (year, month, day) = date.to_calendar_date();
                let year = year + i32::from(month == Month::December);
                let month = month.next();
                Date::from_calendar_date(year, month, day.min(days_in_year_month(year, month))).ok()
            }
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Task {
    pub id: Uuid,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip)]
    pub(crate) original_description: String,
    pub project: Option<String>,
    pub priority: Option<String>,
    pub estimate: Option<String>,
    pub state: TaskState,
    pub status: TaskStatus,
    pub pinned: bool,
    pub created_at: Option<String>,
    pub modified_at: Option<String>,
    pub completed_at: Option<String>,
    pub deleted_at: Option<String>,
    pub imported_uuid: Option<String>,
    pub event_count: usize,
    pub agent: Option<crate::agent::AgentSession>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_host: Option<String>,
    pub work: crate::work::WorkDetails,
    pub improve_category: crate::improve::ImproveCategory,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub categories: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cadence: Option<Cadence>,
    #[serde(skip)]
    pub waiting_until: Option<Date>,
}

impl Task {
    pub(crate) fn remote_agent(&self) -> Option<&str> {
        self.agent_host
            .as_deref()
            .filter(|host| Some(*host) != local_host())
    }

    pub(crate) fn text(&self) -> std::borrow::Cow<'_, str> {
        match self.title.as_deref() {
            Some(title) if !self.description.is_empty() => {
                format!("{title}\n{}", self.description).into()
            }
            Some(title) => title.into(),
            None => self.description.as_str().into(),
        }
    }

    pub(crate) fn can_pin(&self) -> bool {
        self.status == TaskStatus::Pending && self.cadence.is_none()
    }

    pub(crate) fn is_pinned_pending(&self) -> bool {
        self.pinned && self.can_pin()
    }

    pub fn state_label(&self) -> &'static str {
        if self.status == TaskStatus::Completed {
            "Done"
        } else {
            self.state.label()
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TaskView {
    #[serde(flatten)]
    pub task: Task,
    pub urgency: f64,
}

fn valid_host(name: &str) -> bool {
    name != "events"
        && name.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

pub(crate) fn local_host() -> Option<&'static str> {
    static HOST: std::sync::LazyLock<Option<String>> = std::sync::LazyLock::new(|| {
        env::var("DOTFILES_HOST")
            .ok()
            .or_else(|| {
                let path = PathBuf::from(env::var_os("HOME")?).join(".config/dotfiles/host");
                Some(
                    fs::read_to_string(path)
                        .ok()?
                        .trim_end_matches('\n')
                        .to_owned(),
                )
            })
            .filter(|name| valid_host(name))
    });
    HOST.as_deref()
}

pub fn default_events_path() -> Result<PathBuf> {
    if let Some(path) = env::var_os("TD_EVENTS_PATH") {
        return Ok(PathBuf::from(path));
    }

    let home = env::var_os("HOME").ok_or_else(|| anyhow!("HOME is not set"))?;
    let dir = PathBuf::from(home).join("notes/todo");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn resolve_events_path(cli_path: Option<PathBuf>) -> Result<PathBuf> {
    cli_path.map_or_else(default_events_path, Ok)
}

pub fn now_string() -> Result<String> {
    Ok(OffsetDateTime::now_utc().format(&Rfc3339)?)
}

pub fn new_envelope(task_id: Uuid, source: &str, event: Event) -> Result<EventEnvelope> {
    envelope_at(task_id, source, now_string()?, event)
}

pub fn envelope_at(task_id: Uuid, source: &str, at: String, event: Event) -> Result<EventEnvelope> {
    Ok(EventEnvelope {
        schema_version: SCHEMA_VERSION,
        event_id: Uuid::now_v7(),
        clock: None,
        host: None,
        task_id,
        at,
        source: source.to_string(),
        event,
    })
}

// An explicit file stays standalone. The default directory combines host logs.
fn logs(path: &Path) -> Result<Vec<PathBuf>> {
    if !path.is_dir() {
        return Ok(if path.try_exists()? {
            vec![path.to_owned()]
        } else {
            vec![]
        });
    }
    let mut files = Vec::new();
    for entry in fs::read_dir(path)? {
        let file = entry?.path();
        if file.extension().is_some_and(|ext| ext == "jsonl")
            && file
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(valid_host)
        {
            files.push(file);
        }
    }
    let legacy = path.join("events.jsonl");
    if legacy.try_exists()? {
        if !files.is_empty() {
            bail!(
                "found both events.jsonl and host logs in {}; reconcile before continuing",
                path.display()
            );
        }
        files.push(legacy);
    }
    Ok(files)
}

pub fn read_events(path: &Path) -> Result<Vec<EventEnvelope>> {
    let mut events = Vec::new();
    let mut seen_events = HashSet::new();
    let directory = path.is_dir();
    for file in logs(path)? {
        let host = file
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| directory && valid_host(s));
        let reader =
            BufReader::new(File::open(&file).with_context(|| format!("open {}", file.display()))?);
        let mut previous = 0_u64;
        for (index, line) in reader.lines().enumerate() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            let mut envelope: EventEnvelope = serde_json::from_str(&line).with_context(|| {
                format!("parse JSONL line {} from {}", index + 1, file.display())
            })?;
            let issue = if envelope.schema_version != SCHEMA_VERSION {
                Some("unsupported schema version")
            } else if !seen_events.insert(envelope.event_id) {
                Some("duplicate event id")
            } else {
                None
            };
            if let Some(issue) = issue {
                bail!("{} line {}: {issue}", file.display(), index + 1);
            }
            if let Some(host) = host {
                // Legacy entries keep their original order without rewriting the log.
                let clock = envelope.clock.unwrap_or(previous.saturating_add(1));
                if clock <= previous {
                    bail!(
                        "{} line {}: non-increasing clock",
                        file.display(),
                        index + 1
                    );
                }
                previous = clock;
                envelope.clock = Some(clock);
                envelope.host = Some(host.to_owned());
            }
            events.push(envelope);
        }
    }
    if directory {
        events.sort_by(|a, b| (a.clock, &a.host).cmp(&(b.clock, &b.host)));
    }
    let mut seen_tasks = HashSet::new();
    for envelope in &events {
        if matches!(envelope.event, Event::TaskCreated { .. }) {
            if !seen_tasks.insert(envelope.task_id) {
                bail!("duplicate task creation: {}", envelope.task_id);
            }
        } else if !seen_tasks.contains(&envelope.task_id) {
            bail!("event refers to an unknown task: {}", envelope.task_id);
        }
    }
    Ok(events)
}

pub fn append_event(path: &Path, event: &EventEnvelope) -> Result<()> {
    append_events(path, std::slice::from_ref(event))
}

pub fn append_events(path: &Path, events: &[EventEnvelope]) -> Result<()> {
    if events.is_empty() {
        return Ok(());
    }
    let directory = path.is_dir();
    let shared = directory && !path.join("events.jsonl").try_exists()?;
    let target = if shared {
        let host = local_host()
            .context("set DOTFILES_HOST or ~/.config/dotfiles/host before writing tasks")?;
        path.join(format!("{host}.jsonl"))
    } else if directory {
        path.join("events.jsonl")
    } else {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
        }
        path.to_owned()
    };
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&target)
        .with_context(|| format!("open {} for append", target.display()))?;
    let mut clock = if shared {
        file.lock()?;
        let history = read_events(path)?;
        // A sync may have changed ownership since the task was opened.
        let mut pending: HashSet<_> = events.iter().map(|e| e.task_id).collect();
        for entry in history.iter().rev() {
            let Event::TaskAgentLinked { agent } = &entry.event else {
                continue;
            };
            if !pending.remove(&entry.task_id) || agent.is_none() {
                continue;
            }
            if let Some(host) = entry.host.as_deref().filter(|h| Some(*h) != local_host()) {
                bail!("Read-only task. Make changes on {host}.");
            }
        }
        history.last().and_then(|e| e.clock).unwrap_or(0)
    } else {
        0
    };
    let mut bytes = Vec::new();
    for event in events {
        let mut event = event.clone();
        if shared {
            clock = clock.checked_add(1).context("event clock overflow")?;
            event.clock = Some(clock);
        }
        serde_json::to_writer(&mut bytes, &event)?;
        bytes.push(b'\n');
    }
    file.write_all(&bytes)?;
    Ok(())
}

pub fn load_tasks(path: &Path) -> Result<BTreeMap<Uuid, Task>> {
    Ok(project_tasks(&read_events(path)?))
}

#[derive(Default)]
struct StateProjection {
    explicit: Option<TaskState>,
    blocked: bool,
    work: TaskState,
}

impl StateProjection {
    fn apply(&mut self, event: &Event) {
        match event {
            Event::TaskCreated { state, blocked, .. } => {
                self.explicit = *state;
                self.blocked = *blocked;
            }
            Event::TaskUpdated {
                state,
                blocked,
                work,
                ..
            } => {
                if let Some(state) = state {
                    self.explicit = Some(*state);
                }
                if let Some(blocked) = blocked {
                    self.blocked = *blocked;
                }
                if let Some(work) = work {
                    self.work = work.legacy_state.unwrap_or_default();
                }
            }
            _ => {}
        }
    }

    fn value(&self) -> TaskState {
        // Explicit state overrides legacy flags, even after unrelated old-style updates.
        self.explicit.unwrap_or(if self.blocked {
            TaskState::Waiting
        } else {
            self.work
        })
    }
}

pub fn project_tasks(events: &[EventEnvelope]) -> BTreeMap<Uuid, Task> {
    project_tasks_on(events, OffsetDateTime::now_utc().date())
}

fn project_tasks_on(events: &[EventEnvelope], today: Date) -> BTreeMap<Uuid, Task> {
    let mut tasks = BTreeMap::new();
    let mut states: BTreeMap<Uuid, StateProjection> = BTreeMap::new();
    for envelope in events {
        let state = states.entry(envelope.task_id).or_default();
        state.apply(&envelope.event);
        apply_event(&mut tasks, envelope);
        if let Some(task) = tasks.get_mut(&envelope.task_id) {
            if task.cadence.is_some()
                && matches!(
                    envelope.event,
                    Event::TaskCreated { .. } | Event::TaskCompleted
                )
            {
                state.explicit = Some(TaskState::Next);
            }
            task.state = state.value();
        }
    }
    for task in tasks
        .values_mut()
        .filter(|task| task.status == TaskStatus::Pending)
    {
        task.waiting_until = task
            .cadence
            .zip(task.completed_at.as_deref())
            .and_then(|(cadence, at)| {
                OffsetDateTime::parse(at, &Rfc3339)
                    .ok()
                    .and_then(|at| cadence.after(at.to_offset(time::UtcOffset::UTC).date()))
            })
            .filter(|&date| date > today);
        if task.waiting_until.is_some() {
            task.state = TaskState::Waiting;
        }
    }
    tasks
}

pub fn sorted_task_views(tasks: impl IntoIterator<Item = Task>) -> Vec<TaskView> {
    let now = OffsetDateTime::now_utc();
    let mut views: Vec<_> = tasks
        .into_iter()
        .map(|task| TaskView {
            urgency: crate::urgency::score(&task, now),
            task,
        })
        .collect();

    views.sort_by_cached_key(|view| {
        let task = &view.task;
        let rank = if task.status == TaskStatus::Completed {
            0
        } else {
            task.state.sort_order()
        };
        let added = task
            .created_at
            .as_deref()
            .and_then(|at| OffsetDateTime::parse(at, &Rfc3339).ok());
        (rank, added, task.id)
    });
    views
}

pub fn lookup_task_id(tasks: &BTreeMap<Uuid, Task>, query: &str) -> Result<Uuid> {
    if let Ok(id) = Uuid::parse_str(query) {
        if tasks.contains_key(&id) {
            return Ok(id);
        }
    }

    let normalized = query.to_ascii_lowercase().replace('-', "");
    if normalized.is_empty() {
        bail!("task id cannot be empty");
    }

    let matches: Vec<_> = tasks
        .values()
        .filter(|task| {
            let id = task.id.to_string();
            let compact = id.replace('-', "");
            compact.starts_with(&normalized)
                || task
                    .imported_uuid
                    .as_deref()
                    .map(|imported| {
                        imported
                            .to_ascii_lowercase()
                            .replace('-', "")
                            .starts_with(&normalized)
                    })
                    .unwrap_or(false)
        })
        .map(|task| task.id)
        .collect();

    match matches.as_slice() {
        [id] => Ok(*id),
        [] => bail!("no task matches id prefix {query}"),
        _ => bail!("ambiguous task id prefix {query}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recurrence_uses_the_last_completion_and_returns_the_same_task_to_next() {
        fn date(month: Month, day: u8) -> Date {
            Date::from_calendar_date(2026, month, day).unwrap()
        }

        for (cadence, due, next_due) in [
            (
                Cadence::Daily,
                date(Month::February, 1),
                date(Month::March, 5),
            ),
            (
                Cadence::Weekly,
                date(Month::February, 7),
                date(Month::March, 11),
            ),
            (
                Cadence::Monthly,
                date(Month::February, 28),
                date(Month::April, 4),
            ),
        ] {
            let id = Uuid::now_v7();
            let event = |at: &str, event| envelope_at(id, "test", at.into(), event).unwrap();
            let mut events = vec![event(
                "2026-01-30T12:00:00Z",
                Event::TaskCreated {
                    description: "Recurring task".into(),
                    title: None,
                    project: Some("recurring".into()),
                    priority: None,
                    estimate: None,
                    state: None,
                    blocked: false,
                    imported_uuid: None,
                    cadence: Some(cadence),
                },
            )];
            assert_eq!(
                project_tasks_on(&events, date(Month::January, 31))[&id].state,
                TaskState::Next
            );
            events.push(event("2026-01-31T12:00:00Z", Event::TaskCompleted));
            let waiting = project_tasks_on(&events, due.previous_day().unwrap());
            assert_eq!(waiting[&id].status, TaskStatus::Pending);
            assert_eq!(waiting[&id].state, TaskState::Waiting);
            assert_eq!(waiting[&id].waiting_until, Some(due));
            let ready = project_tasks_on(&events, due);
            assert_eq!(ready[&id].state, TaskState::Next);
            assert_eq!(ready[&id].waiting_until, None);

            events.push(event("2026-03-04T12:00:00Z", Event::TaskCompleted));
            let waiting = project_tasks_on(&events, date(Month::March, 4));
            assert_eq!(waiting[&id].waiting_until, Some(next_due));
            assert_eq!(waiting.len(), 1);
        }
    }
}

fn apply_event(tasks: &mut BTreeMap<Uuid, Task>, envelope: &EventEnvelope) {
    match &envelope.event {
        Event::TaskCreated {
            description,
            title,
            project,
            priority,
            estimate,
            imported_uuid,
            cadence,
            ..
        } => {
            tasks.insert(
                envelope.task_id,
                Task {
                    id: envelope.task_id,
                    description: description.clone(),
                    title: title.clone(),
                    original_description: description.clone(),
                    project: project.clone(),
                    priority: priority.clone(),
                    estimate: estimate.clone(),
                    state: TaskState::None,
                    status: TaskStatus::Pending,
                    pinned: false,
                    created_at: Some(envelope.at.clone()),
                    modified_at: Some(envelope.at.clone()),
                    completed_at: None,
                    deleted_at: None,
                    imported_uuid: imported_uuid.clone(),
                    event_count: 1,
                    agent: None,
                    agent_host: None,
                    work: crate::work::WorkDetails::default(),
                    improve_category: crate::improve::ImproveCategory::default(),
                    categories: BTreeMap::new(),
                    cadence: *cadence,
                    waiting_until: None,
                },
            );
        }
        Event::TaskUpdated {
            description,
            title,
            project,
            priority,
            estimate,
            work,
            improve_category,
            category,
            pinned,
            ..
        } => {
            if let Some(task) = tasks.get_mut(&envelope.task_id) {
                if let Some(description) = description {
                    task.description.clone_from(description);
                }
                for (field, update) in [
                    (&mut task.title, title),
                    (&mut task.project, project),
                    (&mut task.priority, priority),
                    (&mut task.estimate, estimate),
                ] {
                    if let Some(value) = update {
                        *field = (!value.is_empty()).then(|| value.clone());
                    }
                }
                if let Some(category) = improve_category {
                    task.improve_category = *category;
                }
                if let Some(category) = category {
                    if let Some(project) = &task.project {
                        task.categories.insert(project.clone(), category.clone());
                    }
                }
                if let Some(pinned) = pinned {
                    task.pinned = *pinned;
                }
                if let Some(work) = work {
                    task.work.clone_from(work);
                    task.work.legacy_state = None;
                }
                task.modified_at = Some(envelope.at.clone());
                task.event_count += 1;
            }
        }
        Event::TaskAgentLinked { agent } => {
            if let Some(task) = tasks.get_mut(&envelope.task_id) {
                task.agent.clone_from(agent);
                task.agent_host = agent.as_ref().and(envelope.host.clone());
                task.modified_at = Some(envelope.at.clone());
                task.event_count += 1;
            }
        }
        Event::TaskCompleted => {
            if let Some(task) = tasks.get_mut(&envelope.task_id) {
                if task.cadence.is_none() {
                    task.status = TaskStatus::Completed;
                }
                task.pinned = false;
                task.completed_at = Some(envelope.at.clone());
                task.modified_at = Some(envelope.at.clone());
                task.event_count += 1;
            }
        }
        Event::TaskDeleted => {
            if let Some(task) = tasks.get_mut(&envelope.task_id) {
                task.status = TaskStatus::Deleted;
                task.deleted_at = Some(envelope.at.clone());
                task.modified_at = Some(envelope.at.clone());
                task.event_count += 1;
            }
        }
        Event::TaskRestored => {
            if let Some(task) = tasks.get_mut(&envelope.task_id) {
                task.status = TaskStatus::Pending;
                task.completed_at = None;
                task.deleted_at = None;
                task.modified_at = Some(envelope.at.clone());
                task.event_count += 1;
            }
        }
    }
}
