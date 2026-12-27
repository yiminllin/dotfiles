use std::{
    io::{Read, Write},
    process::{Child, Command, Stdio},
    sync::{
        mpsc::{self, Receiver},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};

use super::hyperlinks::jira_links;

pub(super) enum Source {
    Pr,
    Jira,
}

pub(super) fn start(source: Source, reference: String) -> Receiver<Option<String>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let request = Request::default();
        let title = match source {
            Source::Pr => pr_title(&reference, &request),
            Source::Jira => jira_title(&reference, &request),
        };
        let _ = sender.send(title);
    });
    receiver
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum PrStatus {
    Open,
    Draft,
    Queued,
    Merged,
    Closed,
}

pub(super) fn pr_metadata(
    reference: &str,
    request: &Request,
) -> Option<(String, Option<PrStatus>)> {
    if !reference.starts_with("https://github.com/") {
        return pr_title(reference, request).map(|title| (title, None));
    }
    let mut command = Command::new("gh");
    command
        .args([
            "api", "graphql", "--hostname", "github.com",
            "-f", "query=query($url: URI!) { resource(url: $url) { ... on PullRequest { title state isDraft mergeQueueEntry { position } } } }",
            "-f", &format!("url={reference}"),
        ])
        .env("GH_PROMPT_DISABLED", "1");
    parse_pr_metadata(&request.output(command)?)
}

fn parse_pr_metadata(raw: &str) -> Option<(String, Option<PrStatus>)> {
    let response: serde_json::Value = serde_json::from_str(raw).ok()?;
    let pr = &response["data"]["resource"];
    let status = match pr["state"].as_str() {
        Some("MERGED") => Some(PrStatus::Merged),
        Some("CLOSED") => Some(PrStatus::Closed),
        Some("OPEN") if pr["mergeQueueEntry"].is_object() => Some(PrStatus::Queued),
        Some("OPEN") if pr["isDraft"].as_bool() == Some(true) => Some(PrStatus::Draft),
        Some("OPEN") => Some(PrStatus::Open),
        _ => None,
    };
    Some((clean_title(pr["title"].as_str()?)?, status))
}

fn pr_title(reference: &str, request: &Request) -> Option<String> {
    let mut command = Command::new("gh");
    command
        .args(["pr", "view", reference, "--json", "title", "--jq", ".title"])
        .env("GH_PROMPT_DISABLED", "1");
    clean_title(&request.output(command)?)
}

fn clean_title(value: &str) -> Option<String> {
    let value: String = value
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect();
    let title = value.split_whitespace().collect::<Vec<_>>().join(" ");
    (!title.is_empty()).then_some(title)
}

pub(super) fn jira_title(reference: &str, request: &Request) -> Option<String> {
    // The configured Jira CLI only resolves tickets on the user's Jira host.
    if !reference.starts_with("https://flyzipline.atlassian.net/browse/") {
        return None;
    }
    let key = jira_links(reference).into_iter().next()?.label;
    let mut command = Command::new("jira");
    command.args(["issue", "view", &key, "--raw"]);
    let raw = request.output(command)?;
    let issue: serde_json::Value = serde_json::from_str(&raw).ok()?;
    clean_title(issue.get("fields")?.get("summary")?.as_str()?)
}

pub(super) fn document_title(reference: &str, request: &Request) -> Option<String> {
    if let Some(page) = confluence_page_id(reference) {
        return confluence_title(page, request);
    }
    let abstract_url = super::hyperlinks::arxiv_paper_id(reference)
        .map(|id| format!("https://arxiv.org/abs/{id}"));
    let mut command = Command::new("curl");
    command.args([
        "--fail",
        "--silent",
        "--location",
        "--max-time",
        "4",
        "--proto",
        "=http,https",
        "--proto-redir",
        "=http,https",
        "--",
        abstract_url.as_deref().unwrap_or(reference),
    ]);
    let html = request.output(command)?;
    let title = html_title(&html)?;
    let title = if let Some(id) = super::hyperlinks::arxiv_paper_id(reference) {
        title.strip_prefix(&format!("[{id}] ")).unwrap_or(&title)
    } else {
        &title
    };
    clean_title(title)
}

fn confluence_page_id(reference: &str) -> Option<&str> {
    let path = reference.strip_prefix("https://flyzipline.atlassian.net/wiki/")?;
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let page = path
        .split_once("/pages/")
        .map(|(_, rest)| rest.split(['/', '#']).next().unwrap_or(""))
        .or_else(|| {
            (path == "pages/viewpage.action")
                .then(|| {
                    query
                        .split(['&', '#'])
                        .find_map(|part| part.strip_prefix("pageId="))
                })
                .flatten()
        })?;
    (!page.is_empty() && page.chars().all(|ch| ch.is_ascii_digit())).then_some(page)
}

fn confluence_title(page: &str, request: &Request) -> Option<String> {
    let user = std::env::var("JIRA_API_USERNAME").ok()?;
    let token = std::env::var("JIRA_API_TOKEN").ok()?;
    let authorization = format!(
        "Authorization: Basic {}\n",
        STANDARD.encode(format!("{user}:{token}"))
    );
    let mut command = Command::new("curl");
    // Keep credentials off argv and never forward them through redirects.
    command.args([
        "--disable",
        "--fail",
        "--silent",
        "--max-time",
        "4",
        "--proto",
        "=https",
        "--header",
        "@-",
        "--header",
        "Accept: application/json",
        "--",
        &format!("https://flyzipline.atlassian.net/wiki/api/v2/pages/{page}"),
    ]);
    let raw = request.output_with_input(command, Some(authorization.as_bytes()))?;
    let value: serde_json::Value = serde_json::from_str(&raw).ok()?;
    clean_title(value.get("title")?.as_str()?)
}

#[cfg(test)]
fn bounded_output(command: Command) -> Option<String> {
    Request::default().output(command)
}

#[derive(Clone, Default)]
pub(super) struct Request(Arc<Mutex<RequestState>>);

#[derive(Default)]
struct RequestState {
    cancelled: bool,
    child: Option<Child>,
}

impl Request {
    pub(super) fn cancel(&self) {
        if let Ok(mut state) = self.0.lock() {
            state.cancelled = true;
            if let Some(child) = state.child.as_mut() {
                let _ = child.kill();
            }
        }
    }

    fn output(&self, command: Command) -> Option<String> {
        self.output_with_input(command, None)
    }

    fn output_with_input(&self, mut command: Command, input: Option<&[u8]>) -> Option<String> {
        let stdout = {
            let mut state = self.0.lock().ok()?;
            if state.cancelled {
                return None;
            }
            let mut child = command
                .stdin(if input.is_some() {
                    Stdio::piped()
                } else {
                    Stdio::null()
                })
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .ok()?;
            if let Some(input) = input {
                if child.stdin.take()?.write_all(input).is_err() {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
            let stdout = child.stdout.take()?;
            state.child = Some(child);
            stdout
        };
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let mut output = String::new();
            let result = stdout
                .take(1_048_576)
                .read_to_string(&mut output)
                .ok()
                .map(|_| output);
            let _ = sender.send(result);
        });
        let start = Instant::now();
        let mut status = None;
        loop {
            {
                let mut state = self.0.lock().ok()?;
                if state.cancelled || start.elapsed() >= Duration::from_secs(5) {
                    if let Some(mut child) = state.child.take() {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                    return None;
                }
                if status.is_none() {
                    status = state.child.as_mut()?.try_wait().ok()?;
                    if status.is_some() {
                        state.child = None;
                    }
                }
            }
            if let Some(status) = status {
                if !status.success() {
                    return None;
                }
                match receiver.try_recv() {
                    Ok(output) => return output,
                    Err(mpsc::TryRecvError::Disconnected) => return None,
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
            thread::sleep(Duration::from_millis(25));
        }
    }
}

pub(super) fn useful_title(title: &str) -> bool {
    !title.trim_start().starts_with('|')
        && !title.trim().is_empty()
        && !title.chars().any(char::is_control)
}

fn html_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let start = start + lower[start..].find('>')? + 1;
    let end = start + lower[start..].find("</title>")?;
    let title = html[start..end]
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ");
    let lower = title.to_ascii_lowercase();
    if ["log in", "login", "sign in", "sign-in", "access denied"]
        .iter()
        .any(|text| lower.contains(text))
    {
        return None;
    }
    let title = clean_title(&title)?;
    useful_title(&title).then_some(title)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_pr_status_distinguishes_queue_membership_from_open() {
        use PrStatus::*;
        for (state, draft, queued, expected) in [
            ("OPEN", false, false, Open),
            ("OPEN", true, false, Draft),
            ("OPEN", false, true, Queued),
            ("MERGED", false, false, Merged),
            ("CLOSED", true, false, Closed),
        ] {
            let raw = serde_json::json!({"data": {"resource": {
                "title": "  Fix   rendering ",
                "state": state,
                "isDraft": draft,
                "mergeQueueEntry": queued.then(|| serde_json::json!({"position": 1})),
            }}});
            assert_eq!(
                parse_pr_metadata(&raw.to_string()),
                Some(("Fix rendering".into(), Some(expected)))
            );
        }
    }

    #[test]
    fn confluence_page_ids_require_the_approved_host_and_numeric_ids() {
        for (url, expected) in [
            (
                "https://flyzipline.atlassian.net/wiki/spaces/FSW/pages/123/Design?x=1#notes",
                Some("123"),
            ),
            (
                "https://flyzipline.atlassian.net/wiki/pages/viewpage.action?pageId=456&x=1",
                Some("456"),
            ),
            (
                "https://other.atlassian.net/wiki/spaces/FSW/pages/123/Design",
                None,
            ),
            (
                "https://flyzipline.atlassian.net.evil/wiki/spaces/FSW/pages/123/Design",
                None,
            ),
            (
                "http://flyzipline.atlassian.net/wiki/spaces/FSW/pages/123/Design",
                None,
            ),
            (
                "https://flyzipline.atlassian.net/wiki/spaces/FSW/pages/no-id/Design",
                None,
            ),
        ] {
            assert_eq!(confluence_page_id(url), expected);
        }
    }

    #[test]
    fn requests_cancel_before_spawn_and_during_a_slow_fetch() {
        let request = Request::default();
        request.cancel();
        let mut command = Command::new("sh");
        command.args(["-c", "exit 0"]);
        assert!(request.output(command).is_none());

        let request = Request::default();
        let worker = request.clone();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let mut command = Command::new("sh");
            command.args(["-c", "exec sleep 10"]);
            let _ = sender.send(worker.output(command));
        });
        let start = Instant::now();
        while request.0.lock().unwrap().child.is_none() {
            assert!(start.elapsed() < Duration::from_secs(2));
            thread::sleep(Duration::from_millis(5));
        }
        request.cancel();
        assert!(receiver
            .recv_timeout(Duration::from_secs(2))
            .unwrap()
            .is_none());
        assert!(request.0.lock().unwrap().child.is_none());
    }

    #[test]
    fn title_helpers_handle_unicode_entities_missing_tools_and_failed_commands() {
        assert_eq!(
            clean_title("  PR\n title\u{1b}  改善 ").as_deref(),
            Some("PR title 改善")
        );
        assert_eq!(
            html_title("<TITLE>設計 &amp; review</TITLE>").as_deref(),
            Some("設計 & review")
        );
        assert!(html_title("<title>Log in - Confluence</title>").is_none());
        assert!(html_title("No title").is_none());
        assert!(bounded_output(Command::new("td-nonexistent-title-helper")).is_none());
        let mut command = Command::new("sh");
        command.args(["-c", "printf 'A title'"]);
        assert_eq!(bounded_output(command).as_deref(), Some("A title"));
        let mut command = Command::new("sh");
        command.args(["-c", "exit 1"]);
        assert!(bounded_output(command).is_none());
    }
}
