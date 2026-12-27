use std::{
    fs,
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
    pub(crate) bazel_output: Option<PathBuf>,
    head: String,
    branch: Option<String>,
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

fn bazel_output(root: &Path, home: &Path) -> Option<PathBuf> {
    let link = root.join("bazel-out");
    fs::read_link(&link).ok()?;
    let out = link.canonicalize().ok()?;
    let execroot = out.parent()?.parent()?;
    let base = execroot.parent()?;
    let cache = home.join(".cache/bazel").canonicalize().ok()?;
    let user_root = base.parent()?;
    if out.file_name()? != "bazel-out"
        || execroot.file_name()? != "execroot"
        || user_root.parent()? != cache
        || !user_root.file_name()?.to_str()?.starts_with("_bazel_")
        || !base
            .file_name()?
            .to_str()?
            .split('-')
            .all(|part| part.len() == 32 && part.bytes().all(|byte| byte.is_ascii_hexdigit()))
    {
        return None;
    }
    let readme = fs::read_to_string(base.join("README")).ok()?;
    let workspace = readme.lines().next()?.strip_prefix("WORKSPACE: ")?;
    (Path::new(workspace) == root).then(|| base.to_owned())
}

fn expunge_bazel(root: &Path, base: &Path) -> Result<()> {
    // Use the cached Bazel version that owns the output base. Do not run the
    // repository's Bazel wrapper or let Bazelisk download a binary.
    let version = fs::read_to_string(base.join("install/build-label.txt"))?;
    let version = version.trim();
    let platform = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "linux-x86_64",
        ("linux", "aarch64") => "linux-arm64",
        ("macos", "x86_64") => "darwin-x86_64",
        ("macos", "aarch64") => "darwin-arm64",
        _ => bail!("no cached Bazel lookup for this platform"),
    };
    if version.is_empty()
        || !version
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.')
    {
        bail!("invalid Bazel version {version:?}");
    }
    let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
    let downloads = home.join(".cache/bazelisk/downloads");
    let digest = fs::read_to_string(
        downloads.join(format!("metadata/bazelbuild/bazel-{version}-{platform}")),
    )
    .with_context(|| format!("Bazel {version} is not cached"))?;
    let digest = digest.trim();
    if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        bail!("invalid cached Bazel digest");
    }
    let output = Command::new(downloads.join("sha256").join(digest).join("bin/bazel"))
        .current_dir(root)
        .args(["--ignore_all_rc_files", "--noblock_for_lock"])
        .arg(format!("--output_base={}", base.display()))
        .args(["clean", "--expunge"])
        .output()?;
    if !output.status.success() || base.exists() {
        bail!(
            "Bazel did not remove {}: {}",
            base.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

impl Cleanup {
    pub(crate) fn inspect(root: &Path) -> Option<Self> {
        Self::inspect_after_expunge(root, None)
    }

    fn inspect_after_expunge(root: &Path, removed_output: Option<&Path>) -> Option<Self> {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        if root.canonicalize().ok()?.as_path() != root || !root.join(".git").is_file() {
            return None;
        }
        let admin = git_path(root, &["rev-parse", "--absolute-git-dir"])?;
        let head = String::from_utf8(git(root, &["rev-parse", "--verify", "HEAD"])?)
            .ok()?
            .trim()
            .to_owned();
        let branch = String::from_utf8(git(root, &["branch", "--show-current"])?)
            .ok()?
            .trim()
            .to_owned();
        if branch.is_empty() {
            if !root.starts_with(home.join(".pi/review-worktrees"))
                || fs::read_to_string(admin.join("pi-review-head"))
                    .ok()?
                    .trim()
                    != head
            {
                return None;
            }
        } else if !root.starts_with(home.join(".pi/task-worktrees"))
            || fs::read_to_string(admin.join("td-branch")).ok()? != branch
        {
            return None;
        }
        if [
            "MERGE_HEAD",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
            "rebase-merge",
            "rebase-apply",
            "sequencer",
            "locked",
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
        let bazel_output = bazel_output(root, &home);
        let bazel_execroot = bazel_output
            .as_deref()
            .or(removed_output)
            .map(|base| base.join("execroot"));
        let mut untracked = 0;
        let mut hasher = DefaultHasher::new();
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
            // Bazel can remove its own workspace symlinks during expunge.
            if !bazel_execroot.as_ref().is_some_and(|execroot| {
                let Ok(name) = std::str::from_utf8(&entry[3..]) else {
                    return false;
                };
                name.starts_with("bazel-")
                    && !name.contains('/')
                    && fs::read_link(root.join(name))
                        .is_ok_and(|target| target.starts_with(execroot))
            }) {
                entry.hash(&mut hasher);
            }
        }
        Some(Self {
            root: root.to_owned(),
            head,
            branch: (!branch.is_empty()).then_some(branch),
            untracked,
            bazel_output,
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
        let untracked = if let Some(base) = &self.bazel_output {
            expunge_bazel(&self.root, base)
                .with_context(|| format!("could not clean Bazel output {}", base.display()))?;
            Self::inspect_after_expunge(&self.root, Some(base))
                .filter(|current| {
                    current.head == self.head
                        && current.branch == self.branch
                        && current.status_hash == self.status_hash
                        && current.bazel_output.is_none()
                })
                .context("review worktree changed during Bazel cleanup; it was kept")?
                .untracked
        } else {
            self.untracked
        };
        let mut command = Command::new("git");
        command
            .arg("--git-dir")
            .arg(&common)
            .args(["worktree", "remove"]);
        if untracked > 0 {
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
