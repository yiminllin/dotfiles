//! PR checkout and Rust project preparation for TD reviews.
mod rust_project;

use anyhow::{bail, ensure, Context, Result};
use serde_json::Value;
use std::{
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
use uuid::Uuid;

pub(super) struct Plan {
    pub(super) worktree: PathBuf,
    base: String,
    head: String,
    pr: Value,
}

pub(super) fn git(root: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()?;
    ensure!(
        output.status.success(),
        "git {}: {}",
        args[0],
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(String::from_utf8(output.stdout)?
        .trim_end_matches('\n')
        .to_owned())
}

fn clean_match(root: &Path, head: &str) -> bool {
    root.is_dir()
        && git(root, &["rev-parse", "--verify", "HEAD"]).is_ok_and(|s| s == head)
        && git(root, &["diff", "--quiet", "HEAD", "--"]).is_ok()
}

fn admin(root: &Path) -> Result<PathBuf> {
    Ok(git(root, &["rev-parse", "--absolute-git-dir"])?.into())
}

fn checkout(root: &Path, number: u64, head: &str, task: Option<Uuid>) -> Result<PathBuf> {
    // Stack navigation only pins revisions; it never switches the checkout.
    let Some(task) = task else {
        return Ok(root.into());
    };
    let task = task.to_string();
    // A TD review must not own or later clean up somebody else's checkout.
    if clean_match(root, head)
        && fs::read_to_string(admin(root)?.join("pi-review-task")).is_ok_and(|s| s.trim() == task)
    {
        return Ok(root.into());
    }
    let mut registered = HashSet::new();
    let listing = git(root, &["worktree", "list", "--porcelain", "-z"])?;
    for record in listing.split("\0\0") {
        let mut fields = record.split('\0');
        let Some(path) = fields
            .next()
            .and_then(|f| f.strip_prefix("worktree "))
            .map(Path::new)
        else {
            continue;
        };
        registered.insert(path);
    }
    let dir = PathBuf::from(env::var_os("HOME").context("HOME is not set")?)
        .join(".pi/review-worktrees")
        .join(&task);
    fs::create_dir_all(&dir)?;
    let dir = dir.canonicalize()?;
    let name = format!("pr-{number}-{}", &head[..12]);
    let mut path = dir.join(&name);
    let mut suffix = 2;
    while registered.contains(path.as_path()) || path.symlink_metadata().is_ok() {
        path = dir.join(format!("{name}-{suffix}"));
        suffix += 1;
    }

    git(
        root,
        &[
            "worktree",
            "add",
            "--detach",
            "--",
            path.to_str().context("invalid worktree path")?,
            head,
        ],
    )?;
    let admin = admin(&path)?;
    fs::write(admin.join("pi-review-head"), format!("{head}\n"))?;
    fs::write(admin.join("pi-review-task"), format!("{task}\n"))?;
    Ok(path)
}

fn valid_oid(oid: &str) -> bool {
    matches!(oid.len(), 40 | 64)
        && oid
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub(super) fn prepare(root: &Path, selector: &str, task: Option<Uuid>) -> Result<Plan> {
    let root = root.canonicalize()?;

    let output = Command::new("gh")
        .current_dir(&root)
        .args([
            "pr",
            "view",
            "--json",
            "number,title,url,body,baseRefName",
            "--",
            selector,
        ])
        .output()?;
    ensure!(
        output.status.success(),
        "could not look up PR {selector}: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    let pr: Value = serde_json::from_slice(&output.stdout)?;
    let number = pr["number"].as_u64().context("missing PR number")?;
    let branch = pr["baseRefName"].as_str().context("missing base branch")?;
    let base_ref = format!("refs/remotes/origin/{branch}");
    let head_ref = format!("refs/remotes/origin/pr/{number}");

    git(
        &root,
        &[
            "fetch",
            "origin",
            &format!("+refs/heads/{branch}:{base_ref}"),
            &format!("+refs/pull/{number}/head:{head_ref}"),
        ],
    )?;
    let head = git(&root, &["rev-parse", &format!("{head_ref}^{{commit}}")])?;
    let base = git(&root, &["merge-base", &base_ref, &head])?;
    ensure!(valid_oid(&base) && valid_oid(&head), "invalid PR revisions");
    let worktree = checkout(&root, number, &head, task)?;
    Ok(Plan {
        worktree,
        base,
        head,
        pr,
    })
}

impl Plan {
    pub(super) fn context(&self) -> Result<Value> {
        let Self {
            worktree,
            base,
            head,
            pr,
        } = self;
        let number = pr["number"].to_string();
        let url = pr["url"].as_str().context("missing PR URL")?;
        let (owner, repo) = super::review_repo(url)
            .and_then(|r| r.split_once('/'))
            .context("invalid GitHub PR URL")?;
        ensure!(
            !matches!(repo, "" | "." | "..") && !repo.contains('/'),
            "invalid repository name"
        );
        let guide = PathBuf::from(env::var_os("HOME").context("HOME is not set")?)
            .join("notes/projects")
            .join(repo)
            .join("pr-reviews")
            .join(&number)
            .join("guide.json");
        Ok(serde_json::json!({
            "repo": worktree, "repo_key": repo, "owner": owner, "repo_name": repo,
            "pr_number": pr["number"], "pr_url": url, "pr_title": pr["title"], "pr_body": pr["body"],
            "context_kind": "pr", "review_label": number, "path": guide,
            "base_oid": base, "head_oid": head, "diffview_rev_arg": format!("{base}..{head}")
        }))
    }
}

pub(crate) fn run(args: &[String]) -> Result<()> {
    match args {
        [op, root, selector] if op == "prepare" => {
            let plan = prepare(Path::new(root), selector, None)?;
            println!("{}", plan.context()?);
            Ok(())
        }
        [op, root, base, head, paths @ ..] if op == "rust-targets" => {
            rust_project::targets(Path::new(root), base, head, paths)
        }
        _ => bail!("expected prepare or rust-targets"),
    }
}
