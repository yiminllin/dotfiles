//! Transient CLI progress and private command logs. Never capture login prompts.
use crate::{packages, Result};
use std::{
    fs::{self, File},
    io::{IsTerminal, Read, Seek, SeekFrom, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        OnceLock,
    },
    time::SystemTime,
};

#[path = "../../paper/icons.rs"]
mod icons;

fn interactive() -> bool {
    std::io::stderr().is_terminal() && std::env::var("TERM").as_deref() != Ok("dumb")
}

static VISIBLE: AtomicBool = AtomicBool::new(false);

pub fn clear() {
    if VISIBLE.swap(false, Ordering::Relaxed) {
        eprint!("\r\x1b[2K");
    }
}

pub fn current(label: impl std::fmt::Display) {
    clear();
    if !interactive() {
        eprintln!("{label}");
        return;
    }
    if std::env::var_os("NO_COLOR").is_none() {
        eprint!("\x1b[34m{}\x1b[0m  ", icons::icon("progress", "current"));
    }
    eprint!("{label}");
    VISIBLE.store(true, Ordering::Relaxed);
}

pub fn step(number: usize, total: usize, label: &str) {
    current(format_args!("[{number}/{total}] {label}"));
}

pub fn error(text: impl std::fmt::Display) {
    if interactive() && std::env::var_os("NO_COLOR").is_none() {
        eprint!("\x1b[31m{}\x1b[0m  ", icons::icon("status", "failed"));
    }
    eprintln!("Error: {text}");
}

pub fn warning(text: impl std::fmt::Display) {
    clear();
    eprintln!("{text}");
}

static LOG: OnceLock<(PathBuf, File)> = OnceLock::new();

pub fn start(home: &Path, command: &str) -> Result<()> {
    let dir = home.join(".local/state/dotfiles");
    fs::create_dir_all(&dir)?;
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_secs();
    let path = dir.join(format!("{command}-{stamp}-{}.log", std::process::id()));
    let file = File::options()
        .create_new(true)
        .append(true)
        .mode(0o600)
        .open(&path)?;
    LOG.set((path, file))
        .map_err(|_| "Install log already open".into())
}

pub fn check(command: &mut Command) -> Result<()> {
    run(command, packages::check, |_| false)
}

pub fn run(
    command: &mut Command,
    action: impl FnOnce(&mut Command) -> Result<()>,
    recover: impl FnOnce(&str) -> bool,
) -> Result<()> {
    let Some((path, file)) = LOG.get() else {
        return action(command);
    };
    writeln!(&*file, "\n$ {command:?}")?;
    let start = file.metadata()?.len();
    command.stdout(file.try_clone()?);
    // Password prompts and diagnostics from sudo must remain visible.
    if command.get_program() != "sudo" {
        command.stderr(file.try_clone()?);
    }
    let Err(error) = action(command) else {
        return Ok(());
    };
    let text = failure_tail(path, start)?;
    if recover(&text) {
        return Ok(());
    }
    clear();
    let lines: Vec<_> = text.lines().collect();
    for line in &lines[lines.len().saturating_sub(15)..] {
        eprintln!("  {line}");
    }
    eprintln!("Full log: {}", path.display());
    Err(error)
}

// Only read output from the failed command, not the whole installation.
fn failure_tail(path: &Path, start: u64) -> Result<String> {
    let mut reader = File::open(path)?;
    let offset = reader.metadata()?.len().saturating_sub(8192).max(start);
    reader.seek(SeekFrom::Start(offset))?;
    let mut tail = Vec::new();
    reader.read_to_end(&mut tail)?;
    Ok(String::from_utf8_lossy(&tail).into_owned())
}
