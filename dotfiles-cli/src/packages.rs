use crate::command::{self, cmd, output, Runner};
use crate::manifest::{Manifest, System};
use crate::Result;
use std::{env, fs, os::unix::fs::PermissionsExt, path::PathBuf, process::Command};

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

    pub fn install(&self, runner: &Runner, package: Package) -> Result<()> {
        match package {
            Package::System(names) => {
                let mut installer = match self.os {
                    Os::Debian => cmd("sudo apt-get install -y"),
                    Os::Fedora => cmd("sudo dnf install -y"),
                    Os::Mac => cmd("brew install"),
                };
                runner.check(installer.args(names))
            }
            Package::Cask(names) => install_casks(runner, names),
            Package::Cargo(name) => runner.check(cmd("rustup run stable cargo install").arg(name)),
            Package::CargoLocal(path) => runner.check(
                cmd("rustup run stable cargo install --locked --path")
                    .arg(self.repo.join(path))
                    .arg("--root")
                    .arg(self.home.join(".cargo")),
            ),
            Package::Go(name) => {
                let target = go_bin()?.join(tool_name(name));
                if target.is_symlink() || target.try_exists()? {
                    let module = name.split('@').next().unwrap();
                    let owned = output(cmd("go version -m").arg(&target)).is_ok_and(|info| {
                        info.lines()
                            .any(|line| line.trim() == format!("path\t{module}"))
                    });
                    if target.is_symlink() || !owned {
                        return Err(
                            format!("Refusing to replace unmanaged {}", target.display()).into(),
                        );
                    }
                }
                runner.check(cmd("go install").arg(name))
            }
            Package::Uv(name) => runner.check(cmd("uv tool install --upgrade").arg(name)),
        }
    }

    // Record each success immediately so a retry resumes at the failed tool.
    pub fn install_cached<'a>(
        &self,
        runner: &Runner,
        key: &str,
        names: &'a [String],
        package: fn(&'a str) -> Package<'a>,
    ) -> Result<()> {
        let cache = env::var_os("DOTFILES_CACHE_DIR")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| self.home.join(".cache/dotfiles"));
        let stamp = cache.join(format!("{key}.json"));
        let force = env::var("DOTFILES_RUN_ONCHANGE_FORCE").as_deref() == Ok("1");
        let mut installed: Vec<String> = fs::read(&stamp)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        installed.retain(|name| names.contains(name));
        fs::create_dir_all(cache)?;
        let mut skipped = 0;
        for (i, name) in names.iter().enumerate() {
            let tool = package(name);
            let binary = tool_name(name);
            let path = match tool {
                Package::Cargo(_) => env::var_os("CARGO_HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| self.home.join(".cargo"))
                    .join("bin"),
                Package::Go(_) => go_bin()?,
                _ => env::var_os("UV_TOOL_BIN_DIR")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| self.home.join(".local/bin")),
            };
            if !force && installed.contains(name) && find(path.join(binary)).is_some() {
                skipped += 1;
                continue;
            }
            let label = name.rsplit('/').next().unwrap();
            runner.progress.tool(label, i, names.len());
            self.install(runner, tool)?;
            if !installed.contains(name) {
                installed.push(name.clone());
            }
            fs::write(&stamp, serde_json::to_vec(&installed)?)?;
        }
        if skipped == names.len() {
            runner.progress.cached();
        }
        Ok(())
    }
}

pub fn install_group(runner: &Runner, platform: &Platform, packages: &System) -> Result<()> {
    let names = match platform.os {
        Os::Debian => &packages.apt,
        Os::Fedora => &packages.dnf,
        Os::Mac => &packages.brew,
    };
    let has_casks = platform.os == Os::Mac && !packages.cask.is_empty();
    if names.is_empty() && !has_casks {
        return Err("no packages configured for this platform".into());
    }
    if !names.is_empty() {
        platform.install(runner, Package::System(names))?;
    }
    if has_casks {
        platform.install(runner, Package::Cask(&packages.cask))?;
    }
    if platform.os == Os::Debian {
        for name in &packages.optional_apt {
            if platform
                .install(runner, Package::System(std::slice::from_ref(name)))
                .is_err()
            {
                runner
                    .progress
                    .warning(format_args!("Skipped optional {name}"));
            }
        }
    }
    Ok(())
}

fn go_bin() -> Result<PathBuf> {
    let dirs = output(&mut cmd("go env GOBIN GOPATH"))?;
    let (bin, path) = dirs
        .split_once('\n')
        .ok_or("Missing Go install directory")?;
    if !bin.is_empty() {
        return Ok(bin.into());
    }
    Ok(env::split_paths(path)
        .next()
        .ok_or("Missing GOPATH")?
        .join("bin"))
}

fn tool_name(spec: &str) -> &str {
    let name = spec.rsplit('/').next().unwrap().split('@').next().unwrap();
    match name {
        "ripgrep" => "rg",
        "fd-find" => "fd",
        "git-delta" => "delta",
        "du-dust" => "dust",
        "tree-sitter-cli" => "tree-sitter",
        "visidata" => "vd",
        _ => name,
    }
}

fn install_casks(runner: &Runner, names: &[String]) -> Result<()> {
    let installed = output(&mut cmd("brew list --cask -1"))?;
    for (i, name) in names.iter().enumerate() {
        runner.progress.tool(name, i, names.len());
        let upgrade = installed.lines().any(|cask| cask == name);
        let action = if upgrade { "upgrade" } else { "install" };
        let mut brew = cmd("brew");
        brew.args([action, "--cask", name]);
        runner.run(&mut brew, command::inherited, |tail| {
            if upgrade || !existing_font(name, tail) {
                return false;
            }
            runner
                .progress
                .warning(format_args!("Skipped {name}: font already exists"));
            true
        })?;
    }
    Ok(())
}

// Only ignore a collision for the requested font, never a download or permission failure.
fn existing_font(name: &str, tail: &str) -> bool {
    name.starts_with("font-")
        && tail
            .lines()
            .rev()
            .find(|line| line.starts_with("Error:"))
            .is_some_and(|line| {
                line.starts_with(&format!(
                    "Error: {name}: It seems there is already a Font at "
                ))
            })
}

#[test]
fn only_skip_the_conflicting_font() {
    // SETUP: Homebrew found a manually installed font.
    let name = "font-ioskeley-mono-term-nerd-font";
    let collision =
        format!("Error: {name}: It seems there is already a Font at '/Library/Fonts/Bold.ttf'.");
    // TEST: Recognize the exact cask collision.
    assert!(existing_font(name, &collision));
    // VERIFY: Other casks and later failures still stop the install.
    assert!(!existing_font("font-commit-mono-nerd-font", &collision));
    assert!(!existing_font(name, "Error: download failed"));
    assert!(!existing_font(
        name,
        &format!("{collision}\nError: permission denied")
    ));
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

fn update_one(runner: &Runner, label: &str, command: &mut Command) -> Result<()> {
    runner.progress.current(label);
    runner.check(command)
}

pub fn update(runner: &Runner, platform: &Platform, manifest: &Manifest) -> Result<()> {
    match platform.os {
        Os::Debian => {
            update_one(runner, "APT package index", &mut cmd("sudo apt-get update"))?;
            update_one(
                runner,
                "Debian packages",
                &mut cmd("sudo apt-get upgrade -y"),
            )?;
        }
        Os::Fedora => update_one(runner, "Fedora packages", &mut cmd("sudo dnf upgrade -y"))?,
        Os::Mac => {
            update_one(runner, "Homebrew package index", &mut cmd("brew update"))?;
            update_one(runner, "Homebrew packages", &mut cmd("brew upgrade"))?;
            update_one(runner, "Homebrew cleanup", &mut cmd("brew cleanup"))?;
        }
    }
    update_one(runner, "Rust", &mut cmd("rustup update"))?;
    for package in &manifest.tools.go {
        runner.progress.current(format_args!("Go tool {package}"));
        platform.install(runner, Package::Go(package))?;
    }
    for package in &manifest.tools.cargo {
        runner
            .progress
            .current(format_args!("Cargo tool {package}"));
        platform.install(runner, Package::Cargo(package))?;
    }
    if find("uv").is_some() {
        update_one(runner, "UV tools", &mut cmd("uv tool upgrade --all"))?;
    }
    if find("fnm").is_some() {
        update_one(runner, "Node LTS", &mut cmd("fnm install --lts"))?;
    }
    update_one(runner, "Pi", &mut pi()?)?;
    let tpm = platform.home.join(".tmux/plugins/tpm/bin/update_plugins");
    if tpm.is_file() {
        update_one(runner, "tmux plugins", Command::new(tpm).arg("all"))?;
    }
    Ok(())
}
