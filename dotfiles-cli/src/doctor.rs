mod report;
use crate::{
    command::{cmd, output},
    github,
    host::{self, Scheduler},
    manifest::Manifest,
    packages::{find, Platform},
    Result, Setup,
};
pub use report::Report;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn check_commands(report: &mut Report, home: &Path, minimal: bool, manifest: &Manifest) {
    let mut commands: Vec<_> = manifest.doctor.common.iter().collect();
    if !minimal {
        commands.extend(&manifest.doctor.full);
    }
    let total = commands.len();
    let mut errors = vec![];
    for name in commands {
        let mut found = find(name);
        // The Linux installer puts Kitty outside PATH.
        if name == "kitty" && found.is_none() {
            found = find(home.join(".local/kitty.app/bin/kitty"));
        }
        if found.is_none() {
            errors.push(format!("{name}: missing from PATH"));
        }
    }
    report.group(
        "Executables",
        total,
        errors,
        "→ Check PATH or rerun ./bootstrap",
    );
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
            "command pi auth check --no-refresh --json --provider $argv[1]",
            provider,
        ])
        .env_remove("FNM_MULTISHELL_PATH")
        .env("PATH", env::join_paths(clean)?)
        .output();
    let label = format!("Pi login ({provider})");
    match result {
        Ok(out) if out.status.success() => report.check(&label, true, ""),
        Ok(out) if out.status.code() == Some(1) => {
            let status: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
            if status["reason"] == "credentials_not_configured" {
                report.check(&label, false, "Login needed");
                report.detail(&format!("→ pi auth login {provider} --no-browser"));
            } else {
                report.check(
                    &label,
                    false,
                    status["reason"].as_str().unwrap_or("Check failed"),
                );
                report.detail(&format!(
                    "→ pi auth check --provider {provider} --no-refresh --json"
                ));
            }
        }
        _ => {
            report.check(&label, false, "Check failed in Fish");
            report.detail(&format!(
                "→ fish -c 'pi auth check --provider {provider} --no-refresh --json'"
            ));
        }
    }
    Ok(())
}

fn check_links(report: &mut Report, home: &Path, repo: &Path, config_root: &Path, minimal: bool) {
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
    for (package, file) in Setup::LINKS {
        check(config_root, package, file);
    }
    check(config_root, "nvim", ".config/nvim/nvim-pack-lock.json");
    check(repo, "paper", ".config/paper/fish.fish");
    if !minimal {
        check(repo, "kitty", ".config/kitty/kitty.conf");
        check(repo, "pi", ".pi/agent/APPEND_SYSTEM.md");
    }
    report.group("Config links", total, errors, "→ dotfiles restow");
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
    let mut errors = vec![];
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
        if actual != expected {
            errors.push(format!("{name}: {actual:.10} (expected {expected:.10})"));
        }
    }
    report.group("Neovim plugins", plugins.len(), errors, "→ dotfiles sync");
    if !minimal {
        let files = ["tpm/tpm", "vim-tmux-navigator/vim-tmux-navigator.tmux"];
        let missing = files
            .iter()
            .filter(|file| !home.join(".tmux/plugins").join(file).is_file())
            .map(|file| format!("Missing ~/.tmux/plugins/{file}"))
            .collect();
        report.group(
            "tmux plugins",
            files.len(),
            missing,
            "→ In tmux, press prefix + I",
        );
    }
    Ok(())
}

fn check_scheduler(report: &mut Report, scheduler: Scheduler) {
    let uid = output(&mut cmd("id -u")).unwrap_or_default();
    let (label, running, repair) = match scheduler {
        Scheduler::Launchd => (
            "launchd",
            output(cmd("launchctl print").arg(format!("gui/{uid}/local.notes-sync"))).is_ok(),
            "→ dotfiles install notes",
        ),
        Scheduler::Tmux => (
            "tmux watcher",
            output(
                cmd("pgrep -u")
                    .arg(uid)
                    .args(["-f", r"/dotfiles/scripts/notes_sync\.py --watch$"]),
            )
            .is_ok(),
            "→ Start tmux, then run dotfiles install notes",
        ),
        Scheduler::Systemd => {
            let linger = output(
                cmd("loginctl show-user")
                    .arg(uid)
                    .args(["-p", "Linger", "--value"]),
            )
            .is_ok_and(|v| v == "yes");
            report.check(
                "User lingering",
                linger,
                if linger { "" } else { "Not enabled" },
            );
            if !linger {
                report.detail("→ dotfiles install notes");
            }
            (
                "systemd timer",
                output(&mut cmd("systemctl --user is-active notes-sync.timer"))
                    .is_ok_and(|s| s == "active"),
                "→ dotfiles install notes",
            )
        }
    };
    if running {
        report.check("Scheduler", true, label);
    } else {
        report.check("Scheduler", false, &format!("{label} inactive"));
        report.detail(repair);
    }
}

fn check_notes(report: &mut Report, home: &Path, scheduler: Scheduler, state: &serde_json::Value) {
    let notes = home.join("notes");
    let tasks = notes.join("todo");
    if tasks.is_dir() && !tasks.is_symlink() {
        report.check("Task storage", true, "");
    } else {
        report.check("Task storage", false, "Expected ~/notes/todo");
    }
    if let Some(reason) = state["repository"].as_str() {
        report.check("Repository", false, reason);
        report.detail("→ git -C ~/notes status");
    } else if github::expected_origin(&notes, "notes").unwrap_or(false) {
        let changes = state["changes"].as_u64().unwrap_or_default();
        report.check("GitHub remote", true, "yiminllin/notes");
        if changes > 0 {
            report.detail(&format!("Local files awaiting sync: {changes}"));
        }
    } else {
        report.check("GitHub remote", false, "Expected yiminllin/notes");
        report.detail("→ Check the fetch and push destinations for origin");
    }
    for (key, label) in [
        ("last_sync", "Last successful sync"),
        ("last_consolidation", "Last proposal check"),
    ] {
        if key == "last_consolidation" && scheduler != Scheduler::Systemd {
            continue;
        }
        let recent = state[key]["recent"] == true;
        report.check(
            label,
            recent,
            state[key]["time"].as_str().unwrap_or("Never recorded"),
        );
        if !recent {
            report.detail("Check the scheduler and ~/.local/state/notes-sync/<host>/status.json");
        }
    }
    if let Some(next) = state["next"].as_str() {
        report.info("Next scheduled sync", next);
    }
    if let Some(error) = state["error"].as_str() {
        report.check("Last run", false, error);
    }
    if state["pending"] == true {
        report.warn("Pending push", "Not published");
    }
    if let Some(copies) = state["conflicts"].as_array() {
        for path in copies.iter().filter_map(|v| v.as_str()) {
            report.warn("Preserved conflict", "Review local copy");
            report.detail(&format!("~/notes/{path}"));
        }
    }
}

fn workspace(report: &mut Report, platform: &Platform, host: &str) -> Result<()> {
    let home = &platform.home;
    let config = home.join(".config/dotfiles");
    let marker = config.join("notes-sync");
    let setting = fs::read_to_string(&marker);
    let scheduler = host::scheduler(host);
    let active = setting.as_ref().is_ok_and(|s| s.trim() == host) && scheduler.is_some();
    let mut probe = cmd("python3 -B");
    probe
        .arg(platform.repo.join("scripts/workspace_health.py"))
        .arg(host);
    if active {
        probe.arg("notes");
    }
    let data = probe
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok())
        .unwrap_or_default();
    if scheduler.is_some() || marker.exists() {
        report.section("activity", "recurring", "Notes sync");
        match (setting, scheduler) {
            (Ok(s), _) if s.trim() == "disabled" => report.detail("Disabled by configuration"),
            (Err(e), _) if e.kind() == std::io::ErrorKind::NotFound => {
                report.warn("Automatic sync", "Not configured");
                report.detail("→ dotfiles install notes");
            }
            (_, Some(s)) if active => {
                if !fs::read_to_string(config.join("host")).is_ok_and(|s| s.trim() == host) {
                    report.check("Host file", false, "Does not match active host");
                }
                check_scheduler(report, s);
                if data["notes"].is_object() {
                    check_notes(report, home, s, &data["notes"]);
                } else {
                    report.check("Sync status", false, "Cannot read workspace state");
                }
            }
            _ => report.check(
                "Sync configuration",
                false,
                "Check ~/.config/dotfiles/notes-sync",
            ),
        }
    }
    report.section("workspace", "desk", "Pi & memory");
    check_pi(report, &platform.repo)?;
    if let Some(memory) = data["memory"].as_object() {
        for (label, error) in memory {
            if let Some(reason) = error.as_str() {
                report.check(label, false, "Check storage");
                report.detail(reason);
            } else {
                report.check(label, true, "");
            }
        }
        if memory.values().any(|e| !e.is_null()) {
            report.detail("→ Check ~/notes, close Pi and rerun ./bootstrap");
        }
    } else {
        report.check("Pi memory", false, "Cannot inspect workspace");
    }
    Ok(())
}

pub fn run(
    platform: &Platform,
    setup: Setup,
    manifest: &Manifest,
    standalone: bool,
) -> Result<Report> {
    let Platform { home, repo, .. } = platform;
    let minimal = setup == Setup::Minimal;
    let config_root = if minimal {
        repo.join("lightweight")
    } else {
        repo.to_owned()
    };
    let host = host::current(home).ok().flatten();
    let name = host.as_deref();
    let profile = if minimal { "minimal" } else { "full" };
    let mut report = Report::new(
        &format!(
            "{} · {} · {profile}",
            name.unwrap_or("No host"),
            std::env::consts::OS
        ),
        standalone,
    );
    if let Some(host) = name {
        if !minimal {
            workspace(&mut report, platform, host)?;
        }
    } else {
        report.check("Host", false, "Missing or invalid");
        report.detail("→ Check DOTFILES_HOST and ~/.config/dotfiles/host");
        if !minimal {
            check_pi(&mut report, repo)?;
        }
    }
    report.section("workspace", "shell", "Environment");
    check_commands(&mut report, home, minimal, manifest);
    check_links(&mut report, home, repo, &config_root, minimal);
    check_plugins(&mut report, home, &config_root, minimal)?;
    Ok(report)
}
