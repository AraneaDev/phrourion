//! Pulls several repositories. Every guard of a single pull applies to each of them,
//! and what happens to one never stops the others.

use crate::{
    git::{self, Applied, Prepared, PullPreview},
    model::{Repo, clean},
};
use anyhow::Result;
use serde::Serialize;
use std::{future::Future, path::PathBuf, sync::Arc};
use tokio::{sync::Semaphore, task::JoinSet};

const AT_A_TIME: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum Outcome {
    Pulled { from: String, to: String },
    Ready { commits: usize },
    UpToDate,
    Skipped { reason: String },
    Failed { error: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PullResult {
    pub name: String,
    pub path: PathBuf,
    #[serde(flatten)]
    pub outcome: Outcome,
}

impl PullResult {
    fn new(repo: &Repo, outcome: Outcome) -> Self {
        Self {
            name: repo.name.clone(),
            path: repo.path.clone(),
            outcome,
        }
    }

    /// The result of a repository that is only checked, not pulled.
    pub fn prepared(repo: &Repo, prepared: &Result<Prepared>) -> Self {
        let outcome = match prepared {
            Ok(Prepared::Ready(preview)) => Outcome::Ready {
                commits: preview.before.behind,
            },
            Ok(Prepared::UpToDate) => Outcome::UpToDate,
            Ok(Prepared::Skipped(reason)) => Outcome::Skipped {
                reason: reason.clone(),
            },
            Err(error) => Outcome::Failed {
                error: format!("{error:#}"),
            },
        };
        Self::new(repo, outcome)
    }

    /// The kind of outcome, and the rest of it on one line.
    pub fn describe(&self) -> (&'static str, String) {
        let short = |commit: &str| commit.chars().take(7).collect::<String>();
        let line = |text: &str| {
            let lines = text.lines().map(clean).collect::<Vec<_>>();
            lines.join("; ")
        };
        match &self.outcome {
            Outcome::Pulled { from, to } => ("pulled", format!("{} -> {}", short(from), short(to))),
            Outcome::Ready { commits: count } => ("ready", commits(*count)),
            Outcome::UpToDate => ("up to date", String::new()),
            Outcome::Skipped { reason } => ("skipped", line(reason)),
            Outcome::Failed { error } => ("failed", line(error)),
        }
    }
}

/// Pulls every repository that can be pulled, or with `dry_run` only says which. Keeps
/// the order.
pub async fn pull(repos: Vec<Repo>, dry_run: bool) -> Vec<PullResult> {
    let mut results = Vec::new();
    let mut ready = Vec::new();
    let mut places = Vec::new();
    for (index, (repo, prepared)) in prepare_all(repos).await.into_iter().enumerate() {
        results.push(PullResult::prepared(&repo, &prepared));
        if let Ok(Prepared::Ready(preview)) = prepared {
            ready.push(*preview);
            places.push(index);
        }
    }
    if !dry_run {
        for (index, result) in places.into_iter().zip(apply_all(ready).await) {
            results[index] = result;
        }
    }
    results
}

/// Counts the outcomes on the first line, then names every repository that is not
/// simply up to date.
pub fn report(results: &[PullResult]) -> String {
    let kinds = ["pulled", "ready", "up to date", "skipped", "failed"];
    let lines: Vec<_> = results.iter().map(PullResult::describe).collect();
    let counts: Vec<_> = kinds
        .iter()
        .map(|kind| (lines.iter().filter(|(k, _)| k == kind).count(), kind))
        .filter(|(count, _)| *count > 0)
        .map(|(count, kind)| format!("{count} {kind}"))
        .collect();
    let mut report = if counts.is_empty() {
        "No repositories".to_string()
    } else {
        counts.join(", ")
    };
    for (result, (kind, detail)) in results.iter().zip(&lines) {
        if result.outcome != Outcome::UpToDate {
            report.push_str(&format!("\n{kind:<9}{}: {detail}", clean(&result.name)));
        }
    }
    report
}

/// How many commits, in words.
pub fn commits(count: usize) -> String {
    format!("{count} commit{}", if count == 1 { "" } else { "s" })
}

/// Fetches every repository and reports what a pull would do. Keeps the order.
pub async fn prepare_all(repos: Vec<Repo>) -> Vec<(Repo, Result<Prepared>)> {
    in_order(repos, |repo| async move {
        let prepared = git::prepare(&repo).await;
        (repo, prepared)
    })
    .await
}

/// Pulls what `prepare_all` found ready. Keeps the order.
pub async fn apply_all(previews: Vec<PullPreview>) -> Vec<PullResult> {
    in_order(previews, |preview| async move {
        let outcome = match git::apply_checked(&preview).await {
            Ok(Applied::Pulled { from, to }) => Outcome::Pulled { from, to },
            Ok(Applied::Skipped(reason)) => Outcome::Skipped { reason },
            Err(error) => Outcome::Failed {
                error: format!("{error:#}"),
            },
        };
        PullResult::new(&preview.repo, outcome)
    })
    .await
}

/// Runs a few jobs at a time and returns their results in the order of the input.
pub(crate) async fn in_order<T, R, F>(inputs: Vec<T>, job: impl Fn(T) -> F) -> Vec<R>
where
    R: Send + 'static,
    F: Future<Output = R> + Send + 'static,
{
    let permits = Arc::new(Semaphore::new(AT_A_TIME));
    let mut jobs = JoinSet::new();
    for (index, input) in inputs.into_iter().enumerate() {
        let permits = permits.clone();
        let work = job(input);
        jobs.spawn(async move {
            let _permit = permits.acquire_owned().await;
            (index, work.await)
        });
    }
    let mut results = jobs.join_all().await;
    results.sort_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}
