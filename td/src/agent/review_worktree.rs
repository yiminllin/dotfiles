use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Cleanup {
    pub(crate) root: PathBuf,
    pub(crate) untracked: usize,
    head: String,
    status_hash: u64,
}

fn git(root: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .ok()?;
    output.status.success().then_some(output.stdout)
}

fn git_path(root: &Path, args: &[&str]) -> Option<PathBuf> {
    let bytes = git(root, args)?;
    let path = std::str::from_utf8(bytes.strip_suffix(b"\n").unwrap_or(&bytes)).ok()?;
    Some(PathBuf::from(path))
}

impl Cleanup {
    pub(crate) fn inspect(root: &Path) -> Option<Self> {
        let parent = PathBuf::from(std::env::var_os("HOME")?)
            .join(".pi/review-worktrees")
            .canonicalize()
            .ok()?;
        if !root.starts_with(parent)
            || root.canonicalize().ok()?.as_path() != root
            || !root.join(".git").is_file()
        {
            return None;
        }
        let admin = git_path(root, &["rev-parse", "--absolute-git-dir"])?;
        let head = std::fs::read_to_string(admin.join("pi-review-head")).ok()?;
        let head = head.trim();
        if git(root, &["rev-parse", "--verify", "HEAD"])?.strip_suffix(b"\n")? != head.as_bytes()
            || git(root, &["branch", "--show-current"])? != b""
            || [
                "MERGE_HEAD",
                "CHERRY_PICK_HEAD",
                "REVERT_HEAD",
                "rebase-merge",
                "rebase-apply",
                "sequencer",
            ]
            .iter()
            .any(|marker| admin.join(marker).exists())
        {
            return None;
        }
        let status = git(
            root,
            &[
                "status",
                "--porcelain",
                "-z",
                "--untracked-files=all",
                "--ignored=matching",
                "--ignore-submodules=none",
            ],
        )?;
        let mut untracked = 0;
        for entry in status
            .split(|byte| *byte == 0)
            .filter(|entry| !entry.is_empty())
        {
            if !entry.starts_with(b"?? ") && !entry.starts_with(b"!! ") {
                return None;
            }
            // The review launcher can regenerate this ignored file in the next checkout.
            if entry != b"!! rust-project.json" {
                untracked += 1;
            }
        }
        let mut hasher = DefaultHasher::new();
        status.hash(&mut hasher);
        Some(Self {
            root: root.to_owned(),
            head: head.to_owned(),
            untracked,
            status_hash: hasher.finish(),
        })
    }

    pub(crate) fn remove(&self) -> Result<()> {
        if Self::inspect(&self.root).as_ref() != Some(self) {
            bail!("review worktree changed; it was kept");
        }
        let common = git_path(
            &self.root,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )
        .context("could not find the review repository")?;
        let mut command = Command::new("git");
        command
            .arg("--git-dir")
            .arg(&common)
            .args(["worktree", "remove"]);
        if self.untracked > 0 {
            command.arg("--force");
        }
        let output = command
            .arg("--")
            .arg(&self.root)
            .current_dir(&common)
            .output()?;
        if !output.status.success() {
            bail!(
                "could not remove review worktree: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        Ok(())
    }
}
