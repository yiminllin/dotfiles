mod command;
mod doctor;
mod github;
mod host;
mod install;
mod manifest;
mod notes;
mod packages;
mod progress;
mod stow;

use std::{
    env,
    path::Path,
    process::{Command, ExitCode},
};

use command::{cmd, Runner};
use install::Install;
use manifest::Manifest;
use packages::Platform;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const USAGE: &str =
    "usage: dotfiles doctor | restow [pi] | install [--minimal] [--host NAME] | install notes | install GROUP | update | sync";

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

    fn detect(platform: &Platform) -> Result<Self> {
        let Platform { home, repo, .. } = platform;
        for (package, file) in Self::LINKS {
            let Ok(active) = home.join(file).canonicalize() else {
                continue;
            };
            if active == repo.join(package).join(file) {
                return Ok(Self::Full);
            }
            if active == repo.join("lightweight").join(package).join(file) {
                return Ok(Self::Minimal);
            }
        }
        Err("no Neovim, Fish or tmux config links to this checkout".into())
    }
}

fn run(command: &mut Command) -> Result<ExitCode> {
    let status = command
        .status()
        .map_err(|err| format!("{command:?}: {err}"))?;
    Ok(ExitCode::from(status.code().unwrap_or(1) as u8))
}

fn restow(runner: &Runner, home: &Path, setup: Setup, manifest: &Manifest) -> Result<ExitCode> {
    if setup == Setup::Full && manifest.stow.full.iter().any(|name| name == "pi") {
        notes::setup_pi_memory(runner, home, false)?;
    }
    stow::restow(runner, home, setup, manifest)
}

fn sync(runner: &Runner, platform: &Platform) -> Result<ExitCode> {
    let home = &platform.home;
    if home.join("dotfiles").canonicalize()? != platform.repo {
        return Err("sync requires the ~/dotfiles checkout".into());
    }
    let setup = Setup::detect(platform)?;
    runner.progress.current("Pulling dotfiles");
    runner.check(&mut cmd("git pull --ff-only"))?;
    let manifest = Manifest::load()?;
    runner.progress.current("Config links");
    let status = restow(runner, home, setup, &manifest)?;
    if status != ExitCode::SUCCESS {
        return Ok(status);
    }

    if setup == Setup::Full {
        runner.progress.current("CLI tools");
        install::local_tools(runner, platform, &manifest)?;
        runner.progress.current("Language servers");
        install::language_servers(runner)?;
    }

    runner.progress.current("Neovim plugins");
    sync_nvim(runner, home)?;
    if cmd("tmux list-sessions")
        .output()
        .is_ok_and(|out| out.status.success())
    {
        runner.progress.current("tmux config");
        runner.check(cmd("tmux source-file").arg(home.join(".tmux.conf")))?;
    }
    runner.progress.clear();
    println!("Dotfiles synced");
    Ok(ExitCode::SUCCESS)
}

fn sync_nvim(runner: &Runner, home: &Path) -> Result<()> {
    let app = env::var_os("NVIM_APPNAME")
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "nvim".into());
    let config = env::var_os("XDG_CONFIG_HOME")
        .filter(|p| !p.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| home.join(".config"))
        .join(app);
    if config.join("nvim-pack-lock.json").is_file() {
        runner.check(
            cmd("nvim --headless -i NONE -u")
                .arg(config.join("init.lua"))
                .args(["-l", "scripts/sync_nvim_packages.lua"]),
        )?;
    }
    Ok(())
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
        return sync(&runner, &platform);
    }
    let manifest = Manifest::load()?;
    match args.as_slice() {
        ["doctor"] => {
            return Ok(
                doctor::run(&platform, Setup::detect(&platform)?, &manifest, true)?.summary(),
            )
        }
        ["restow", "pi"] => {
            runner.progress.current("Pi links");
            notes::setup_pi_memory(&runner, home, false)?;
            return stow::restow_pi(home);
        }
        ["restow"] => {
            runner.progress.current("Config links");
            return restow(&runner, home, Setup::detect(&platform)?, &manifest);
        }
        ["install", args @ ..] => {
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
