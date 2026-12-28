//! Keep the latest TD agent status from each host in memory.
//!
//! Remote hosts connect through Cloudflare Access, which signs their identity.
//! The local host uses a Unix socket that only its owner can open.

use anyhow::{bail, Context, Result};
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Request, State},
    http::StatusCode,
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
    Extension, Json, Router,
};
use jsonwebtoken::{decode, decode_header, jwk::JwkSet, Algorithm, DecodingKey, Validation};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    env, fs, io,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::net::{TcpListener, UnixListener};

const ADDRESS: &str = "127.0.0.1:18081";
const STALE_AFTER: Duration = Duration::from_secs(90);
/// Limits how often requests with unknown key IDs can trigger a key download.
const KEY_REFRESH_INTERVAL: Duration = Duration::from_secs(10);

/// Contains no secrets.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    /// Host that uses the Unix socket.
    local_host: String,
    /// `https://<team>.cloudflareaccess.com`
    team_url: String,
    /// Audience (AUD) tag of the Access application.
    audience: String,
    /// Service token Client ID to host.
    clients: BTreeMap<String, String>,
}

/// Session ID to the details that TD shows. The server does not interpret them.
type Agents = serde_json::Map<String, serde_json::Value>;

struct Report {
    agents: Agents,
    received: Instant,
}

#[derive(Serialize)]
struct HostStatus {
    agents: Agents,
    stale: bool,
}

type Reports = Arc<Mutex<BTreeMap<String, Report>>>;

/// The authenticated host making the request.
#[derive(Clone)]
struct Caller(String);

struct Access {
    config: Config,
    http: reqwest::Client,
    keys: tokio::sync::Mutex<Keys>,
}

struct Keys {
    set: JwkSet,
    fetched: Option<Instant>,
}

#[derive(Deserialize)]
struct Claims {
    /// Client ID of the service token.
    common_name: String,
}

impl Access {
    async fn key(&self, id: &str) -> Result<DecodingKey> {
        let mut keys = self.keys.lock().await;
        // Cloudflare rotates its keys, so an unknown ID may be a new one.
        let may_fetch = keys
            .fetched
            .is_none_or(|at| at.elapsed() >= KEY_REFRESH_INTERVAL);
        if keys.set.find(id).is_none() && may_fetch {
            let fetched = self.fetch_keys().await;
            // Set this last: a client that disconnects cancels the download, not later ones.
            keys.fetched = Some(Instant::now());
            keys.set = fetched?;
        }
        let key = keys.set.find(id).context("unknown signing key")?;
        Ok(DecodingKey::from_jwk(key)?)
    }

    async fn fetch_keys(&self) -> Result<JwkSet> {
        let url = format!("{}/cdn-cgi/access/certs", self.config.team_url);
        let response = self.http.get(url).send().await?.error_for_status()?;
        Ok(response.json().await?)
    }

    async fn host(&self, token: &str) -> Result<&String> {
        let id = decode_header(token)?.kid.context("missing key ID")?;
        let mut rules = Validation::new(Algorithm::RS256);
        rules.set_required_spec_claims(&["exp", "iss", "aud"]);
        rules.set_issuer(&[&self.config.team_url]);
        rules.set_audience(&[&self.config.audience]);
        rules.validate_nbf = true;
        let claims = decode::<Claims>(token, &self.key(&id).await?, &rules)?.claims;
        let host = self.config.clients.get(&claims.common_name);
        host.context("service token is not assigned to a host")
    }
}

async fn authenticate(
    State(access): State<Arc<Access>>,
    mut request: Request,
    next: Next,
) -> Response {
    let token = request
        .headers()
        .get("cf-access-jwt-assertion")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    match access.host(token).await {
        Ok(host) => {
            request.extensions_mut().insert(Caller(host.clone()));
            next.run(request).await
        }
        Err(error) => {
            eprintln!("Rejected request: {error:#}");
            (StatusCode::UNAUTHORIZED, "Cloudflare Access required").into_response()
        }
    }
}

async fn read_status(State(reports): State<Reports>) -> Json<BTreeMap<String, HostStatus>> {
    let status = |(host, report): (&String, &Report)| {
        let agents = report.agents.clone();
        let stale = report.received.elapsed() >= STALE_AFTER;
        (host.clone(), HostStatus { agents, stale })
    };
    Json(reports.lock().unwrap().iter().map(status).collect())
}

/// Replace all agents of the calling host, so closed sessions disappear.
async fn write_status(
    State(reports): State<Reports>,
    Extension(Caller(host)): Extension<Caller>,
    body: Bytes,
) -> StatusCode {
    let Ok(agents) = serde_json::from_slice(&body) else {
        return StatusCode::BAD_REQUEST;
    };
    let received = Instant::now();
    let report = Report { agents, received };
    reports.lock().unwrap().insert(host, report);
    StatusCode::NO_CONTENT
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [path] = args.as_slice() else {
        bail!("usage: td-status-server CONFIG");
    };
    let config: Config = serde_json::from_slice(&fs::read(path).context("read the config")?)?;
    let socket = PathBuf::from(env::var_os("XDG_RUNTIME_DIR").context("missing XDG_RUNTIME_DIR")?)
        .join("td-status.sock");

    let api = Router::new()
        .route("/status", get(read_status).put(write_status))
        .layer(DefaultBodyLimit::max(256 * 1024))
        .with_state(Reports::default());
    let local = api
        .clone()
        .layer(Extension(Caller(config.local_host.clone())));
    let access = Arc::new(Access {
        config,
        http: reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()?,
        keys: tokio::sync::Mutex::new(Keys {
            set: JwkSet { keys: Vec::new() },
            fetched: None,
        }),
    });
    let remote = api.layer(middleware::from_fn_with_state(access, authenticate));

    // Binding the port first proves that no other server owns the socket file.
    let tcp = TcpListener::bind(ADDRESS).await.context(ADDRESS)?;
    match fs::remove_file(&socket) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
        _ => (),
    }
    let unix = UnixListener::bind(&socket)?;
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))?;
    eprintln!("Listening on http://{ADDRESS} and {}", socket.display());
    tokio::try_join!(axum::serve(tcp, remote), axum::serve(unix, local))?;
    Ok(())
}
