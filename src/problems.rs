//! What is wrong with a repository, spelled out.

use crate::{
    cache::CACHE_PLACEHOLDER,
    git::{self, LocalState},
    model::{Failure, FailureSource, Item, Observation, RemoteState, Repo, clean},
    pull, remote,
};
use serde::Serialize;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Conflict,
    Diverged,
    Ci,
    Release,
    LocalError,
    ProviderError,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub kind: Kind,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<Failure>,
}

impl Problem {
    fn new(kind: Kind, message: String) -> Self {
        Self {
            kind,
            message,
            url: None,
            failure: None,
        }
    }

    /// The problem in words: a heading, then what is known about it, indented. Leaves
    /// out the log.
    pub fn lines(&self) -> Vec<String> {
        let mut heading = match self.kind {
            Kind::LocalError => format!("Git error: {}", self.message),
            Kind::ProviderError => format!("Provider error: {}", self.message),
            _ => self.message.clone(),
        };
        let mut lines = Vec::new();
        if let Some(failure) = &self.failure {
            if let Some(job) = &failure.job
                && !self.message.contains(job.as_str())
            {
                heading.push_str(&format!(" in {job}"));
            }
            if let Some(step) = &failure.step {
                heading.push_str(&format!(" at {step}"));
            }
            if failure.source == FailureSource::Log {
                heading.push_str(" (from the log)");
            }
            lines.extend(failure.message.iter().flat_map(|text| text.lines()));
            lines.extend(failure.location.as_deref());
            lines.extend(failure.note.as_deref());
        }
        lines.extend(self.url.as_deref().filter(|url| !url.is_empty()));
        let details = lines.into_iter().map(|line| format!("  {}", clean(line)));
        std::iter::once(clean(&heading)).chain(details).collect()
    }
}

/// Everything that is wrong according to these observations. Local work, unpushed and
/// incoming commits are not.
pub fn problems(local: &Observation<LocalState>, remote: &RemoteState) -> Vec<Problem> {
    let mut found = Vec::new();
    if let Some(error) = &local.error {
        found.push(Problem::new(Kind::LocalError, one_line(error)));
    } else if let Some(state) = &local.data {
        found.extend(conflict(state));
        found.extend(diverged(state));
    }
    for (kind, checks) in [(Kind::Ci, &remote.ci), (Kind::Release, &remote.publication)] {
        // What was seen before an error may have changed since.
        if checks.error.is_some() {
            continue;
        }
        let failed = checks.data.iter().flatten().filter(|item| item.failed());
        found.extend(failed.map(|item| Problem {
            url: Some(item.url.clone()),
            failure: item.failure.clone(),
            ..Problem::new(kind, format!("{} {}", item.title, ending(item)))
        }));
    }
    for error in remote_errors(remote) {
        let problem = Problem::new(Kind::ProviderError, one_line(error));
        if !found.contains(&problem) {
            found.push(problem);
        }
    }
    found
}

fn conflict(state: &LocalState) -> Option<Problem> {
    // An unmerged entry of `git status` has ten fields before its path.
    let files: Vec<_> = state
        .changes
        .iter()
        .filter(|change| change.starts_with("u "))
        .filter_map(|change| change.splitn(11, ' ').nth(10))
        .collect();
    (state.conflicts > 0).then(|| {
        let count = state.conflicts;
        let plural = if count == 1 { "" } else { "s" };
        let message = format!("{count} file{plural} in conflict: {}", files.join(", "));
        Problem::new(Kind::Conflict, message)
    })
}

fn diverged(state: &LocalState) -> Option<Problem> {
    (!state.upstream.is_empty() && state.ahead > 0 && state.behind > 0).then(|| {
        let message = format!(
            "{} has {} of its own and misses {} of {}",
            state.branch,
            pull::commits(state.ahead),
            pull::commits(state.behind),
            state.upstream
        );
        Problem::new(Kind::Diverged, message)
    })
}

/// How a failed check ended.
fn ending(item: &Item) -> &'static str {
    let words: Vec<_> = item.detail.split_whitespace().take(2).collect();
    for (word, ending) in [
        ("timed_out", "timed out"),
        ("cancelled", "was cancelled"),
        ("action_required", "needs action"),
        ("warning", "gave a warning"),
    ] {
        if words.contains(&word) {
            return ending;
        }
    }
    "failed"
}

fn remote_errors(remote: &RemoteState) -> impl Iterator<Item = &str> {
    [
        remote.default_branch.error.as_deref(),
        remote.branches.error.as_deref(),
        remote.prs.error.as_deref(),
        remote.review_requests.error.as_deref(),
        remote.issues.error.as_deref(),
        remote.proposals.error.as_deref(),
        remote.drafts.error.as_deref(),
        remote.published.error.as_deref(),
        remote.ci.error.as_deref(),
        remote.publication.error.as_deref(),
    ]
    .into_iter()
    .flatten()
    .filter(|error| *error != CACHE_PLACEHOLDER)
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A repository with its problems.
#[derive(Clone, Debug, Serialize)]
pub struct RepoProblems {
    pub name: String,
    pub path: PathBuf,
    pub problems: Vec<Problem>,
}

impl RepoProblems {
    /// Whether Git or the provider could not be asked everything.
    pub fn incomplete(&self) -> bool {
        self.problems
            .iter()
            .any(|p| matches!(p.kind, Kind::LocalError | Kind::ProviderError))
    }

    /// The repository and its problems in words, with the logs if asked for.
    pub fn report(&self, logs: bool) -> String {
        let mut report = clean(&self.name);
        for problem in &self.problems {
            for line in problem.lines() {
                report.push_str(&format!("\n  {line}"));
            }
            let log = problem.failure.as_ref().and_then(|f| f.log.as_deref());
            if let Some(log) = log.filter(|_| logs) {
                report.push_str("\n\n    End of the log:");
                for line in log.lines() {
                    report.push_str(format!("\n    {line}").trim_end_matches(' '));
                }
                report.push('\n');
            }
        }
        report
    }
}

/// Observes these repositories now, and returns the ones with problems.
pub async fn check(repos: Vec<Repo>) -> Vec<RepoProblems> {
    let checked = pull::in_order(repos, |repo| async move {
        let (local, remote) = tokio::join!(git::snapshot(&repo), remote::observe_cached(&repo));
        let local = match local {
            Ok(state) => Observation::success(state),
            Err(error) => Observation::failure(format!("{error:#}")),
        };
        RepoProblems {
            problems: problems(&local, &remote),
            name: repo.name,
            path: repo.path,
        }
    })
    .await;
    let found = checked.into_iter().filter(|repo| !repo.problems.is_empty());
    found.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::FailureSource;

    fn item(title: &str, detail: &str) -> Item {
        Item {
            title: title.into(),
            url: format!("https://example.com/{title}"),
            detail: detail.into(),
            ..Item::default()
        }
    }

    fn healthy() -> (Observation<LocalState>, RemoteState) {
        let local = LocalState {
            branch: "main".into(),
            upstream: "origin/main".into(),
            ..LocalState::default()
        };
        let remote = RemoteState {
            default_branch: Observation::success("main".into()),
            ci: Observation::success(vec![item("test", "completed success | abc")]),
            publication: Observation::unsupported(),
            ..RemoteState::default()
        };
        (Observation::success(local), remote)
    }

    fn only(local: &Observation<LocalState>, remote: &RemoteState) -> Problem {
        let mut found = problems(local, remote);
        assert_eq!(found.len(), 1, "{found:?}");
        found.remove(0)
    }

    #[test]
    fn a_healthy_repository_and_a_disabled_feature_are_no_problem() {
        let (local, mut remote) = healthy();
        remote.issues = Observation::unsupported();
        assert_eq!(problems(&local, &remote), []);
        // Nor is what has not been looked at yet.
        assert_eq!(
            problems(&Observation::default(), &RemoteState::default()),
            []
        );
    }

    #[test]
    fn local_changes_are_not_a_problem() {
        let (mut local, remote) = healthy();
        let state = local.data.as_mut().unwrap();
        (state.modified, state.untracked, state.ahead) = (2, 1, 3);
        assert_eq!(problems(&local, &remote), []);
        local.data.as_mut().unwrap().ahead = 0;
        local.data.as_mut().unwrap().behind = 3;
        assert_eq!(problems(&local, &remote), []);
    }

    #[test]
    fn conflicts_name_their_files() {
        let (mut local, remote) = healthy();
        let state = local.data.as_mut().unwrap();
        state.conflicts = 2;
        state.changes = vec![
            "u UU N... 100644 100644 100644 100644 a b c src/a file.rs".into(),
            "? notes.txt".into(),
            "u AA N... 000000 100644 100644 100644 a b c b.rs".into(),
        ];
        let problem = only(&local, &remote);
        assert_eq!(problem.kind, Kind::Conflict);
        assert_eq!(problem.message, "2 files in conflict: src/a file.rs, b.rs");
    }

    #[test]
    fn a_diverged_branch_says_how_far() {
        let (mut local, remote) = healthy();
        let state = local.data.as_mut().unwrap();
        (state.ahead, state.behind) = (1, 4);
        let problem = only(&local, &remote);
        assert_eq!(problem.kind, Kind::Diverged);
        assert_eq!(
            problem.message,
            "main has 1 commit of its own and misses 4 commits of origin/main"
        );
    }

    #[test]
    fn a_failed_check_carries_its_error() {
        let (local, mut remote) = healthy();
        let mut failed = item("test", "completed failure | abc");
        failed.failure = Some(Failure {
            message: Some("Error: no".into()),
            source: FailureSource::Annotation,
            ..Failure::default()
        });
        remote.ci.data.as_mut().unwrap().push(failed.clone());
        let problem = only(&local, &remote);
        assert_eq!(problem.kind, Kind::Ci);
        assert_eq!(problem.message, "test failed");
        assert_eq!(problem.url.as_deref(), Some("https://example.com/test"));
        assert_eq!(problem.failure, failed.failure);
    }

    #[test]
    fn a_failed_release_run_is_a_problem_of_its_own() {
        let (local, mut remote) = healthy();
        remote.publication =
            Observation::success(vec![item("publish", "completed timed_out | abc")]);
        let problem = only(&local, &remote);
        assert_eq!(problem.kind, Kind::Release);
        assert_eq!(problem.message, "publish timed out");
    }

    #[test]
    fn errors_are_reported_once_and_apart() {
        let (_, mut remote) = healthy();
        remote.prs = Observation::failure("HTTP 401");
        remote.ci = Observation::failure("HTTP 401");
        remote.issues = Observation::failure("HTTP 500");
        let found = problems(&Observation::failure("not a repository"), &remote);
        let told: Vec<_> = found.iter().map(|p| (p.kind, p.message.as_str())).collect();
        assert_eq!(
            told,
            [
                (Kind::LocalError, "not a repository"),
                (Kind::ProviderError, "HTTP 401"),
                (Kind::ProviderError, "HTTP 500"),
            ]
        );
    }

    #[test]
    fn a_stale_failure_is_not_reported_as_current() {
        let (local, mut remote) = healthy();
        let mut old = Observation::success(vec![item("test", "completed failure | abc")]);
        old.error = Some("offline".into());
        remote.ci = old;
        assert_eq!(only(&local, &remote).kind, Kind::ProviderError);
        // The dashboard's own note that a refresh is under way is no error.
        remote.ci.error = Some(crate::cache::CACHE_PLACEHOLDER.into());
        assert_eq!(problems(&local, &remote), []);
    }

    fn failed(source: FailureSource) -> Problem {
        Problem {
            kind: Kind::Ci,
            message: "validate failed".into(),
            url: Some("https://example.com/7".into()),
            failure: Some(Failure {
                job: Some("validate".into()),
                step: Some("Run npm test".into()),
                message: Some("Error: no\nsecond line".into()),
                location: Some("src/a.ts:40".into()),
                source,
                log: Some("the\nlog".into()),
                note: Some("No access".into()),
                complete: true,
            }),
        }
    }

    #[test]
    fn a_problem_is_written_out_with_its_place_and_link() {
        assert_eq!(
            failed(FailureSource::Annotation).lines(),
            [
                "validate failed at Run npm test",
                "  Error: no",
                "  second line",
                "  src/a.ts:40",
                "  No access",
                "  https://example.com/7",
            ]
        );
    }

    #[test]
    fn a_guess_from_the_log_is_labelled() {
        let lines = failed(FailureSource::Log).lines();
        assert_eq!(lines[0], "validate failed at Run npm test (from the log)");
    }
}
