//! Personal GitHub access for the two workspace repositories only.
use crate::command::{cmd, inherited, output, Runner};
use crate::packages::Platform;
use crate::Result;
use std::{
    fs,
    io::{self, IsTerminal},
    path::Path,
    process::Command,
};

const OWNER: &str = "yiminllin";
const PERSONAL: &str = "gh-personal";
const HELPER: &str = "credential.https://github.com.helper";
const NOTES_URL: &str = "https://github.com/yiminllin/notes.git";

pub fn git(repo: &Path, args: &'static str) -> Command {
    let mut git = cmd(args);
    git.current_dir(repo).env("GIT_TERMINAL_PROMPT", "0");
    git
}

pub fn expected_origin(repo: &Path, name: &str) -> Result<bool> {
    for args in [
        "git remote get-url --all origin",
        "git remote get-url --push --all origin",
    ] {
        let url = output(&mut git(repo, args))?;
        let url = url.strip_suffix(".git").unwrap_or(&url);
        if ![
            "git@github.com:",
            "git@github-personal:",
            "ssh://git@github.com/",
            "https://github.com/",
        ]
        .iter()
        .any(|prefix| url == format!("{prefix}{OWNER}/{name}"))
        {
            return Ok(false);
        }
    }
    Ok(true)
}

fn gh(home: &Path, profile: &str, args: &'static str) -> Command {
    let mut gh = cmd(args);
    for key in ["GH_TOKEN", "GITHUB_TOKEN", "GH_HOST"] {
        gh.env_remove(key);
    }
    if !profile.is_empty() {
        gh.env("GH_CONFIG_DIR", home.join(".config").join(profile));
    }
    gh
}

fn personal_profile(runner: &Runner, home: &Path) -> Result<&'static str> {
    let user = |profile| {
        output(&mut gh(
            home,
            profile,
            "gh api user --hostname github.com --jq .login",
        ))
    };
    // Reuse the old notes-only profile or an existing personal default login.
    for profile in [PERSONAL, "gh-notes", ""] {
        if user(profile).is_ok_and(|name| name == OWNER) {
            return Ok(profile);
        }
    }
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("Personal GitHub access required. Run setup in a terminal.".into());
    }
    // A failed account lookup alone is not a reason to start OAuth.
    if !cmd("curl -q -fsS --max-time 10 -o /dev/null https://api.github.com/")
        .output()?
        .status
        .success()
    {
        return Err("Cannot reach GitHub. Check your network and retry.".into());
    }
    let config = home.join(".config").join(PERSONAL);
    fs::create_dir_all(&config)?;
    let directory = config.canonicalize()?;
    for repo in [home.join("dotfiles"), home.join("notes")] {
        if repo
            .canonicalize()
            .is_ok_and(|path| directory.starts_with(path))
        {
            return Err("Keep the personal GitHub CLI config outside the repositories.".into());
        }
    }
    runner.progress.prompt(|| {
        println!(
            "Sign in as {OWNER} for notes and dotfiles. Your default GitHub login stays unchanged."
        );
        inherited(
            gh(
                home,
                PERSONAL,
                "gh auth login --hostname github.com --web --git-protocol https",
            )
            .env("GIT_CONFIG_GLOBAL", config.join("gitconfig")),
        )
    })?;
    if user(PERSONAL).as_deref().ok() != Some(OWNER) {
        return Err("Expected yiminllin. Repository settings were not changed.".into());
    }
    Ok(PERSONAL)
}

fn configure(repo: &Path, url: &str, helper: &str) -> Result<()> {
    // Reset inherited helpers for GitHub in this checkout, not in global Git config.
    output(git(repo, "git config --local --add").args([HELPER, ""]))?;
    output(git(repo, "git config --local --add").args([HELPER, helper]))?;
    output(git(repo, "git remote set-url origin").arg(url))?;
    // An explicit push URL takes precedence over the fetch URL.
    if git(repo, "git config --local --get remote.origin.pushurl")
        .output()?
        .status
        .success()
    {
        output(git(repo, "git remote set-url --push origin").arg(url))?;
    }
    Ok(())
}

pub fn connect(runner: &Runner, platform: &Platform, clone: bool) -> Result<()> {
    let home = &platform.home;
    let notes = home.join("notes");
    let dotfiles = &platform.repo;
    let manage_dotfiles = *dotfiles == home.join("dotfiles")
        && dotfiles.join(".git").is_dir()
        && expected_origin(dotfiles, "dotfiles").unwrap_or(false);
    let profile = personal_profile(runner, home)?;
    for name in ["notes", "dotfiles"] {
        if name == "dotfiles" && !manage_dotfiles {
            continue;
        }
        let mut check = gh(home, profile, "gh api");
        check.arg(format!("repos/{OWNER}/{name}")).args([
            "--hostname",
            "github.com",
            "--jq",
            ".permissions.push",
        ]);
        if !output(&mut check).is_ok_and(|value| value == "true") {
            return Err(format!("Cannot verify {OWNER} write access to {name}. Repository settings were not changed.").into());
        }
    }
    let prefix = if profile.is_empty() {
        String::new()
    } else {
        format!(r#"GH_CONFIG_DIR="$HOME/.config/{profile}" "#)
    };
    let helper = format!("!unset GH_TOKEN GITHUB_TOKEN GH_HOST; {prefix}gh auth git-credential");
    if clone {
        runner.check(
            cmd("git clone --branch main -c credential.https://github.com.helper= -c")
                .env("GIT_TERMINAL_PROMPT", "0")
                .arg(format!("{HELPER}={helper}"))
                .arg(NOTES_URL)
                .arg(notes),
        )?;
    } else {
        configure(&notes, NOTES_URL, &helper)?;
    }
    if manage_dotfiles {
        configure(
            dotfiles,
            "https://github.com/yiminllin/dotfiles.git",
            &helper,
        )?;
    }
    Ok(())
}
