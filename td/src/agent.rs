use std::{
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::data::{append_event, load_tasks, new_envelope, Event, Task, TaskStatus};

mod review_worktree;
pub(crate) use review_worktree::Cleanup;

fn has_session(task: &Task, session: &str) -> bool {
    task.status != TaskStatus::Deleted
        && task
            .agent
            .as_ref()
            .is_some_and(|agent| agent.session_id == session)
}

pub(crate) fn linked_task<'a>(
    session: &str,
    tasks: impl IntoIterator<Item = &'a Task>,
) -> Result<Option<&'a Task>> {
    let mut matches = tasks.into_iter().filter(|task| has_session(task, session));
    let task = matches.next();
    if let (Some(first), Some(second)) = (task, matches.next()) {
        bail!(
            "Pi session is linked to more than one task ({}, {}); unlink the extra task first",
            first.id,
            second.id
        );
    }
    Ok(task)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSession {
    pub session_id: String,
    pub worktree: PathBuf,
    #[serde(default)]
    pub name: String,
}

impl AgentSession {
    pub fn new(worktree: PathBuf, session_id: Option<String>, name: String) -> Result<Self> {
        let name = name.trim().replace(['\n', '\r', '\t'], " ");
        if name.is_empty() || name.chars().any(char::is_control) {
            bail!("agent name must be nonempty and contain no control characters");
        }
        let worktree = if let Ok(suffix) = worktree.strip_prefix("~") {
            PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?).join(suffix)
        } else {
            worktree
        };
        let worktree = worktree.canonicalize().context("worktree does not exist")?;
        if !worktree.is_dir() {
            bail!("worktree must be an existing directory");
        }
        let session_id = session_id.unwrap_or_else(|| Uuid::now_v7().to_string());
        if session_id.is_empty()
            || !session_id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        {
            bail!("session ID must contain only letters, numbers, '.', '_' or '-'");
        }
        Ok(Self {
            session_id,
            worktree,
            name,
        })
    }
}

pub fn save_link(path: &Path, id: Uuid, agent: Option<AgentSession>) -> Result<()> {
    if let Some(agent) = &agent {
        let tasks = load_tasks(path)?;
        if let Some(other) = tasks
            .values()
            .find(|task| task.id != id && has_session(task, &agent.session_id))
        {
            bail!(
                "Pi session is already linked to task {}; unlink it first",
                other.id
            );
        }
    }
    append_event(
        path,
        &new_envelope(id, "agent", Event::TaskAgentLinked { agent })?,
    )
}

pub(crate) fn save_settings(path: &Path, task: &Task, agent: AgentSession) -> Result<()> {
    let renaming = task
        .agent
        .as_ref()
        .is_some_and(|old| old.session_id == agent.session_id && old.name != agent.name);
    if renaming && std::env::var_os("TMUX").is_some() {
        if let Some(session) = find_live_session(&live_sessions()?, &agent.session_id)? {
            save_link(path, task.id, Some(agent.clone()))?;
            return set_agent_name(&session.pane, &agent.name)
                .context("Name saved, but tmux name update failed");
        }
    }
    save_link(path, task.id, Some(agent))
}

pub fn link_running(path: &Path, id: Uuid, selected: AgentSession) -> Result<()> {
    let agent = AgentSession::new(selected.worktree, Some(selected.session_id), selected.name)?;
    if !live_sessions()?
        .iter()
        .any(|session| session.matches(&agent))
    {
        bail!("Pi session is no longer running; select it again");
    }
    save_link(path, id, Some(agent))
}

fn tmux(args: &[&str]) -> Result<String> {
    let output = Command::new("tmux")
        .args(args)
        .output()
        .context("could not run tmux")?;
    if !output.status.success() {
        bail!("tmux: {}", String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

fn set_agent_name(pane: &str, name: &str) -> Result<()> {
    // tmux treats a trailing semicolon in an argument as a command separator.
    let escaped = name.strip_suffix(';').map(|prefix| format!("{prefix}\\;"));
    let name = escaped.as_deref().unwrap_or(name);
    tmux(&["set-option", "-pt", pane, "@pi_agent_name", name]).map(|_| ())
}

pub fn default_name(task: &Task) -> String {
    use crate::work::{jira_key, pr_number, WorkCategory};

    let split_reference = |ch: char| ch.is_whitespace() || matches!(ch, ';' | ',' | '>');
    if task.work.category == WorkCategory::Review {
        if let Some(number) = task.work.prs.split(split_reference).find_map(pr_number) {
            return format!("review-{number}");
        }
    }
    for reference in task.work.jira.split(split_reference) {
        if let Some(key) = jira_key(reference) {
            return key.to_ascii_lowercase().replace('_', "-");
        }
        if !reference.is_empty() && reference.bytes().all(|byte| byte.is_ascii_digit()) {
            return format!("fsw-{reference}");
        }
    }

    const MAX_LENGTH: usize = 32;
    let title = task
        .title
        .as_deref()
        .unwrap_or(&task.description)
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default();
    let mut name = String::new();
    let mut length = 0;
    for word in title
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
    {
        let word = word.to_lowercase();
        let word_length = word.chars().count();
        if name.is_empty() {
            name.extend(word.chars().take(MAX_LENGTH));
            length = word_length.min(MAX_LENGTH);
        } else if length + 1 + word_length <= MAX_LENGTH {
            name.push('-');
            name.push_str(&word);
            length += 1 + word_length;
        } else {
            break;
        }
    }
    if name.is_empty() {
        "agent".into()
    } else {
        name
    }
}

pub(crate) fn review_pr(task: &Task) -> Option<&str> {
    let reference = task.work.prs.trim();
    if task.work.category != crate::work::WorkCategory::Review
        || reference.is_empty()
        || reference
            .chars()
            .any(|ch| ch.is_whitespace() || matches!(ch, ';' | '>'))
    {
        return None;
    }
    let number = reference
        .split("/pull/")
        .nth(1)
        .unwrap_or(reference)
        .trim_end_matches('/');
    number.parse::<u64>().ok().map(|_| reference)
}

fn review_repo(pr: &str) -> Option<&str> {
    pr.split_once("/pull/")
        .and_then(|(repo, _)| github_repo(repo))
}

fn matches_review_repo(path: &Path, expected: &str) -> bool {
    Command::new("git")
        .args(["remote", "get-url", "origin"])
        .current_dir(path)
        .output()
        .is_ok_and(|output| {
            output.status.success()
                && github_repo(String::from_utf8_lossy(&output.stdout).trim())
                    .is_some_and(|repo| repo.eq_ignore_ascii_case(expected))
        })
}

fn review_checkout(pr: &str) -> Result<PathBuf> {
    if let Some(expected) = review_repo(pr) {
        let panes = tmux(&["list-panes", "-a", "-F", "#{pane_current_path}"])?;
        let paths = std::env::current_dir()
            .ok()
            .into_iter()
            .chain(panes.lines().map(PathBuf::from));
        if let Some(path) = paths
            .into_iter()
            .find(|path| matches_review_repo(path, expected))
        {
            return Ok(path);
        }
    }
    bail!("No matching repo in tmux. Choose a checkout of the PR repo.")
}

pub(crate) fn open_quick_review(
    path: &Path,
    task: &Task,
    pr: &str,
    preparing: impl FnOnce() -> Result<()>,
) -> Result<()> {
    if std::env::var_os("TMUX").is_none() {
        bail!("Quick review needs tmux; run td inside a tmux session");
    }
    let root = match &task.agent {
        Some(agent)
            if agent.worktree.is_dir()
                && review_repo(pr)
                    .is_none_or(|repo| matches_review_repo(&agent.worktree, repo)) =>
        {
            agent.worktree.clone()
        }
        _ => review_checkout(pr)?,
    };
    preparing()?;
    let (worktree, plan) = prepare_pr(&root, pr, task.id)?;
    let agent = AgentSession::new(worktree, None, format!("quick-{}", default_name(task)))?;
    let mut target = vec!["display-message", "-p"];
    let source_pane = std::env::var("TD_SOURCE_PANE").ok();
    if let Some(pane) = &source_pane {
        target.extend(["-t", pane]);
    }
    target.push("#{session_id}");
    let session = tmux(&target)?;
    let output = Command::new("tmux")
        .args([
            "new-window",
            "-d",
            "-t",
            &format!("{session}:"),
            "-P",
            "-F",
            "#{pane_id}",
            "-n",
            "quick-review",
            "-c",
        ])
        .arg(&agent.worktree)
        .args([
            "env",
            &format!("TD_PI_SESSION_ID={}", agent.session_id),
            &format!("TD_PI_AGENT_NAME={}", agent.name),
            "fish",
            "-c",
            "review --quick --prepared-pr \"$argv[1]\"; or read -P 'Press Enter to close: '",
            "--",
            &plan,
        ])
        .output()
        .context("could not open quick review window")?;
    if !output.status.success() {
        bail!(
            "could not open quick review window: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let pane = String::from_utf8(output.stdout)?;
    let pane = pane.trim();
    tag_agent_window(pane, &agent.session_id, Some(task.id))?;
    save_link(path, task.id, Some(agent))?;
    tmux(&["select-window", "-t", pane])?;
    Ok(())
}

fn github_repo(url: &str) -> Option<&str> {
    let repo = [
        "https://github.com/",
        "git@github.com:",
        "ssh://git@github.com/",
    ]
    .iter()
    .find_map(|prefix| url.strip_prefix(prefix))?
    .trim_end_matches('/');
    Some(repo.strip_suffix(".git").unwrap_or(repo))
}

fn prepare_pr(worktree: &Path, pr: &str, task: Uuid) -> Result<(PathBuf, String)> {
    let output = Command::new("fish")
        .args([
            "-c",
            "review --prepare-pr \"$argv[1]\" --td-task \"$argv[2]\"",
            "--",
            pr,
            &task.to_string(),
        ])
        .current_dir(worktree)
        .output()
        .context("could not prepare PR review worktree")?;
    if !output.status.success() {
        bail!(
            "could not prepare PR review worktree: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    #[derive(Deserialize)]
    struct Prepared {
        worktree: PathBuf,
    }
    let plan = String::from_utf8(output.stdout)?;
    let prepared: Prepared = serde_json::from_str(&plan).context("invalid PR review plan")?;
    let path = prepared
        .worktree
        .canonicalize()
        .context("prepared review worktree is missing")?;
    Ok((path, plan.trim_end().to_owned()))
}

fn workspace(path: &Path) -> Result<String> {
    let script = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?)
        .join(".tmux/tmux-sessionizer");
    let output = Command::new(script)
        .arg("--ensure")
        .arg(path)
        .output()
        .context("could not prepare tmux workspace")?;
    if !output.status.success() {
        bail!(
            "could not prepare tmux workspace: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

fn window_name(task: &Task, workspace: &str) -> Result<String> {
    let role = if task.work.category == crate::work::WorkCategory::Review {
        "review"
    } else {
        "agent"
    };
    let windows = tmux(&["list-windows", "-t", workspace, "-F", "#{window_name}"])?;
    let mut index = 1;
    loop {
        let name = format!("󰚩 {role}-{index}");
        if !windows.lines().any(|existing| existing == name) {
            return Ok(name);
        }
        index += 1;
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct RunningSession {
    pub session_id: String,
    pub worktree: PathBuf,
    pub pane: String,
    pub(crate) window: String,
    pub(crate) window_owner: String,
}

impl RunningSession {
    pub fn matches(&self, agent: &AgentSession) -> bool {
        self.session_id == agent.session_id && self.worktree == agent.worktree
    }
}

pub fn find_live_session<'a>(
    sessions: &'a [RunningSession],
    session_id: &str,
) -> Result<Option<&'a RunningSession>> {
    let mut matches = sessions
        .iter()
        .filter(|session| session.session_id == session_id);
    let session = matches.next();
    if matches.next().is_some() {
        bail!("Multiple live Pi panes use session ID {session_id}. Close the extra panes, then retry.");
    }
    Ok(session)
}

pub fn live_sessions() -> Result<Vec<RunningSession>> {
    let panes = tmux(&[
        "list-panes",
        "-a",
        "-F",
        "#{pane_id}\t#{@pi_session_id}\t#{@pi_session_owner}\t#{@pi_session_cwd}\t#{@td_agent_session}\t#{window_id}",
    ])?;
    let candidates: Vec<_> = panes
        .lines()
        .filter_map(|line| {
            let fields: Vec<_> = line.split('\t').collect();
            if fields.len() != 6 || fields[1].is_empty() || fields[3].is_empty() {
                return None;
            }
            let pid = fields[2].parse::<u32>().ok()?;
            Some((
                pid,
                RunningSession {
                    pane: fields[0].to_owned(),
                    session_id: fields[1].to_owned(),
                    worktree: PathBuf::from(fields[3]),
                    window_owner: fields[4].to_owned(),
                    window: fields[5].to_owned(),
                },
            ))
        })
        .collect();
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    let pids = candidates
        .iter()
        .map(|(pid, _)| pid.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let output = Command::new("ps")
        .args(["-p", &pids, "-o", "pid="])
        .output()
        .context("could not check Pi processes")?;
    let alive: std::collections::HashSet<u32> = String::from_utf8(output.stdout)?
        .split_whitespace()
        .filter_map(|pid| pid.parse().ok())
        .collect();
    Ok(candidates
        .into_iter()
        .filter(|(pid, _)| alive.contains(pid))
        .map(|(_, session)| session)
        .collect())
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CloseTarget {
    Window(String),
    Review { editor: String, pi: String },
    Pane(String),
}

impl CloseTarget {
    pub fn label(&self) -> String {
        match self {
            Self::Window(id) => format!("tmux window {id} and all its panes"),
            Self::Review { editor, pi } => format!("review window {editor} and Pi window {pi}"),
            Self::Pane(id) => format!("Pi pane {id} (keep its existing window)"),
        }
    }
}

fn window_has_other_session(sessions: &[RunningSession], window: &str, session_id: &str) -> bool {
    sessions
        .iter()
        .any(|session| session.window == window && session.session_id != session_id)
}

pub fn close_target(task: &Task) -> Result<Option<CloseTarget>> {
    let Some(agent) = &task.agent else {
        return Ok(None);
    };
    if std::env::var_os("TMUX").is_none() {
        return Ok(None);
    }
    let sessions = live_sessions()?;
    let Some(session) = sessions.iter().find(|session| session.matches(agent)) else {
        if sessions
            .iter()
            .any(|session| session.session_id == agent.session_id)
        {
            return Ok(None);
        }
        // A review window can still contain Diffview after its Pi pane exits.
        let windows = tmux(&[
            "list-windows",
            "-a",
            "-F",
            "#{window_id}\t#{@td_agent_session}",
        ])?;
        let mut owned = windows.lines().filter_map(|line| {
            let (window, owner) = line.split_once('\t')?;
            (owner == agent.session_id).then_some(window)
        });
        return Ok(owned.next().and_then(|window| {
            owned
                .all(|other| other == window)
                .then_some(window)
                .filter(|window| !window_has_other_session(&sessions, window, &agent.session_id))
                .map(|window| CloseTarget::Window(window.to_owned()))
        }));
    };
    if session.window_owner != agent.session_id
        || window_has_other_session(&sessions, &session.window, &agent.session_id)
    {
        return Ok(Some(CloseTarget::Pane(session.pane.clone())));
    }
    if review_pr(task).is_some() {
        let editor = tmux(&["show-option", "-pqv", "-t", &session.pane, "@review_editor"])?;
        if !editor.is_empty() {
            let info = tmux(&[
                "display-message",
                "-pt",
                &editor,
                "#{window_id} #{@td_agent_session} #{@td_review_task} #{@review_pi}",
            ])?;
            if let Some((window, tags)) = info.split_once(' ') {
                if tags == format!("{} {} {}", agent.session_id, task.id, session.pane)
                    && window != session.window
                    && !window_has_other_session(&sessions, window, &agent.session_id)
                {
                    return Ok(Some(CloseTarget::Review {
                        editor: window.to_owned(),
                        pi: session.window.clone(),
                    }));
                }
            }
        }
    }
    Ok(Some(CloseTarget::Window(session.window.clone())))
}

fn worktree_in_use(
    path: &Path,
    task: &Task,
    root: &Path,
    closing: Option<&CloseTarget>,
) -> Result<bool> {
    let other_task = load_tasks(path)?.values().any(|other| {
        other.id != task.id
            && other.status == TaskStatus::Pending
            && other
                .agent
                .as_ref()
                .is_some_and(|agent| agent.worktree == root)
    });
    if other_task
        || live_sessions()?.iter().any(|session| {
            session.worktree == root
                && !(closing.is_some()
                    && task
                        .agent
                        .as_ref()
                        .is_some_and(|agent| session.matches(agent)))
        })
    {
        return Ok(true);
    }
    // A review without Pi can still have an editor open in a different window.
    let panes = tmux(&[
        "list-panes",
        "-a",
        "-F",
        "#{window_id}\t#{pane_current_path}\t#{pane_current_command}",
    ])?;
    Ok(panes.lines().any(|line| {
        let fields: Vec<_> = line.split('\t').collect();
        fields.len() == 3
            && !match closing {
                Some(CloseTarget::Window(id)) => fields[0] == id,
                Some(CloseTarget::Review { editor, pi }) => fields[0] == editor || fields[0] == pi,
                _ => false,
            }
            && Path::new(fields[1]).starts_with(root)
            && !matches!(fields[2], "bash" | "dash" | "fish" | "sh" | "zsh" | "login")
    }))
}

pub(crate) fn review_cleanup(
    path: &Path,
    task: &Task,
    target: Option<&CloseTarget>,
) -> Result<Option<Cleanup>> {
    if review_pr(task).is_none()
        || matches!(target, Some(CloseTarget::Pane(_)))
        || std::env::var_os("TMUX").is_none()
    {
        return Ok(None);
    }
    let cleanup = task
        .agent
        .as_ref()
        .and_then(|agent| Cleanup::inspect(&agent.worktree));
    if let Some(cleanup) = &cleanup {
        if worktree_in_use(path, task, &cleanup.root, target)? {
            return Ok(None);
        }
    }
    Ok(cleanup)
}

fn confirmed_target<'a>(
    task: &Task,
    target: Option<&'a CloseTarget>,
) -> Result<Option<&'a CloseTarget>> {
    match target {
        Some(target) => match close_target(task)? {
            Some(current) if &current != target => {
                bail!("agent moved; close the review manually")
            }
            Some(_) => Ok(Some(target)),
            None => Ok(None),
        },
        None => Ok(None),
    }
}

fn close(target: &CloseTarget) -> Result<()> {
    match target {
        CloseTarget::Window(id) => tmux(&["kill-window", "-t", id]),
        CloseTarget::Review { editor, pi } => {
            tmux(&["kill-window", "-t", pi, ";", "kill-window", "-t", editor])
        }
        CloseTarget::Pane(id) => tmux(&["kill-pane", "-t", id]),
    }
    .with_context(|| format!("task marked Done, but could not close {}", target.label()))?;
    Ok(())
}

#[derive(Serialize)]
struct FinishReview<'a> {
    task: Uuid,
    close: &'a CloseTarget,
    cleanup: &'a Cleanup,
}

pub(crate) fn finish_review(path: &Path, encoded: &str) -> Result<()> {
    #[derive(Deserialize)]
    struct Plan {
        task: Uuid,
        close: CloseTarget,
        cleanup: Cleanup,
    }
    let Plan {
        task,
        close: target,
        cleanup,
    } = serde_json::from_str(encoded)?;
    let tasks = load_tasks(path)?;
    let task = tasks.get(&task).context("review task is missing")?;
    if task.status != TaskStatus::Completed
        || !matches!(target, CloseTarget::Window(_) | CloseTarget::Review { .. })
        || task.agent.as_ref().map(|agent| &agent.worktree) != Some(&cleanup.root)
    {
        bail!("review task changed; its worktree was kept");
    }
    if let Some(target) = confirmed_target(task, Some(&target))? {
        close(target)?;
    }
    remove_review_worktree(path, task, &cleanup)
}

fn remove_review_worktree(path: &Path, task: &Task, cleanup: &Cleanup) -> Result<()> {
    if worktree_in_use(path, task, &cleanup.root, None)? {
        bail!("review worktree is still in use; it was kept");
    }
    cleanup
        .remove()
        .context("task marked Done, but review worktree was kept")
}

pub(crate) fn complete(
    path: &Path,
    task: &Task,
    target: Option<&CloseTarget>,
    cleanup: Option<&Cleanup>,
    actor: &str,
) -> Result<()> {
    if task.status != TaskStatus::Pending {
        return Ok(());
    }
    if let Some(date) = task.waiting_until {
        bail!("task repeats on {date}");
    }
    let target = confirmed_target(task, target)?;
    // The window being closed may contain td itself.
    append_event(path, &new_envelope(task.id, actor, Event::TaskCompleted)?)?;
    if let Some(cleanup) = cleanup {
        if let Some(target) = target {
            // A tmux job lives long enough to remove the worktree after closing its window.
            let plan = serde_json::to_string(&FinishReview {
                task: task.id,
                close: target,
                cleanup,
            })?;
            let exe = std::env::current_exe()?;
            let quote = |s: &str| format!("'{}'", s.replace('\'', "'\\''")).replace('#', "##");
            let log = path.canonicalize()?;
            let home = std::env::var("HOME").context("HOME is not set")?;
            let socket = std::env::var("TMUX").context("TMUX is not set")?;
            let command = format!(
                "exec env HOME={} TMUX={} {} --events {} finish-review-cleanup {}",
                quote(&home),
                quote(&socket),
                quote(exe.to_str().context("invalid td path")?),
                quote(log.to_str().context("invalid task log path")?),
                quote(&plan)
            );
            tmux(&["run-shell", "-b", &command])?;
        } else {
            remove_review_worktree(path, task, cleanup)?;
        }
    } else if let Some(target) = target {
        close(target)?;
    }
    Ok(())
}

/// Returns true if a new window was opened, or false if a live session was reused.
pub fn open(
    path: &Path,
    task: &Task,
    worktree: Option<PathBuf>,
    session_id: Option<String>,
    name: Option<String>,
) -> Result<bool> {
    open_with_status(path, task, worktree, session_id, name, || Ok(()))
}

pub(crate) fn open_with_status(
    path: &Path,
    task: &Task,
    worktree: Option<PathBuf>,
    session_id: Option<String>,
    name: Option<String>,
    preparing: impl FnOnce() -> Result<()>,
) -> Result<bool> {
    if std::env::var_os("TMUX").is_none() {
        bail!("Open agent needs tmux; run td inside a tmux session");
    }
    let pr = review_pr(task);
    let mut agent = match (worktree, &task.agent, pr) {
        (Some(worktree), _, _) => AgentSession::new(
            worktree,
            session_id,
            name.unwrap_or_else(|| default_name(task)),
        )?,
        (None, Some(agent), _) => agent.clone(),
        (None, None, Some(pr)) => AgentSession::new(
            review_checkout(pr)?,
            session_id,
            name.unwrap_or_else(|| default_name(task)),
        )?,
        (None, None, None) => bail!("Choose an existing worktree first (--worktree PATH)"),
    };
    let sessions = live_sessions()?;
    let running = find_live_session(&sessions, &agent.session_id)?;
    if running.is_none() {
        if let Some(other) = sessions
            .iter()
            .find(|session| session.window_owner == agent.session_id)
        {
            bail!(
                "This task's tmux window {} is running another Pi conversation. Switch back to the linked conversation or close the other Pi pane, then retry.",
                other.window
            );
        }
        if !agent.worktree.is_dir() {
            bail!("saved worktree is missing; choose another existing directory");
        }
    }
    let name = if agent.name.is_empty() {
        default_name(task)
    } else {
        agent.name.clone()
    };
    if let Some(pane) = running.map(|session| session.pane.as_str()) {
        if task.agent.as_ref() != Some(&agent) {
            save_link(path, task.id, Some(agent))?;
        }
        set_agent_name(pane, &name)?;
        tmux(&["switch-client", "-t", pane])?;
        tmux(&["select-window", "-t", pane])?;
        tmux(&["select-pane", "-t", pane])?;
        return Ok(false);
    }
    let review = if let Some(pr) = pr {
        preparing()?;
        let (worktree, plan) = prepare_pr(&agent.worktree, pr, task.id)?;
        agent.worktree = worktree;
        Some(plan)
    } else {
        None
    };
    // Save the final checkout before launch so retry uses the same session identity.
    if task.agent.as_ref() != Some(&agent) {
        save_link(path, task.id, Some(agent.clone()))?;
    }
    let workspace = workspace(&agent.worktree)?;
    let mut command = Command::new("tmux");
    command
        .args([
            "new-window",
            "-d",
            "-t",
            &format!("{workspace}:"),
            "-P",
            "-F",
            "#{pane_id}",
            "-n",
            &window_name(task, &workspace)?,
            "-c",
        ])
        .arg(&agent.worktree);
    if let Some(plan) = &review {
        command.args([
            "env",
            &format!("TD_PI_SESSION_ID={}", agent.session_id),
            &format!("TD_PI_AGENT_NAME={name}"),
            "fish",
            "-c",
            "review --prepared-pr \"$argv[1]\"",
            "--",
            plan,
        ]);
    } else {
        command.args(["pi", "--session-id", &agent.session_id, "--name", &name]);
    }
    let output = command.output().context("could not open agent window")?;
    if !output.status.success() {
        bail!(
            "could not open agent window: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let pane = String::from_utf8(output.stdout)?;
    let pane = pane.trim();
    tag_agent_window(pane, &agent.session_id, review.is_some().then_some(task.id))?;
    if review.is_none() {
        set_agent_name(pane, &name)?;
    }
    tmux(&["switch-client", "-t", pane])?;
    tmux(&["select-window", "-t", pane])?;
    tmux(&["select-pane", "-t", pane])?;
    Ok(true)
}

fn tag_agent_window(pane: &str, session_id: &str, review_task: Option<Uuid>) -> Result<()> {
    tmux(&["set-option", "-wt", pane, "automatic-rename", "off"])?;
    tmux(&["set-option", "-wt", pane, "@td_agent_session", session_id])?;
    if let Some(id) = review_task {
        tmux(&[
            "set-option",
            "-wt",
            pane,
            "@td_review_task",
            &id.to_string(),
        ])?;
    }
    Ok(())
}
