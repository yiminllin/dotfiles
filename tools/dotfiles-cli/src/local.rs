//! Install repository-owned binaries independently of external package upgrades.
use crate::{
    command::{cmd, output, Runner},
    packages::{find, Platform},
    Result,
};
use std::{
    env, fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
};

const CLI: &str = "dotfiles-cli";

fn inputs(repo: &Path, tool: &str) -> Result<u64> {
    let mut hash = DefaultHasher::new();
    let root = repo.join("tools").join(tool);
    // Include uncommitted edits, newly added modules and removed files, not just HEAD.
    let mut files = vec![root.join("Cargo.toml"), root.join("Cargo.lock")];
    let mut dirs = vec![root.join("src")];
    if root.join("build.rs").is_file() {
        files.push(root.join("build.rs"));
    }
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                dirs.push(entry.path());
            } else if entry.path().extension().is_some_and(|ext| ext == "rs") {
                files.push(entry.path());
            }
        }
    }
    // These files are compiled into the binaries, not just read at runtime.
    if matches!(tool, CLI | "td" | "review-tui") {
        files.push(repo.join("stow/shared/paper/icons.rs"));
        files.push(repo.join("stow/shared/paper/.config/paper/icons.json"));
    }
    if tool == CLI {
        files.push(repo.join("stow/shared/paper/.config/paper/colors.json"));
    }
    files.sort();
    for path in files {
        path.hash(&mut hash);
        fs::read(path)?.hash(&mut hash);
    }
    Ok(hash.finish())
}

fn binaries(root: &Path, bin: &Path) -> Result<Vec<PathBuf>> {
    let metadata = output(
        cmd("rustup run stable cargo metadata --offline --no-deps --format-version 1")
            .arg("--manifest-path")
            .arg(root.join("Cargo.toml")),
    )?;
    let metadata: serde_json::Value = serde_json::from_str(&metadata)?;
    let targets = metadata["packages"][0]["targets"]
        .as_array()
        .ok_or("Missing Cargo targets")?;
    let paths: Vec<_> = targets
        .iter()
        .filter(|t| t["kind"][0] == "bin")
        .filter_map(|t| t["name"].as_str())
        .map(|name| bin.join(name))
        .collect();
    if paths.is_empty() {
        return Err(format!("No binaries in {}", root.display()).into());
    }
    Ok(paths)
}

fn record(platform: &Platform, tool: &str, fingerprint: u64) -> Result<()> {
    let cache = platform.cache_dir().join("local");
    fs::create_dir_all(&cache)?;
    fs::write(cache.join(tool), fingerprint.to_string())?;
    Ok(())
}

// Bootstrap installs the CLI before handing control to Rust.
pub fn record_cli(platform: &Platform) -> Result<()> {
    record(platform, CLI, inputs(&platform.repo, CLI)?)
}

pub fn sync(runner: &Runner, platform: &Platform, tool: &str) -> Result<bool> {
    let label = if tool == CLI { "dotfiles CLI" } else { tool };
    runner.progress.syncing(format_args!("Checking {label}"));
    let built = install(runner, platform, tool)?;
    runner
        .progress
        .done(label, if built { "rebuilt" } else { "unchanged" });
    Ok(built)
}

pub fn install(runner: &Runner, platform: &Platform, tool: &str) -> Result<bool> {
    if !tool
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        || tool.is_empty()
    {
        return Err(format!("Invalid local tool name: {tool}").into());
    }
    let root = platform.repo.join("tools").join(tool);
    let prefix = platform
        .home
        .join(if tool == CLI { ".local" } else { ".cargo" });
    let bins = binaries(&root, &prefix.join("bin"))?;
    let stamp = platform.cache_dir().join("local").join(tool);
    let fingerprint = inputs(&platform.repo, tool)?;
    let installed = || bins.iter().all(|bin| find(bin).is_some());
    if env::var("DOTFILES_RUN_ONCHANGE_FORCE").as_deref() != Ok("1")
        && fs::read_to_string(&stamp).ok() == Some(fingerprint.to_string())
        && installed()
    {
        return Ok(false);
    }
    runner.check(
        cmd("rustup run stable cargo install --locked --path")
            .arg(root)
            .arg("--root")
            .arg(prefix),
    )?;
    if !installed() || inputs(&platform.repo, tool)? != fingerprint {
        return Err(format!("Could not verify {tool} installation. Retry sync.").into());
    }
    record(platform, tool, fingerprint)?;
    Ok(true)
}
