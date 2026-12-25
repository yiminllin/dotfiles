use crate::manifest::Manifest;
use crate::Result;
use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Command, Stdio},
};

#[derive(Clone, Copy, PartialEq)]
pub enum Os {
    Debian,
    Fedora,
    Mac,
}

impl Os {
    pub fn detect() -> Result<Self> {
        if cfg!(target_os = "macos") {
            return Ok(Self::Mac);
        }
        let release = fs::read_to_string("/etc/os-release")?.to_lowercase();
        if release.contains("debian") || release.contains("ubuntu") {
            Ok(Self::Debian)
        } else if release.contains("fedora") {
            Ok(Self::Fedora)
        } else {
            Err("unsupported operating system".into())
        }
    }
}

pub struct Platform {
    pub os: Os,
    pub home: PathBuf,
    pub repo: PathBuf,
}

pub enum Package<'a> {
    System(&'a [String]),
    Cask(&'a [String]),
    Cargo(&'a str),
    CargoLocal(&'a str),
    Go(&'a str),
    Uv(&'a str),
}

impl Platform {
    pub fn detect() -> Result<Self> {
        let home = env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .ok_or("HOME is not set")?;
        let repo = env::current_dir()?;
        if !repo.join("dotfiles-cli/Cargo.toml").is_file() {
            return Err("run from the dotfiles repository root".into());
        }
        Ok(Self {
            os: Os::detect()?,
            home: home.into(),
            repo,
        })
    }

    pub fn install(&self, package: Package) -> Result<()> {
        match package {
            Package::System(names) => {
                let mut installer = match self.os {
                    Os::Debian => cmd("sudo apt-get install -y"),
                    Os::Fedora => cmd("sudo dnf install -y"),
                    Os::Mac => cmd("brew install"),
                };
                check(installer.args(names))
            }
            Package::Cask(names) => check(cmd("brew install --cask").args(names)),
            Package::Cargo(name) => check(cmd("cargo install").arg(name)),
            Package::CargoLocal(path) => check(
                cmd("cargo install --locked --path")
                    .arg(self.repo.join(path))
                    .arg("--root")
                    .arg(self.home.join(".cargo")),
            ),
            Package::Go(name) => check(cmd("go install").arg(name)),
            Package::Uv(name) => check(cmd("uv tool install").arg(name)),
        }
    }

    // Cache only successful installs. Comments and other lists do not invalidate the stamp.
    pub fn install_cached<'a>(
        &self,
        key: &str,
        names: &'a [String],
        package: fn(&'a str) -> Package<'a>,
    ) -> Result<()> {
        let cache = env::var_os("DOTFILES_CACHE_DIR")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| self.home.join(".cache/dotfiles"));
        let stamp = cache.join(format!("{key}.json"));
        let list = serde_json::to_vec(names)?;
        if env::var("DOTFILES_RUN_ONCHANGE_FORCE").as_deref() != Ok("1")
            && fs::read(&stamp).is_ok_and(|old| old == list)
        {
            return Ok(());
        }
        for name in names {
            self.install(package(name))?;
        }
        fs::create_dir_all(cache)?;
        fs::write(stamp, list)?;
        Ok(())
    }
}

// Only split fixed command words. Pass paths and other values with .arg().
pub fn cmd(words: &'static str) -> Command {
    let mut words = words.split_whitespace();
    let mut command = Command::new(words.next().unwrap());
    command.args(words);
    command
}

pub fn check(command: &mut Command) -> Result<()> {
    let status = command
        .status()
        .map_err(|err| format!("{command:?}: {err}"))?;
    if !status.success() {
        return Err(format!("{command:?}: {status}").into());
    }
    Ok(())
}

pub fn find(name: impl AsRef<std::path::Path>) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .map(|dir| dir.join(&name))
        .find(|path| {
            path.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

pub fn pi() -> Result<Command> {
    if find("npm").is_none() {
        return Err("npm is required for Pi".into());
    }
    Ok(cmd(
        "npm install -g --ignore-scripts @earendil-works/pi-coding-agent",
    ))
}

fn update_one(label: &str, command: &mut Command) -> Result<()> {
    check(command.stdout(Stdio::null()))?;
    println!("Updated {label}");
    Ok(())
}

pub fn update(platform: &Platform, manifest: &Manifest) -> Result<()> {
    match platform.os {
        Os::Debian => {
            update_one("APT package index", &mut cmd("sudo apt-get update"))?;
            update_one("Debian packages", &mut cmd("sudo apt-get upgrade -y"))?;
        }
        Os::Fedora => update_one("Fedora packages", &mut cmd("sudo dnf upgrade -y"))?,
        Os::Mac => {
            update_one("Homebrew package index", &mut cmd("brew update"))?;
            update_one("Homebrew packages", &mut cmd("brew upgrade"))?;
            update_one("Homebrew cleanup", &mut cmd("brew cleanup"))?;
        }
    }
    update_one("Rust", &mut cmd("rustup update"))?;
    for package in &manifest.tools.cargo {
        update_one(
            &format!("Cargo tool {package}"),
            cmd("cargo install").arg(package),
        )?;
    }
    if find("uv").is_some() {
        update_one("UV tools", &mut cmd("uv tool upgrade --all"))?;
    }
    if find("fnm").is_some() {
        update_one("Node LTS", &mut cmd("fnm install --lts"))?;
    }
    update_one("Pi", &mut pi()?)?;
    let tpm = platform.home.join(".tmux/plugins/tpm/bin/update_plugins");
    if tpm.is_file() {
        update_one("tmux plugins", Command::new(tpm).arg("all"))?;
    }
    Ok(())
}
