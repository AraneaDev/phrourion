//! Pulls several repositories. Every guard of a single pull applies to each of them,
//! and what happens to one never stops the others.

use crate::{
    git::{self, Applied, Prepared, PullPreview},
    model::Repo,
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
async fn in_order<T, R, F>(inputs: Vec<T>, job: impl Fn(T) -> F) -> Vec<R>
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
