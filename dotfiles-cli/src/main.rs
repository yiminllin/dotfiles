mod doctor;
mod host;
mod install;
mod manifest;
mod packages;
mod stow;

use std::{
    env,
    path::Path,
    process::{Command, ExitCode},
};

use manifest::Manifest;
use packages::{check, cmd, Platform};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const USAGE: &str =
    "usage: dotfiles doctor | restow [pi] | install [--minimal] [--host NAME] | install GROUP | update | sync";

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

fn sync(platform: &Platform) -> Result<ExitCode> {
    let home = &platform.home;
    if home.join("dotfiles").canonicalize()? != platform.repo {
        return Err("sync requires the ~/dotfiles checkout".into());
    }
    let setup = Setup::detect(platform)?;
    check(&mut cmd("git pull --ff-only"))?;
    let manifest = Manifest::load()?;
    let status = stow::restow(home, setup, &manifest)?;
    if status != ExitCode::SUCCESS {
        return Ok(status);
    }

    if setup == Setup::Full {
        install::local_tools(platform, &manifest)?;
        install::language_servers()?;
    }

    sync_nvim(home)?;
    if cmd("tmux list-sessions")
        .output()
        .is_ok_and(|out| out.status.success())
    {
        check(cmd("tmux source-file").arg(home.join(".tmux.conf")))?;
    }
    println!("Dotfiles synced");
    Ok(ExitCode::SUCCESS)
}

fn sync_nvim(home: &Path) -> Result<()> {
    let app = env::var_os("NVIM_APPNAME")
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "nvim".into());
    let config = env::var_os("XDG_CONFIG_HOME")
        .filter(|p| !p.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| home.join(".config"))
        .join(app);
    if config.join("nvim-pack-lock.json").is_file() {
        check(
            cmd("nvim --headless -i NONE -u")
                .arg(config.join("init.lua"))
                .args(["-l", "scripts/sync_nvim_packages.lua"]),
        )?;
    }
    Ok(())
}

fn main() -> Result<ExitCode> {
    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let platform = Platform::detect()?;
    let home = &platform.home;
    if args == ["sync"] {
        return sync(&platform);
    }
    let manifest = Manifest::load()?;
    match args.as_slice() {
        ["doctor"] => return doctor::run(&platform, Setup::detect(&platform)?, &manifest),
        ["restow", "pi"] => return stow::restow_pi(home),
        ["restow"] => return stow::restow(home, Setup::detect(&platform)?, &manifest),
        ["install", name] if !name.starts_with('-') => {
            let group = manifest
                .optional
                .get(*name)
                .ok_or_else(|| format!("unknown optional group: {name}"))?;
            install::optional(&platform, group)?;
        }
        ["install"] | ["install", "--host", _] => {
            host::setup(home, args.get(2).copied())?;
            install::install(&platform, Setup::Full, &manifest)?;
            // Plugins and the first scheduled sync may still be pending.
            if doctor::run(&platform, Setup::Full, &manifest)? != ExitCode::SUCCESS {
                eprintln!("Install complete. Review the doctor report above.");
            }
        }
        ["install", "--minimal"] | ["install", "--minimal", "--host", _] => {
            host::setup(home, args.get(3).copied())?;
            install::install(&platform, Setup::Minimal, &manifest)?;
        }
        ["update"] => {
            if Setup::detect(&platform)? != Setup::Full {
                return Err("package updates require the full setup".into());
            }
            packages::update(&platform, &manifest)?;
        }
        _ => return Err(USAGE.into()),
    }
    Ok(ExitCode::SUCCESS)
}
