use super::{review_plan::git, *};
use anyhow::ensure;
use std::fs;

pub(crate) fn create(repo: PathBuf, name: String, id: Uuid) -> Result<AgentSession> {
    ensure!(
        std::env::var_os("TMUX").is_some(),
        "Open td inside tmux to create a workspace"
    );
    let mut agent = AgentSession::new(repo, None, name)?;
    let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
    agent.worktree = create_in(&agent.worktree, &agent.name, id, &home)?;
    Ok(agent)
}

fn create_in(repo: &Path, name: &str, id: Uuid, home: &Path) -> Result<PathBuf> {
    let slug = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase();
    ensure!(
        !slug.is_empty() && slug.len() <= 100,
        "Choose a short agent name containing letters or digits"
    );
    let common = git(
        repo,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    let remote = git(repo, &["remote", "get-url", "origin"]).unwrap_or_default();
    let trunk = if remote.contains("FlightSystems") || common.ends_with("/FlightSystems/.git") {
        "develop"
    } else {
        "main"
    };
    let parent = [
        format!("refs/heads/{trunk}"),
        format!("refs/remotes/origin/{trunk}"),
    ]
    .into_iter()
    .find(|r| git(repo, &["rev-parse", "--verify", r]).is_ok())
    .with_context(|| format!("No {trunk} branch in repository"))?;
    let branch = format!("td/{slug}");
    let root = home
        .join(".pi/task-worktrees")
        .join(repo_name(&remote, &common)?)
        .join(&slug);
    ensure!(!root.try_exists()?, "Task workspace exists; attach with C");
    git(
        repo,
        &[
            "worktree",
            "add",
            "--no-track",
            "-b",
            &branch,
            "--",
            root.to_str().context("invalid path")?,
            &parent,
        ],
    )?;
    let admin = PathBuf::from(git(&root, &["rev-parse", "--absolute-git-dir"])?);
    fs::write(admin.join("td-branch"), branch)?;
    fs::write(admin.join("td-parent"), parent)?;
    fs::write(admin.join("td-task"), id.to_string())?;
    Ok(root.canonicalize()?)
}

pub(super) fn managed(root: &Path, id: Uuid) -> bool {
    if !root.join(".git").is_file() {
        return false;
    }
    let Ok(admin) = git(root, &["rev-parse", "--absolute-git-dir"]) else {
        return false;
    };
    let admin = Path::new(&admin);
    if !admin.join("td-branch").is_file() {
        return false;
    }
    match fs::read_to_string(admin.join("td-task")) {
        Ok(owner) => owner.parse::<Uuid>().ok() == Some(id),
        // Older worktrees store the task ID in the parent directory.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            root.parent()
                .and_then(Path::file_name)
                .and_then(|name| name.to_str())
                .and_then(|name| name.parse::<Uuid>().ok())
                == Some(id)
        }
        Err(_) => false,
    }
}

fn repo_name<'a>(origin: &'a str, common: &'a str) -> Result<&'a str> {
    let name = origin
        .trim_end_matches('/')
        .trim_end_matches(".git")
        .rsplit(['/', ':'])
        .next()
        .filter(|s| !s.is_empty())
        .or_else(|| Path::new(common).parent()?.file_name()?.to_str())
        .context("Missing repository name")?;
    ensure!(!matches!(name, "." | ".."), "Invalid repository name");
    Ok(name)
}

pub(super) fn guide_dir(root: &Path, branch: &str) -> Result<PathBuf> {
    let mut key = String::new();
    let mut separator = false;
    for c in branch.chars() {
        let valid = c.is_ascii_alphanumeric() || "._-".contains(c);
        if valid || !separator {
            key.push(if valid { c } else { '-' });
        }
        separator = !valid;
    }
    let origin = git(root, &["remote", "get-url", "origin"]).unwrap_or_default();
    let common = git(
        root,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    let repo = repo_name(&origin, &common)?;
    ensure!(!key.is_empty(), "Invalid review path");
    Ok(
        PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?)
            .join("notes/projects")
            .join(repo)
            .join("branch-reviews")
            .join(key),
    )
}

/// Only replace an absent editor owned by this task. Never refetch or move the checkout.
pub(super) fn resume_editor(
    session: &RunningSession,
    agent: &AgentSession,
    task: &Task,
) -> Result<Option<String>> {
    if !session.matches(agent) || session.window_owner != agent.session_id {
        return Ok(None);
    }
    let pi = &session.pane;
    let editor = tmux(&["show-option", "-pqv", "-t", pi, "@review_editor"])?;
    if editor.is_empty() {
        return Ok(None);
    }
    if let Ok(info) = tmux(&[
        "display-message",
        "-pt",
        &editor,
        "#{pane_id} #{@review_pi} #{@td_review_task}",
    ]) {
        if !info.is_empty() {
            return Ok((info == format!("{editor} {pi} {}", task.id)).then_some(editor));
        }
    }
    let saved = tmux(&["show-option", "-pqv", "-t", pi, "@td_review_launch"])?;
    if saved.is_empty() {
        return Ok(None);
    }
    let launch: serde_json::Value = serde_json::from_str(&saved)?;
    if launch["task"] != task.id.to_string()
        || launch["selector"] != serde_json::json!(review_pr(task))
    {
        return Ok(None);
    }
    let context = launch.get("context").filter(|v| !v.is_null());
    if let Some(ctx) = context {
        ensure!(
            ctx["head_oid"] == git(&agent.worktree, &["rev-parse", "HEAD"])?,
            "PR checkout changed; cannot reopen this review"
        );
    } else if launch["branch"] != git(&agent.worktree, &["branch", "--show-current"])? {
        return Ok(None);
    }
    let workspace = tmux(&["display-message", "-pt", pi, "#{session_id}"])?;
    open_review(agent, task, &workspace, pi, context).map(Some)
}

pub(super) fn open_review(
    agent: &AgentSession,
    task: &Task,
    workspace: &str,
    pi: &str,
    review: Option<&serde_json::Value>,
) -> Result<String> {
    let editor = tmux_output(new_window(workspace, "Review", &agent.worktree).args([
        "env",
        &format!("TD_REVIEW_BIN={}", std::env::current_exe()?.display()),
        &format!("TD_REVIEW_AGENT={}", agent.name),
        &format!("TD_REVIEW_TASK={}", task.id),
        &if let Some(ctx) = review {
            format!("TD_REVIEW_CONTEXT={ctx}")
        } else {
            "TD_LOCAL_REVIEW=1".to_owned()
        },
        &format!(
            "TD_REVIEW_STACK={}",
            serde_json::to_string(&review_stack(task).collect::<Vec<_>>())?
        ),
        "nvim",
        "+lua require('utils.diffview_review_task').open()",
    ]))?;
    tag_agent_window(&editor, &agent.session_id, Some(task.id))?;
    tmux(&["set-option", "-pt", &editor, "@review_pi", pi])?;
    tmux(&["set-option", "-pt", pi, "@review_editor", &editor])?;
    Ok(editor)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn isolated_workspace_preserves_source_and_rejects_collisions() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let repo = tmp.path().join("dotfiles");
        fs::create_dir(&repo)?;
        git(&repo, &["init", "-b", "main"])?;
        git(
            &repo,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.org",
                "commit",
                "--allow-empty",
                "-m",
                "base",
            ],
        )?;
        fs::write(repo.join("dirty"), "source")?;
        git(&repo, &["add", "dirty"])?;
        let id = Uuid::now_v7();
        let root = create_in(&repo, "My Agent", id, tmp.path())?;
        assert_eq!(
            root,
            tmp.path()
                .canonicalize()?
                .join(".pi/task-worktrees/dotfiles/my-agent")
        );
        assert!(managed(&root, id));
        assert!(!managed(&root, Uuid::now_v7()));
        assert_eq!(git(&root, &["branch", "--show-current"])?, "td/my-agent");
        assert_eq!(git(&repo, &["branch", "--show-current"])?, "main");
        assert_eq!(git(&repo, &["diff", "--cached", "--name-only"])?, "dirty");
        assert!(!root.join("dirty").exists());
        assert!(create_in(&repo, "My Agent", Uuid::now_v7(), tmp.path()).is_err());

        let legacy = root
            .parent()
            .unwrap()
            .with_file_name(id.to_string())
            .join("my-agent");
        fs::create_dir_all(legacy.parent().unwrap())?;
        git(
            &repo,
            &[
                "worktree",
                "move",
                root.to_str().unwrap(),
                legacy.to_str().unwrap(),
            ],
        )?;
        let admin = git(&legacy, &["rev-parse", "--absolute-git-dir"])?;
        fs::remove_file(Path::new(&admin).join("td-task"))?;
        assert!(managed(&legacy, id));
        assert!(!managed(&legacy, Uuid::now_v7()));
        Ok(())
    }
}
