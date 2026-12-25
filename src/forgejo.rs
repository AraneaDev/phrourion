//! Forgejo/Gitea-compatible hosting adapter. HTTP-based: no gh-equivalent CLI
//! exists for Forgejo, so this talks to the REST API directly.

use crate::{
    auth::{KeyringCredentialStore, resolve_credential},
    model::{Failure, Item, Observation, Origin, ProviderKind, RemoteState, Repo},
    provider::{self, FailureFuture, RemoteProvider, SnapshotFuture},
    provider_http::{Auth, HttpClient},
};
use anyhow::{Context, Result};
use reqwest::StatusCode;
use serde_json::Value;
use std::fmt;

// Carries the HTTP status alongside the message so callers can distinguish a
// disabled repo feature (404 on /pulls, /releases, /issues) from a real
// failure, without parsing the Display string back apart.
#[derive(Debug)]
struct HttpError {
    status: StatusCode,
    message: String,
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.status, self.message)
    }
}

impl std::error::Error for HttpError {}

fn is_not_found(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<HttpError>()
        .is_some_and(|e| e.status == StatusCode::NOT_FOUND)
}

pub fn env_token_var(host: &str) -> String {
    crate::auth::env_var_for_host(host)
}

pub(crate) fn base_url(host: &str) -> String {
    let root =
        std::env::var("PHROURION_FORGEJO_TEST_URL").unwrap_or_else(|_| format!("https://{host}"));
    format!("{root}/api/v1")
}

fn client(host: &str) -> Result<HttpClient> {
    let credential =
        resolve_credential(&KeyringCredentialStore, ProviderKind::Forgejo, host, None)?;
    let auth = credential
        .secret()
        .map(|token| Auth::Token(token.into()))
        .unwrap_or(Auth::None);
    HttpClient::new(&base_url(host), auth)
}

/// The start of a link to this server. Forgejo leaves it out of the links to its own CI.
fn web_root(host: &str) -> String {
    base_url(host).trim_end_matches("/api/v1").to_string()
}

fn absolute(host: &str, url: String) -> String {
    if url.starts_with('/') {
        web_root(host) + &url
    } else {
        url
    }
}

/// The number of the run and the place of the job in it, if this is a link to a job of
/// the project on this server.
fn job_link(repo: &Repo, url: &str) -> Option<(u64, usize)> {
    let url = absolute(&repo.identity.host, url.to_string());
    let path = url
        .strip_prefix(&web_root(&repo.identity.host))?
        .strip_prefix(&format!("/{}/actions/runs/", repo.identity.project))?;
    let (run, job) = path.split_once("/jobs/")?;
    Some((run.parse().ok()?, job.split('/').next()?.parse().ok()?))
}

/// Finds the job behind a failed commit status, and reads its log.
async fn job_failure(repo: &Repo, item: &Item) -> Result<Failure> {
    let Some((number, place)) = job_link(repo, &item.url) else {
        return Ok(Failure::noted(provider::OTHER_SERVICE, true));
    };
    let host = repo.identity.host.as_str();
    let actions = format!("repos/{}/actions", repo.identity.project);
    let runs = get(
        host,
        &format!("{actions}/runs"),
        &[("run_number", &number.to_string())],
    )
    .await?;
    // A server that does not know the filter answers with other runs too.
    let run = runs["workflow_runs"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|run| run["index_in_repo"] == number)
        .and_then(|run| run["id"].as_u64())
        .context("The run was not found")?;
    let jobs = get(host, &format!("{actions}/runs/{run}/jobs"), &[]).await?;
    let jobs = jobs.as_array().context("Expected a list of jobs")?;
    // The status is called "workflow / job (event)".
    let is_named = |job: &&Value| {
        job["name"]
            .as_str()
            .is_some_and(|name| item.title.contains(&format!("/ {name} (")))
    };
    let job = jobs
        .get(place)
        .filter(is_named)
        .or_else(|| jobs.iter().find(is_named))
        .or_else(|| jobs.get(place))
        .context("The job was not found")?;
    let id = job["id"].as_u64().context("The job has no ID")?;
    let log = client(host)?
        .get_bytes(&format!("{actions}/jobs/{id}/logs"), provider::LOG_DOWNLOAD)
        .await;
    let name = job["name"].as_str().map(str::to_string);
    Ok(provider::explain(name, None, Ok(Vec::new()), log))
}

pub(crate) async fn get(host: &str, path: &str, query: &[(&str, &str)]) -> Result<Value> {
    let endpoint = if query.is_empty() {
        path.to_string()
    } else {
        let mut serializer = url::form_urlencoded::Serializer::new(String::new());
        serializer.extend_pairs(query.iter().copied());
        format!("{path}?{}", serializer.finish())
    };
    match client(host)?.get_json_value(&endpoint).await {
        Err(error) if error.to_string().contains("HTTP 404 Not Found") => Err(HttpError {
            status: StatusCode::NOT_FOUND,
            message: error.to_string(),
        }
        .into()),
        result => result,
    }
}

// `Ok(None)` means the endpoint 404'd on the first page — Forgejo/Gitea
// returns that for a repo feature the owner has turned off (e.g.
// has_pull_requests/has_releases/has_issues: false), not for "no items
// exist" (that's an empty `Ok(Some(vec![]))`). Only checked on page 1: a
// 404 after a successful earlier page would be a real, separate failure,
// not a disabled-feature signal.
pub(crate) async fn paginated(
    host: &str,
    path: &str,
    query: &[(&str, &str)],
) -> Result<Option<Vec<Value>>> {
    let mut rows = Vec::new();
    let mut page: u32 = 1;
    loop {
        let page_str = page.to_string();
        let mut full_query: Vec<(&str, &str)> = query.to_vec();
        full_query.push(("page", &page_str));
        full_query.push(("limit", "50"));
        let value = match get(host, path, &full_query).await {
            Ok(v) => v,
            Err(e) if page == 1 && is_not_found(&e) => return Ok(None),
            Err(e) => return Err(e),
        };
        let batch = value.as_array().context("Expected a JSON array")?.clone();
        let count = batch.len();
        rows.extend(batch);
        if count < 50 {
            break;
        }
        page += 1;
    }
    Ok(Some(rows))
}

pub struct Forgejo;

impl RemoteProvider for Forgejo {
    fn failure<'a>(&'a self, repo: &'a Repo, item: &'a Item) -> FailureFuture<'a> {
        Box::pin(async move {
            match job_failure(repo, item).await {
                Ok(failure) => failure,
                Err(error) if is_not_found(&error) => {
                    Failure::noted("This server does not offer the log of a job", false)
                }
                Err(error) => {
                    Failure::noted(format!("The job could not be read: {error:#}"), false)
                }
            }
        })
    }

    fn snapshot<'a>(&'a self, repo: &'a Repo) -> SnapshotFuture<'a> {
        Box::pin(async move {
            let host = repo.identity.host.as_str();
            let project = repo.identity.project.as_str();
            let mut state = RemoteState::default();

            match get(host, &format!("repos/{project}"), &[]).await {
                Ok(v) => {
                    state.default_branch = match v["default_branch"].as_str() {
                        Some(branch) => Observation::success(branch.to_string()),
                        None => Observation::failure("Missing default branch"),
                    }
                }
                // `Observation::failure` only keeps the top-level Display of
                // an anyhow::Error, which for a `.context(...)`-wrapped error
                // is just the context string. Format with `{e:?}` instead to
                // preserve the full "caused by" chain, including the actual
                // underlying reqwest/transport detail.
                Err(e) => state.default_branch = Observation::failure(format!("{e:?}")),
            }

            let branches_path = format!("repos/{project}/branches");
            let pulls_path = format!("repos/{project}/pulls");
            let issues_path = format!("repos/{project}/issues");
            let releases_path = format!("repos/{project}/releases");
            let (branches, pulls, issues, releases) = tokio::join!(
                paginated(host, &branches_path, &[]),
                paginated(host, &pulls_path, &[("state", "open")]),
                paginated(host, &issues_path, &[("state", "open"), ("type", "issues")]),
                paginated(host, &releases_path, &[]),
            );

            state.branches = match branches {
                Ok(Some(rows)) => Observation::success(
                    rows.iter()
                        .map(|v| Item {
                            title: provider::text(v, "name"),
                            detail: v["commit"]["id"].as_str().unwrap_or("?").into(),
                            url: String::new(),
                            ..Default::default()
                        })
                        .collect(),
                ),
                Ok(None) => Observation::unsupported(),
                Err(e) => Observation::failure(format!("{e:?}")),
            };

            match pulls {
                Ok(Some(rows)) => {
                    state.prs = Observation::success(rows.iter().map(provider::pr_item).collect());
                    state.proposals = Observation::success(
                        rows.iter()
                            .filter_map(|v| {
                                provider::release_evidence(v, &repo.release_labels).map(
                                    |evidence| {
                                        let mut item = provider::pr_item(v);
                                        item.detail = format!("{evidence} | {}", item.detail);
                                        item
                                    },
                                )
                            })
                            .collect(),
                    );
                }
                // Pull requests are a repo feature Forgejo/Gitea lets an owner
                // turn off (has_pull_requests: false) — the API 404s the
                // endpoint entirely rather than returning an empty list.
                Ok(None) => {
                    state.prs = Observation::unsupported();
                    state.proposals = Observation::unsupported();
                }
                Err(e) => {
                    let message = format!("{e:?}");
                    state.prs = Observation::failure(message.clone());
                    state.proposals = Observation::failure(message);
                }
            }

            state.issues = match issues {
                Ok(Some(rows)) => Observation::success(
                    rows.iter()
                        .filter(|v| provider::matches_issue_labels(v, &repo.issue_labels))
                        .map(provider::issue_item)
                        .collect(),
                ),
                // Issues are also a togglable repo feature (has_issues: false).
                Ok(None) => Observation::unsupported(),
                Err(e) => Observation::failure(format!("{e:?}")),
            };

            match releases {
                Ok(Some(rows)) => {
                    state.drafts = Observation::success(
                        rows.iter()
                            .filter(|v| v["draft"] == true)
                            .map(provider::release_item)
                            .collect(),
                    );
                    state.published = Observation::success(
                        rows.iter()
                            .filter(|v| v["draft"] == false)
                            .map(provider::release_item)
                            .collect(),
                    );
                }
                // Releases are also togglable (has_releases: false).
                Ok(None) => {
                    state.drafts = Observation::unsupported();
                    state.published = Observation::unsupported();
                }
                Err(e) => {
                    let message = format!("{e:?}");
                    state.drafts = Observation::failure(message.clone());
                    state.published = Observation::failure(message);
                }
            }

            // Combined commit-status for the default branch: Forgejo exposes
            // this as a single aggregated call (unlike GitHub's separate
            // check-runs and statuses endpoints), covering both native CI
            // and external status contexts reported against that commit.
            state.ci = if let Some(branch) = &state.default_branch.data {
                let encoded =
                    url::form_urlencoded::byte_serialize(branch.as_bytes()).collect::<String>();
                match get(
                    host,
                    &format!("repos/{project}/commits/{encoded}/status"),
                    &[],
                )
                .await
                {
                    Ok(v) => {
                        let sha = provider::text(&v, "sha");
                        let items = v["statuses"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(|s| Item {
                                title: provider::text(s, "context"),
                                url: absolute(host, provider::text(s, "target_url")),
                                detail: format!(
                                    "{} | {sha}",
                                    // Forgejo calls it status, GitHub's API state.
                                    s["status"].as_str().or(s["state"].as_str()).unwrap_or("")
                                ),
                                origin: s["id"].as_u64().map(Origin::Status),
                                ..Default::default()
                            })
                            .collect();
                        Observation::success(items)
                    }
                    Err(e) => Observation::failure(format!("{e:?}")),
                }
            } else {
                Observation::failure("Default branch is unknown")
            };

            state.review_requests = Observation::unsupported();
            state.publication = Observation::unsupported();

            state
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::FailureSource;

    // Rust's test harness runs #[test]/#[tokio::test] fns concurrently on
    // separate threads by default, but PHROURION_FORGEJO_TEST_URL and any
    // PHROURION_TOKEN_* var are process-global. Every test below that reads
    // or writes one of those vars holds this lock for its whole body so no
    // two such tests interleave (mirrors tests/forgejo_workflow.rs's
    // LIVE_TEST_LOCK for the same reason). Shared with src/provider.rs's
    // tests, which also set PHROURION_FORGEJO_TEST_URL.
    use crate::test_support::{
        FORGEJO_ENV_LOCK as ENV_LOCK, MockServer, TestServer, mock_server, response, test_server,
    };

    fn test_repo() -> Repo {
        Repo {
            id: "t".into(),
            name: "t".into(),
            path: std::env::temp_dir(),
            remote: "origin".into(),
            identity: crate::model::Remote {
                kind: crate::model::ProviderKind::Forgejo,
                host: "mock".into(),
                project: "org/repo".into(),
            },
            enabled: true,
            release_workflows: vec![],
            release_labels: vec![],
            issue_labels: vec![],
            workspaces: vec![],
        }
    }

    struct MockResponse {
        status: u16,
        body: String,
    }

    // Queues provider-specific responses while the provider-neutral request
    // parser and TCP server live in crate::test_support.
    async fn serve_mock(responses: Vec<MockResponse>) -> MockServer {
        mock_server(
            responses
                .into_iter()
                .map(|response_| response(response_.status, &response_.body))
                .collect(),
        )
        .await
    }

    // Like serve_mock, but for callers that fire several requests
    // concurrently (e.g. Forgejo::snapshot()'s tokio::join!): spawns a
    // fresh thread per accepted connection and routes each one by matching
    // `pattern` against the request's first line (method + path + query),
    // so response order doesn't need to match request order. Any path that
    // matches no route gets `[]` (a harmless empty page/object). The owned
    // server handle keeps it alive for exactly the calling test's scope.
    async fn serve_routed_mock(routes: Vec<(&'static str, String)>) -> TestServer {
        test_server(move |request| {
            let body = routes
                .iter()
                .find(|(pattern, _)| request.path().contains(pattern))
                .map(|(_, body)| body.as_str())
                .unwrap_or("[]");
            response(200, body)
        })
        .await
    }

    // Caller must hold ENV_LOCK for the duration of this call. Awaits `fut`
    // (not merely constructs it) before restoring the previous value, so the
    // override is actually in effect while the request runs.
    async fn with_test_url<T>(url: &str, fut: impl std::future::Future<Output = T>) -> T {
        let previous = std::env::var("PHROURION_FORGEJO_TEST_URL").ok();
        unsafe {
            std::env::set_var("PHROURION_FORGEJO_TEST_URL", url);
        }
        let result = fut.await;
        unsafe {
            match &previous {
                Some(v) => std::env::set_var("PHROURION_FORGEJO_TEST_URL", v),
                None => std::env::remove_var("PHROURION_FORGEJO_TEST_URL"),
            }
        }
        result
    }

    #[test]
    fn http_error_display_includes_status_and_message() {
        let err = HttpError {
            status: StatusCode::NOT_FOUND,
            message: "nope".into(),
        };
        assert_eq!(
            err.to_string(),
            format!("{}: {}", StatusCode::NOT_FOUND, "nope")
        );
    }

    #[tokio::test]
    async fn get_returns_parsed_json_on_success_via_a_local_mock_server() {
        let _guard = ENV_LOCK.lock().await;
        let server = serve_mock(vec![MockResponse {
            status: 200,
            body: r#"{"hello":"world"}"#.into(),
        }])
        .await;
        let value = with_test_url(server.root_url(), get("mock", "anything", &[]))
            .await
            .expect("mock server returned 200 with valid JSON");
        assert_eq!(value["hello"], "world");
        assert_eq!(server.next_request().url_path(), "/api/v1/anything");
    }

    #[tokio::test]
    async fn paginated_collects_a_single_short_page_via_a_local_mock_server() {
        let _guard = ENV_LOCK.lock().await;
        let server = serve_mock(vec![MockResponse {
            status: 200,
            body: r#"[{"id":1},{"id":2}]"#.into(),
        }])
        .await;
        let rows = with_test_url(server.root_url(), paginated("mock", "items", &[]))
            .await
            .expect("page should parse")
            .expect("feature is not reported disabled");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["id"], 1);
        assert_eq!(rows[1]["id"], 2);
    }

    #[tokio::test]
    async fn paginated_returns_none_when_the_first_page_404s() {
        let _guard = ENV_LOCK.lock().await;
        let server = serve_mock(vec![MockResponse {
            status: 404,
            body: r#"{"message":"Not Found"}"#.into(),
        }])
        .await;
        let result = with_test_url(
            server.root_url(),
            paginated("mock", "disabled-feature", &[]),
        )
        .await;
        assert!(result.unwrap().is_none());
    }

    #[tokio::test]
    async fn paginated_propagates_a_404_on_a_later_page_as_a_real_error() {
        let _guard = ENV_LOCK.lock().await;
        // A full 50-item first page forces a second request; the 404 there
        // must NOT be read as "feature disabled" (that's only true on page
        // 1) — it's a genuine failure partway through pagination.
        let full_page: String = format!(
            "[{}]",
            (0..50)
                .map(|i| format!(r#"{{"id":{i}}}"#))
                .collect::<Vec<_>>()
                .join(",")
        );
        let server = serve_mock(vec![
            MockResponse {
                status: 200,
                body: full_page,
            },
            MockResponse {
                status: 404,
                body: r#"{"message":"Not Found"}"#.into(),
            },
        ])
        .await;
        let result = with_test_url(server.root_url(), paginated("mock", "items", &[])).await;
        assert!(
            result.is_err(),
            "a 404 past page 1 should propagate as Err, not Ok(None)"
        );
    }

    #[tokio::test]
    async fn paginated_continues_past_a_full_page_and_advances_the_page_number() {
        let _guard = ENV_LOCK.lock().await;
        let full_page: String = format!(
            "[{}]",
            (0..50)
                .map(|i| format!(r#"{{"id":{i}}}"#))
                .collect::<Vec<_>>()
                .join(",")
        );
        let server = serve_mock(vec![
            MockResponse {
                status: 200,
                body: full_page,
            },
            MockResponse {
                status: 200,
                body: r#"[{"id":9001},{"id":9002},{"id":9003}]"#.into(),
            },
        ])
        .await;
        let rows = with_test_url(server.root_url(), paginated("mock", "items", &[]))
            .await
            .expect("both pages should parse")
            .expect("feature is not reported disabled");

        // Exactly 50 on page 1 must NOT be treated as the short/last page
        // (`< 50`, not `<= 50`) — it has to fetch page 2 and append it.
        assert_eq!(
            rows.len(),
            53,
            "a full 50-item page must fetch another page, not stop at exactly 50"
        );
        assert_eq!(rows[50]["id"], 9001);

        let _first_request = server.next_request();
        let second_request = server.next_request().path().to_lowercase();
        assert!(
            second_request.contains("page=2"),
            "expected the second request to ask for page 2: {second_request}"
        );
    }

    #[tokio::test]
    async fn get_sends_the_token_only_when_it_is_non_empty() {
        let _guard = ENV_LOCK.lock().await;
        let host = "mock";
        let var = env_token_var(host);
        let previous_token = std::env::var(&var).ok();
        let server = serve_mock(vec![
            MockResponse {
                status: 200,
                body: "{}".into(),
            },
            MockResponse {
                status: 200,
                body: "{}".into(),
            },
        ])
        .await;

        unsafe {
            std::env::set_var(&var, "s3cr3t");
        }
        with_test_url(server.root_url(), get(host, "with-token", &[]))
            .await
            .unwrap();
        let with_token = server
            .next_request()
            .header("authorization")
            .map(str::to_string);

        unsafe {
            std::env::set_var(&var, "");
        }
        with_test_url(server.root_url(), get(host, "without-token", &[]))
            .await
            .unwrap();
        let without_token = server
            .next_request()
            .header("authorization")
            .map(str::to_string);

        unsafe {
            match &previous_token {
                Some(v) => std::env::set_var(&var, v),
                None => std::env::remove_var(&var),
            }
        }

        assert_eq!(with_token.as_deref(), Some("token s3cr3t"));
        assert!(without_token.is_none());
    }

    #[tokio::test]
    async fn credentialed_public_http_is_rejected_before_sending() {
        let _guard = ENV_LOCK.lock().await;
        let host = "forge.example";
        let var = env_token_var(host);
        let previous_token = std::env::var(&var).ok();
        unsafe {
            std::env::set_var(&var, "s3cr3t");
        }
        let result = with_test_url("http://example.com", get(host, "user", &[])).await;
        unsafe {
            match previous_token {
                Some(value) => std::env::set_var(&var, value),
                None => std::env::remove_var(&var),
            }
        }
        assert!(result.unwrap_err().to_string().contains("require HTTPS"));
    }

    #[test]
    fn not_found_is_detected_only_for_a_404_http_error() {
        let not_found: anyhow::Error = HttpError {
            status: StatusCode::NOT_FOUND,
            message: "The target couldn't be found.".into(),
        }
        .into();
        assert!(is_not_found(&not_found));

        let server_error: anyhow::Error = HttpError {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: "boom".into(),
        }
        .into();
        assert!(!is_not_found(&server_error));

        let other: anyhow::Error = anyhow::anyhow!("Forgejo request failed");
        assert!(!is_not_found(&other));
    }

    #[test]
    fn env_token_var_uppercases_the_host_and_replaces_non_alphanumerics() {
        assert_eq!(
            env_token_var("codeberg.org"),
            "PHROURION_TOKEN_CODEBERG_2EORG"
        );
        assert_eq!(
            env_token_var("forge.example.com:3000"),
            "PHROURION_TOKEN_FORGE_2EEXAMPLE_2ECOM_3A3000"
        );
    }

    #[tokio::test]
    async fn base_url_defaults_to_https_and_honors_the_test_override() {
        // Rust's test harness still runs #[test]/#[tokio::test] fns on
        // separate threads by default, and every other test in this module
        // that touches PHROURION_FORGEJO_TEST_URL holds ENV_LOCK for its
        // whole body — so this one must too, or the two race.
        let _guard = ENV_LOCK.lock().await;
        let previous = std::env::var("PHROURION_FORGEJO_TEST_URL").ok();
        unsafe {
            std::env::remove_var("PHROURION_FORGEJO_TEST_URL");
        }
        assert_eq!(base_url("codeberg.org"), "https://codeberg.org/api/v1");
        unsafe {
            std::env::set_var("PHROURION_FORGEJO_TEST_URL", "http://localhost:3000");
        }
        assert_eq!(base_url("codeberg.org"), "http://localhost:3000/api/v1");
        unsafe {
            match &previous {
                Some(value) => std::env::set_var("PHROURION_FORGEJO_TEST_URL", value),
                None => std::env::remove_var("PHROURION_FORGEJO_TEST_URL"),
            }
        }
    }

    #[tokio::test]
    async fn forgejo_snapshot_splits_releases_into_drafts_and_published() {
        let _guard = ENV_LOCK.lock().await;
        let server = serve_routed_mock(vec![(
            "/releases",
            r#"[{"tag_name":"v1-draft","draft":true,"html_url":"u1","published_at":""},{"tag_name":"v2-published","draft":false,"html_url":"u2","published_at":"2024-01-01"}]"#.into(),
        )])
        .await;
        let repo = test_repo();
        let state = with_test_url(server.root_url(), Forgejo.snapshot(&repo)).await;

        let drafts = state.drafts.data.expect("drafts should be populated");
        assert_eq!(drafts.len(), 1);
        assert_eq!(drafts[0].title, "v1-draft");

        let published = state.published.data.expect("published should be populated");
        assert_eq!(published.len(), 1);
        assert_eq!(published[0].title, "v2-published");
    }

    // Answers like a server with one failed job, whose log is the fixture.
    async fn failing_server() -> TestServer {
        serve_routed_mock(vec![
            (
                "/actions/jobs/9313/logs",
                include_str!("../tests/fixtures/forgejo/job-log.txt").into(),
            ),
            (
                "/actions/runs/2850/jobs",
                r#"[{"id":9312,"name":"docker","status":"success"},{"id":9313,"name":"test","status":"failure"}]"#.into(),
            ),
            (
                "/actions/runs",
                r#"{"total_count":1,"workflow_runs":[{"id":2850,"index_in_repo":220}]}"#.into(),
            ),
            (
                "/commits/main/status",
                r#"{"sha":"abc","state":"failure","statuses":[{"id":5,"context":"CI / test (push)","status":"failure","target_url":"/org/repo/actions/runs/220/jobs/1"},{"id":6,"context":"docs","status":"success","target_url":"https://docs.example.com/1"}]}"#.into(),
            ),
            ("/branches", "[]".into()),
            ("/pulls", "[]".into()),
            ("/issues", "[]".into()),
            ("/releases", "[]".into()),
            ("/repos/org/repo", r#"{"default_branch":"main"}"#.into()),
        ])
        .await
    }

    #[tokio::test]
    async fn a_failed_status_is_seen_and_explained() {
        let _guard = ENV_LOCK.lock().await;
        let server = failing_server().await;
        let repo = test_repo();
        let (checks, failure) = with_test_url(server.root_url(), async {
            let checks = Forgejo.snapshot(&repo).await.ci.data.unwrap();
            let failure = Forgejo.failure(&repo, &checks[0]).await;
            (checks, failure)
        })
        .await;
        assert!(checks[0].failed() && !checks[1].failed());
        assert!(
            checks[0].url.starts_with("http") && checks[0].url.ends_with("/runs/220/jobs/1"),
            "{}",
            checks[0].url
        );
        assert_eq!(checks[1].url, "https://docs.example.com/1");
        assert_eq!(failure.job.as_deref(), Some("test"));
        assert_eq!(
            failure.message.as_deref(),
            Some("Error: Test timed out in 5000ms.")
        );
        assert_eq!(failure.location.as_deref(), Some("src/widget.test.ts:31"));
        assert_eq!(failure.source, FailureSource::Log);
        assert!(failure.complete);
    }

    #[tokio::test]
    async fn another_service_and_an_older_server_give_name_and_link() {
        let _guard = ENV_LOCK.lock().await;
        let server = test_server(|_| response(404, "{}")).await;
        let mut item = Item {
            title: "lint".into(),
            url: "https://ci.example.com/7".into(),
            ..Item::default()
        };
        let repo = test_repo();
        let failure = with_test_url(server.root_url(), Forgejo.failure(&repo, &item)).await;
        assert_eq!(failure.note.as_deref(), Some(provider::OTHER_SERVICE));
        item.url = "/org/repo/actions/runs/220/jobs/1".into();
        let failure = with_test_url(server.root_url(), Forgejo.failure(&repo, &item)).await;
        assert!(failure.message.is_none() && !failure.complete);
        assert_eq!(
            failure.note.as_deref(),
            Some("This server does not offer the log of a job")
        );
    }
}
