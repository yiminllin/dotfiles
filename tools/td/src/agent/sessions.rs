use super::{tmux, AgentSession, RunningSession};
use crate::data::{local_host, Task, TaskStatus};
use anyhow::{bail, Context, Result};
use rustix::process::{test_kill_process, Pid};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    io::Write,
    process::{Command, Stdio},
};

const IDENTITY: &str = "#{pane_id}\t#{@pi_session_id}\t#{@pi_session_owner}\t#{@pi_session_cwd}\t#{@td_agent_session}\t#{window_id}";

fn alive(pid: &str) -> bool {
    let Some(pid) = pid
        .parse::<i32>()
        .ok()
        .filter(|p| *p > 0)
        .and_then(Pid::from_raw)
    else {
        return false;
    };
    matches!(
        test_kill_process(pid),
        Ok(()) | Err(rustix::io::Errno::PERM)
    )
}

fn running(row: &str) -> Option<RunningSession> {
    let [pane, id, owner, cwd, window_owner, window] =
        row.split('\t').collect::<Vec<_>>().try_into().ok()?;
    if id.is_empty() || !alive(owner) {
        return None;
    }
    Some(RunningSession {
        pane: pane.into(),
        session_id: id.into(),
        worktree: cwd.into(),
        window_owner: window_owner.into(),
        window: window.into(),
    })
}

pub fn live_sessions() -> Result<Vec<RunningSession>> {
    Ok(tmux(&["list-panes", "-a", "-F", IDENTITY])?
        .lines()
        .filter_map(running)
        .filter(|s| !s.worktree.as_os_str().is_empty())
        .collect())
}

// Separate free-form fields from the identity and each other, including empty values.
fn published<T>(
    fields: &str,
    mut map: impl FnMut(RunningSession, &str) -> Option<T>,
) -> Result<Vec<T>> {
    let format = format!("{IDENTITY}\x1f#{{pane_start_command}}\x1f{fields}");
    let panes = tmux(&["list-panes", "-a", "-F", &format])?;
    Ok(panes
        .lines()
        .filter_map(published_row)
        .filter_map(|(session, fields)| map(session, fields))
        .collect())
}

fn published_row(row: &str) -> Option<(RunningSession, &str)> {
    let (identity, rest) = row.split_once('\x1f')?;
    let (command, fields) = rest.split_once('\x1f')?;
    if command
        .split_whitespace()
        .any(|arg| arg.ends_with("--review-worker"))
    {
        return None;
    }
    Some((running(identity)?, fields))
}

pub(crate) fn toggle_dim(pane: &str, id: &str) -> Result<()> {
    let row = tmux(&[
        "display-message",
        "-p",
        "-t",
        pane,
        &format!("{IDENTITY}\x1f#{{@pi_agent_dimmed}}"),
    ])?;
    if let Some(value) = dim_change(&row, pane, id) {
        tmux(&["set-option", "-pt", pane, "@pi_agent_dimmed", value])?;
    }
    Ok(())
}

fn dim_change(row: &str, pane: &str, id: &str) -> Option<&'static str> {
    let (identity, dim) = row.split_once('\x1f')?;
    let s = running(identity)?;
    (s.session_id == id && s.pane == pane).then_some(if dim == "1" { "0" } else { "1" })
}

fn clean(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn select(tasks: &[Task]) -> Result<Option<AgentSession>> {
    let by_session: HashMap<&str, &Task> = tasks
        .iter()
        .filter_map(|task| {
            task.agent
                .as_ref()
                .map(|agent| (agent.session_id.as_str(), task))
        })
        .collect();
    let rows = published("#{pane_title}", |s, title| {
        if s.worktree.as_os_str().is_empty() {
            return None;
        }
        let workspace = s
            .worktree
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| clean(title));
        let description = by_session
            .get(s.session_id.as_str())
            .map(|task| {
                task.title.as_deref().unwrap_or_else(|| {
                    task.description
                        .lines()
                        .find(|line| !line.trim().is_empty())
                        .unwrap_or_default()
                })
            })
            .unwrap_or_default();
        Some((
            workspace,
            clean(description),
            AgentSession {
                session_id: s.session_id,
                worktree: s.worktree,
            },
        ))
    })?;
    let width = rows
        .iter()
        .map(|(workspace, _, _)| workspace.chars().count())
        .max()
        .unwrap_or(12)
        .max(12);
    let choices: Vec<(String, AgentSession)> = rows
        .into_iter()
        .map(|(workspace, description, agent)| {
            (format!("{workspace:<width$}  {description}"), agent)
        })
        .collect();
    let mut child = Command::new("fzf")
        .args(["--no-multi", "--prompt=Link Pi session > "])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .context("could not start fzf")?;
    let mut input = child.stdin.take().unwrap();
    for (label, _) in &choices {
        if writeln!(input, "{label}").is_err() {
            break;
        }
    }
    drop(input);
    let output = child.wait_with_output()?;
    match output.status.code() {
        Some(1 | 130) => return Ok(None),
        Some(0) => (),
        _ => bail!("Pi session selection failed"),
    }
    let selected = String::from_utf8(output.stdout)?;
    Ok(choices
        .into_iter()
        .find(|(label, _)| label.trim_end() == selected.trim())
        .map(|(_, agent)| agent))
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) enum ProgressState {
    Done,
    Current,
    Pending,
    Blocked,
}

#[derive(PartialEq, Serialize, Deserialize)]
pub(crate) struct ProgressLine {
    pub text: String,
    pub state: Option<ProgressState>,
    pub nested: bool,
}

impl From<&str> for ProgressLine {
    fn from(text: &str) -> Self {
        Self {
            text: text.into(),
            state: None,
            nested: false,
        }
    }
}

#[derive(PartialEq)]
pub(crate) struct Snapshot {
    pub id: String,
    pub pane: String,
    pub state: &'static str,
    pub dimmed: bool,
    pub pin: Vec<ProgressLine>,
}

pub(crate) fn snapshots() -> Result<Vec<Snapshot>> {
    read_snapshots(true)
}

fn read_snapshots(local: bool) -> Result<Vec<Snapshot>> {
    let fields = concat!(
        "#{@pi_agent_status}\x1f#{@pi_agent_status_owner}\x1f#{pane_pipe}\x1f",
        "#{@pi_agent_input_wait}\x1f#{@pi_agent_run_state}\x1f",
        "#{@pi_agent_dimmed}\x1f#{@pi_agent_progress}"
    );
    published(fields, |s, fields| {
        let [report, owner, pipe, waiting, run, dim, progress] =
            fields.split('\x1f').collect::<Vec<_>>().try_into().ok()?;
        // Only the local Board may infer status from pane contents.
        let pane = local.then_some(s.pane.as_str());
        Some(Snapshot {
            state: state(pane, report, owner, pipe, waiting, run),
            dimmed: dim == "1",
            id: s.session_id,
            pane: s.pane,
            pin: match pin(progress) {
                Some(lines) => lines,
                None if local => vec!["Progress unavailable".into(), "Run /reload in Pi".into()],
                None => Vec::new(),
            },
        })
    })
}

// Only publish structured progress for unambiguous links owned by this host.
pub(crate) fn export(tasks: impl Iterator<Item = Task>) -> Result<String> {
    let host = local_host().context("missing host")?;
    let links = tasks
        .filter(|t| t.status == TaskStatus::Pending && t.agent_host.as_deref() == Some(host))
        .filter_map(|t| t.agent);
    let mut sessions = read_snapshots(false)?;
    // Progress can describe company work, so work machines share only the state.
    if host.starts_with("work-") {
        sessions.iter_mut().for_each(|session| session.pin.clear());
    }
    let mut updates = BTreeMap::new();
    for link in links {
        let mut matches = sessions.iter().filter(|s| s.id == link.session_id);
        if let (Some(s), None) = (matches.next(), matches.next()) {
            updates.insert(
                s.id.as_str(),
                serde_json::json!({"state": s.state, "pin": s.pin}),
            );
        }
    }
    Ok(serde_json::to_string(&updates)?)
}

#[derive(PartialEq, Deserialize)]
pub(crate) struct Remote {
    pub state: String,
    pub pin: Vec<ProgressLine>,
}

impl Remote {
    pub(crate) fn parse(value: Value) -> Option<Self> {
        let remote: Self = serde_json::from_value(value).ok()?;
        // Status uses local badges, but progress contains free text.
        let safe = |line: &ProgressLine| !line.text.chars().any(char::is_control);
        remote.pin.iter().all(safe).then_some(remote)
    }
}

fn state(
    pane: Option<&str>,
    report: &str,
    owner: &str,
    pipe: &str,
    waiting: &str,
    run: &str,
) -> &'static str {
    if alive(waiting) {
        return "BLOCKED";
    }
    if pipe == "1" && !owner.is_empty() {
        if let Some((_, status)) = report.rsplit_once(':').filter(|(token, _)| *token == owner) {
            match status {
                "working" => return "RUN",
                "blocked" => return "BLOCKED",
                "idle" | "done" => return "WAIT",
                "error" => return "ERR",
                _ => (),
            }
        }
    }
    match run {
        "RUN" => return "RUN",
        "WAIT" => return "WAIT",
        _ => (),
    }
    let Some(pane) = pane else { return "UNKNOWN" };
    let Ok(content) = tmux(&["capture-pane", "-p", "-t", pane]) else {
        return "UNKNOWN";
    };
    let mut result = "UNKNOWN";
    for line in content.lines().rev().take(7).map(str::trim_start) {
        if let Some(rest) = line.strip_prefix("──") {
            let mut words = rest.split_whitespace();
            if words.next().is_some_and(|w| !w.contains('─'))
                && matches!(
                    words.next().and_then(|w| w.split(['.', '(']).next()),
                    Some("Working" | "Retrying" | "Compacting" | "Auto-compacting" | "Summarizing")
                )
            {
                return "RUN";
            }
        }
        if ["Error:", "Retry failed after", "No models available"]
            .iter()
            .any(|prefix| line.starts_with(prefix))
        {
            result = "ERR";
        }
        if result == "UNKNOWN" && line.contains("──") {
            result = "WAIT";
        }
    }
    result
}

fn progress_state(item: &Value) -> Option<ProgressState> {
    match item["status"].as_str()? {
        "done" => Some(ProgressState::Done),
        "current" => Some(ProgressState::Current),
        "pending" => Some(ProgressState::Pending),
        _ => None,
    }
}

fn pin(raw: &str) -> Option<Vec<ProgressLine>> {
    let snapshot: Value = serde_json::from_str(raw).ok()?;
    if !alive(&snapshot.get("pid")?.to_string()) {
        return None;
    }
    let plan = snapshot.get("plan")?;
    if plan.is_null() {
        return Some(vec!["No pinned progress".into()]);
    }
    let mut lines = vec![ProgressLine::from(clean(plan["goal"].as_str()?).as_str())];
    for item in plan["milestones"].as_array()? {
        let label = clean(item["label"].as_str()?);
        let label = match label.split_once(' ') {
            Some((head, rest))
                if matches!(
                    head.trim_end_matches('\u{fe0f}'),
                    "🔍" | "📦" | "👀" | "🚀" | "📝"
                ) =>
            {
                rest
            }
            _ => &label,
        };
        let state = progress_state(item)?;
        lines.push(ProgressLine {
            text: label.into(),
            state: Some(state),
            nested: false,
        });
        if state != ProgressState::Done {
            for task in item["tasks"].as_array().into_iter().flatten() {
                lines.push(ProgressLine {
                    text: clean(task["label"].as_str()?),
                    state: Some(progress_state(task)?),
                    nested: true,
                });
            }
        }
    }
    if let Some(blocker) = plan["blocker"].as_str().filter(|s| !s.is_empty()) {
        lines.push(ProgressLine {
            text: format!("Blocked: {}", clean(blocker)),
            state: Some(ProgressState::Blocked),
            nested: false,
        });
    }
    Some(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exclude_workers_and_incomplete_rows() {
        let row = format!("%7\tabc\t{}\t/work\t\t@2", std::process::id());
        assert!(published_row(&row).is_none());
        assert!(
            published_row(&format!("{row}\x1fpi --review-worker --session child\x1f")).is_none()
        );
        assert!(published_row(&format!("{row}\x1fpi\x1f")).is_some());
    }

    #[test]
    fn dim_only_the_original_live_session() {
        let row = format!("%7\tabc\t{}\t/work\t\t@2\x1f", std::process::id());
        assert_eq!(dim_change(&row, "%7", "other"), None);
        assert_eq!(dim_change(&row, "%7", "abc"), Some("1"));
        assert_eq!(dim_change(&(row + "1"), "%7", "abc"), Some("0"));
        assert!(running("%7\tabc\t0\t/work\t\t@2").is_none());
    }

    #[test]
    fn active_prompt_then_owned_pipe_then_extension() {
        let pid = std::process::id().to_string();
        assert_eq!(state(None, "a:working", "a", "1", &pid, "RUN"), "BLOCKED");
        assert_eq!(state(None, "a:error", "a", "1", "", "WAIT"), "ERR");
        assert_eq!(state(None, "a:error", "b", "1", "", "WAIT"), "WAIT");
        assert_eq!(state(None, "a:blocked", "a", "0", "", "RUN"), "RUN");
    }
}
