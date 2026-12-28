//! Exchange live agent status with other hosts through the status server.

use super::sessions::{self, Remote};
use crate::data::load_tasks;
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::HashMap,
    env,
    ffi::OsString,
    fs,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

const URL: &str = "https://td-status.yimin.page/status";
/// The Cloudflare service token. Rebuilding the work-fs container keeps only `~/data`.
const ACCESS_HEADERS: [&str; 2] = [
    ".config/td/access-headers",
    "data/.config/td/access-headers",
];
/// Shows that this host is alive. The server marks hosts stale after 90 seconds.
const HEARTBEAT: Duration = Duration::from_secs(30);

/// The server's own host uses its socket. Other hosts go through Cloudflare Access.
fn add_route(curl: &mut Command) -> Result<()> {
    if let Some(dir) = env::var_os("XDG_RUNTIME_DIR") {
        let socket = PathBuf::from(dir).join("td-status.sock");
        if socket.exists() {
            curl.arg("--unix-socket").arg(socket);
            curl.arg("http://localhost/status");
            return Ok(());
        }
    }
    let home = PathBuf::from(env::var_os("HOME").context("missing HOME")?);
    let headers = ACCESS_HEADERS
        .iter()
        .map(|path| home.join(path))
        .find(|path| path.exists())
        .context("no status server socket or access-headers file")?;
    // curl reads the secret from the file, so it stays out of the process list.
    let mut from_file = OsString::from("@");
    from_file.push(headers);
    curl.arg("-H").arg(from_file).arg(URL);
    Ok(())
}

/// Read the status of all hosts, or replace this host's status with `body`.
fn request(body: Option<&str>) -> Result<Vec<u8>> {
    let mut curl = Command::new("curl");
    curl.args(["-q", "-fsS", "--max-time", "10"]);
    add_route(&mut curl)?;
    if body.is_some() {
        curl.args(["-X", "PUT", "--data-binary", "@-"]);
    }
    let mut child = curl
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("could not start curl")?;
    // If curl exits early, its own error below is more useful than a broken pipe.
    let _ = child
        .stdin
        .take()
        .unwrap()
        .write_all(body.unwrap_or_default().as_bytes());
    let output = child.wait_with_output()?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(output.stdout)
}

/// Report this host's agents when they change, and at least every heartbeat.
pub(crate) fn report(events: &Path) -> Result<()> {
    let mut sent: Option<(String, Instant)> = None;
    let mut working = None;
    loop {
        let result = load_tasks(events)
            .and_then(|tasks| sessions::export(tasks.into_values()))
            .and_then(|agents| {
                let unchanged = sent
                    .as_ref()
                    .is_some_and(|(last, at)| *last == agents && at.elapsed() < HEARTBEAT);
                if !unchanged {
                    request(Some(&agents))?;
                    sent = Some((agents, Instant::now()));
                }
                Ok(())
            });
        // Log changes only, not every retry.
        if working != Some(result.is_ok()) {
            match &result {
                Ok(()) => eprintln!("Reporting agent status"),
                Err(error) => eprintln!("Cannot report agent status: {error:#}"),
            }
        }
        working = Some(result.is_ok());
        sleep(Duration::from_secs(if result.is_ok() { 1 } else { 5 }));
    }
}

/// Host to its agents by session ID. A host that stopped reporting has no agents.
pub(crate) type Hosts = HashMap<String, HashMap<String, Remote>>;

pub(crate) fn fetch() -> Result<Hosts> {
    let data = request(None)?;
    let hosts = parse(&data)?;
    // The cache only speeds up the next start, so failing to write it is fine.
    let _ = save(&data);
    Ok(hosts)
}

/// The last reply, to show something while the first fetch runs.
pub(crate) fn cached() -> Hosts {
    let data = cache_path().and_then(|path| fs::read(path).ok());
    data.and_then(|data| parse(&data).ok()).unwrap_or_default()
}

fn cache_path() -> Option<PathBuf> {
    Some(PathBuf::from(env::var_os("HOME")?).join(".cache/td/agents.json"))
}

fn save(data: &[u8]) -> Result<()> {
    let path = cache_path().context("missing HOME")?;
    if fs::read(&path).is_ok_and(|saved| saved == data) {
        return Ok(());
    }
    fs::create_dir_all(path.parent().unwrap())?;
    // Replace the file in one step, because several td windows can save at once.
    let temporary = path.with_extension(std::process::id().to_string());
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true).mode(0o600);
    options.open(&temporary)?.write_all(data)?;
    fs::rename(temporary, path)?;
    Ok(())
}

fn parse(data: &[u8]) -> Result<Hosts> {
    #[derive(Deserialize)]
    struct Host {
        agents: HashMap<String, Value>,
        stale: bool,
    }
    let hosts: HashMap<String, Host> = serde_json::from_slice(data)?;
    let live_agents = |host: Host| {
        let agents = host.agents.into_iter().filter(|_| !host.stale);
        // Another td version may send entries that this one cannot read.
        agents
            .filter_map(|(id, value)| Some((id, Remote::parse(value)?)))
            .collect()
    };
    Ok(hosts
        .into_iter()
        .map(|(name, host)| (name, live_agents(host)))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keep_readable_agents_and_hide_stale_hosts() {
        // SETUP: One fresh host with a valid agent, an unknown format and unsafe text.
        let data = br#"{
            "fresh": {"stale": false, "agents": {
                "ok": {"state": "RUN", "pin": [{"text": "Goal", "state": "Current", "nested": false}]},
                "format": "RUN",
                "escape": {"state": "RUN", "pin": [{"text": "\u001b[2J", "state": null, "nested": false}]}
            }},
            "silent": {"stale": true, "agents": {"old": {"state": "RUN", "pin": []}}}
        }"#;

        // TEST: Parse the server's reply.
        let hosts = parse(data).unwrap();

        // VERIFY: One bad entry does not hide the others, and a silent host has no agents.
        let fresh = &hosts["fresh"];
        assert_eq!(fresh.keys().collect::<Vec<_>>(), ["ok"]);
        assert_eq!(fresh["ok"].pin[0].text, "Goal");
        assert!(hosts["silent"].is_empty());
    }
}
