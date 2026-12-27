use crate::command::{cmd, output, Runner};
use crate::{manifest::Manifest, Result};
use std::{env, fs, path::Path};

pub const FULL: &str = "stow/full";
pub const MINIMAL: &str = "stow/minimal";
pub const SHARED: &str = "stow/shared";

pub fn restow_pi(runner: &Runner, home: &Path) -> Result<()> {
    runner.check(
        cmd("stow --no-folding --restow -d stow/full --target")
            .arg(home)
            .arg("pi"),
    )
}

fn mounted_gitconfig(home: &Path) -> bool {
    cmd("mountpoint -q")
        .arg(home.join(".gitconfig"))
        .status()
        .is_ok_and(|s| s.success())
}

fn no_folding(package: &str) -> bool {
    matches!(package, "fish" | "pi")
}

pub fn restow_full(runner: &Runner, home: &Path, manifest: &Manifest) -> Result<()> {
    let (local, other): (Vec<_>, Vec<_>) = manifest.stow.full.iter().partition(|p| no_folding(p));

    if !local.is_empty() {
        runner.check(
            cmd("stow --no-folding --restow -d stow/full --target")
                .arg(home)
                .args(local),
        )?;
    }
    let mut stow = cmd("stow -d stow/full --target");
    stow.arg(home);
    if mounted_gitconfig(home) {
        stow.arg(r"--ignore=^\.gitconfig$");
    }
    // Add missing packages before Stow 2.3 can fold a partially linked .config.
    stow.args(other);
    runner.check(&mut stow)?;
    runner.check(stow.arg("--restow"))?;
    restow_paper(runner, home)
}

pub fn stow_minimal(runner: &Runner, home: &Path, manifest: &Manifest) -> Result<()> {
    // Restore both .config entries before Stow can fold the directory into Paper.
    for package in &manifest.stow.minimal {
        let mut stow = cmd("stow --restow -d stow/minimal -t");
        stow.arg(home);
        if no_folding(package) {
            stow.arg("--no-folding");
        }
        runner.check(stow.arg(package))?;
    }
    restow_paper(runner, home)
}

fn restow_paper(runner: &Runner, home: &Path) -> Result<()> {
    runner.check(
        cmd("stow --restow -d stow/shared -t")
            .arg(home)
            .arg("paper"),
    )
}

pub fn install_minimal(runner: &Runner, home: &Path, manifest: &Manifest) -> Result<()> {
    for package in &manifest.stow.minimal {
        if !Path::new(MINIMAL).join(package).is_dir() {
            return Err(format!("missing {MINIMAL}/{package}").into());
        }
    }
    for file in [".config/fish", ".config/nvim", ".tmux.conf"] {
        let path = home.join(file);
        if file == ".config/fish" && path.is_dir() && !path.is_symlink() {
            let config = path.join("config.fish");
            let repo = env::current_dir()?;
            // Only switching from the full profile needs a whole-directory backup.
            if !config
                .canonicalize()
                .is_ok_and(|p| p == repo.join("stow/full/fish/.config/fish/config.fish"))
            {
                backup(
                    runner,
                    &config,
                    &path.join(format!("config.fish.bak.{}", std::process::id())),
                    &repo,
                )?;
                continue;
            }
        }
        if path.is_symlink() {
            fs::remove_file(path)?;
        } else if path.exists() {
            let backup = home.join(format!("{file}.bak.{}", std::process::id()));
            move_to_backup(&path, &backup)?;
        }
    }
    stow_minimal(runner, home, manifest)
}

fn move_to_backup(path: &Path, dest: &Path) -> Result<()> {
    if dest.try_exists()? || dest.is_symlink() {
        return Err(format!("backup already exists: {}", dest.display()).into());
    }
    fs::create_dir_all(dest.parent().unwrap())?;
    fs::rename(path, dest)?;
    Ok(())
}

fn backup(runner: &Runner, target: &Path, dest: &Path, repo: &Path) -> Result<()> {
    if target.is_symlink() {
        if target.canonicalize().is_ok_and(|p| p.starts_with(repo)) {
            fs::remove_file(target)?;
            return Ok(());
        }
    } else if !target.try_exists()? {
        return Ok(());
    }
    move_to_backup(target, dest)?;
    runner.progress.warning(format_args!(
        "Backed up {} to {}",
        target.display(),
        dest.display()
    ));
    Ok(())
}

// Only tracked configuration can displace an existing home file. Stow handles
// untracked files itself and refuses conflicts instead of backing up runtime data.
fn backup_package(
    runner: &Runner,
    package: &Path,
    home: &Path,
    backups: &Path,
    repo: &Path,
    mounted: bool,
) -> Result<()> {
    let name = package.file_name().unwrap();
    let files = output(cmd("git ls-files -z").current_dir(package))?;
    for file in files.split_terminator('\0').map(Path::new) {
        if file == Path::new(".stow-local-ignore")
            || (name == "paper" && !file.starts_with(".config"))
            || (name == "pi"
                && matches!(
                    file.to_str(),
                    Some(".pi/agent/settings.json" | ".pi/agent/hermes-memory-config.json")
                ))
            || (mounted && file == Path::new(".gitconfig"))
            || !package.join(file).try_exists()?
        {
            continue;
        }
        // Stop at the first folded link: following it would edit the checkout.
        let mut prefix = std::path::PathBuf::new();
        for part in file {
            prefix.push(part);
            let target = home.join(&prefix);
            if prefix == file || target.is_symlink() || !target.is_dir() {
                backup(runner, &target, &backups.join(prefix), repo)?;
                break;
            }
        }
    }
    Ok(())
}

pub fn install_full(runner: &Runner, home: &Path, manifest: &Manifest) -> Result<()> {
    let repo = env::current_dir()?;
    let date = cmd("date +%Y%m%d-%H%M%S").output()?;
    let stamp = String::from_utf8(date.stdout)?;
    let backups =
        home.join(".dotfiles-backups")
            .join(format!("{}-{}", stamp.trim(), std::process::id()));
    let mounted = mounted_gitconfig(home);
    for package in &manifest.stow.full {
        let mut stow = cmd("stow -d stow/full -t");
        stow.arg(home);
        if no_folding(package) {
            stow.arg("--no-folding");
        }
        if package == "git" && mounted {
            stow.arg(r"--ignore=^\.gitconfig$");
        }
        backup_package(
            runner,
            &Path::new(FULL).join(package),
            home,
            &backups,
            &repo,
            mounted,
        )?;
        // TPM installs plugins beside the stowed files, not inside the checkout.
        if package == "tmux" {
            fs::create_dir_all(home.join(".tmux/plugins"))?;
        }
        runner.check(stow.arg(package))?;
    }
    backup_package(
        runner,
        &Path::new(SHARED).join("paper"),
        home,
        &backups,
        &repo,
        mounted,
    )?;
    restow_paper(runner, home)
}
