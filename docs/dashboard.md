# Read the dashboard

## What it shows

For every registered repository, Phrourion reports:

- **local state**, including the current branch, clean or dirty working tree,
  staged changes, untracked files, conflicts, and Git operations in progress
- **remote state**, including the default branch, branch position, and provider
  reachability
- **open work**, including pull requests, open issues, and release proposals
  detected from explicit branch, label, and title evidence
- **pending releases**, separating proposed, draft, and published release data
- **checks**, including the configured workflow runs and their current result

Unknown, unavailable, and unsupported data stay distinct from a real zero. A
failed remote query never turns into an empty list, and cached data remains
visible with its stale state while a refresh is retried.

Local status updates every five seconds and Git fetch runs every minute.
Provider polling starts immediately, then scales with the number of enabled
repositories on each host, including those outside the current view. The
interval is two minutes per repository plus 12 seconds per configured
GitHub release workflow.
With 15 repositories on one host and no workflows, that means 30 minutes
between automatic API refreshes. Press `r` for the selected repository or
`R` for all visible repositories to refresh sooner. Pagination, retries and
manual refreshes can increase request usage.

## How it is arranged

From top to bottom:

- **Header:** the filter, the active workspace and the number of repositories in it.
- **Figures:** health, local work, open reviews, checks and the next thing to do,
  counted over every registered repository. Windows narrower than 112 columns or
  shorter than 32 rows get them on one line.
- **Workspaces:** each workspace with its number of checkouts, in a sidebar from
  150 columns and on one line below that. Without workspaces it stays away.
- **Repositories:** ordered by attention needed. A mark at the left edge shows the
  selected row, and a thin bar shows the position in a longer list.
- **Details:** the selected repository in six tabs, with its folder, remote and
  default branch beside them when there is room.

Colors follow the terminal. Without 256 colors or true color, lines separate the
panes instead of backgrounds.

## How it works

Local observations use Git commands in the registered checkout. Remote
observations use a provider adapter with a neutral result model, so the TUI does
not need to know whether data came from GitHub, GitLab, Bitbucket, or Forgejo.
GitHub uses a direct API token when one is configured and otherwise falls back
to `gh api`. All adapters validate provider responses before using them.

The registry lives outside the repositories at
`$XDG_CONFIG_HOME/phrourion/repos.toml`, or the platform configuration directory
when XDG is not available. It stores paths and remote identities, not tokens.
