//! Hosting adapters return neutral records. No hosting-specific types reach the UI.
use crate::{
    auth::{KeyringCredentialStore, resolve_credential},
    command, failure,
    model::{Failure, FailureSource, Item, Observation, Origin, ProviderKind, RemoteState, Repo},
    provider_http::{Auth, HttpClient},
};
use anyhow::{Context, Result};
use serde_json::Value;
use std::{future::Future, pin::Pin, time::Duration};

pub type SnapshotFuture<'a> = Pin<Box<dyn Future<Output = RemoteState> + Send + 'a>>;

pub type FailureFuture<'a> = Pin<Box<dyn Future<Output = Failure> + Send + 'a>>;

pub trait RemoteProvider: Send + Sync {
    fn snapshot<'a>(&'a self, repo: &'a Repo) -> SnapshotFuture<'a>;
    /// Finds out why this check or run of the repository failed.
    fn failure<'a>(&'a self, _: &'a Repo, _: &'a Item) -> FailureFuture<'a> {
        Box::pin(async {
            Failure::noted(
                "Errors of this provider are not read yet; see its page",
                true,
            )
        })
    }
}

pub fn adapter(kind: &ProviderKind) -> Box<dyn RemoteProvider> {
    match kind {
        ProviderKind::Github => Box::new(Github),
        ProviderKind::Forgejo => Box::new(crate::forgejo::Forgejo),
        ProviderKind::Gitlab => Box::new(crate::gitlab::Gitlab),
        ProviderKind::Bitbucket => Box::new(crate::bitbucket::Bitbucket),
        _ => Box::new(Unsupported),
    }
}

struct Unsupported;
impl RemoteProvider for Unsupported {
    fn snapshot<'a>(&'a self, _: &'a Repo) -> SnapshotFuture<'a> {
        Box::pin(async {
            RemoteState {
                default_branch: Observation::unsupported(),
                branches: Observation::unsupported(),
                prs: Observation::unsupported(),
                review_requests: Observation::unsupported(),
                issues: Observation::unsupported(),
                proposals: Observation::unsupported(),
                drafts: Observation::unsupported(),
                published: Observation::unsupported(),
                ci: Observation::unsupported(),
                publication: Observation::unsupported(),
            }
        })
    }
}

pub struct Github;

const RATE_LIMIT_ATTEMPTS: u32 = 3;
const RATE_LIMIT_BACKOFF: Duration = Duration::from_secs(1);

// Test seam, same pattern as PHROURION_GH/PHROURION_FORGEJO_TEST_URL: lets
// tests exercise the real retry loop (attempt count, backoff doubling)
// without paying RATE_LIMIT_BACKOFF's real delay on every attempt — which
// otherwise taxes every mutation-testing run of the whole suite, not just
// this crate's own `cargo test`.
fn initial_backoff() -> Duration {
    std::env::var("PHROURION_RATE_LIMIT_BACKOFF_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .map(Duration::from_millis)
        .unwrap_or(RATE_LIMIT_BACKOFF)
}

// gh reports both primary and secondary rate limits as plain text on stderr, no
// structured status; matching a substring is the only signal command::run exposes.
fn is_rate_limited(error: &str) -> bool {
    let lower = error.to_lowercase();
    lower.contains("rate limit") || lower.contains("http 429")
}

async fn gh_api(repo: &Repo, endpoint: &str, pages: bool) -> Result<Value> {
    let extra: &[&str] = if pages {
        &["--paginate", "--slurp"]
    } else {
        &[]
    };
    let text = gh_text(repo, endpoint, extra).await?;
    serde_json::from_str(&text).context("Invalid provider JSON")
}

async fn gh_text(repo: &Repo, endpoint: &str, extra: &[&str]) -> Result<String> {
    let executable = std::env::var("PHROURION_GH").unwrap_or_else(|_| "gh".into());
    let mut args = vec![
        "api",
        "--hostname",
        repo.identity.host.as_str(),
        "--method",
        "GET",
        endpoint,
    ];
    args.extend(extra);
    let mut backoff = initial_backoff();
    let mut attempts_left = RATE_LIMIT_ATTEMPTS;
    loop {
        attempts_left -= 1;
        match command::run(&executable, &args, &repo.path).await {
            Ok(text) => return Ok(text),
            Err(e) if attempts_left > 0 && is_rate_limited(&e.to_string()) => {
                tokio::time::sleep(backoff).await;
                backoff *= 2;
            }
            Err(e) => return Err(e),
        }
    }
}

async fn http_api(client: &HttpClient, endpoint: &str, pages: bool) -> Result<Value> {
    if pages {
        Ok(Value::Array(
            client.paginate_json_link_header(endpoint).await?,
        ))
    } else {
        Ok(client.get_json_value(endpoint).await?)
    }
}

fn github_base_url(host: &str) -> String {
    std::env::var("PHROURION_GITHUB_BASE_URL").unwrap_or_else(|_| {
        if host == "github.com" {
            "https://api.github.com/".into()
        } else {
            format!("https://{host}/api/v3/")
        }
    })
}

/// The client for GitHub's API, unless there is no token and `gh` has to ask.
fn http_client(repo: &Repo) -> Result<Option<HttpClient>> {
    let credential = resolve_credential(
        &KeyringCredentialStore,
        ProviderKind::Github,
        &repo.identity.host,
        None,
    )?;
    credential
        .secret()
        .map(|token| {
            HttpClient::new(
                &github_base_url(&repo.identity.host),
                Auth::Bearer(token.into()),
            )
        })
        .transpose()
}

async fn api(repo: &Repo, endpoint: &str, pages: bool) -> Result<Value> {
    match http_client(repo)? {
        Some(client) => http_api(&client, endpoint, pages).await,
        None => gh_api(repo, endpoint, pages).await,
    }
}

async fn job_log(repo: &Repo, id: u64) -> Result<Vec<u8>> {
    let endpoint = format!("repos/{}/actions/jobs/{id}/logs", repo.identity.project);
    if let Some(client) = http_client(repo)? {
        return client.get_bytes(&endpoint, LOG_DOWNLOAD).await;
    }
    // Newer versions of gh refuse escape codes without this, older ones do not know it.
    const ALLOW: &str = "--allow-escape-sequences";
    let text = match gh_text(repo, &endpoint, &[]).await {
        Err(error) if error.to_string().contains(ALLOW) => {
            gh_text(repo, &endpoint, &[ALLOW]).await?
        }
        result => result?,
    };
    Ok(text.into_bytes())
}

/// Whether the provider answered that this was deleted. A 404 is not that certain: the
/// log of a job can appear a little later, and a missing permission can look the same.
fn is_gone(error: &anyhow::Error) -> bool {
    format!("{error:#}").contains("HTTP 410")
}

/// Puts together what a provider said about a failed job.
pub(crate) fn explain(
    job: Option<String>,
    step: Option<String>,
    annotations: Result<Vec<Value>>,
    log: Result<Vec<u8>>,
) -> Failure {
    let mut complete = true;
    let mut note = None;
    let annotated = match annotations {
        Ok(rows) => failure::from_annotations(&rows),
        Err(error) => {
            complete &= is_gone(&error);
            None
        }
    };
    let log = match log {
        Ok(log) => Some(failure::tail(&log)).filter(|log| !log.is_empty()),
        Err(error) => {
            complete &= is_gone(&error);
            let text = format!("{error:#}");
            note = Some(if is_gone(&error) || text.contains("HTTP 404") {
                "The log is not available".to_string()
            } else if is_rate_limited(&text) {
                "The rate limit was reached before the log was read".to_string()
            } else if text.contains("HTTP 403") {
                "No access to the log".to_string()
            } else {
                format!("The log could not be read: {text}")
            });
            None
        }
    };
    let (message, location, source) = if let Some((message, location)) = annotated {
        (Some(message), location, FailureSource::Annotation)
    } else if let Some((message, location)) = log.as_deref().and_then(failure::from_log) {
        (Some(message), location, FailureSource::Log)
    } else {
        (None, None, FailureSource::None)
    };
    Failure {
        job,
        step,
        message,
        location,
        source,
        log,
        note,
        complete,
    }
}

/// The step at which a job failed.
fn failed_step(job: &Value) -> Option<String> {
    job["steps"]
        .as_array()?
        .iter()
        .find(|step| is_failed(step))
        .and_then(|step| step["name"].as_str())
        .map(str::to_string)
}

fn is_failed(v: &Value) -> bool {
    matches!(
        v["conclusion"].as_str(),
        Some("failure" | "timed_out" | "cancelled")
    )
}

async fn job_failure(repo: &Repo, id: u64) -> Failure {
    let base = format!("repos/{}", repo.identity.project);
    let (job, rows, log) = (
        format!("{base}/actions/jobs/{id}"),
        format!("{base}/check-runs/{id}/annotations?per_page=100"),
        job_log(repo, id),
    );
    let (job, rows, log) = tokio::join!(api(repo, &job, false), api(repo, &rows, true), log);
    let rows = rows.and_then(|rows| flatten_pages(rows, None));
    let job_known = job.as_ref().map_or_else(is_gone, |_| true);
    let job = job.unwrap_or_default();
    let mut failure = explain(
        job["name"].as_str().map(str::to_string),
        failed_step(&job),
        rows,
        log,
    );
    failure.complete &= job_known;
    failure
}

async fn run_failure(repo: &Repo, id: u64) -> Failure {
    let endpoint = format!(
        "repos/{}/actions/runs/{id}/jobs?per_page=100",
        repo.identity.project
    );
    let jobs = api(repo, &endpoint, true)
        .await
        .and_then(|jobs| flatten_pages(jobs, Some("jobs")));
    let jobs = match jobs {
        Ok(jobs) => jobs,
        Err(error) => {
            return Failure::noted(format!("The jobs could not be read: {error:#}"), false);
        }
    };
    // A job that failed says more than the ones cancelled because of it.
    let job = jobs
        .iter()
        .find(|job| job["conclusion"] == "failure")
        .or_else(|| jobs.iter().find(|job| is_failed(job)));
    match job.and_then(|job| job["id"].as_u64()) {
        Some(job) => job_failure(repo, job).await,
        None => Failure::noted("The run failed without a failed job", true),
    }
}

fn check_origin(v: &Value) -> Option<Origin> {
    let id = v["id"].as_u64()?;
    Some(if v["app"]["slug"] == "github-actions" {
        Origin::Job(id)
    } else {
        Origin::Check(id)
    })
}

/// How much of a log is downloaded at most, counted from its end.
pub(crate) const LOG_DOWNLOAD: usize = 4 * 1024 * 1024;
pub(crate) const OTHER_SERVICE: &str = "Reported by another service; its page has the details";

async fn check_failure(repo: &Repo, id: u64) -> Failure {
    let endpoint = format!(
        "repos/{}/check-runs/{id}/annotations?per_page=100",
        repo.identity.project
    );
    let rows = api(repo, &endpoint, true)
        .await
        .and_then(|rows| flatten_pages(rows, None));
    let mut failure = explain(None, None, rows, Ok(Vec::new()));
    failure.note = Some(OTHER_SERVICE.into());
    failure
}

async fn github_failure(repo: &Repo, item: &Item) -> Failure {
    match item.origin {
        Some(Origin::Job(id)) => job_failure(repo, id).await,
        Some(Origin::Run { id, .. }) => run_failure(repo, id).await,
        Some(Origin::Check(id)) => check_failure(repo, id).await,
        Some(Origin::Status(_)) | None => Failure::noted(OTHER_SERVICE, true),
    }
}

pub fn flatten_pages(value: Value, key: Option<&str>) -> Result<Vec<Value>> {
    let pages = value.as_array().context("Expected paginated response")?;
    let mut rows = Vec::new();
    for page in pages {
        let page = match key {
            Some(k) => page
                .get(k)
                .with_context(|| format!("Missing paginated field `{k}`"))?,
            None => page,
        };
        let array = page
            .as_array()
            .context("Incomplete or malformed provider page")?;
        rows.extend(array.iter().cloned());
    }
    Ok(rows)
}

pub(crate) fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().into()
}

pub fn release_evidence(v: &Value, labels: &[String]) -> Option<String> {
    let names: Vec<_> = v["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| l["name"].as_str())
        .collect();
    if names
        .iter()
        .any(|n| *n == "autorelease: pending" || labels.iter().any(|x| x == n))
    {
        return Some("release label".into());
    }
    if v["head"]["ref"]
        .as_str()
        .unwrap_or("")
        .starts_with("release-please--")
    {
        return Some("Release Please branch".into());
    }
    let title = text(v, "title").to_lowercase();
    if title.starts_with("chore(main): release")
        || title.starts_with("chore: release")
        || title.starts_with("release:")
    {
        return Some("candidate: title only".into());
    }
    None
}

pub(crate) fn pr_item(v: &Value) -> Item {
    Item {
        title: format!("#{} {}", v["number"], text(v, "title")),
        url: text(v, "html_url"),
        detail: format!(
            "{} -> {} | head {} | {}",
            v["head"]["ref"].as_str().unwrap_or("?"),
            v["base"]["ref"].as_str().unwrap_or("?"),
            v["head"]["sha"].as_str().unwrap_or("?"),
            if v["draft"] == true { "draft" } else { "open" }
        ),
        ..Default::default()
    }
}

// GitHub's issues endpoint also returns pull requests; only the latter carry this key.
fn is_pull_request(v: &Value) -> bool {
    !v["pull_request"].is_null()
}

// An empty filter list means unfiltered; otherwise the issue must carry at least one.
pub(crate) fn matches_issue_labels(v: &Value, labels: &[String]) -> bool {
    if labels.is_empty() {
        return true;
    }
    v["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| l["name"].as_str())
        .any(|n| labels.iter().any(|x| x == n))
}

pub(crate) fn issue_item(v: &Value) -> Item {
    Item {
        title: format!("#{} {}", v["number"], text(v, "title")),
        url: text(v, "html_url"),
        detail: v["labels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|l| l["name"].as_str())
            .collect::<Vec<_>>()
            .join(", "),
        ..Default::default()
    }
}

pub(crate) fn release_item(v: &Value) -> Item {
    Item {
        title: text(v, "tag_name"),
        url: text(v, "html_url"),
        detail: format!("published {}", text(v, "published_at")),
        ..Default::default()
    }
}

fn requested_reviewer(v: &Value, login: &str) -> bool {
    !login.is_empty()
        && v["requested_reviewers"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|u| u["login"].as_str() == Some(login))
}

fn run_item(v: &Value) -> Item {
    Item {
        title: text(v, "name"),
        url: text(v, "html_url"),
        detail: format!(
            "{} {} | {}",
            text(v, "status"),
            text(v, "conclusion"),
            text(v, "head_sha")
        ),
        origin: v["id"].as_u64().map(|id| Origin::Run {
            id,
            attempt: v["run_attempt"].as_u64().unwrap_or(1),
        }),
        ..Default::default()
    }
}

impl RemoteProvider for Github {
    fn failure<'a>(&'a self, repo: &'a Repo, item: &'a Item) -> FailureFuture<'a> {
        Box::pin(github_failure(repo, item))
    }

    fn snapshot<'a>(&'a self, repo: &'a Repo) -> SnapshotFuture<'a> {
        Box::pin(async move {
            let base = format!("repos/{}", repo.identity.project);
            let mut state = RemoteState::default();
            match api(repo, &base, false).await {
                Ok(v) => {
                    state.default_branch = match v["default_branch"].as_str() {
                        Some(branch) => Observation::success(branch.to_string()),
                        None => Observation::failure("Missing default branch"),
                    }
                }
                Err(e) => state.default_branch = Observation::failure(e),
            }
            let branches_url = format!("{base}/branches?per_page=100");
            let prs_url = format!("{base}/pulls?state=open&per_page=100");
            let issues_url = format!("{base}/issues?state=open&per_page=100");
            let releases_url = format!("{base}/releases?per_page=100");
            let (branches, prs, issues, releases) = tokio::join!(
                api(repo, &branches_url, true),
                api(repo, &prs_url, true),
                api(repo, &issues_url, true),
                api(repo, &releases_url, true)
            );
            state.branches = match branches.and_then(|v| flatten_pages(v, None)) {
                Ok(rows) => Observation::success(
                    rows.iter()
                        .map(|v| Item {
                            title: text(v, "name"),
                            detail: v["commit"]["sha"].as_str().unwrap_or("?").into(),
                            url: String::new(),
                            ..Default::default()
                        })
                        .collect(),
                ),
                Err(e) => Observation::failure(e),
            };
            match prs.and_then(|v| flatten_pages(v, None)) {
                Ok(rows) => {
                    state.prs = Observation::success(rows.iter().map(pr_item).collect());
                    state.proposals = Observation::success(
                        rows.iter()
                            .filter_map(|v| {
                                release_evidence(v, &repo.release_labels).map(|evidence| {
                                    let mut item = pr_item(v);
                                    item.detail = format!("{evidence} | {}", item.detail);
                                    item
                                })
                            })
                            .collect(),
                    );
                    state.review_requests = if rows.iter().any(|pr| {
                        pr["requested_reviewers"]
                            .as_array()
                            .is_some_and(|users| !users.is_empty())
                    }) {
                        match api(repo, "user", false).await {
                            Ok(user) => {
                                let login = text(&user, "login");
                                Observation::success(
                                    rows.iter()
                                        .filter(|pr| requested_reviewer(pr, &login))
                                        .map(pr_item)
                                        .collect(),
                                )
                            }
                            Err(error) => Observation::failure(error),
                        }
                    } else {
                        Observation::success(Vec::new())
                    };
                }
                Err(e) => {
                    state.prs = Observation::failure(&e);
                    state.proposals = Observation::failure(&e);
                    state.review_requests = Observation::failure(e);
                }
            }
            state.issues = match issues.and_then(|v| flatten_pages(v, None)) {
                Ok(rows) => Observation::success(
                    rows.iter()
                        .filter(|v| !is_pull_request(v))
                        .filter(|v| matches_issue_labels(v, &repo.issue_labels))
                        .map(issue_item)
                        .collect(),
                ),
                Err(e) => Observation::failure(e),
            };
            match releases.and_then(|v| flatten_pages(v, None)) {
                Ok(rows) => {
                    state.drafts = Observation::success(
                        rows.iter()
                            .filter(|v| v["draft"] == true)
                            .map(release_item)
                            .collect(),
                    );
                    state.published = Observation::success(
                        rows.iter()
                            .filter(|v| v["draft"] == false)
                            .map(release_item)
                            .collect(),
                    );
                }
                Err(e) => {
                    state.drafts = Observation::failure(&e);
                    state.published = Observation::failure(e);
                }
            }
            // Exact default-branch commit checks, including external status contexts.
            state.ci = if let Some(branch) = &state.default_branch.data {
                // Use the exact tip already returned by the branch listing.
                // Keep CI available when branch enumeration failed or omitted it.
                let tip = state.branches.data.as_ref().and_then(|branches| {
                    branches.iter().find(|item| {
                        item.title == *branch && item.detail != "?" && !item.detail.is_empty()
                    })
                });
                let sha = if let Some(tip) = tip {
                    Ok(tip.detail.clone())
                } else {
                    let branch =
                        url::form_urlencoded::byte_serialize(branch.as_bytes()).collect::<String>();
                    api(repo, &format!("{base}/commits/{branch}"), false)
                        .await
                        .map(|commit| text(&commit, "sha"))
                };
                match sha {
                    Ok(sha) => {
                        let checks = api(
                            repo,
                            &format!("{base}/commits/{sha}/check-runs?per_page=100"),
                            true,
                        )
                        .await
                        .and_then(|v| flatten_pages(v, Some("check_runs")));
                        let statuses = api(
                            repo,
                            &format!("{base}/commits/{sha}/status?per_page=100"),
                            true,
                        )
                        .await
                        .and_then(|v| flatten_pages(v, Some("statuses")));
                        match (checks, statuses) {
                            (Ok(checks), Ok(statuses)) => {
                                let mut items: Vec<_> = checks
                                    .iter()
                                    .map(|v| Item {
                                        title: text(v, "name"),
                                        url: text(v, "html_url"),
                                        detail: format!(
                                            "{} {} | {sha}",
                                            text(v, "status"),
                                            text(v, "conclusion")
                                        ),
                                        origin: check_origin(v),
                                        ..Default::default()
                                    })
                                    .collect();
                                items.extend(statuses.iter().map(|v| Item {
                                    title: text(v, "context"),
                                    url: text(v, "target_url"),
                                    detail: format!("{} | {sha}", text(v, "state")),
                                    origin: v["id"].as_u64().map(Origin::Status),
                                    ..Default::default()
                                }));
                                Observation::success(items)
                            }
                            (Err(e), _) | (_, Err(e)) => Observation::failure(e),
                        }
                    }
                    Err(e) => Observation::failure(e),
                }
            } else {
                Observation::failure("Default branch is unknown")
            };
            state.publication = if repo.release_workflows.is_empty() {
                Observation::unsupported()
            } else {
                let mut items = Vec::new();
                let mut error = None;
                for workflow in &repo.release_workflows {
                    let encoded = url::form_urlencoded::byte_serialize(workflow.as_bytes())
                        .collect::<String>();
                    match api(
                        repo,
                        &format!("{base}/actions/workflows/{encoded}/runs?per_page=100"),
                        true,
                    )
                    .await
                    .and_then(|v| flatten_pages(v, Some("workflow_runs")))
                    {
                        Ok(rows) => {
                            // Retain every running attempt, plus the latest completed attempt.
                            let mut completed = false;
                            for v in rows {
                                if v["status"] != "completed" {
                                    items.push(run_item(&v));
                                } else if !completed {
                                    items.push(run_item(&v));
                                    completed = true;
                                }
                            }
                        }
                        Err(e) => {
                            error = Some(e);
                            break;
                        }
                    }
                }
                match error {
                    Some(e) => Observation::failure(e),
                    None => Observation::success(items),
                }
            };
            state
        })
    }
}

pub fn repo_url(repo: &Repo) -> Option<String> {
    if repo.identity.kind == ProviderKind::Local {
        None
    } else {
        Some(format!(
            "https://{}/{}",
            repo.identity.host, repo.identity.project
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Rust's test harness runs different #[test]/#[tokio::test] fns
    // concurrently on separate threads by default, but PHROURION_GH is
    // process-global. Every test below that sets it holds this lock for
    // its whole body so no two such tests interleave.
    static GH_ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    fn test_repo() -> Repo {
        Repo {
            id: "t".into(),
            name: "t".into(),
            path: std::env::temp_dir(),
            remote: "origin".into(),
            identity: crate::model::Remote {
                kind: ProviderKind::Github,
                host: "example.com".into(),
                project: "org/repo".into(),
            },
            enabled: true,
            release_workflows: vec![],
            release_labels: vec![],
            issue_labels: vec![],
            workspaces: vec![],
        }
    }

    // Written by a child process. A handle of our own could be inherited by a process
    // that another test is just starting, and a file open for writing cannot be run.
    fn write_executable(dir: &std::path::Path, name: &str, contents: &str) -> std::path::PathBuf {
        use std::io::Write;
        let path = dir.join(name);
        let mut child = std::process::Command::new("sh")
            .args(["-c", "cat > \"$0\" && chmod 755 \"$0\""])
            .arg(&path)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(contents.as_bytes()).unwrap();
        drop(stdin);
        assert!(child.wait().unwrap().success());
        path
    }

    // A fake `gh` for testing api()/Github::snapshot() without a real
    // network call or a `gh` installation. api()'s args are always
    // `api --hostname HOST --method GET ENDPOINT [--paginate --slurp]`,
    // so the endpoint is always positional arg $6. `overrides` maps an
    // endpoint substring to the raw JSON gh would print for it; anything
    // else gets an empty page (`[[]]` for --paginate --slurp calls, `{}`
    // otherwise) so the rest of snapshot()'s concurrent calls succeed
    // harmlessly instead of hanging or failing the whole snapshot.
    fn fake_gh(dir: &std::path::Path, overrides: &[(&str, &str)]) -> std::path::PathBuf {
        let mut script = String::from("#!/bin/sh\nendpoint=\"$6\"\ncase \"$endpoint\" in\n");
        for (pattern, body) in overrides {
            script.push_str(&format!("  *{pattern}*) printf '%s' '{body}' ;;\n"));
        }
        script.push_str(
            "  *) if [ \"$7\" = \"--paginate\" ]; then printf '%s' '[[]]'; else printf '%s' '{}'; fi ;;\n",
        );
        script.push_str("esac\n");
        write_executable(dir, "fake-gh", &script)
    }

    // Caller must hold GH_ENV_LOCK for the duration of this call.
    async fn with_fake_gh<T>(gh: &std::path::Path, fut: impl std::future::Future<Output = T>) -> T {
        let previous = std::env::var("PHROURION_GH").ok();
        unsafe {
            std::env::set_var("PHROURION_GH", gh);
        }
        let result = fut.await;
        unsafe {
            match &previous {
                Some(v) => std::env::set_var("PHROURION_GH", v),
                None => std::env::remove_var("PHROURION_GH"),
            }
        }
        result
    }

    #[test]
    fn pagination_requires_every_page_to_have_expected_shape() {
        assert_eq!(flatten_pages(json!([[1], [2, 3]]), None).unwrap().len(), 3);
        assert!(flatten_pages(json!([[1], {"message":"denied"}]), None).is_err());
        assert!(flatten_pages(json!({"message":"denied"}), None).is_err());
    }

    #[test]
    fn pagination_reports_the_missing_field_when_a_page_has_no_requested_key() {
        let error = flatten_pages(json!([{"check_runs": []}, {}]), Some("check_runs"))
            .unwrap_err()
            .to_string();

        assert!(
            error.contains("Missing paginated field `check_runs`"),
            "{error}"
        );
    }

    #[test]
    fn rate_limit_detection_matches_ghs_stderr_phrasing_only() {
        assert!(is_rate_limited(
            "gh: API rate limit exceeded for user ID 123. (HTTP 403)"
        ));
        assert!(is_rate_limited(
            "gh: You have exceeded a secondary rate limit. (HTTP 403)"
        ));
        assert!(is_rate_limited("gh: (HTTP 429)"));
        assert!(!is_rate_limited("gh: Not Found (HTTP 404)"));
        assert!(!is_rate_limited("gh: Bad credentials (HTTP 401)"));
    }

    #[test]
    fn review_requests_match_the_authenticated_login_only() {
        let pr = json!({
            "requested_reviewers": [{"login": "octocat"}, {"login": "hubot"}],
        });
        assert!(requested_reviewer(&pr, "octocat"));
        assert!(!requested_reviewer(&pr, "someone-else"));
        assert!(!requested_reviewer(&pr, ""));
        assert!(!requested_reviewer(&json!({}), "octocat"));
    }

    #[test]
    fn issue_label_filter_is_permissive_when_empty_and_an_any_match_otherwise() {
        let issue = json!({"labels": [{"name": "bug"}, {"name": "triage"}]});
        assert!(matches_issue_labels(&issue, &[]));
        assert!(matches_issue_labels(&issue, &["bug".into()]));
        assert!(matches_issue_labels(
            &issue,
            &["unrelated".into(), "triage".into()]
        ));
        assert!(!matches_issue_labels(&issue, &["unrelated".into()]));
        assert!(!matches_issue_labels(&json!({}), &["bug".into()]));
    }

    #[test]
    fn issue_listing_excludes_pull_requests_and_joins_labels() {
        let issue = json!({
            "number": 42,
            "title": "Crash on empty registry",
            "html_url": "https://github.com/o/r/issues/42",
            "labels": [{"name": "bug"}, {"name": "triage"}],
        });
        let pr = json!({
            "number": 43,
            "title": "Fix crash",
            "pull_request": {"url": "https://api.github.com/repos/o/r/pulls/43"},
        });
        assert!(!is_pull_request(&issue));
        assert!(is_pull_request(&pr));
        let item = issue_item(&issue);
        assert_eq!(item.title, "#42 Crash on empty registry");
        assert_eq!(item.url, "https://github.com/o/r/issues/42");
        assert_eq!(item.detail, "bug, triage");
    }

    #[test]
    fn text_and_issue_items_tolerate_missing_or_malformed_optional_fields() {
        assert_eq!(text(&json!({"title": 42}), "title"), "");
        assert_eq!(text(&json!({}), "title"), "");

        let item = issue_item(&json!({
            "number": 7,
            "title": "Incomplete issue",
            "labels": [{"name": "bug"}, {"name": 42}, "malformed"],
        }));
        assert_eq!(item.title, "#7 Incomplete issue");
        assert_eq!(item.detail, "bug");
    }

    #[test]
    fn unlabeled_release_branches_are_detected_but_version_fixes_are_not() {
        assert_eq!(
            release_evidence(
                &json!({"head":{"ref":"release-please--branches--main"}}),
                &[]
            )
            .as_deref(),
            Some("Release Please branch")
        );
        assert!(release_evidence(&json!({"title":"fix: bump runtime version"}), &[]).is_none());
        assert_eq!(
            release_evidence(&json!({"title":"chore(main): release 1.2.3"}), &[]).as_deref(),
            Some("candidate: title only")
        );
    }

    #[test]
    fn release_evidence_detects_the_autorelease_pending_label() {
        assert_eq!(
            release_evidence(&json!({"labels":[{"name":"autorelease: pending"}]}), &[]).as_deref(),
            Some("release label")
        );
    }

    #[test]
    fn release_evidence_detects_a_caller_configured_release_label_but_not_an_unrelated_one() {
        let labels = ["needs-release".to_string()];
        assert_eq!(
            release_evidence(&json!({"labels":[{"name":"needs-release"}]}), &labels).as_deref(),
            Some("release label")
        );
        assert!(release_evidence(&json!({"labels":[{"name":"unrelated"}]}), &labels).is_none());
    }

    #[test]
    fn release_evidence_detects_any_of_the_three_title_prefixes() {
        assert!(release_evidence(&json!({"title": "chore: release 1.0"}), &[]).is_some());
        assert!(release_evidence(&json!({"title": "release: cut 2.0"}), &[]).is_some());
        assert!(release_evidence(&json!({"title": "unrelated change"}), &[]).is_none());
    }

    #[test]
    fn pr_item_formats_title_url_and_detail_from_a_pull_request() {
        let v = json!({
            "number": 42,
            "title": "Add feature",
            "html_url": "https://example.com/pr/42",
            "head": {"ref": "feature-x", "sha": "abcdef1"},
            "base": {"ref": "main"},
            "draft": false
        });
        let item = pr_item(&v);
        assert_eq!(item.title, "#42 Add feature");
        assert_eq!(item.url, "https://example.com/pr/42");
        assert_eq!(item.detail, "feature-x -> main | head abcdef1 | open");
    }

    #[test]
    fn pr_item_uses_placeholders_and_marks_drafts() {
        let item = pr_item(&json!({
            "number": 9,
            "title": "Draft change",
            "draft": true,
        }));
        assert_eq!(item.title, "#9 Draft change");
        assert_eq!(item.url, "");
        assert_eq!(item.detail, "? -> ? | head ? | draft");
    }

    #[test]
    fn release_item_formats_tag_url_and_published_detail() {
        let v = json!({
            "tag_name": "v1.2.3",
            "html_url": "https://example.com/releases/v1.2.3",
            "published_at": "2024-01-01T00:00:00Z"
        });
        let item = release_item(&v);
        assert_eq!(item.title, "v1.2.3");
        assert_eq!(item.url, "https://example.com/releases/v1.2.3");
        assert_eq!(item.detail, "published 2024-01-01T00:00:00Z");
    }

    #[test]
    fn run_item_formats_status_conclusion_and_sha() {
        let v = json!({
            "name": "CI",
            "html_url": "https://example.com/runs/1",
            "status": "completed",
            "conclusion": "success",
            "head_sha": "deadbee"
        });
        let item = run_item(&v);
        assert_eq!(item.title, "CI");
        assert_eq!(item.url, "https://example.com/runs/1");
        assert_eq!(item.detail, "completed success | deadbee");
    }

    #[test]
    fn release_and_workflow_items_use_empty_strings_for_missing_fields() {
        let release = release_item(&json!({}));
        assert_eq!(release.title, "");
        assert_eq!(release.url, "");
        assert_eq!(release.detail, "published ");

        let run = run_item(&json!({}));
        assert_eq!(run.title, "");
        assert_eq!(run.url, "");
        assert_eq!(run.detail, "  | ");
    }

    #[tokio::test]
    async fn adapter_dispatches_supported_providers_and_falls_back_to_unsupported() {
        let _forgejo_guard = crate::test_support::FORGEJO_ENV_LOCK.lock().await;
        let _gitlab_guard = crate::gitlab::GITLAB_ENV_LOCK.lock().await;
        let _bitbucket_guard = crate::bitbucket::BITBUCKET_ENV_LOCK.lock().await;
        let _gh_guard = GH_ENV_LOCK.lock().await;
        let repo = test_repo();

        // Force a fast, deterministic failure instead of depending on
        // whether a real `gh` is installed or reachable in this environment.
        let previous_gh = std::env::var("PHROURION_GH").ok();
        unsafe {
            std::env::set_var("PHROURION_GH", "/nonexistent/phrourion-test-gh-binary");
        }
        let github_state = adapter(&ProviderKind::Github).snapshot(&repo).await;
        unsafe {
            match &previous_gh {
                Some(v) => std::env::set_var("PHROURION_GH", v),
                None => std::env::remove_var("PHROURION_GH"),
            }
        }

        let previous_url = std::env::var("PHROURION_FORGEJO_TEST_URL").ok();
        unsafe {
            // Nothing listens on this local port: an instant, network- and
            // DNS-independent connection refusal (it's a literal IP).
            std::env::set_var("PHROURION_FORGEJO_TEST_URL", "http://127.0.0.1:1");
        }
        let forgejo_state = adapter(&ProviderKind::Forgejo).snapshot(&repo).await;
        unsafe {
            match &previous_url {
                Some(v) => std::env::set_var("PHROURION_FORGEJO_TEST_URL", v),
                None => std::env::remove_var("PHROURION_FORGEJO_TEST_URL"),
            }
        }

        let previous_gitlab_url = std::env::var("PHROURION_GITLAB_BASE_URL").ok();
        unsafe {
            std::env::set_var("PHROURION_GITLAB_BASE_URL", "http://127.0.0.1:1/api/v4/");
        }
        let gitlab_state = adapter(&ProviderKind::Gitlab).snapshot(&repo).await;
        unsafe {
            match &previous_gitlab_url {
                Some(value) => std::env::set_var("PHROURION_GITLAB_BASE_URL", value),
                None => std::env::remove_var("PHROURION_GITLAB_BASE_URL"),
            }
        }

        let previous_bitbucket_url = std::env::var("PHROURION_BITBUCKET_BASE_URL").ok();
        unsafe {
            std::env::set_var("PHROURION_BITBUCKET_BASE_URL", "http://127.0.0.1:1/2.0/");
        }
        let bitbucket_state = adapter(&ProviderKind::Bitbucket).snapshot(&repo).await;
        unsafe {
            match &previous_bitbucket_url {
                Some(value) => std::env::set_var("PHROURION_BITBUCKET_BASE_URL", value),
                None => std::env::remove_var("PHROURION_BITBUCKET_BASE_URL"),
            }
        }

        let unsupported_state = adapter(&ProviderKind::Local).snapshot(&repo).await;

        // Unsupported never attempts anything: every field is the disabled
        // placeholder, not an error.
        assert!(!unsupported_state.default_branch.supported);

        // Github attempted (and failed to even start) a real call — a
        // *supported* feature that errored, observably distinct both from
        // "feature disabled" and from api()'s own success path.
        let github_error = github_state
            .default_branch
            .error
            .clone()
            .unwrap_or_default();
        assert!(github_state.default_branch.supported);
        assert!(
            github_error.contains("Cannot start"),
            "expected a process-spawn failure, got: {github_error}"
        );

        assert!(forgejo_state.default_branch.supported);
        assert!(forgejo_state.default_branch.error.is_some());
        assert!(gitlab_state.default_branch.supported);
        assert!(gitlab_state.default_branch.error.is_some());
        assert!(bitbucket_state.default_branch.supported);
        assert!(bitbucket_state.default_branch.error.is_some());
    }

    #[tokio::test]
    async fn api_retries_on_a_rate_limited_error_then_succeeds() {
        let _guard = GH_ENV_LOCK.lock().await;
        let dir = tempfile::tempdir().unwrap();
        let counter = dir.path().join("count");
        let script = format!(
            "#!/bin/sh\n\
             n=$(cat '{counter}' 2>/dev/null || echo 0)\n\
             n=$((n+1))\n\
             echo \"$n\" > '{counter}'\n\
             if [ \"$n\" -lt 2 ]; then\n\
             \x20 echo 'secondary rate limit exceeded' >&2\n\
             \x20 exit 1\n\
             fi\n\
             printf '%s' '{{\"ok\":true}}'\n",
            counter = counter.display()
        );
        let gh = write_executable(dir.path(), "fake-gh-retry", &script);
        let repo = test_repo();
        let previous_backoff = std::env::var("PHROURION_RATE_LIMIT_BACKOFF_MS").ok();
        unsafe {
            std::env::set_var("PHROURION_RATE_LIMIT_BACKOFF_MS", "1");
        }
        let value = with_fake_gh(&gh, api(&repo, "some/endpoint", false)).await;
        unsafe {
            match &previous_backoff {
                Some(v) => std::env::set_var("PHROURION_RATE_LIMIT_BACKOFF_MS", v),
                None => std::env::remove_var("PHROURION_RATE_LIMIT_BACKOFF_MS"),
            }
        }
        let value = value.expect("should succeed after one retry");
        assert_eq!(value["ok"], true);
        assert_eq!(
            std::fs::read_to_string(&counter).unwrap().trim(),
            "2",
            "expected exactly one retry"
        );
    }

    #[tokio::test]
    async fn api_gives_up_after_exhausting_rate_limit_retries() {
        let _guard = GH_ENV_LOCK.lock().await;
        let dir = tempfile::tempdir().unwrap();
        let counter = dir.path().join("count");
        let script = format!(
            "#!/bin/sh\n\
             n=$(cat '{counter}' 2>/dev/null || echo 0)\n\
             n=$((n+1))\n\
             echo \"$n\" > '{counter}'\n\
             echo 'secondary rate limit exceeded' >&2\n\
             exit 1\n",
            counter = counter.display()
        );
        let gh = write_executable(dir.path(), "fake-gh-exhaust", &script);
        let repo = test_repo();
        let previous_backoff = std::env::var("PHROURION_RATE_LIMIT_BACKOFF_MS").ok();
        unsafe {
            std::env::set_var("PHROURION_RATE_LIMIT_BACKOFF_MS", "1");
        }
        let result = with_fake_gh(&gh, api(&repo, "some/endpoint", false)).await;
        unsafe {
            match &previous_backoff {
                Some(v) => std::env::set_var("PHROURION_RATE_LIMIT_BACKOFF_MS", v),
                None => std::env::remove_var("PHROURION_RATE_LIMIT_BACKOFF_MS"),
            }
        }
        assert!(result.is_err());
        // RATE_LIMIT_ATTEMPTS = 3: exactly 3 attempts — neither a premature
        // give-up nor an infinite retry loop.
        assert_eq!(std::fs::read_to_string(&counter).unwrap().trim(), "3");
    }

    #[tokio::test]
    async fn api_uses_github_http_token_without_gh() {
        let _guard = GH_ENV_LOCK.lock().await;
        let server = crate::test_support::test_server(|request| {
            assert_eq!(request.header("authorization"), Some("Bearer github-token"));
            assert_eq!(request.path(), "/user");
            crate::test_support::response(200, r#"{"login":"octocat"}"#)
        })
        .await;
        let previous_token = std::env::var("PHROURION_GITHUB_TOKEN").ok();
        let previous_base = std::env::var("PHROURION_GITHUB_BASE_URL").ok();
        unsafe {
            std::env::set_var("PHROURION_GITHUB_TOKEN", "github-token");
            std::env::set_var("PHROURION_GITHUB_BASE_URL", server.root_url());
        }
        let value = api(&test_repo(), "user", false).await.unwrap();
        unsafe {
            match previous_token {
                Some(value) => std::env::set_var("PHROURION_GITHUB_TOKEN", value),
                None => std::env::remove_var("PHROURION_GITHUB_TOKEN"),
            }
            match previous_base {
                Some(value) => std::env::set_var("PHROURION_GITHUB_BASE_URL", value),
                None => std::env::remove_var("PHROURION_GITHUB_BASE_URL"),
            }
        }
        assert_eq!(value["login"], "octocat");
    }

    #[tokio::test]
    async fn github_http_api_follows_link_header_pagination() {
        let _guard = GH_ENV_LOCK.lock().await;
        let server = crate::test_support::test_server(|request| {
            assert_eq!(request.header("authorization"), Some("Bearer github-token"));
            match request.path() {
                "/items" => crate::test_support::response(200, r#"[{"id":1}]"#)
                    .header("Link", "</items?page=2>; rel=\"next\""),
                "/items?page=2" => crate::test_support::response(200, r#"[{"id":2}]"#),
                path => panic!("unexpected GitHub endpoint {path}"),
            }
        })
        .await;
        let previous_token = std::env::var("PHROURION_GITHUB_TOKEN").ok();
        let previous_base = std::env::var("PHROURION_GITHUB_BASE_URL").ok();
        unsafe {
            std::env::set_var("PHROURION_GITHUB_TOKEN", "github-token");
            std::env::set_var("PHROURION_GITHUB_BASE_URL", server.root_url());
        }
        let value = api(&test_repo(), "items", true).await.unwrap();
        unsafe {
            match previous_token {
                Some(value) => std::env::set_var("PHROURION_GITHUB_TOKEN", value),
                None => std::env::remove_var("PHROURION_GITHUB_TOKEN"),
            }
            match previous_base {
                Some(value) => std::env::set_var("PHROURION_GITHUB_BASE_URL", value),
                None => std::env::remove_var("PHROURION_GITHUB_BASE_URL"),
            }
        }
        assert_eq!(flatten_pages(value, None).unwrap().len(), 2);
    }

    #[tokio::test]
    async fn github_snapshot_reuses_branch_tip_and_skips_unneeded_login() {
        let _guard = GH_ENV_LOCK.lock().await;
        let dir = tempfile::tempdir().unwrap();
        let gh = write_executable(
            dir.path(),
            "gh",
            r#"#!/bin/sh
echo "$6" >> calls
case "$6" in
  repos/org/repo) echo '{"default_branch":"main"}' ;;
  */branches*) echo '[[{"name":"main","commit":{"sha":"abc"}}]]' ;;
  */commits/abc/check-runs*) echo '[{"check_runs":[]}]' ;;
  */commits/abc/status*) echo '[{"statuses":[]}]' ;;
  */pulls*|*/issues*|*/releases*) echo '[[]]' ;;
  *) exit 1 ;;
esac
"#,
        );
        let mut repo = test_repo();
        repo.path = dir.path().into();
        let state = with_fake_gh(&gh, Github.snapshot(&repo)).await;
        assert!(state.ci.data.unwrap().is_empty());
        assert!(state.review_requests.data.unwrap().is_empty());
        let calls = std::fs::read_to_string(dir.path().join("calls")).unwrap();
        assert_eq!(calls.lines().count(), 7, "{calls}");
    }

    #[tokio::test]
    async fn github_snapshot_resolves_reviewers_and_falls_back_to_commit_lookup() {
        let _guard = GH_ENV_LOCK.lock().await;
        let dir = tempfile::tempdir().unwrap();
        let gh = fake_gh(
            dir.path(),
            &[
                ("pulls", r#"[[{"requested_reviewers":[{"login":"me"}]}]]"#),
                ("user", r#"{"login":"me"}"#),
                ("commits/main", r#"{"sha":"abc"}"#),
                ("commits/abc/check-runs", r#"[{"check_runs":[]}]"#),
                ("commits/abc/status", r#"[{"statuses":[]}]"#),
                ("branches", "[[]]"),
                ("repos/org/repo", r#"{"default_branch":"main"}"#),
            ],
        );
        let state = with_fake_gh(&gh, Github.snapshot(&test_repo())).await;
        assert_eq!(state.review_requests.data.unwrap().len(), 1);
        assert!(state.ci.data.unwrap().is_empty());
    }

    #[tokio::test]
    async fn github_snapshot_splits_releases_into_drafts_and_published() {
        let _guard = GH_ENV_LOCK.lock().await;
        let dir = tempfile::tempdir().unwrap();
        let gh = fake_gh(
            dir.path(),
            &[(
                "releases",
                r#"[[{"tag_name":"v1-draft","draft":true,"html_url":"u1","published_at":""},{"tag_name":"v2-published","draft":false,"html_url":"u2","published_at":"2024-01-01"}]]"#,
            )],
        );
        let repo = test_repo();
        let state = with_fake_gh(&gh, Github.snapshot(&repo)).await;

        let drafts = state.drafts.data.expect("drafts should be populated");
        assert_eq!(drafts.len(), 1);
        assert_eq!(drafts[0].title, "v1-draft");

        let published = state.published.data.expect("published should be populated");
        assert_eq!(published.len(), 1);
        assert_eq!(published[0].title, "v2-published");
    }

    #[tokio::test]
    async fn github_snapshot_filters_pull_requests_out_of_issues() {
        let _guard = GH_ENV_LOCK.lock().await;
        let dir = tempfile::tempdir().unwrap();
        let gh = fake_gh(
            dir.path(),
            &[(
                "issues",
                r#"[[{"number":1,"title":"real issue","html_url":"u1","labels":[]},{"number":2,"title":"a pr shaped like an issue","html_url":"u2","labels":[],"pull_request":{}}]]"#,
            )],
        );
        let repo = test_repo();
        let state = with_fake_gh(&gh, Github.snapshot(&repo)).await;

        let issues = state.issues.data.expect("issues should be populated");
        assert_eq!(issues.len(), 1);
        assert!(issues[0].title.contains("real issue"));
    }

    #[tokio::test]
    async fn github_snapshot_publication_retains_every_running_attempt_plus_latest_completed() {
        let _guard = GH_ENV_LOCK.lock().await;
        let dir = tempfile::tempdir().unwrap();
        let gh = fake_gh(
            dir.path(),
            &[(
                "actions/workflows",
                r#"[{"workflow_runs":[
                    {"name":"r1","html_url":"u1","status":"in_progress","conclusion":"","head_sha":"s1"},
                    {"name":"r2","html_url":"u2","status":"completed","conclusion":"success","head_sha":"s2"},
                    {"name":"r3","html_url":"u3","status":"completed","conclusion":"failure","head_sha":"s3"}
                ]}]"#,
            )],
        );
        let mut repo = test_repo();
        repo.release_workflows = vec!["ci.yml".into()];
        let state = with_fake_gh(&gh, Github.snapshot(&repo)).await;

        let items = state
            .publication
            .data
            .expect("publication should be populated");
        assert_eq!(
            items.len(),
            2,
            "should keep the running run plus only the latest completed one"
        );
        assert_eq!(items[0].title, "r1");
        assert_eq!(items[1].title, "r2");
    }

    #[tokio::test]
    async fn initial_backoff_defaults_to_one_second_and_honors_the_test_override() {
        let _guard = GH_ENV_LOCK.lock().await;
        let previous = std::env::var("PHROURION_RATE_LIMIT_BACKOFF_MS").ok();
        unsafe {
            std::env::remove_var("PHROURION_RATE_LIMIT_BACKOFF_MS");
        }
        assert_eq!(initial_backoff(), RATE_LIMIT_BACKOFF);

        unsafe {
            std::env::set_var("PHROURION_RATE_LIMIT_BACKOFF_MS", "42");
        }
        assert_eq!(initial_backoff(), Duration::from_millis(42));

        unsafe {
            match &previous {
                Some(v) => std::env::set_var("PHROURION_RATE_LIMIT_BACKOFF_MS", v),
                None => std::env::remove_var("PHROURION_RATE_LIMIT_BACKOFF_MS"),
            }
        }
    }

    #[test]
    fn repo_url_is_none_for_local_and_a_github_style_https_url_otherwise() {
        let mut repo = test_repo();
        repo.identity.kind = ProviderKind::Local;
        assert_eq!(repo_url(&repo), None);

        repo.identity.kind = ProviderKind::Github;
        repo.identity.host = "example.com".into();
        repo.identity.project = "org/repo".into();
        assert_eq!(repo_url(&repo), Some("https://example.com/org/repo".into()));
    }

    // Answers like fake_gh, and with an error and exit code 1 for the endpoints in `refused`.
    // Every endpoint asked for is added to the file `calls`.
    fn failing_job_gh(dir: &std::path::Path, refused: &[(&str, &str)]) -> std::path::PathBuf {
        let mut script = String::from("#!/bin/sh\necho \"$6 $7\" >> calls\ncase \"$6 $7\" in\n");
        for (pattern, error) in refused {
            script.push_str(&format!("  {pattern}) echo '{error}' >&2; exit 1 ;;\n"));
        }
        let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/github");
        script.push_str(&format!(
            r#"  */actions/jobs/7/logs*) cat '{fixtures}/job-log.txt' ;;
  */actions/jobs/7*) echo '{{"name":"validate","steps":[{{"name":"Run npm ci","conclusion":"success"}},{{"name":"Run npm test","conclusion":"failure"}}]}}' ;;
  */check-runs/7/annotations*) printf '['; cat '{fixtures}/annotations.json'; printf ']' ;;
  */actions/runs/9/jobs*) echo '[{{"jobs":[{{"id":6,"conclusion":"success"}},{{"id":7,"conclusion":"failure"}}]}}]' ;;
  */actions/runs/8/jobs*) echo '[{{"jobs":[]}}]' ;;
  *) echo "unexpected $6" >&2; exit 1 ;;
esac
"#
        ));
        write_executable(dir, "gh", &script)
    }

    async fn github_failure(origin: Origin, refused: &[(&str, &str)]) -> (Failure, String) {
        let _guard = GH_ENV_LOCK.lock().await;
        let dir = tempfile::tempdir().unwrap();
        let gh = failing_job_gh(dir.path(), refused);
        let mut repo = test_repo();
        repo.path = dir.path().into();
        let item = Item {
            title: "validate".into(),
            detail: "completed failure | abc".into(),
            origin: Some(origin),
            ..Item::default()
        };
        let failure = with_fake_gh(&gh, Github.failure(&repo, &item)).await;
        let calls = std::fs::read_to_string(dir.path().join("calls")).unwrap_or_default();
        (failure, calls)
    }

    #[tokio::test]
    async fn a_failed_job_gives_step_error_place_and_log() {
        let (failure, _) = github_failure(Origin::Job(7), &[]).await;
        assert_eq!(failure.job.as_deref(), Some("validate"));
        assert_eq!(failure.step.as_deref(), Some("Run npm test"));
        assert_eq!(
            failure.message.as_deref(),
            Some("Error: a tagged pin requires a replacement tag")
        );
        assert_eq!(failure.location.as_deref(), Some("src/bump-pins.ts:40"));
        assert_eq!(failure.source, FailureSource::Annotation);
        assert!(failure.log.unwrap().contains("Failed Tests 1"));
        assert!(failure.complete && failure.note.is_none());
    }

    #[tokio::test]
    async fn the_log_is_used_when_annotations_are_missing() {
        let refused = [("*/annotations*", "gh: Not Found (HTTP 404)")];
        let (failure, _) = github_failure(Origin::Job(7), &refused).await;
        assert_eq!(failure.source, FailureSource::Log);
        assert_eq!(
            failure.message.as_deref(),
            Some("Error: a tagged pin requires a replacement tag")
        );
    }

    #[tokio::test]
    async fn a_403_log_is_named_and_tried_again_later() {
        let refused = [("*/logs*", "gh: Resource not accessible (HTTP 403)")];
        let (failure, _) = github_failure(Origin::Job(7), &refused).await;
        assert_eq!(failure.source, FailureSource::Annotation);
        assert_eq!(failure.note.as_deref(), Some("No access to the log"));
        assert!(failure.log.is_none() && !failure.complete);
    }

    #[tokio::test]
    async fn escape_codes_are_allowed_only_when_gh_asks_for_it() {
        let (_, calls) = github_failure(Origin::Job(7), &[]).await;
        assert!(!calls.contains("--allow-escape-sequences"), "{calls}");
        let refused = [(
            "*\"/logs \"",
            "the response contains terminal escape sequences; pass --allow-escape-sequences to output it anyway",
        )];
        let (failure, calls) = github_failure(Origin::Job(7), &refused).await;
        assert!(calls.contains("/logs --allow-escape-sequences"), "{calls}");
        assert!(failure.log.is_some());
    }

    #[tokio::test]
    async fn a_failed_run_is_explained_by_its_failed_job() {
        let (failure, _) = github_failure(Origin::Run { id: 9, attempt: 1 }, &[]).await;
        assert_eq!(failure.step.as_deref(), Some("Run npm test"));
    }

    #[tokio::test]
    async fn a_run_without_jobs_says_so() {
        let (failure, _) = github_failure(Origin::Run { id: 8, attempt: 1 }, &[]).await;
        assert_eq!(failure.source, FailureSource::None);
        assert_eq!(
            failure.note.as_deref(),
            Some("The run failed without a failed job")
        );
        assert!(failure.complete);
    }

    #[tokio::test]
    async fn checks_of_another_service_get_no_invented_error() {
        let (failure, calls) = github_failure(Origin::Status(7), &[]).await;
        assert_eq!(calls, "");
        assert!(failure.message.is_none() && failure.log.is_none());
        assert_eq!(
            failure.note.as_deref(),
            Some("Reported by another service; its page has the details")
        );
        // A check run of another app can still carry annotations, but has no job.
        let (failure, calls) = github_failure(Origin::Check(7), &[]).await;
        assert!(!calls.contains("actions/jobs"), "{calls}");
        assert_eq!(failure.source, FailureSource::Annotation);
    }

    #[tokio::test]
    async fn a_missing_log_is_looked_for_again() {
        let refused = [("*/logs*", "gh: Not Found (HTTP 404)")];
        let (failure, _) = github_failure(Origin::Job(7), &refused).await;
        assert_eq!(failure.note.as_deref(), Some("The log is not available"));
        assert!(!failure.complete);
        let refused = [("*/logs*", "gh: Gone (HTTP 410)")];
        let (failure, _) = github_failure(Origin::Job(7), &refused).await;
        assert!(failure.complete);
    }

    #[test]
    fn a_rate_limit_is_not_called_missing_access() {
        let error = anyhow::anyhow!("gh: API rate limit exceeded for user (HTTP 403)");
        let failure = explain(None, None, Ok(Vec::new()), Err(error));
        assert_eq!(
            failure.note.as_deref(),
            Some("The rate limit was reached before the log was read")
        );
        assert!(!failure.complete);
    }

    #[test]
    fn runs_remember_their_attempt() {
        let item = run_item(&json!({"id": 9, "run_attempt": 2}));
        assert_eq!(item.origin, Some(Origin::Run { id: 9, attempt: 2 }));
    }

    #[test]
    fn check_runs_remember_who_made_them() {
        let run = |slug: &str| json!({"id": 7, "app": {"slug": slug}});
        assert_eq!(check_origin(&run("github-actions")), Some(Origin::Job(7)));
        assert_eq!(check_origin(&run("codecov")), Some(Origin::Check(7)));
        assert_eq!(check_origin(&json!({})), None);
    }
}
