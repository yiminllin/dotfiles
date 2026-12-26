//! Run commands with private logs, except for interactive prompts.
use crate::{progress, Result};
use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
    time::SystemTime,
};

// Only split fixed command words. Pass paths and other values with .arg().
pub fn cmd(words: &'static str) -> Command {
    let mut words = words.split_whitespace();
    let mut command = Command::new(words.next().unwrap());
    command.args(words);
    command
}

pub fn output(command: &mut Command) -> Result<String> {
    let result = command.output()?;
    if !result.status.success() {
        return Err(format!(
            "{command:?} failed: {}",
            String::from_utf8_lossy(&result.stderr).trim()
        )
        .into());
    }
    Ok(String::from_utf8(result.stdout)?.trim_end().to_owned())
}

pub fn inherited(command: &mut Command) -> Result<()> {
    let status = command
        .status()
        .map_err(|err| format!("{command:?}: {err}"))?;
    if !status.success() {
        return Err(format!("{command:?}: {status}").into());
    }
    Ok(())
}

#[derive(Default)]
pub struct Runner {
    pub progress: progress::Progress,
    log: Option<(PathBuf, File)>,
}

// Only expire our own regular command logs, never backup directories or symlinks.
fn expire_logs(dir: &Path) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)?.flatten() {
        let path = entry.path();
        let Some(stem) = path
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_suffix(".log"))
        else {
            continue;
        };
        let parts: Vec<_> = stem.split('-').collect();
        let ["install" | "sync" | "update", stamp, pid] = parts.as_slice() else {
            continue;
        };
        if stamp.parse::<u64>().is_err() || pid.parse::<u32>().is_err() {
            continue;
        }
        if let Ok(meta) = path.symlink_metadata() {
            if meta.is_file()
                && meta
                    .modified()?
                    .elapsed()
                    .is_ok_and(|age| age.as_secs() > 30 * 86400)
            {
                let _ = fs::remove_file(path);
            }
        }
    }
    Ok(())
}

impl Runner {
    pub fn logged(home: &Path, command: &str) -> Result<Self> {
        let dir = home.join(".local/state/dotfiles");
        fs::create_dir_all(&dir)?;
        if !dir.is_symlink() {
            let _ = expire_logs(&dir);
        }
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)?
            .as_secs();
        let path = dir.join(format!("{command}-{stamp}-{}.log", std::process::id()));
        let file = File::options()
            .create_new(true)
            .append(true)
            .mode(0o600)
            .open(&path)?;
        Ok(Self {
            log: Some((path, file)),
            ..Self::default()
        })
    }

    pub fn tool(&self, name: &str, index: usize, total: usize) {
        self.progress
            .item(&format!("Installing {name}"), Some((index, total)));
    }

    pub fn cached(&self) {
        self.progress.cached();
    }

    pub fn warning(&self, message: impl std::fmt::Display) {
        self.progress.warning(message);
    }

    pub fn status(&self, message: impl std::fmt::Display) {
        self.progress.current(message);
    }

    pub fn prompt(&self, command: &mut Command) -> Result<()> {
        self.progress.prompt(|| inherited(command))
    }

    pub fn check(&self, command: &mut Command) -> Result<()> {
        self.run(command, inherited, |_| false)
    }

    pub fn run(
        &self,
        command: &mut Command,
        action: impl FnOnce(&mut Command) -> Result<()>,
        recover: impl FnOnce(&str) -> bool,
    ) -> Result<()> {
        let Some((path, file)) = self.log.as_ref() else {
            return action(command);
        };
        writeln!(&*file, "\n$ {command:?}")?;
        let start = file.metadata()?.len();
        // Authenticate before starting the timer redraws for long sudo commands.
        command.stdout(file.try_clone()?).stderr(file.try_clone()?);
        if command.get_program() == "sudo" && progress::interactive() {
            self.prompt(&mut cmd("sudo -v"))?;
        }
        let Err(error) = action(command) else {
            return Ok(());
        };
        let text = failure_tail(path, start)?;
        if recover(&text) {
            return Ok(());
        }
        self.progress.prompt(|| {
            let lines: Vec<_> = text.lines().collect();
            for line in &lines[lines.len().saturating_sub(15)..] {
                eprintln!("  {line}");
            }
            eprintln!("Full log: {}", path.display());
        });
        Err(error)
    }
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
