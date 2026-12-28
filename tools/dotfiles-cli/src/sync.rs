//! Pull once, then apply the checkout using its own version of the CLI.
use crate::{
    command::{cmd, output, Runner},
    config::Config,
    doctor, install, local,
    manifest::Manifest,
    packages::Platform,
    td_status, Result, Setup,
};
use std::{
    env,
    path::Path,
    process::{Command, ExitCode},
    time::Instant,
};

const RESUME: &str = "DOTFILES_SYNC_RESUME";

pub fn run(runner: &Runner, platform: &Platform) -> Result<ExitCode> {
    let home = &platform.home;
    if home.join("dotfiles").canonicalize()? != platform.repo {
        return Err("sync requires the ~/dotfiles checkout".into());
    }
    let setup = Setup::detect(platform)?;
    if env::var_os(RESUME).is_some() {
        env::remove_var(RESUME);
        return apply(runner, platform, setup);
    }

    let started = Instant::now();
    install::prepend(home.join(".cargo/bin"))?;
    runner.progress.syncing("Pulling dotfiles");
    let before = output(&mut cmd("git rev-parse HEAD"))?;
    runner.check(&mut cmd("git pull --ff-only"))?;
    let count = output(cmd("git rev-list --count").arg(format!("{before}..HEAD")))?;
    let summary = match count.as_str() {
        "0" => "up to date".into(),
        "1" => "1 new commit".into(),
        _ => format!("{count} new commits"),
    };
    runner.progress.done("Dotfiles", &summary);

    let status = if local::sync(runner, platform, "dotfiles-cli")? {
        let child = Command::new(home.join(".local/bin/dotfiles"))
            .arg("sync")
            .env(RESUME, "1")
            .status()?;
        ExitCode::from(child.code().unwrap_or(1) as u8)
    } else {
        apply(runner, platform, setup)?
    };
    if status == ExitCode::SUCCESS {
        runner
            .progress
            .done("Synced", &format!("{}s", started.elapsed().as_secs()));
    }
    Ok(status)
}

fn apply(runner: &Runner, platform: &Platform, setup: Setup) -> Result<ExitCode> {
    let home = &platform.home;
    let manifest = Manifest::load()?;
    runner.progress.syncing("Config links");
    Config::Restow(setup).apply(runner, platform, &manifest)?;
    runner.progress.done("Configuration", "");

    if setup == Setup::Full {
        for tool in &manifest.tools.cargo_local {
            local::sync(runner, platform, tool)?;
        }
        runner.progress.syncing("TD status services");
        td_status::enable(runner, platform)?;
        runner.progress.done("TD status services", "");
        runner.progress.syncing("Language servers");
        install::language_servers(runner)?;
        runner.progress.done("Language servers", "");
    }

    runner.progress.syncing("Neovim plugins");
    sync_nvim(runner, home)?;
    runner.progress.done("Neovim plugins", "");
    if cmd("tmux list-sessions")
        .output()
        .is_ok_and(|out| out.status.success())
    {
        runner.progress.syncing("tmux config");
        runner.check(cmd("tmux source-file").arg(home.join(".tmux.conf")))?;
        runner.progress.done("tmux", "reloaded");
    }
    Ok(doctor::run(platform, setup, &manifest, true)?.summary())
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
