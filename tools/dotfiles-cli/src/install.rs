mod tools;

use crate::command::{cmd, Runner};
use crate::manifest::Manifest;
use crate::packages::{find, install_group, Os, Package, Platform};
use crate::{config::Config, doctor, host, notes, td_status, Result, Setup};
use std::{env, fs, os::unix::fs::DirBuilderExt, path::PathBuf, process::ExitCode};
pub use tools::{language_servers, prepend};

#[derive(Clone, Copy, PartialEq)]
pub enum Install<'a> {
    Full,
    Minimal,
    Notes,
    Optional(&'a str),
}

struct Installer<'a> {
    target: Install<'a>,
    runner: Runner,
    platform: &'a Platform,
    manifest: &'a Manifest,
    build: PathBuf,
    notes_host: Option<String>,
    health: Option<doctor::Report>,
}

type Stage = (&'static str, fn(&mut Installer<'_>) -> Result<()>);

const SYSTEM: Stage = ("System packages", system);
const PREPARE_NOTES: Stage = ("GitHub & private notes", prepare_notes);
const ENABLE_NOTES: Stage = ("Notes sync", enable_notes);

impl Install<'_> {
    fn stages(self) -> &'static [Stage] {
        match self {
            Self::Full => &[
                SYSTEM,
                ("Node.js & npm", tools::node),
                ("Pi setup & Claude Code", tools::install_pi),
                PREPARE_NOTES,
                ("Terminal & fonts", tools::desktop),
                ("Language runtimes", tools::languages),
                ("Go tools", go_tools),
                ("Rust tools", rust_tools),
                ("Python tools", python_tools),
                ("Local tools", tools::build_local),
                ("Configuration & Pi memory", configure),
                ("Neovim & language servers", neovim),
                ("tmux plugins", tools::tmux_plugins),
                ENABLE_NOTES,
                ("TD status services", enable_td_status),
                ("Health check", health),
            ],
            Self::Minimal => &[SYSTEM, ("fzf & config", minimal)],
            Self::Notes => &[PREPARE_NOTES, ENABLE_NOTES],
            Self::Optional(_) => &[("Optional packages", optional)],
        }
    }
}

pub fn install(
    runner: Runner,
    platform: &Platform,
    manifest: &Manifest,
    target: Install,
    requested_host: Option<&str>,
) -> Result<ExitCode> {
    let home = &platform.home;
    let label = match target {
        Install::Optional(name) => {
            if !manifest.optional.contains_key(name) {
                return Err(format!("unknown optional group: {name}").into());
            }
            name.to_owned()
        }
        _ => {
            host::setup(home, requested_host)?;
            host::current(home)?.ok_or("Missing host")?
        }
    };
    let mut installer = Installer {
        target,
        runner,
        platform,
        manifest,
        build: env::temp_dir().join(format!("dotfiles-{}", std::process::id())),
        notes_host: None,
        health: None,
    };
    let needs_build = matches!(target, Install::Full | Install::Minimal);
    if needs_build {
        // Keep shared directories from being folded into a single Stow package.
        fs::create_dir_all(home.join(".config"))?;
        fs::DirBuilder::new().mode(0o700).create(&installer.build)?;
    }
    let result = installer.run(&label);
    // Clean up on failure too, but report the stage error first.
    let cleanup = needs_build.then(|| fs::remove_dir_all(&installer.build));
    result?;
    cleanup.transpose()?;
    Ok(installer
        .health
        .map_or(ExitCode::SUCCESS, doctor::Report::summary))
}

impl Installer<'_> {
    fn run(&mut self, label: &str) -> Result<()> {
        let stages = self.target.stages();
        self.runner
            .progress
            .begin(label, stages.iter().map(|(name, _)| *name).collect());
        for (_, run) in stages {
            let result = run(self);
            self.runner.progress.end_stage(result.is_ok());
            result?;
        }
        Ok(())
    }
}

fn neovim(ctx: &mut Installer) -> Result<()> {
    language_servers(&ctx.runner)
}

fn health(ctx: &mut Installer) -> Result<()> {
    ctx.health = Some(doctor::run(ctx.platform, Setup::Full, ctx.manifest, false)?);
    Ok(())
}

fn go_tools(ctx: &mut Installer) -> Result<()> {
    ctx.platform
        .install_cached(&ctx.runner, "go-tools", &ctx.manifest.tools.go, Package::Go)
}

fn rust_tools(ctx: &mut Installer) -> Result<()> {
    ctx.platform.install_cached(
        &ctx.runner,
        "cargo-tools",
        &ctx.manifest.tools.cargo,
        Package::Cargo,
    )
}

fn python_tools(ctx: &mut Installer) -> Result<()> {
    ctx.platform
        .install_cached(&ctx.runner, "uv-tools", &ctx.manifest.tools.uv, Package::Uv)
}

fn optional(ctx: &mut Installer) -> Result<()> {
    let Install::Optional(name) = ctx.target else {
        unreachable!()
    };
    let packages = &ctx.manifest.optional[name];
    let platform = ctx.platform;
    let runner = &ctx.runner;
    if platform.os == Os::Debian && !packages.apt.is_empty() {
        runner.check(&mut cmd("sudo apt-get update"))?;
    }
    install_group(runner, platform, packages)
}

fn system(ctx: &mut Installer) -> Result<()> {
    let (runner, platform, build, manifest) = (&ctx.runner, ctx.platform, &ctx.build, ctx.manifest);
    let setup = if ctx.target == Install::Minimal {
        Setup::Minimal
    } else {
        Setup::Full
    };
    let home = &platform.home;
    fs::create_dir_all(home.join(".local/bin"))?;
    match platform.os {
        Os::Debian => {
            if setup == Setup::Full {
                tools::debian_nvim(runner, home, build, false)?;
            }
            runner.check(&mut cmd("sudo apt-get update"))?;
            if setup == Setup::Full {
                runner.check(&mut cmd(
                    "sudo apt-get install -y software-properties-common",
                ))?;
            }
        }
        Os::Fedora => runner.check(&mut cmd("sudo dnf makecache --refresh"))?,
        Os::Mac => tools::homebrew(runner)?,
    }
    install_group(runner, platform, manifest.system(setup))?;
    if platform.os == Os::Debian && setup == Setup::Minimal {
        tools::debian_nvim(runner, home, build, true)?;
    }
    runner
        .check(
            cmd("nvim --headless -u NONE -i NONE")
                .args(["+if !has(\"nvim-0.12\") | cquit | endif", "+qa"]),
        )
        .map_err(|_| "Neovim 0.12 or newer is required".into())
}

fn prepare_notes(installer: &mut Installer) -> Result<()> {
    installer.notes_host = notes::prepare(
        &installer.runner,
        installer.platform,
        installer.target == Install::Full,
    )?;
    if installer.target == Install::Notes && installer.notes_host.is_none() {
        return Err("Notes sync is disabled or the host does not match this platform. Check ~/.config/dotfiles.".into());
    }
    Ok(())
}

fn enable_notes(installer: &mut Installer) -> Result<()> {
    if let Some(name) = &installer.notes_host {
        notes::enable(&installer.runner, &installer.platform.home, name)?;
    }
    Ok(())
}

fn enable_td_status(ctx: &mut Installer) -> Result<()> {
    td_status::enable(&ctx.runner, ctx.platform)
}

fn configure(installer: &mut Installer) -> Result<()> {
    let runner = &installer.runner;
    let platform = installer.platform;
    Config::Install(Setup::Full).apply(runner, platform, installer.manifest)?;
    if platform.os == Os::Fedora {
        runner.check(
            cmd("sudo ln -sfn")
                .arg(platform.repo.join("hardware/keyd/default.conf"))
                .arg("/etc/keyd/default.conf"),
        )?;
    }
    Ok(())
}

fn minimal(ctx: &mut Installer) -> Result<()> {
    let (runner, home) = (&ctx.runner, &ctx.platform.home);
    tools::fzf(runner, home)?;
    Config::Install(Setup::Minimal).apply(runner, ctx.platform, ctx.manifest)?;
    if find("delta").is_some() {
        runner.check(&mut cmd("git config --global core.pager delta"))?;
    }
    Ok(())
}
