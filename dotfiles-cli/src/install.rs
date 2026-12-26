use crate::manifest::{Manifest, System};
use crate::packages::{self, cmd, find, pi, Os, Package, Platform};
use crate::progress::{self, check};
use crate::{stow, Result, Setup};
use std::{
    env, fs,
    path::Path,
    process::{Command, Stdio},
};

fn prepend(dir: impl AsRef<Path>) -> Result<()> {
    let path = env::var_os("PATH").unwrap_or_default();
    let dirs = std::iter::once(dir.as_ref().to_owned()).chain(env::split_paths(&path));
    env::set_var("PATH", env::join_paths(dirs)?);
    Ok(())
}

fn download(url: &str) -> Result<Vec<u8>> {
    let output = cmd("curl --proto =https --tlsv1.2 -fsSL")
        .arg(url)
        .stderr(Stdio::inherit())
        .output()?;
    if !output.status.success() {
        return Err(format!("download failed: {url}").into());
    }
    Ok(output.stdout)
}

fn upstream(url: &str, shell: &mut Command) -> Result<()> {
    use std::io::Write;
    let script = download(url)?;
    progress::run(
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

fn debian_nvim(home: &Path, build: &Path, minimal: bool) -> Result<()> {
    let arch = match env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" if minimal => "arm64",
        _ => return Err("unsupported Debian architecture".into()),
    };
    let name = format!("nvim-linux-{arch}");
    let url = format!("https://github.com/neovim/neovim/releases/latest/download/{name}.tar.gz");
    let archive = build.join(format!("{name}.tar.gz"));
    check(cmd("curl -fSL").arg(url).arg("-o").arg(&archive))?;
    let mut remove = cmd("sudo rm -rf /opt/nvim-linux-x86_64");
    if minimal {
        remove.args(["/opt/nvim-linux64", "/opt/nvim-linux-arm64"]);
    }
    check(&mut remove)?;
    check(cmd("sudo tar -C /opt -xzf").arg(&archive))?;
    fs::remove_file(archive)?;
    let bin = format!("/opt/{name}/bin");
    if !minimal {
        return prepend(bin);
    }
    let local = home.join(".local/bin");
    let nvim = find(format!("{bin}/nvim")).ok_or("Neovim missing after extraction")?;
    check(cmd("ln -sf").arg(nvim).arg(local.join("nvim")))?;
    for (source, name) in [("fdfind", "fd"), ("batcat", "bat")] {
        if let (Some(path), None) = (find(source), find(name)) {
            check(cmd("ln -sf").arg(path).arg(local.join(name)))?;
        }
    }
    prepend(local)
}

fn install_group(platform: &Platform, packages: &System) -> Result<()> {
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
        platform.install(Package::System(names))?;
    }
    if has_casks {
        platform.install(Package::Cask(&packages.cask))?;
    }
    if platform.os == Os::Debian {
        for name in &packages.optional_apt {
            if platform
                .install(Package::System(std::slice::from_ref(name)))
                .is_err()
            {
                progress::warning(format_args!("Skipped optional {name}"));
            }
        }
    }
    Ok(())
}

pub fn optional(platform: &Platform, packages: &System) -> Result<()> {
    if platform.os == Os::Debian && !packages.apt.is_empty() {
        check(&mut cmd("sudo apt-get update"))?;
    }
    install_group(platform, packages)
}

fn system(platform: &Platform, build: &Path, setup: Setup, manifest: &Manifest) -> Result<()> {
    let home = &platform.home;
    fs::create_dir_all(home.join(".local/bin"))?;
    match platform.os {
        Os::Debian => {
            if setup == Setup::Full {
                debian_nvim(home, build, false)?;
            }
            check(&mut cmd("sudo apt-get update"))?;
            if setup == Setup::Full {
                check(&mut cmd(
                    "sudo apt-get install -y software-properties-common",
                ))?;
            }
        }
        Os::Fedora => check(&mut cmd("sudo dnf makecache --refresh"))?,
        Os::Mac => {
            if find("brew").is_none() {
                let script =
                    download("https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh")?;
                progress::clear();
                packages::check(cmd("/bin/bash -c").arg(String::from_utf8(script)?))?;
            }
            prepend("/usr/local/bin")?;
            prepend("/opt/homebrew/bin")?;
        }
    }
    install_group(platform, manifest.system(setup))?;
    if platform.os == Os::Debian && setup == Setup::Minimal {
        debian_nvim(home, build, true)?;
    }
    check(
        cmd("nvim --headless -u NONE -i NONE")
            .args(["+if !has(\"nvim-0.12\") | cquit | endif", "+qa"]),
    )
    .map_err(|_| "Neovim 0.12 or newer is required".into())
}

fn fzf(home: &Path) -> Result<()> {
    let dir = home.join(".fzf");
    if dir.join(".git").is_dir() {
        check(cmd("git -C").arg(&dir).args(["pull", "--ff-only"]))?;
    } else if dir.exists() || dir.is_symlink() {
        return Err("~/.fzf is not a Git checkout".into());
    } else {
        check(cmd("git clone --depth 1 https://github.com/junegunn/fzf.git").arg(&dir))?;
    }
    check(Command::new(dir.join("install")).args(["--all", "--no-update-rc"]))?;
    prepend(dir.join("bin"))
}

fn desktop(home: &Path, os: Os, build: &Path) -> Result<()> {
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
        check(
            cmd("curl -fsSL")
                .arg(url)
                .args(["-o", "tmux.tar.gz"])
                .current_dir(build),
        )?;
        check(cmd("tar -xzf tmux.tar.gz --strip-components=1").current_dir(build))?;
        check(cmd("sh autogen.sh").current_dir(build))?;
        check(
            cmd("./configure")
                .arg(format!("--prefix={}", prefix.display()))
                .arg("--enable-images")
                .current_dir(build),
        )?;
        check(cmd("make").current_dir(build))?;
        check(cmd("make install").current_dir(build))?;
    }
    check(cmd("ln -sfn").arg(tmux).arg(home.join(".local/bin/tmux")))?;
    upstream(
        "https://sw.kovidgoyal.net/kitty/installer.sh",
        &mut cmd("sh /dev/stdin"),
    )?;
    let kitty = home.join(".local/kitty.app");
    if os == Os::Mac {
        check(
            cmd("ln -sfn")
                .arg(kitty.join("bin/kitty"))
                .arg(home.join(".local/bin/kitty")),
        )?;
    }
    if os == Os::Fedora {
        let apps = home.join(".local/share/applications");
        fs::create_dir_all(&apps)?;
        fs::copy(
            kitty.join("share/applications/kitty.desktop"),
            apps.join("kitty.desktop"),
        )?;
        check(cmd("update-desktop-database").arg(apps))?;
        let fonts = home.join(".local/share/fonts");
        fs::create_dir_all(&fonts)?;
        let zip = build.join("CommitMono.zip");
        check(cmd("curl -fL https://github.com/ryanoasis/nerd-fonts/releases/latest/download/CommitMono.zip -o").arg(&zip))?;
        progress::clear();
        packages::check(
            cmd("unzip")
                .arg(zip)
                .arg("-d")
                .arg(fonts.join("CommitMono")),
        )?;
        check(&mut cmd("fc-cache -fv"))?;
    }
    Ok(())
}

fn languages(home: &Path, os: Os, build: &Path) -> Result<()> {
    let juliaup = home.join(".juliaup/bin/juliaup");
    if juliaup.is_file() {
        check(Command::new(&juliaup).args(["self", "update"]))?;
        check(Command::new(juliaup).arg("update"))?;
    } else {
        upstream(
            "https://install.julialang.org",
            &mut cmd("sh -s -- --yes --add-to-path=no"),
        )?;
    }
    upstream(
        "https://fnm.vercel.app/install",
        &mut cmd("bash -s -- --skip-shell"),
    )?;
    upstream(
        "https://astral.sh/uv/install.sh",
        cmd("sh").env("UV_NO_MODIFY_PATH", "1"),
    )?;
    if os == Os::Debian {
        let archive = build.join("go.tar.gz");
        check(cmd("curl -fL https://go.dev/dl/go1.25.5.linux-amd64.tar.gz -o").arg(&archive))?;
        check(&mut cmd("sudo rm -rf /usr/local/go"))?;
        check(cmd("sudo tar -C /usr/local -xzf").arg(archive))?;
        prepend("/usr/local/go/bin")?;
    }
    for path in [".cargo/bin", ".juliaup/bin", ".local/share/fnm"] {
        prepend(home.join(path))?;
    }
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
    check(&mut cmd("fnm install --lts"))?;
    check(&mut cmd("uv python install"))?;
    Ok(())
}

pub fn local_tools(platform: &Platform, manifest: &Manifest) -> Result<()> {
    // Prefer rustup over workspace-specific Cargo wrappers during sync.
    prepend(platform.home.join(".cargo/bin"))?;
    for tool in &manifest.tools.cargo_local {
        platform.install(Package::CargoLocal(tool))?;
    }
    Ok(())
}

pub fn language_servers() -> Result<()> {
    check(cmd("nvim --headless -u NONE -i NONE -l").arg("scripts/install_nvim_lsp.lua"))
}

fn full(platform: &Platform, build: &Path, manifest: &Manifest) -> Result<()> {
    let home = &platform.home;
    let os = platform.os;
    progress::step(2, 9, "Terminal tools");
    desktop(home, os, build)?;
    fzf(home)?;
    progress::step(3, 9, "Runtimes");
    languages(home, os, build)?;
    progress::step(4, 9, "CLI tools");
    let tools = &manifest.tools;
    for tool in &tools.go {
        platform.install(Package::Go(tool))?;
    }
    platform.install_cached("cargo-tools", &tools.cargo, Package::Cargo)?;
    platform.install_cached("uv-tools", &tools.uv, Package::Uv)?;
    if os == Os::Fedora {
        let keyd = build.join("keyd");
        check(cmd("git clone https://github.com/rvaiya/keyd").arg(&keyd))?;
        check(cmd("make -C").arg(&keyd))?;
        check(cmd("sudo make -C").arg(keyd).arg("install"))?;
    }
    local_tools(platform, manifest)?;
    progress::step(5, 9, "GitHub & notes");
    let notes_host = crate::notes::prepare(platform)?;
    progress::step(6, 9, "Pi & config");
    check(&mut pi()?)?;
    stow::install_full(home, manifest)?;
    progress::step(7, 9, "Editor & tmux");
    language_servers()?;
    if os == Os::Fedora {
        check(
            cmd("sudo ln -sfn")
                .arg(env::current_dir()?.join("keyd/default.conf"))
                .arg("/etc/keyd/default.conf"),
        )?;
    }
    let tpm = home.join(".tmux/plugins/tpm");
    if !tpm.is_dir() {
        check(cmd("git clone https://github.com/tmux-plugins/tpm").arg(&tpm))?;
        check(&mut Command::new(tpm.join("bin/install_plugins")))?;
    }
    progress::step(8, 9, "Pi login & sync");
    progress::clear();
    packages::check(&mut cmd("bash scripts/setup_pi_login.sh"))?;
    if let Some(name) = notes_host {
        crate::notes::enable(home, &name)?;
    }
    Ok(())
}

fn minimal(home: &Path, manifest: &Manifest) -> Result<()> {
    progress::step(2, 2, "fzf & config");
    fzf(home)?;
    stow::install_minimal(home, manifest)?;
    if find("delta").is_some() {
        check(&mut cmd("git config --global core.pager delta"))?;
    }
    Ok(())
}

pub fn install(platform: &Platform, setup: Setup, manifest: &Manifest) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    let home = &platform.home;
    // Keep shared directories from being folded into a single Stow package.
    fs::create_dir_all(home.join(".config"))?;
    let build = env::temp_dir().join(format!("dotfiles-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&build)?;
    let steps = if setup == Setup::Minimal { 2 } else { 9 };
    progress::step(1, steps, "System packages");
    let result = system(platform, &build, setup, manifest).and_then(|()| match setup {
        Setup::Minimal => minimal(home, manifest),
        Setup::Full => full(platform, &build, manifest),
    });
    let cleanup = fs::remove_dir_all(build);
    result?;
    Ok(cleanup?)
}
