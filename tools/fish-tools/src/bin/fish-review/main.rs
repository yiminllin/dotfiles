//! Shared PR checkout and Rust project preparation for Fish and TD reviews.
mod rust_project;

use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Serialize, Deserialize)]
struct Plan {
    worktree: PathBuf,
    base: String,
    head: String,
    pr: Value,
}

fn git(root: &Path, args: &[&str]) -> Result<String> {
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

fn checkout(root: &Path, number: u64, head: &str, task: Option<&str>) -> Result<PathBuf> {
    // A TD review must not own or later clean up somebody else's checkout.
    if clean_match(root, head) {
        match task {
            None => return Ok(root.into()),
            Some(id)
                if fs::read_to_string(admin(root)?.join("pi-review-task"))
                    .is_ok_and(|s| s.trim() == id) =>
            {
                return Ok(root.into())
            }
            _ => (),
        }
    }
    let mut registered = HashSet::new();
    let listing = git(root, &["worktree", "list", "--porcelain", "-z"])?;
    let target = format!("HEAD {head}");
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
        if task.is_none() && path != root && fields.any(|f| f == target) && clean_match(path, head)
        {
            return Ok(path.into());
        }
    }
    let common = git(
        root,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    let repo_id = format!("{:x}", Sha256::digest(common.as_bytes()));
    let dir = PathBuf::from(env::var_os("HOME").context("HOME is not set")?)
        .join(".pi/review-worktrees")
        .join(&repo_id[..12]);
    fs::create_dir_all(&dir)?;
    let dir = dir.canonicalize()?;
    let name = format!("pr-{number}-{}", &head[..12]);
    let mut path = dir.join(&name);
    let mut suffix = 2;
    while registered.contains(path.as_path()) || path.symlink_metadata().is_ok() {
        path = dir.join(format!("{name}-{suffix}"));
        suffix += 1;
    }
    eprintln!("review: creating detached worktree {}", path.display());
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
    if let Some(task) = task {
        fs::write(admin.join("pi-review-task"), format!("{task}\n"))?;
    }
    Ok(path)
}

fn valid_oid(oid: &str) -> bool {
    matches!(oid.len(), 40 | 64)
        && oid
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn prepare(root: &Path, selector: &str, task: Option<&str>) -> Result<Plan> {
    let root = root.canonicalize()?;
    eprintln!("review: looking up PR {selector}...");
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
        .stderr(Stdio::inherit())
        .output()?;
    ensure!(output.status.success(), "could not look up PR {selector}");
    let pr: Value = serde_json::from_slice(&output.stdout)?;
    let number = pr["number"].as_u64().context("missing PR number")?;
    let branch = pr["baseRefName"].as_str().context("missing base branch")?;
    let base_ref = format!("refs/remotes/origin/{branch}");
    let head_ref = format!("refs/remotes/origin/pr/{number}");
    eprintln!("review: fetching PR {number} and its base...");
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

fn print_fields(plan: Plan) -> Result<()> {
    let root = &plan.worktree;
    ensure!(
        root.is_absolute() && !root.to_string_lossy().contains('\n'),
        "invalid worktree path"
    );
    ensure!(
        valid_oid(&plan.base) && valid_oid(&plan.head),
        "invalid prepared review revisions"
    );
    ensure!(
        clean_match(root, &plan.head),
        "prepared checkout changed; start the review again"
    );
    let number = plan.pr["number"].as_u64().context("missing PR number")?;
    println!(
        "{}\n{}\n{}\n{number}\n{}",
        root.display(),
        plan.base,
        plan.head,
        plan.pr
    );
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [op, root, selector, task @ ..] if op == "prepare" && task.len() <= 1 => {
            let plan = prepare(Path::new(root), selector, task.first().map(String::as_str))
                .context("review: could not resolve PR worktree")?;
            println!("{}", serde_json::to_string(&plan)?);
            Ok(())
        }
        [op, root, selector] if op == "resolve" => {
            print_fields(prepare(Path::new(root), selector, None)?)
        }
        [op, root, encoded] if op == "unpack" => {
            let plan: Plan = serde_json::from_str(encoded)?;
            ensure!(
                plan.worktree == Path::new(root),
                "launch from the prepared worktree"
            );
            print_fields(plan)
        }
        [op, root, base, head, paths @ ..] if op == "rust-targets" => {
            rust_project::targets(Path::new(root), base, head, paths)
        }
        _ => bail!("expected prepare, resolve, unpack or rust-targets"),
    }
}
