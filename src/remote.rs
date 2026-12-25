//! Observes a repository at its provider and finds out why its checks failed.

use crate::{
    cache,
    model::{Failure, FailureSource, Item, Observation, RemoteState, Repo},
    provider::{self, RemoteProvider},
};

/// How many failed checks of one repository are looked up at a time.
const LOOKUPS: usize = 5;

/// Observes the repository, and explains its failed checks. What `previous` knows about
/// the same failure is used again.
pub async fn observe(repo: &Repo, previous: &RemoteState) -> RemoteState {
    let provider = provider::adapter(&repo.identity.kind);
    observe_with(provider.as_ref(), repo, previous).await
}

/// Like `observe`, starting from the cache of the dashboard and saving to it.
pub async fn observe_cached(repo: &Repo) -> RemoteState {
    let previous = cache::cached(repo);
    let state = observe(repo, &previous).await;
    cache::save_cache(repo, &state.clone().retain_previous(&previous));
    state
}

async fn observe_with(
    provider: &dyn RemoteProvider,
    repo: &Repo,
    previous: &RemoteState,
) -> RemoteState {
    let mut state = provider.snapshot(repo).await;
    let mut lookups = LOOKUPS;
    for (checks, known) in [
        (&mut state.ci, &previous.ci),
        (&mut state.publication, &previous.publication),
    ] {
        explain(provider, repo, checks, known, &mut lookups).await;
    }
    state
}

async fn explain(
    provider: &dyn RemoteProvider,
    repo: &Repo,
    checks: &mut Observation<Vec<Item>>,
    known: &Observation<Vec<Item>>,
    lookups: &mut usize,
) {
    let known = known.data.as_deref().unwrap_or_default();
    for item in checks
        .data
        .iter_mut()
        .flatten()
        .filter(|item| item.failed())
    {
        let saved = known
            .iter()
            .find(|old| {
                (&old.origin, &old.url, &old.detail) == (&item.origin, &item.url, &item.detail)
            })
            .and_then(|old| old.failure.as_ref());
        if let Some(saved) = saved.filter(|failure| failure.complete) {
            item.failure = Some(saved.clone());
            continue;
        }
        let found = if *lookups > 0 {
            *lookups -= 1;
            provider.failure(repo, item).await
        } else {
            Failure::noted("Many checks failed; this one is not looked up yet", false)
        };
        // A lookup that failed this time does not undo what an earlier one found.
        item.failure = Some(match saved {
            Some(saved) if found.source == FailureSource::None && !found.complete => saved.clone(),
            _ => found,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        model::Origin,
        provider::{FailureFuture, SnapshotFuture},
    };
    use std::sync::Mutex;

    /// Reports these checks, and explains each with its own title.
    #[derive(Default)]
    struct Fake {
        checks: Vec<Item>,
        asked: Mutex<Vec<String>>,
        offline: bool,
    }

    impl RemoteProvider for Fake {
        fn snapshot<'a>(&'a self, _: &'a Repo) -> SnapshotFuture<'a> {
            Box::pin(async {
                RemoteState {
                    ci: Observation::success(self.checks.clone()),
                    ..RemoteState::default()
                }
            })
        }
        fn failure<'a>(&'a self, _: &'a Repo, item: &'a Item) -> FailureFuture<'a> {
            Box::pin(async {
                self.asked.lock().unwrap().push(item.title.clone());
                if self.offline {
                    return Failure::default();
                }
                Failure {
                    message: Some(format!("why {}", item.title)),
                    source: FailureSource::Log,
                    complete: true,
                    ..Failure::default()
                }
            })
        }
    }

    fn check(id: u64, detail: &str) -> Item {
        Item {
            title: format!("job {id}"),
            detail: detail.into(),
            origin: Some(Origin::Job(id)),
            ..Item::default()
        }
    }

    fn repo() -> Repo {
        toml::from_str(
            "id='r'\nname='r'\npath='.'\nremote=''\nidentity={kind='local',host='',project=''}",
        )
        .unwrap()
    }

    async fn observe(fake: &Fake, previous: &RemoteState) -> RemoteState {
        observe_with(fake, &repo(), previous).await
    }

    fn message(state: &RemoteState, at: usize) -> Option<&str> {
        let checks = state.ci.data.as_ref().unwrap();
        checks[at].failure.as_ref()?.message.as_deref()
    }

    const FAILED: &str = "completed failure | abc";

    #[tokio::test]
    async fn green_repositories_make_no_extra_requests() {
        let fake = Fake {
            checks: vec![check(1, "completed success | abc")],
            ..Fake::default()
        };
        let state = observe(&fake, &RemoteState::default()).await;
        assert!(fake.asked.lock().unwrap().is_empty());
        assert!(state.ci.data.unwrap()[0].failure.is_none());
    }

    #[tokio::test]
    async fn a_saved_failure_is_not_fetched_again() {
        let fake = Fake {
            checks: vec![check(1, FAILED)],
            ..Fake::default()
        };
        let first = observe(&fake, &RemoteState::default()).await;
        let second = observe(&fake, &first).await;
        assert_eq!(fake.asked.lock().unwrap().len(), 1);
        assert_eq!(message(&second, 0), Some("why job 1"));
    }

    #[tokio::test]
    async fn a_rerun_replaces_the_saved_failure() {
        let mut fake = Fake {
            checks: vec![check(1, FAILED)],
            ..Fake::default()
        };
        let first = observe(&fake, &RemoteState::default()).await;
        fake.checks = vec![check(2, FAILED)];
        assert_eq!(message(&observe(&fake, &first).await, 0), Some("why job 2"));
    }

    #[tokio::test]
    async fn a_new_attempt_of_the_same_run_replaces_the_saved_failure() {
        let attempt = |attempt| Item {
            title: format!("attempt {attempt}"),
            origin: Some(Origin::Run { id: 9, attempt }),
            ..check(9, FAILED)
        };
        let mut fake = Fake {
            checks: vec![attempt(1)],
            ..Fake::default()
        };
        let first = observe(&fake, &RemoteState::default()).await;
        fake.checks = vec![attempt(2)];
        assert_eq!(
            message(&observe(&fake, &first).await, 0),
            Some("why attempt 2")
        );
    }

    #[tokio::test]
    async fn an_incomplete_failure_is_retried_but_never_lost() {
        let mut fake = Fake {
            checks: vec![check(1, FAILED)],
            ..Fake::default()
        };
        let mut first = observe(&fake, &RemoteState::default()).await;
        let checks = first.ci.data.as_mut().unwrap();
        checks[0].failure.as_mut().unwrap().complete = false;
        fake.offline = true;
        let second = observe(&fake, &first).await;
        assert_eq!(fake.asked.lock().unwrap().len(), 2);
        assert_eq!(message(&second, 0), Some("why job 1"));
    }

    #[tokio::test]
    async fn only_five_jobs_are_looked_up() {
        let fake = Fake {
            checks: (1..=7).map(|id| check(id, FAILED)).collect(),
            ..Fake::default()
        };
        let state = observe(&fake, &RemoteState::default()).await;
        assert_eq!(fake.asked.lock().unwrap().len(), 5);
        let checks = state.ci.data.unwrap();
        let last = checks[6].failure.as_ref().unwrap();
        assert!(last.note.as_ref().unwrap().contains("not looked up"));
        assert!(!last.complete);
    }
}
