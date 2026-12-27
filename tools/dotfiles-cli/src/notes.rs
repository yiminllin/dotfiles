use crate::command::{self, cmd, output, Runner};
use crate::packages::{Os, Platform};
use crate::{
    github::{self, git},
    host::{self, Scheduler},
    Result,
};
use std::{env, fs, io::Write, os::unix::fs::symlink, path::Path};

fn local_projects(home: &Path) -> bool {
    let projects = env::var_os("PI_CODING_AGENT_DIR")
        .filter(|dir| !dir.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| home.join(".pi/agent"))
        .join("projects-memory");
    projects.is_dir() && !projects.is_symlink()
}

pub fn setup_pi_memory(runner: &Runner, platform: &Platform, installing: bool) -> Result<String> {
    let home = &platform.home;
    let host = host::current(home)?.ok_or("Set the dotfiles host before Pi setup")?;
    let mut setup = cmd("python3 -B tools/pi-memory/setup_pi_memory.py --host");
    setup.arg(&host);
    if local_projects(home) {
        if !supported(platform, &host)? {
            return Err(
                "Cannot import Pi projects. Check the host and ~/.config/dotfiles/notes-sync."
                    .into(),
            );
        }
        // Full install already refreshed notes in the GitHub stage.
        if !installing {
            validate(&home.join("notes"))?;
            access_notes(runner, platform, Access::Import)?;
        }
        setup.arg("--import-local");
    }
    runner.check(&mut setup)?;
    Ok(host)
}

#[derive(PartialEq)]
enum Access {
    Probe,
    Pull,
    Import,
}

fn access_notes(runner: &Runner, platform: &Platform, mode: Access) -> Result<()> {
    let notes = platform.home.join("notes");
    let args = if mode == Access::Probe {
        "git ls-remote --exit-code origin refs/heads/main"
    } else {
        if !output(&mut git(&notes, "git diff --cached --name-only"))?.is_empty() {
            return Err("Resolve staged changes in ~/notes before importing Pi memory.".into());
        }
        "git fetch --no-tags origin refs/heads/main"
    };
    let mut access = git(&notes, args);
    access
        .env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes")
        .env("LC_ALL", "C");
    let result = access.output()?;
    if !result.status.success() {
        let error = String::from_utf8_lossy(&result.stderr).to_ascii_lowercase();
        if ![
            "repository not found",
            "permission denied (publickey",
            "authentication failed",
            "could not read username",
            "could not read password",
        ]
        .iter()
        .any(|msg| error.contains(msg))
        {
            return Err("Could not reach notes on origin/main. Check the network and Git remote. No login attempted.".into());
        }
        if mode == Access::Import {
            return Err(
                "Cannot access notes. Run dotfiles install notes to set up GitHub access.".into(),
            );
        }
        github::connect(runner, platform, false)?;
        runner.check(&mut access)?;
    }
    if mode != Access::Probe {
        runner.check(&mut git(
            &notes,
            "git merge --ff-only --no-autostash --no-overwrite-ignore FETCH_HEAD",
        ))?;
    }
    Ok(())
}

fn validate(notes: &Path) -> Result<()> {
    if !notes.join(".git").is_dir()
        || output(&mut git(notes, "git branch --show-current"))? != "main"
    {
        return Err("Expected a ~/notes checkout on main. Nothing moved.".into());
    }
    if !github::expected_origin(notes, "notes")? {
        return Err("Expected yiminllin/notes as the only origin destination.".into());
    }
    Ok(())
}

fn supported(platform: &Platform, name: &str) -> Result<bool> {
    match (platform.os, host::scheduler(name)) {
        (Os::Mac, Some(Scheduler::Launchd))
        | (Os::Debian | Os::Fedora, Some(Scheduler::Systemd | Scheduler::Tmux)) => (),
        _ => return Ok(false),
    }
    for file in ["host", "notes-sync"] {
        let path = platform.home.join(".config/dotfiles").join(file);
        if path.try_exists()? && fs::read_to_string(path)?.trim() != name {
            return Ok(false);
        }
    }
    Ok(true)
}

pub fn sync_now(runner: &Runner, platform: &Platform) -> Result<()> {
    let home = &platform.home;
    let host = host::current(home)?.ok_or("Set the dotfiles host first")?;
    if !supported(platform, &host)? || !home.join(".config/dotfiles/notes-sync").is_file() {
        return Err("Check the host and enable notes sync with dotfiles install notes".into());
    }
    validate(&home.join("notes"))?;
    runner.progress.syncing("Syncing notes");
    runner.check(&mut cmd("python3 -B tools/notes-sync/notes_sync.py --now"))?;
    runner.progress.done("Notes", "synced");
    Ok(())
}

// Prepare before Stow creates the host's memory directory. Enable only after installation.
pub fn prepare(runner: &Runner, platform: &Platform, full: bool) -> Result<Option<String>> {
    let home = &platform.home;
    let name = host::current(home)?.ok_or("Set the dotfiles host first")?;
    if !supported(platform, &name)? {
        return Ok(None);
    }
    if !home
        .join("dotfiles/tools/notes-sync/notes_sync.py")
        .is_file()
    {
        return Err("Notes sync requires ~/dotfiles/tools/notes-sync/notes_sync.py".into());
    }
    let notes = home.join("notes");
    if !notes.try_exists()? && !notes.is_symlink() {
        github::connect(runner, platform, true)?;
        runner.progress.record("GitHub: notes cloned");
        return Ok(Some(name));
    }
    validate(&notes)?;
    if (full && local_projects(home))
        || output(&mut git(&notes, "git status --porcelain"))?.is_empty()
    {
        access_notes(runner, platform, Access::Pull)?;
        runner.progress.record("GitHub: notes fetched");
    } else {
        access_notes(runner, platform, Access::Probe)?;
        runner.progress.record("GitHub: notes access verified");
        runner
            .progress
            .warning("Local changes in ~/notes. Skipping pull.");
    }
    Ok(Some(name))
}

pub fn enable(runner: &Runner, home: &Path, name: &str) -> Result<()> {
    validate(&home.join("notes"))?;
    let config = home.join(".config/dotfiles");
    fs::create_dir_all(&config)?;
    for file in ["host", "notes-sync"] {
        let path = config.join(file);
        if !path.try_exists()? {
            writeln!(fs::File::create_new(path)?, "{name}")?;
        } else if fs::read_to_string(path)?.trim() != name {
            return Err("Host or notes sync setting changed during setup".into());
        }
    }
    runner
        .progress
        .prompt(|| println!("Enabling automatic notes commits and pushes on {name}."));
    let repo = home.join("dotfiles");
    match host::scheduler(name).ok_or("Unsupported notes host")? {
        Scheduler::Systemd => {
            runner.check(
                cmd("systemctl --user link")
                    .arg(repo.join("tools/notes-sync/systemd/notes-sync.service"))
                    .arg(repo.join("tools/notes-sync/systemd/notes-sync.timer")),
            )?;
            runner.check(&mut cmd("systemctl --user daemon-reload"))?;
            runner.check(&mut cmd("systemctl --user enable --now notes-sync.timer"))?;
            let user = output(&mut cmd("id -un"))?;
            let linger = output(
                cmd("loginctl show-user")
                    .arg(&user)
                    .args(["-p", "Linger", "--value"]),
            )?;
            if linger == "no" {
                runner.progress.prompt(|| {
                    println!("Enabling lingering so all your user services can run without login.");
                    command::inherited(cmd("loginctl enable-linger").arg(user))
                })?;
            }
        }
        Scheduler::Tmux => {
            // Future servers start the watcher from .tmux.conf.
            if cmd("tmux has-session").output()?.status.success() {
                runner.check(
                    cmd("tmux run-shell -b")
                        .arg("python3 -B ~/dotfiles/tools/notes-sync/notes_sync.py --watch"),
                )?;
            }
        }
        Scheduler::Launchd => {
            let dir = home.join("Library/LaunchAgents");
            fs::create_dir_all(&dir)?;
            let plist = dir.join("local.notes-sync.plist");
            let source = repo.join("tools/notes-sync/launchd/local.notes-sync.plist");
            if !plist.try_exists()? {
                symlink(&source, &plist)?;
            } else if plist.canonicalize()? != source.canonicalize()? {
                return Err("Existing notes LaunchAgent points elsewhere".into());
            }
            let domain = format!("gui/{}", output(&mut cmd("id -u"))?);
            if !cmd("launchctl print")
                .arg(format!("{domain}/local.notes-sync"))
                .output()?
                .status
                .success()
            {
                runner.check(cmd("launchctl bootstrap").arg(domain).arg(plist))?;
            }
        }
    }
    Ok(())
}
