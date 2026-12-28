mod command;
mod config;
mod doctor;
mod github;
mod host;
mod install;
mod local;
mod manifest;
mod notes;
mod packages;
mod progress;
mod stow;
mod sync;
mod td_status;

use std::{env, process::ExitCode};

use command::Runner;
use config::Config;
use install::Install;
use manifest::Manifest;
use packages::Platform;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const USAGE: &str =
    "usage: dotfiles doctor | restow [pi] | install [--minimal] [--host NAME] | install notes | install GROUP | update | sync [notes]";

#[derive(Clone, Copy, PartialEq)]
enum Setup {
    Full,
    Minimal,
}

impl Setup {
    // Detection order matters when switching between setups.
    const LINKS: [(&'static str, &'static str); 3] = [
        ("nvim", ".config/nvim/init.lua"),
        ("fish", ".config/fish/config.fish"),
        ("tmux", ".tmux.conf"),
    ];

    fn stow_dir(self) -> &'static str {
        match self {
            Self::Full => stow::FULL,
            Self::Minimal => stow::MINIMAL,
        }
    }

    fn detect(platform: &Platform) -> Result<Self> {
        let Platform { home, repo, .. } = platform;
        for (package, file) in Self::LINKS {
            let active = home.join(file).canonicalize().ok();
            for setup in [Self::Full, Self::Minimal] {
                if active.as_ref() == Some(&repo.join(setup.stow_dir()).join(package).join(file)) {
                    return Ok(setup);
                }
            }
        }
        Err("no Neovim, Fish or tmux config links to this checkout".into())
    }
}

fn main() -> ExitCode {
    execute().unwrap_or_else(|error| {
        progress::error(error);
        ExitCode::FAILURE
    })
}

fn execute() -> Result<ExitCode> {
    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let platform = Platform::detect()?;
    let home = &platform.home;
    let command = args.first().copied().ok_or(USAGE)?;
    let runner = match command {
        "install" | "sync" | "update" => Runner::logged(home, command)?,
        _ => Runner::default(),
    };
    if args == ["sync"] {
        return sync::run(&runner, &platform);
    }
    if args == ["sync", "notes"] {
        notes::sync_now(&runner, &platform)?;
        return Ok(ExitCode::SUCCESS);
    }
    let manifest = Manifest::load()?;
    match args.as_slice() {
        ["doctor"] => {
            return Ok(
                doctor::run(&platform, Setup::detect(&platform)?, &manifest, true)?.summary(),
            )
        }
        ["restow", "pi"] => Config::Pi.apply(&runner, &platform, &manifest)?,
        ["restow"] => {
            Config::Restow(Setup::detect(&platform)?).apply(&runner, &platform, &manifest)?
        }
        ["install", args @ ..] => {
            if env::var_os("DOTFILES_CLI_BUILT").is_some() {
                env::remove_var("DOTFILES_CLI_BUILT");
                local::record_cli(&platform)?;
            }
            let (target, requested_host) = match args {
                [] | ["--host", _] => (Install::Full, args.get(1).copied()),
                ["--minimal"] | ["--minimal", "--host", _] => {
                    (Install::Minimal, args.get(2).copied())
                }
                ["notes"] => (Install::Notes, None),
                [name] if !name.starts_with('-') => (Install::Optional(name), None),
                _ => return Err(USAGE.into()),
            };
            if install::install(runner, &platform, &manifest, target, requested_host)?
                != ExitCode::SUCCESS
            {
                eprintln!("Installed with unresolved checks. Run dotfiles doctor for details.");
                return Ok(ExitCode::FAILURE);
            }
        }
        ["update"] => {
            if Setup::detect(&platform)? != Setup::Full {
                return Err("package updates require the full setup".into());
            }
            packages::update(&runner, &platform, &manifest)?;
            runner.progress.clear();
        }
        _ => return Err(USAGE.into()),
    }
    eprintln!("{command} complete");
    Ok(ExitCode::SUCCESS)
}
