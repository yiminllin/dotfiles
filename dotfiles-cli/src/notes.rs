use crate::command::{self, cmd, output, Runner};
use crate::packages::{Os, Platform};
use crate::{
    host::{self, Scheduler},
    Result,
};
use std::{
    env, fs,
    io::{self, IsTerminal, Write},
    os::unix::fs::symlink,
    path::Path,
    process::Command,
};

pub fn setup_pi_memory(runner: &Runner, home: &Path, import_local: bool) -> Result<()> {
    let host = host::current(home)?.ok_or("Set the dotfiles host before Pi setup")?;
    let mut setup = cmd("python3 scripts/setup_pi_memory.py --host");
    setup.arg(host);
    if import_local {
        setup.arg("--import-local");
    }
    runner.check(&mut setup)
}

fn clone_notes(runner: &Runner, home: &Path) -> Result<()> {
    let config = home.join(".config/dotfiles");
    let gh_config = env::var_os("GH_CONFIG_DIR")
        .map(Into::into)
        .unwrap_or_else(|| {
            env::var_os("XDG_CONFIG_HOME")
                .map(Into::into)
                .unwrap_or_else(|| home.join(".config"))
                .join("gh")
        });
    // Do not switch the work account or use its environment tokens for notes.
    let gh = |args, personal: bool| {
        let mut gh = cmd(args);
        for key in ["GH_TOKEN", "GITHUB_TOKEN", "GH_HOST"] {
            gh.env_remove(key);
        }
        if personal {
            gh.env("GH_CONFIG_DIR", home.join(".config/gh-notes"));
        }
        gh
    };
    let user = |personal| output(&mut gh("gh api user --jq .login", personal)).unwrap_or_default();
    let mut account = user(false);
    let separate =
        account != "yiminllin" && (!account.is_empty() || gh_config.join("hosts.yml").exists());
    if separate {
        account = user(true);
    }
    if account != "yiminllin" {
        if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
            return Err(
                "Private notes require a personal GitHub login. Run setup in a terminal.".into(),
            );
        }
        fs::create_dir_all(&config)?;
        runner.progress.prompt(|| {
            println!("Sign in to GitHub as yiminllin for private notes.");
            command::inherited(
                gh(
                    "gh auth login --hostname github.com --web --git-protocol https",
                    separate,
                )
                .env("GIT_CONFIG_GLOBAL", config.join("gh-gitconfig")),
            )
        })?;
        if user(separate) != "yiminllin" {
            return Err("Expected yiminllin. Notes were not cloned.".into());
        }
    }
    let prefix = if separate {
        r#"GH_CONFIG_DIR="$HOME/.config/gh-notes" "#
    } else {
        ""
    };
    let helper = format!("credential.https://github.com.helper=!unset GH_TOKEN GITHUB_TOKEN GH_HOST; {prefix}gh auth git-credential");
    runner.check(
        cmd("git clone --branch main -c credential.https://github.com.helper= -c")
            .env("GIT_TERMINAL_PROMPT", "0")
            .arg(helper)
            .arg("https://github.com/yiminllin/notes.git")
            .arg(home.join("notes")),
    )
}

fn git(notes: &Path, args: &'static str) -> Command {
    let mut git = cmd(args);
    git.current_dir(notes).env("GIT_TERMINAL_PROMPT", "0");
    git
}

fn validate(notes: &Path) -> Result<()> {
    if !notes.join(".git").is_dir()
        || output(&mut git(notes, "git branch --show-current"))? != "main"
    {
        return Err("Expected a ~/notes checkout on main. Nothing moved.".into());
    }
    for args in [
        "git remote get-url --all origin",
        "git remote get-url --push --all origin",
    ] {
        let url = output(&mut git(notes, args))?;
        let url = url.strip_suffix(".git").unwrap_or(&url);
        if !matches!(
            url,
            "git@github.com:yiminllin/notes"
                | "git@github-personal:yiminllin/notes"
                | "ssh://git@github.com/yiminllin/notes"
                | "https://github.com/yiminllin/notes"
        ) {
            return Err("Expected yiminllin/notes as the only origin destination.".into());
        }
    }
    Ok(())
}

// Prepare before Stow creates the host's memory directory. Enable only after installation.
pub fn prepare(runner: &Runner, platform: &Platform, full: bool) -> Result<Option<String>> {
    let home = &platform.home;
    let name = host::current(home)?.ok_or("Set the dotfiles host first")?;
    match (platform.os, host::scheduler(&name)) {
        (Os::Mac, Some(Scheduler::Launchd))
        | (Os::Debian | Os::Fedora, Some(Scheduler::Systemd | Scheduler::Tmux)) => (),
        _ => return Ok(None),
    }
    for file in ["host", "notes-sync"] {
        let path = home.join(".config/dotfiles").join(file);
        if path.try_exists()? && fs::read_to_string(path)?.trim() != name {
            return Ok(None);
        }
    }
    if !home.join("dotfiles/scripts/notes_sync.py").is_file() {
        return Err("Notes sync requires ~/dotfiles/scripts/notes_sync.py".into());
    }
    let notes = home.join("notes");
    if !notes.try_exists()? && !notes.is_symlink() {
        clone_notes(runner, home)?;
        runner.progress.record("GitHub: notes cloned");
        return Ok(Some(name));
    }
    validate(&notes)?;
    // A first project import needs the remote host tree, even with unrelated local edits.
    let projects = env::var_os("PI_CODING_AGENT_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| home.join(".pi/agent"))
        .join("projects-memory");
    let importing = full && projects.is_dir() && !projects.is_symlink();
    if importing || output(&mut git(&notes, "git status --porcelain"))?.is_empty() {
        if importing && !output(&mut git(&notes, "git diff --cached --name-only"))?.is_empty() {
            return Err("Resolve staged changes in ~/notes before importing Pi memory.".into());
        }
        runner.check(
            git(&notes, "git fetch --no-tags origin refs/heads/main")
                .env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes"),
        )?;
        runner.check(&mut git(
            &notes,
            "git merge --ff-only --no-autostash --no-overwrite-ignore FETCH_HEAD",
        ))?;
        runner.progress.record("GitHub: notes fetched");
    } else {
        runner
            .progress
            .record("GitHub: not checked (local changes)");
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
                    .arg(repo.join("systemd/notes-sync.service"))
                    .arg(repo.join("systemd/notes-sync.timer")),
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
                        .arg("python3 -B ~/dotfiles/scripts/notes_sync.py --watch"),
                )?;
            }
        }
        Scheduler::Launchd => {
            let dir = home.join("Library/LaunchAgents");
            fs::create_dir_all(&dir)?;
            let plist = dir.join("local.notes-sync.plist");
            let source = repo.join("launchd/local.notes-sync.plist");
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
