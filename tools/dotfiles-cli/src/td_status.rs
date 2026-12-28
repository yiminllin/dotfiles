//! Run the TD live status services on hosts that are set up for them.
use crate::{
    command::{cmd, output, Runner},
    host::{self, Scheduler},
    local,
    packages::Platform,
    Result,
};
use std::fs;

pub fn enable(runner: &Runner, platform: &Platform) -> Result<()> {
    let Platform { home, repo, .. } = platform;
    let serves = home.join(".config/td/status-server.json").is_file();
    // Same locations as ACCESS_HEADERS in td.
    let connects = [".config", "data/.config"]
        .iter()
        .any(|dir| home.join(dir).join("td/access-headers").is_file());
    if !serves && !connects {
        return Ok(());
    }
    let host = host::current(home)?.unwrap_or_default();
    let files = repo.join("tools/td/services");
    match host::scheduler(&host) {
        Some(Scheduler::Systemd) => {
            let mut services = vec!["td-report-agents.service"];
            let mut restart = services.clone();
            if serves {
                let server = "td-status-server.service";
                services.push(server);
                // A restart forgets all hosts until they report again, so avoid it.
                if local::install(runner, platform, "td-status-server")? {
                    restart.push(server);
                }
            }
            let units = home.join(".config/systemd/user");
            fs::create_dir_all(&units)?;
            for service in &services {
                fs::copy(files.join(service), units.join(service))?;
            }
            runner.check(&mut cmd("systemctl --user daemon-reload"))?;
            runner.check(cmd("systemctl --user enable --now").args(&services))?;
            runner.check(cmd("systemctl --user restart").args(&restart))?;
        }
        Some(Scheduler::Launchd) => {
            let agents = home.join("Library/LaunchAgents");
            fs::create_dir_all(&agents)?;
            let plist = agents.join("local.td-report-agents.plist");
            fs::copy(files.join("local.td-report-agents.plist"), &plist)?;
            let domain = format!("gui/{}", output(&mut cmd("id -u"))?);
            let service = format!("{domain}/local.td-report-agents");
            let loaded = cmd("launchctl print").arg(&service).output()?;
            if loaded.status.success() {
                runner.check(cmd("launchctl kickstart -k").arg(service))?;
            } else {
                runner.check(cmd("launchctl bootstrap").arg(domain).arg(plist))?;
            }
        }
        Some(Scheduler::Tmux) => {
            // The tmux config starts the sender again, like on every tmux start.
            let _ = cmd("pkill -f").arg("^[^ ]*/td report-agents$").status()?;
            if cmd("tmux has-session").output()?.status.success() {
                runner.check(cmd("tmux source-file").arg(home.join(".tmux.conf")))?;
            }
        }
        None => (),
    }
    Ok(())
}
