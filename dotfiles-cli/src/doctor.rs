use crate::{
    host::{self, Scheduler},
    manifest::Manifest,
    packages::{find, Platform},
    Result, Setup,
};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

#[derive(Default)]
pub struct Report {
    verbose: bool,
    progress: crate::progress::Progress,
    details: Vec<String>,
    counts: Vec<(&'static str, usize, usize)>,
}

impl Report {
    fn section(&mut self, name: &'static str) {
        if self.verbose {
            self.progress.current(name);
            self.details.push(format!("\n{name}"));
        }
        self.counts.push((name, 0, 0));
    }

    fn check(&mut self, ok: bool, detail: impl std::fmt::Display) {
        let (_, passed, total) = self.counts.last_mut().unwrap();
        *total += 1;
        *passed += usize::from(ok);
        if self.verbose {
            self.details
                .push(format!("  {} {detail}", if ok { "✓" } else { "✗" }));
        }
    }

    pub fn summary(self) -> ExitCode {
        self.progress.clear();
        for line in self.details {
            println!("{line}");
        }
        let mut checks = 0;
        let mut errors = 0;
        for (name, passed, total) in self.counts {
            if self.verbose || passed != total {
                println!("  {name:<18} {passed}/{total}");
            }
            checks += total;
            errors += total - passed;
        }
        println!("Health: {}/{} checks passed", checks - errors, checks);
        if errors == 0 {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }
}

fn check_commands(report: &mut Report, home: &Path, minimal: bool, manifest: &Manifest) {
    let mut commands: Vec<_> = manifest.doctor.common.iter().collect();
    if !minimal {
        commands.extend(&manifest.doctor.full);
    }
    report.section("Executables");
    for name in commands {
        let mut found = find(name);
        // The Linux installer puts Kitty outside PATH.
        if name == "kitty" && found.is_none() {
            found = find(home.join(".local/kitty.app/bin/kitty"));
        }
        match found {
            Some(path) => report.check(true, format_args!("{name:<20} {}", path.display())),
            None => report.check(false, format_args!("{name:<20} missing")),
        }
    }
}

fn check_pi(report: &mut Report, repo: &Path) -> Result<()> {
    // Test a new Fish process, not the PATH that fnm gave bootstrap.
    let temp = env::var_os("FNM_MULTISHELL_PATH").map(|dir| PathBuf::from(dir).join("bin"));
    let path = env::var_os("PATH").unwrap_or_default();
    let clean = env::split_paths(&path).filter(|dir| Some(dir) != temp.as_ref());
    let settings: serde_json::Value =
        serde_json::from_slice(&fs::read(repo.join("pi/.pi/agent/settings.json"))?)?;
    let provider = settings["defaultProvider"]
        .as_str()
        .ok_or("Missing Pi default provider")?;
    let result = Command::new("fish")
        .args([
            "-c",
            "command pi auth check --no-refresh --provider $argv[1]",
            provider,
        ])
        .env_remove("FNM_MULTISHELL_PATH")
        .env("PATH", env::join_paths(clean)?)
        .output();
    let ready = result.as_ref().is_ok_and(|out| out.status.success());
    report.check(ready, "Pi credentials configured in a new Fish shell");
    let status = match result.ok().and_then(|out| out.status.code()) {
        Some(0) => "credentials configured",
        Some(1) => "login needed",
        Some(2) => "invalid authentication state",
        _ => "unavailable in a new Fish shell",
    };
    report.details.push(format!("Pi ({provider}): {status}"));
    Ok(())
}

fn check_links(report: &mut Report, home: &Path, repo: &Path, config_root: &Path, minimal: bool) {
    report.section("Config links");
    let mut check = |base: &Path, package: &str, file: &str| {
        let expected = base.join(package).join(file);
        // Stow can link a whole directory instead of individual files.
        match home.join(file).canonicalize() {
            Ok(path) if path == expected => {
                report.check(true, format_args!("~/{file} → {}", path.display()))
            }
            Ok(path) => report.check(
                false,
                format_args!(
                    "~/{file} → {} (expected {})",
                    path.display(),
                    expected.display()
                ),
            ),
            Err(err) => report.check(
                false,
                format_args!("~/{file}: {err} (expected {})", expected.display()),
            ),
        }
    };
    for (package, file) in Setup::LINKS {
        check(config_root, package, file);
    }
    check(config_root, "nvim", ".config/nvim/nvim-pack-lock.json");
    check(repo, "paper", ".config/paper/fish.fish");
    if !minimal {
        check(repo, "kitty", ".config/kitty/kitty.conf");
        check(repo, "pi", ".pi/agent/APPEND_SYSTEM.md");
    }
}

fn check_plugins(
    report: &mut Report,
    home: &Path,
    config_root: &Path,
    minimal: bool,
) -> Result<()> {
    let mut data = env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"));
    if minimal {
        data.push("dotfiles-lightweight");
    }
    let packages = data.join("nvim/site/pack/core/opt");
    let lock = fs::read(config_root.join("nvim/.config/nvim/nvim-pack-lock.json"))?;
    let lock: serde_json::Value = serde_json::from_slice(&lock)?;
    let plugins = lock["plugins"]
        .as_object()
        .ok_or("invalid Neovim lockfile")?;
    report.section("Neovim plugins");
    for (name, plugin) in plugins {
        let expected = plugin["rev"].as_str().ok_or("missing plugin revision")?;
        let output = Command::new("git")
            .arg("--git-dir")
            .arg(packages.join(name).join(".git"))
            .args(["rev-parse", "--verify", "HEAD"])
            .output();
        let revision = output
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok());
        let actual = revision.as_deref().map(str::trim).unwrap_or("unavailable");
        if actual == expected {
            report.check(true, format_args!("{name:<28} {actual:.10}"));
        } else {
            report.check(
                false,
                format_args!("{name:<28} {actual} (expected {expected})"),
            );
        }
    }
    if !minimal {
        report.section("tmux plugins");
        for file in ["tpm/tpm", "vim-tmux-navigator/vim-tmux-navigator.tmux"] {
            let path = home.join(".tmux/plugins").join(file);
            report.check(path.is_file(), path.display());
        }
    }
    Ok(())
}

fn check_notes(report: &mut Report, home: &Path, host: &str) {
    let config = home.join(".config/dotfiles");
    let enabled = fs::read_to_string(config.join("notes-sync")).unwrap_or_default();
    if matches!(enabled.trim(), "" | "disabled") {
        report.details.push("Notes sync: disabled".into());
        return;
    }
    report.section("Notes sync");
    let scheduler = host::scheduler(host);
    let label = match scheduler {
        Some(Scheduler::Systemd) => "systemd",
        Some(Scheduler::Tmux) => "tmux",
        Some(Scheduler::Launchd) => "launchd",
        None => "unknown",
    };
    report.details.push(format!(
        "Notes sync: configured for {} ({label})",
        enabled.trim()
    ));
    let matches = enabled.trim() == host
        && fs::read_to_string(config.join("host")).is_ok_and(|name| name.trim() == host);
    report.check(matches, format!("Configured for {host}"));
    let path = home
        .join(".local/state/notes-sync")
        .join(host)
        .join("status.json");
    let status: serde_json::Value = fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let recent = fs::metadata(path)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|age| age.as_secs() < 13 * 3600));
    let last = status["last_sync"].as_str();
    report.check(
        recent && last.is_some(),
        format!("Last sync: {}", last.unwrap_or("never")),
    );
    if let Some(error) = status["error"].as_str() {
        report.check(false, error);
    }
    if let Some(copies) = status["conflicts"].as_array() {
        for copy in copies.iter().filter_map(|v| v.as_str()) {
            if home.join("notes").join(copy).is_file() {
                report.details.push(format!("  Preserved conflict: {copy}"));
            }
        }
    }
    if scheduler == Some(Scheduler::Systemd) {
        let last = status["last_consolidation"].as_str();
        report.check(
            last.is_some(),
            format!("Last proposal check: {}", last.unwrap_or("never")),
        );
    }
}

pub fn run(
    platform: &Platform,
    setup: Setup,
    manifest: &Manifest,
    verbose: bool,
) -> Result<Report> {
    let Platform { home, repo, .. } = platform;
    let minimal = setup == Setup::Minimal;
    let config_root = if minimal {
        repo.join("lightweight")
    } else {
        repo.to_owned()
    };
    let mut report = Report {
        verbose,
        ..Report::default()
    };
    report.details.push(format!(
        "Setup: {}",
        if minimal { "minimal" } else { "full" }
    ));
    match crate::host::current(home) {
        Ok(Some(name)) => {
            report.details.push(format!("Host: {name}"));
            check_notes(&mut report, home, &name);
        }
        Ok(None) => report
            .details
            .push("Host: not configured (~/.config/dotfiles/host)".into()),
        Err(err) => report.details.push(format!("Host: invalid ({err})")),
    }
    check_commands(&mut report, home, minimal, manifest);
    if !minimal {
        check_pi(&mut report, repo)?;
    }
    check_links(&mut report, home, repo, &config_root, minimal);
    check_plugins(&mut report, home, &config_root, minimal)?;
    Ok(report)
}
