use crate::command::{cmd, Runner};
use crate::{manifest::Manifest, run, Result, Setup};
use std::{env, fs, path::Path, process::ExitCode};

fn link_pi_memory(runner: &Runner, home: &Path) -> Result<()> {
    let host = crate::host::current(home)?.ok_or("Set the dotfiles host before Pi setup")?;
    runner.check(cmd("python3 scripts/setup_pi_memory.py --host").arg(host))
}

pub fn restow_pi(runner: &Runner, home: &Path) -> Result<ExitCode> {
    link_pi_memory(runner, home)?;
    run(cmd("stow --no-folding --restow --target")
        .arg(home)
        .arg("pi"))
}

fn mounted_gitconfig(home: &Path) -> bool {
    cmd("mountpoint -q")
        .arg(home.join(".gitconfig"))
        .status()
        .is_ok_and(|s| s.success())
}

pub fn restow(runner: &Runner, home: &Path, setup: Setup, manifest: &Manifest) -> Result<ExitCode> {
    let mut stow = cmd("stow --target");
    stow.arg(home);
    if setup == Setup::Minimal {
        // Restore both .config entries before Stow can fold the directory into Paper.
        let status = run(cmd("stow --restow --dir lightweight --target")
            .arg(home)
            .args(&manifest.stow.minimal))?;
        if status != ExitCode::SUCCESS {
            return Ok(status);
        }
        return run(stow.args(["--restow", "paper"]));
    }
    if manifest.stow.full.iter().any(|name| name == "pi") {
        link_pi_memory(runner, home)?;
    }
    if mounted_gitconfig(home) {
        stow.arg(r"--ignore=^\.gitconfig$");
    }
    // Add missing packages before Stow 2.3 can fold a partially linked .config.
    stow.args(&manifest.stow.full);
    runner.check(&mut stow)?;
    run(stow.arg("--restow"))
}

pub fn install_minimal(runner: &Runner, home: &Path, manifest: &Manifest) -> Result<()> {
    for package in &manifest.stow.minimal {
        if !Path::new("lightweight").join(package).is_dir() {
            return Err(format!("missing lightweight/{package}").into());
        }
    }
    for file in [".config/fish", ".config/nvim", ".tmux.conf"] {
        let path = home.join(file);
        if path.is_symlink() {
            fs::remove_file(path)?;
        } else if path.exists() {
            let backup = home.join(format!("{file}.bak.{}", std::process::id()));
            move_to_backup(&path, &backup)?;
        }
    }
    runner.check(
        cmd("stow -d lightweight -t")
            .arg(home)
            .args(&manifest.stow.minimal),
    )?;
    runner.check(cmd("stow -t").arg(home).arg("paper"))
}

fn move_to_backup(path: &Path, dest: &Path) -> Result<()> {
    if dest.try_exists()? || dest.is_symlink() {
        return Err(format!("backup already exists: {}", dest.display()).into());
    }
    fs::create_dir_all(dest.parent().unwrap())?;
    fs::rename(path, dest)?;
    Ok(())
}

// Stop at symlinks: descending through a folded Stow link would edit the repo.
fn backup(runner: &Runner, source: &Path, target: &Path, dest: &Path, repo: &Path) -> Result<()> {
    // Pi memory setup owns this link, not Stow.
    if source == Path::new("pi/.pi/agent/hermes-memory-config.json") {
        return Ok(());
    }
    if target.is_symlink() {
        if target.canonicalize().is_ok_and(|p| p.starts_with(repo)) {
            fs::remove_file(target)?;
            return Ok(());
        }
    } else if !target.try_exists()? {
        return Ok(());
    } else if source.is_dir() && !source.is_symlink() && target.is_dir() {
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            let name = entry.file_name();
            backup(
                runner,
                &entry.path(),
                &target.join(&name),
                &dest.join(name),
                repo,
            )?;
        }
        return Ok(());
    }
    move_to_backup(target, dest)?;
    runner.warning(format_args!(
        "Backed up {} to {}",
        target.display(),
        dest.display()
    ));
    Ok(())
}

pub fn install_full(runner: &Runner, home: &Path, manifest: &Manifest) -> Result<()> {
    if manifest.stow.full.iter().any(|name| name == "pi") {
        link_pi_memory(runner, home)?;
    }
    let repo = env::current_dir()?;
    let date = cmd("date +%Y%m%d-%H%M%S").output()?;
    let stamp = String::from_utf8(date.stdout)?;
    let backups =
        home.join(".dotfiles-backups")
            .join(format!("{}-{}", stamp.trim(), std::process::id()));
    let mounted = mounted_gitconfig(home);
    for package in &manifest.stow.full {
        let mut stow = cmd("stow -t");
        stow.arg(home);
        if package == "git" && mounted {
            stow.arg(r"--ignore=^\.gitconfig$");
        }
        for entry in fs::read_dir(package)? {
            let entry = entry?;
            let name = entry.file_name();
            if (package == "paper" && name != ".config") || (mounted && name == ".gitconfig") {
                continue;
            }
            backup(
                runner,
                &entry.path(),
                &home.join(&name),
                &backups.join(name),
                &repo,
            )?;
        }
        // TPM installs plugins beside the stowed files, not inside the checkout.
        if package == "tmux" {
            fs::create_dir_all(home.join(".tmux/plugins"))?;
        }
        runner.check(stow.arg(package))?;
    }
    Ok(())
}
