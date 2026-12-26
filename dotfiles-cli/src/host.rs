use crate::Result;
use std::{
    env, fs,
    io::{self, IsTerminal, Write},
    path::Path,
};

const FILE: &str = ".config/dotfiles/host";

#[derive(Clone, Copy, PartialEq)]
pub enum Scheduler {
    Systemd,
    Tmux,
    Launchd,
}

pub fn scheduler(host: &str) -> Option<Scheduler> {
    match host {
        "home-fedora" => Some(Scheduler::Systemd),
        "work-fs" => Some(Scheduler::Tmux),
        "home-mac" | "work-mac" => Some(Scheduler::Launchd),
        _ => None,
    }
}

fn validate(name: &str) -> Result<()> {
    if name == "events" {
        return Err("events is reserved for the legacy td log".into());
    }
    for part in name.split('-') {
        if part.is_empty()
            || !part
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        {
            return Err("use lowercase letters and digits separated by single hyphens".into());
        }
    }
    Ok(())
}

pub fn current(home: &Path) -> Result<Option<String>> {
    let path = home.join(FILE);
    let name = if let Ok(name) = env::var("DOTFILES_HOST") {
        name
    } else if path.try_exists()? {
        fs::read_to_string(path)?.trim_end_matches('\n').to_owned()
    } else {
        return Ok(None);
    };
    validate(&name)?;
    Ok(Some(name))
}

pub fn setup(home: &Path, requested: Option<&str>) -> Result<()> {
    if let Some(name) = current(home)? {
        if requested.is_some_and(|value| value != name) {
            return Err(format!("host is already {name}; check DOTFILES_HOST or ~/{FILE}").into());
        }
        return Ok(());
    }

    let mut input = String::new();
    let name = match requested {
        Some(name) => name,
        None if io::stdin().is_terminal() => {
            eprint!("Host (work-mac, work-fs, home-mac, home-fedora or custom): ");
            io::stderr().flush()?;
            io::stdin().read_line(&mut input)?;
            input.trim()
        }
        None => return Err("specify --host NAME for a new non-interactive install".into()),
    };
    validate(name)?;
    fs::create_dir_all(home.join(".config/dotfiles"))?;
    writeln!(fs::File::create_new(home.join(FILE))?, "{name}")?;
    Ok(())
}
