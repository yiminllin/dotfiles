use crate::command::{cmd, Runner};
use crate::manifest::{Manifest, System};
use crate::packages::{find, pi, Os, Package, Platform};
use crate::{doctor, host, notes, stow, Result, Setup};
use std::{
    env, fs,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
};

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
                ("Node.js & npm", node),
                ("Pi installation & login", install_pi),
                PREPARE_NOTES,
                ("Terminal & fonts", desktop),
                ("Language runtimes", languages),
                ("Go tools", go_tools),
                ("Rust tools", rust_tools),
                ("Python tools", python_tools),
                ("Local tools", build_local),
                ("Configuration & Pi memory", configure),
                ("Neovim & language servers", neovim),
                ("tmux plugins", tmux_plugins),
                ENABLE_NOTES,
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

fn prepend(dir: impl AsRef<Path>) -> Result<()> {
    let path = env::var_os("PATH").unwrap_or_default();
    let dirs = std::iter::once(dir.as_ref().to_owned()).chain(env::split_paths(&path));
    env::set_var("PATH", env::join_paths(dirs)?);
    Ok(())
}

fn curl() -> Command {
    cmd("curl --proto =https --tlsv1.2 -fsSL --retry 3 --retry-max-time 60 --connect-timeout 15")
}

fn download(url: &str) -> Result<Vec<u8>> {
    let output = curl().arg(url).output()?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(format!("download failed: {url}: {}", detail.trim()).into());
    }
    Ok(output.stdout)
}

fn upstream(runner: &Runner, url: &str, shell: &mut Command) -> Result<()> {
    use std::io::Write;
    let script = download(url)?;
    runner.run(
        shell,
        |shell| {
            let mut child = shell.stdin(Stdio::piped()).spawn()?;
            let written = child.stdin.take().unwrap().write_all(&script);
            let status = child.wait()?;
            written?;
            if !status.success() {
                return Err(format!("{url}: {status}").into());
            }
            Ok(())
        },
        |_| false,
    )
}

fn debian_nvim(runner: &Runner, home: &Path, build: &Path, minimal: bool) -> Result<()> {
    let arch = match env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" if minimal => "arm64",
        _ => return Err("unsupported Debian architecture".into()),
    };
    let name = format!("nvim-linux-{arch}");
    let url = format!("https://github.com/neovim/neovim/releases/latest/download/{name}.tar.gz");
    let archive = build.join(format!("{name}.tar.gz"));
    runner.check(curl().arg(url).arg("-o").arg(&archive))?;
    let mut remove = cmd("sudo rm -rf /opt/nvim-linux-x86_64");
    if minimal {
        remove.args(["/opt/nvim-linux64", "/opt/nvim-linux-arm64"]);
    }
    runner.check(&mut remove)?;
    runner.check(cmd("sudo tar -C /opt -xzf").arg(&archive))?;
    fs::remove_file(archive)?;
    let bin = format!("/opt/{name}/bin");
    if !minimal {
        return prepend(bin);
    }
    let local = home.join(".local/bin");
    let nvim = find(format!("{bin}/nvim")).ok_or("Neovim missing after extraction")?;
    runner.check(cmd("ln -sf").arg(nvim).arg(local.join("nvim")))?;
    for (source, name) in [("fdfind", "fd"), ("batcat", "bat")] {
        if let (Some(path), None) = (find(source), find(name)) {
            runner.check(cmd("ln -sf").arg(path).arg(local.join(name)))?;
        }
    }
    prepend(local)
}

fn install_group(runner: &Runner, platform: &Platform, packages: &System) -> Result<()> {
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
                runner.warning(format_args!("Skipped optional {name}"));
            }
        }
    }
    Ok(())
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
                debian_nvim(runner, home, build, false)?;
            }
            runner.check(&mut cmd("sudo apt-get update"))?;
            if setup == Setup::Full {
                runner.check(&mut cmd(
                    "sudo apt-get install -y software-properties-common",
                ))?;
            }
        }
        Os::Fedora => runner.check(&mut cmd("sudo dnf makecache --refresh"))?,
        Os::Mac => {
            if find("brew").is_none() {
                let script =
                    download("https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh")?;
                runner.prompt(cmd("/bin/bash -c").arg(String::from_utf8(script)?))?;
            }
            prepend("/usr/local/bin")?;
            prepend("/opt/homebrew/bin")?;
        }
    }
    install_group(runner, platform, manifest.system(setup))?;
    if platform.os == Os::Debian && setup == Setup::Minimal {
        debian_nvim(runner, home, build, true)?;
    }
    runner
        .check(
            cmd("nvim --headless -u NONE -i NONE")
                .args(["+if !has(\"nvim-0.12\") | cquit | endif", "+qa"]),
        )
        .map_err(|_| "Neovim 0.12 or newer is required".into())
}

fn fzf(runner: &Runner, home: &Path) -> Result<()> {
    let dir = home.join(".fzf");
    if dir.join(".git").is_dir() {
        runner.check(cmd("git -C").arg(&dir).args(["pull", "--ff-only"]))?;
    } else if dir.exists() || dir.is_symlink() {
        return Err("~/.fzf is not a Git checkout".into());
    } else {
        runner.check(cmd("git clone --depth 1 https://github.com/junegunn/fzf.git").arg(&dir))?;
    }
    runner.check(Command::new(dir.join("install")).args(["--all", "--no-update-rc"]))?;
    prepend(dir.join("bin"))
}

fn desktop_link(runner: &Runner, home: &Path, name: &str, target: &Path) -> Result<()> {
    let link = home.join(".local/bin").join(name);
    if !link.is_symlink() && !link.try_exists()? {
        std::os::unix::fs::symlink(target, link)?;
        return Ok(());
    }
    let old = link
        .read_link()
        .map_err(|_| format!("Refusing to replace {}", link.display()))?;
    if old == target {
        return Ok(());
    }
    // Only tmux changes its install prefix when the upstream revision changes.
    if name != "tmux" || !old.starts_with(home.join(".local/opt")) || !old.ends_with("bin/tmux") {
        return Err(format!("Unmanaged link: {}", link.display()).into());
    }
    runner.check(cmd("ln -sfn").arg(target).arg(link))
}

fn desktop(ctx: &mut Installer) -> Result<()> {
    let (runner, home, os, build) = (&ctx.runner, &ctx.platform.home, ctx.platform.os, &ctx.build);
    runner.progress.item("Checking tmux", None);
    let output = cmd("git ls-remote --exit-code https://github.com/tmux/tmux.git HEAD").output()?;
    let rev = String::from_utf8(output.stdout)?;
    let rev = rev
        .split_whitespace()
        .next()
        .ok_or("missing tmux revision")?;
    if !output.status.success() || rev.len() != 40 || !rev.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid tmux revision".into());
    }
    let prefix = home.join(format!(".local/opt/tmux-{}", &rev[..12]));
    let tmux = prefix.join("bin/tmux");
    if find(&tmux).is_none() {
        let url = format!("https://codeload.github.com/tmux/tmux/tar.gz/{rev}");
        runner.check(
            curl()
                .arg(url)
                .args(["-o", "tmux.tar.gz"])
                .current_dir(build),
        )?;
        runner.check(cmd("tar -xzf tmux.tar.gz --strip-components=1").current_dir(build))?;
        runner.check(cmd("sh autogen.sh").current_dir(build))?;
        runner.check(
            cmd("./configure")
                .arg(format!("--prefix={}", prefix.display()))
                .arg("--enable-images")
                .current_dir(build),
        )?;
        runner.progress.item("Compiling tmux", None);
        runner.check(cmd("make").current_dir(build))?;
        runner.check(cmd("make install").current_dir(build))?;
    }
    desktop_link(runner, home, "tmux", &tmux)?;
    runner.progress.item("Installing Kitty", None);
    upstream(
        runner,
        "https://sw.kovidgoyal.net/kitty/installer.sh",
        &mut cmd("sh /dev/stdin"),
    )?;
    let kitty = home.join(".local/kitty.app");
    if os == Os::Mac {
        desktop_link(runner, home, "kitty", &kitty.join("bin/kitty"))?;
    }
    if os == Os::Fedora {
        let apps = home.join(".local/share/applications");
        fs::create_dir_all(&apps)?;
        fs::copy(
            kitty.join("share/applications/kitty.desktop"),
            apps.join("kitty.desktop"),
        )?;
        runner.check(cmd("update-desktop-database").arg(apps))?;
        runner.progress.item("Installing CommitMono fonts", None);
        let fonts = home.join(".local/share/fonts");
        fs::create_dir_all(&fonts)?;
        let zip = build.join("CommitMono.zip");
        runner.check(curl().arg("https://github.com/ryanoasis/nerd-fonts/releases/latest/download/CommitMono.zip").arg("-o").arg(&zip))?;
        runner.check(
            cmd("unzip -n")
                .arg(zip)
                .arg("-d")
                .arg(fonts.join("CommitMono")),
        )?;
        runner.check(&mut cmd("fc-cache -fv"))?;
    }
    runner.progress.item("Installing fzf", None);
    fzf(runner, home)
}

fn node(ctx: &mut Installer) -> Result<()> {
    let (runner, home) = (&ctx.runner, &ctx.platform.home);
    upstream(
        runner,
        "https://fnm.vercel.app/install",
        &mut cmd("bash -s -- --skip-shell"),
    )?;
    prepend(home.join(".local/share/fnm"))?;
    let output = cmd("fnm env --json").output()?;
    if !output.status.success() {
        return Err("fnm env failed".into());
    }
    let vars: std::collections::HashMap<String, String> = serde_json::from_slice(&output.stdout)?;
    for (name, value) in vars {
        env::set_var(name, value);
    }
    prepend(Path::new(&env::var_os("FNM_MULTISHELL_PATH").ok_or("missing fnm path")?).join("bin"))?;
    prepend(home.join(".local/bin"))?;
    runner.check(&mut cmd("fnm install --lts --use"))
}

fn languages(ctx: &mut Installer) -> Result<()> {
    let (runner, home, os, build) = (&ctx.runner, &ctx.platform.home, ctx.platform.os, &ctx.build);
    runner.progress.item("Julia", None);
    let juliaup = home.join(".juliaup/bin/juliaup");
    if juliaup.is_file() {
        runner.check(Command::new(&juliaup).args(["self", "update"]))?;
        runner.check(Command::new(juliaup).arg("update"))?;
    } else {
        upstream(
            runner,
            "https://install.julialang.org",
            &mut cmd("sh -s -- --yes --add-to-path=no"),
        )?;
    }
    runner.progress.item("uv", None);
    upstream(
        runner,
        "https://astral.sh/uv/install.sh",
        cmd("sh").env("UV_NO_MODIFY_PATH", "1"),
    )?;
    if os == Os::Debian {
        let archive = build.join("go.tar.gz");
        runner.check(
            curl()
                .arg("https://go.dev/dl/go1.25.5.linux-amd64.tar.gz")
                .arg("-o")
                .arg(&archive),
        )?;
        runner.check(&mut cmd("sudo rm -rf /usr/local/go"))?;
        runner.check(cmd("sudo tar -C /usr/local -xzf").arg(archive))?;
        prepend("/usr/local/go/bin")?;
    }
    prepend(home.join(".cargo/bin"))?;
    prepend(home.join(".juliaup/bin"))?;
    runner.progress.item("Updating stable Rust", None);
    runner.check(&mut cmd("rustup update stable --no-self-update"))?;
    runner.progress.item("Python", None);
    runner.check(&mut cmd("uv python install"))?;
    Ok(())
}

pub fn local_tools(runner: &Runner, platform: &Platform, manifest: &Manifest) -> Result<()> {
    // Prefer rustup over workspace-specific Cargo wrappers during sync.
    prepend(platform.home.join(".cargo/bin"))?;
    for (i, tool) in manifest.tools.cargo_local.iter().enumerate() {
        runner
            .progress
            .item(tool, Some((i, manifest.tools.cargo_local.len())));
        platform.install(runner, Package::CargoLocal(tool))?;
    }
    Ok(())
}

pub fn language_servers(runner: &Runner) -> Result<()> {
    runner.check(cmd("nvim --headless -u NONE -i NONE -l").arg("scripts/install_nvim_lsp.lua"))
}

fn install_pi(ctx: &mut Installer) -> Result<()> {
    let runner = &ctx.runner;
    runner.progress.item("Installing Pi", None);
    runner.check(&mut pi()?)?;
    runner.prompt(&mut cmd("bash scripts/setup_pi_login.sh"))
}

fn prepare_notes(installer: &mut Installer) -> Result<()> {
    installer.notes_host = notes::prepare(&installer.runner, installer.platform)?;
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

fn build_local(installer: &mut Installer) -> Result<()> {
    let runner = &installer.runner;
    if installer.platform.os == Os::Fedora {
        runner.progress.item("Building keyd", None);
        let keyd = installer.build.join("keyd");
        runner.check(cmd("git clone https://github.com/rvaiya/keyd").arg(&keyd))?;
        runner.check(cmd("make -C").arg(&keyd))?;
        runner.check(cmd("sudo make -C").arg(keyd).arg("install"))?;
    }
    local_tools(runner, installer.platform, installer.manifest)
}

fn configure(installer: &mut Installer) -> Result<()> {
    let runner = &installer.runner;
    let platform = installer.platform;
    stow::install_full(runner, &platform.home, installer.manifest)?;
    if platform.os == Os::Fedora {
        runner.check(
            cmd("sudo ln -sfn")
                .arg(platform.repo.join("keyd/default.conf"))
                .arg("/etc/keyd/default.conf"),
        )?;
    }
    Ok(())
}

fn tmux_plugins(ctx: &mut Installer) -> Result<()> {
    let (runner, home) = (&ctx.runner, &ctx.platform.home);
    let tpm = home.join(".tmux/plugins/tpm");
    if !tpm.is_dir() {
        runner.check(cmd("git clone https://github.com/tmux-plugins/tpm").arg(&tpm))?;
        runner.check(&mut Command::new(tpm.join("bin/install_plugins")))?;
    }
    Ok(())
}

fn minimal(ctx: &mut Installer) -> Result<()> {
    let (runner, home) = (&ctx.runner, &ctx.platform.home);
    fzf(runner, home)?;
    stow::install_minimal(runner, home, ctx.manifest)?;
    if find("delta").is_some() {
        runner.check(&mut cmd("git config --global core.pager delta"))?;
    }
    Ok(())
}
