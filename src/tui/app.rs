use crate::{
    auth::AuthAccount,
    cache::cached,
    git::{CheckoutPreview, LocalState, PullPreview},
    model::{Item, Observation, ProviderKind, RemoteState, Repo, clean},
    problems::problems,
    pull::PullResult,
    registry::{self, Registry},
};
use std::time::Instant;

// A confirmed-fresh CI failure, for attention ranking only. Deliberately
// stricter than ci_label(): a stale or currently-errored check is not a
// confirmed attention signal (see README's "Actions" section), even though
// the table still displays its last-known value via ci_label().
pub(super) fn ci_failed_confirmed(state: &RemoteState) -> bool {
    let observation = &state.ci;
    observation.supported
        && observation.error.is_none()
        && observation
            .data
            .as_ref()
            .is_some_and(|checks| checks.iter().any(Item::failed))
}

pub(super) fn known_count<T>(value: &Observation<Vec<T>>) -> usize {
    if value.supported && value.error.is_none() {
        value.data.as_ref().map_or(0, Vec::len)
    } else {
        0
    }
}

#[derive(Clone)]
pub struct RowState {
    pub repo: Repo,
    pub local: Observation<LocalState>,
    pub remote: RemoteState,
    pub fetched: Option<Instant>,
    pub local_busy: bool,
    pub remote_busy: bool,
    pub next_remote: Instant,
    pub failures: u32,
    pub fetch_busy: bool,
    pub next_fetch: Instant,
    pub fetch_failures: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum AttentionPriority {
    Problem,
    Pending,
    LocalWork,
    Quiet,
}

impl RowState {
    /// The job and step behind "CI failed", if they are known.
    pub(super) fn failed_job(&self) -> Option<String> {
        let failed = self.remote.ci.data.iter().flatten();
        let item = failed.into_iter().find(|item| item.failed())?;
        let failure = item.failure.as_ref()?;
        let job = clean(failure.job.as_ref().unwrap_or(&item.title));
        Some(match &failure.step {
            Some(step) => format!("{job} › {}", clean(step)),
            None => job,
        })
    }

    pub(super) fn attention(&self) -> (AttentionPriority, String) {
        use AttentionPriority::*;
        let local = self
            .local
            .data
            .as_ref()
            .filter(|_| self.local.supported && self.local.error.is_none());
        if local.is_some_and(|s| s.conflicts > 0) {
            return (Problem, "Conflicts".into());
        }
        if local.is_some_and(|s| !s.upstream.is_empty() && s.ahead > 0 && s.behind > 0) {
            return (Problem, "Diverged".into());
        }
        if ci_failed_confirmed(&self.remote) {
            return (Problem, "CI failed".into());
        }
        if let Some(s) = local.filter(|s| !s.upstream.is_empty()) {
            if s.ahead > 0 {
                return (Pending, format!("{} unpushed", s.ahead));
            }
            if s.behind > 0 {
                return (Pending, format!("{} incoming", s.behind));
            }
        }
        if known_count(&self.remote.proposals) + known_count(&self.remote.drafts) > 0 {
            return (Pending, "Release pending".into());
        }
        if local.is_some_and(LocalState::dirty) {
            return (LocalWork, "Local changes".into());
        }
        // An empty reason does not claim that unavailable observations are healthy.
        (Quiet, String::new())
    }
}

pub(super) enum Mode {
    Normal,
    Add(String),
    Filter,
    Confirm(Box<PullPreview>),
    ConfirmAll(Box<PullPlan>),
    /// The failures of one repository with the ends of their logs.
    Log {
        text: Vec<String>,
        scroll: u16,
    },
    Checkout(String),
    ConfirmCheckout(Box<CheckoutPreview>),
    Remove(String),
    Help {
        previous: Box<Mode>,
        scroll: u16,
        pending: Box<Option<PendingPreview>>,
    },
    Workspace(usize),
    CreateWorkspace(String),
    AddWorkspace(String),
    RemoveWorkspace(String),
    Accounts(AuthForm),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AuthField {
    Provider,
    Host,
    Token,
}

#[derive(Clone)]
pub(super) struct AuthForm {
    pub provider: String,
    pub host: String,
    pub token: String,
    pub field: AuthField,
}

impl AuthForm {
    pub(super) fn new(account: Option<&AuthAccount>) -> Self {
        Self {
            provider: account
                .map(|account| match account.provider {
                    ProviderKind::Github => "github",
                    ProviderKind::Gitlab => "gitlab",
                    ProviderKind::Forgejo => "forgejo",
                    ProviderKind::Bitbucket => "bitbucket",
                    ProviderKind::BitbucketServer => "bitbucket-server",
                    ProviderKind::Local => "local",
                })
                .unwrap_or("github")
                .into(),
            host: account
                .map(|account| account.host.clone())
                .unwrap_or_else(|| "github.com".into()),
            token: String::new(),
            field: AuthField::Provider,
        }
    }

    pub(super) fn input_mut(&mut self) -> &mut String {
        match self.field {
            AuthField::Provider => &mut self.provider,
            AuthField::Host => &mut self.host,
            AuthField::Token => &mut self.token,
        }
    }
}

/// What a pull of all visible repositories would do, waiting for a yes.
pub(super) struct PullPlan {
    pub ready: Vec<PullPreview>,
    /// The repositories that will not be pulled.
    pub others: Vec<PullResult>,
    pub scroll: u16,
}

pub(super) enum PendingPreview {
    Pull(PullPreview),
    PullAll(PullPlan),
    Checkout(CheckoutPreview),
}

pub struct App {
    pub rows: Vec<RowState>,
    pub selected: usize,
    pub filter: String,
    pub tab: usize,
    pub scroll: u16,
    pub log: Vec<String>,
    pub workspaces: Vec<String>,
    pub active_workspace: Option<String>,
    pub startup_dir: std::path::PathBuf,
    pub(super) auth_accounts: Vec<AuthAccount>,
    pub(super) mode: Mode,
    pub(super) action_busy: bool,
    /// Git is writing files into a checkout, which must not be cut short.
    pub(super) changing_checkouts: bool,
    pub(super) quitting: bool,
    /// A question that came up while something was being typed.
    pub(super) waiting: Option<PendingPreview>,
}

impl App {
    pub fn new(repos: Vec<Repo>) -> Self {
        Self::with_registry(Registry {
            repos,
            ..Registry::default()
        })
    }

    pub fn with_registry(data: Registry) -> Self {
        let startup_dir = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
        let active_workspace = data.active_workspace.filter(|active| {
            data.workspaces
                .iter()
                .any(|workspace| workspace.eq_ignore_ascii_case(active))
        });
        Self {
            rows: data
                .repos
                .into_iter()
                .filter(|r| r.enabled)
                .map(|repo| RowState {
                    remote: cached(&repo),
                    repo,
                    local: Observation::default(),
                    fetched: None,
                    local_busy: false,
                    remote_busy: false,
                    next_remote: Instant::now(),
                    failures: 0,
                    fetch_busy: false,
                    next_fetch: Instant::now(),
                    fetch_failures: 0,
                })
                .collect(),
            selected: 0,
            filter: String::new(),
            tab: 0,
            scroll: 0,
            log: Vec::new(),
            workspaces: data.workspaces,
            active_workspace,
            startup_dir,
            auth_accounts: data.auth_accounts,
            mode: Mode::Normal,
            action_busy: false,
            changing_checkouts: false,
            quitting: false,
            waiting: None,
        }
    }

    /// Asks to quit, and says whether to do so now. Only asking again cuts a pull short.
    pub(super) fn quit(&mut self) -> bool {
        let now = self.quitting || !self.changing_checkouts;
        self.quitting = true;
        now
    }

    /// Whether what quitting was waiting for is done.
    pub(super) fn may_leave(&self) -> bool {
        self.quitting && !self.changing_checkouts
    }

    /// Asks a question that had to wait, once nothing is being typed or read.
    pub(super) fn present_waiting(&mut self) {
        if !matches!(self.mode, Mode::Normal) {
            return;
        }
        self.mode = match self.waiting.take() {
            Some(PendingPreview::Pull(preview)) => Mode::Confirm(Box::new(preview)),
            Some(PendingPreview::PullAll(plan)) => Mode::ConfirmAll(Box::new(plan)),
            Some(PendingPreview::Checkout(preview)) => Mode::ConfirmCheckout(Box::new(preview)),
            None => return,
        };
    }

    pub(super) fn workspace_options(&self) -> Vec<String> {
        registry::workspace_names(&Registry {
            workspaces: self.workspaces.clone(),
            ..Registry::default()
        })
    }

    pub(super) fn active_workspace_index(&self) -> usize {
        let options = self.workspace_options();
        self.active_workspace
            .as_deref()
            .and_then(|active| {
                options
                    .iter()
                    .position(|workspace| workspace.eq_ignore_ascii_case(active))
            })
            .unwrap_or(0)
    }
    pub(super) fn open_accounts(&mut self) {
        let account = self.auth_accounts.first();
        self.mode = Mode::Accounts(AuthForm::new(account));
    }
    pub fn open_help(&mut self) {
        if matches!(self.mode, Mode::Help { .. }) {
            return;
        }
        let previous = std::mem::replace(&mut self.mode, Mode::Normal);
        self.mode = Mode::Help {
            previous: Box::new(previous),
            scroll: 0,
            pending: Box::new(None),
        };
    }
    pub(super) fn close_help(&mut self) {
        let mode = std::mem::replace(&mut self.mode, Mode::Normal);
        self.mode = match mode {
            Mode::Help {
                previous, pending, ..
            } => match *pending {
                Some(PendingPreview::Pull(preview)) => Mode::Confirm(Box::new(preview)),
                Some(PendingPreview::PullAll(plan)) => Mode::ConfirmAll(Box::new(plan)),
                Some(PendingPreview::Checkout(preview)) => Mode::ConfirmCheckout(Box::new(preview)),
                None => *previous,
            },
            other => other,
        };
    }
    /// Shows why the checks of the selected repository failed, from the end of the log.
    pub(super) fn open_log(&mut self) {
        let Some(row) = self.current().map(|i| &self.rows[i]) else {
            return;
        };
        let mut text = Vec::new();
        for problem in problems(&row.local, &row.remote) {
            let Some(failure) = &problem.failure else {
                continue;
            };
            if !text.is_empty() {
                text.push(String::new());
            }
            text.extend(problem.lines());
            text.push(String::new());
            match &failure.log {
                Some(log) => text.extend(log.lines().map(clean)),
                None => text.push("No log".into()),
            }
        }
        if !text.is_empty() {
            let scroll = u16::MAX;
            self.mode = Mode::Log { text, scroll };
        }
    }
    pub(super) fn visible(&self) -> Vec<usize> {
        let query = self.filter.to_lowercase();
        let mut visible: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                let in_workspace = self.active_workspace.as_deref().is_none_or(|workspace| {
                    r.repo
                        .workspaces
                        .iter()
                        .any(|membership| membership.eq_ignore_ascii_case(workspace))
                });
                in_workspace
                    && format!("{} {}", r.repo.name, r.repo.path.display())
                        .to_lowercase()
                        .contains(&query)
            })
            .map(|(i, _)| i)
            .collect();
        visible.sort_by_cached_key(|&i| {
            let row = &self.rows[i];
            (
                row.attention().0,
                clean(&row.repo.name).to_lowercase(),
                row.repo.id.clone(),
            )
        });
        visible
    }
    pub(super) fn visible_repos(&self) -> Vec<Repo> {
        self.visible()
            .into_iter()
            .map(|i| self.rows[i].repo.clone())
            .collect()
    }
    pub(super) fn current(&self) -> Option<usize> {
        self.visible().get(self.selected).copied()
    }
    pub(super) fn update_rows(&mut self, update: impl FnOnce(&mut Vec<RowState>)) {
        let selected_id = self.current().map(|i| self.rows[i].repo.id.clone());
        update(&mut self.rows);
        let visible = self.visible();
        self.selected = selected_id
            .and_then(|id| visible.iter().position(|&i| self.rows[i].repo.id == id))
            .unwrap_or_else(|| self.selected.min(visible.len().saturating_sub(1)));
    }
    pub(super) fn record(&mut self, s: impl ToString) {
        self.log.push(s.to_string());
        if self.log.len() > 100 {
            self.log.remove(0);
        }
    }
}
