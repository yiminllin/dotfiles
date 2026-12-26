//! Apply managed Pi files before Stow, then verify the selected configuration.
use crate::{
    command::{cmd, Runner},
    manifest::Manifest,
    notes,
    packages::Platform,
    stow, Result, Setup,
};
use std::path::Path;

#[derive(Clone, Copy)]
pub enum Config {
    Install(Setup),
    Restow(Setup),
    Pi,
}

impl Config {
    pub fn apply(self, runner: &Runner, platform: &Platform, manifest: &Manifest) -> Result<()> {
        let home = &platform.home;
        let installing = matches!(self, Self::Install(_));
        let profile = match self {
            Self::Pi => None,
            Self::Install(setup) | Self::Restow(setup) => Some(setup),
        };
        let pi = match profile {
            None => true,
            Some(Setup::Full) => manifest.stow.full.iter().any(|p| p == "pi"),
            Some(Setup::Minimal) => false,
        };
        let pi_host = if pi {
            Some(notes::setup_pi_memory(runner, platform, installing)?)
        } else {
            None
        };
        match self {
            Self::Install(Setup::Full) => stow::install_full(runner, home, manifest)?,
            Self::Install(Setup::Minimal) => stow::install_minimal(runner, home, manifest)?,
            Self::Restow(Setup::Full) => stow::restow_full(runner, home, manifest)?,
            Self::Restow(Setup::Minimal) => stow::stow_minimal(runner, home, manifest)?,
            Self::Pi => stow::restow_pi(runner, home)?,
        }
        // Full bootstrap runs the complete doctor after enabling the scheduler.
        if matches!(self, Self::Install(Setup::Full)) {
            return Ok(());
        }
        let (_, errors) = links(platform, profile);
        if !errors.is_empty() {
            return Err(errors.join("\n").into());
        }
        if let Some(host) = pi_host {
            runner.check(
                cmd("python3 -B scripts/workspace_health.py")
                    .arg(host)
                    .arg("verify"),
            )?;
        }
        Ok(())
    }
}

// Without a profile, verify only the Pi package.
pub fn links(platform: &Platform, profile: Option<Setup>) -> (usize, Vec<String>) {
    let Platform { home, repo, .. } = platform;
    let mut errors = vec![];
    let mut total = 0;
    let mut check = |base: &Path, package: &str, file: &str| {
        let expected = base.join(package).join(file);
        // Stow can link a whole directory instead of individual files.
        total += 1;
        if home.join(file).canonicalize().ok().as_ref() != Some(&expected) {
            errors.push(format!("~/{file} → expected {}", expected.display()));
        }
    };
    if let Some(setup) = profile {
        let root = if setup == Setup::Minimal {
            repo.join("lightweight")
        } else {
            repo.clone()
        };
        for (package, file) in Setup::LINKS {
            check(&root, package, file);
        }
        check(&root, "nvim", ".config/nvim/nvim-pack-lock.json");
        check(repo, "paper", ".config/paper/fish.fish");
        if setup == Setup::Full {
            check(repo, "kitty", ".config/kitty/kitty.conf");
        }
    }
    if profile != Some(Setup::Minimal) {
        check(repo, "pi", ".pi/agent/APPEND_SYSTEM.md");
    }
    (total, errors)
}
