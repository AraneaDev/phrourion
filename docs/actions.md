# Actions and keyboard shortcuts

## Actions

The dashboard orders repositories by attention needed: conflicts, diverged
branches, and failed CI first; unpushed commits, incoming updates, and pending
release proposals or drafts next; ordinary uncommitted changes just above quiet
checkouts. Repositories within each group sort alphabetically. The Attention
column shows the highest-priority reason, and selection stays on the same
repository when refreshes change the order. Stale or unavailable observations
do not count as confirmed attention signals; their existing status indicators
remain visible. Compact terminals show repository, attention, and sync columns.
When a repository newly enters conflict, failed-CI, diverged, or pending-release
state while `phro` is running, it raises a desktop notification (`notify-send`
on Linux, `osascript` on macOS) once for that transition, not on every refresh.

The dashboard is read-only until you choose an action. It can refresh local and
remote state, open a repository in the browser, add or remove a checkout, pull
the selected repository after confirmation, and check out a pull request's
branch by number. Press `t` on a selected repository to open a new terminal in
that checkout's folder. Phrourion prefers `$TERMINAL`, then detects `foot`,
`kitty`, `alacritty`, `wezterm`, or `gnome-terminal`.

A pull is allowed only when the checkout is still the registered one, the branch
is attached and unchanged, the working tree is clean, the upstream is configured,
and the update is fast-forward only. A PR checkout is allowed only when the
working tree is clean and no local branch already has the target name; it fetches
GitHub's `refs/pull/<number>/head` and creates a new local branch (`pr/<number>`)
from it. Phrourion never stashes changes, resets, rebases, or resolves conflicts.

Press `P` to pull every repository in view; the filter and the workspace count.
Phrourion fetches them all, then lists what it will pull and what it leaves alone,
with the reason, and asks once. The same rules apply to every repository, and a
failure in one does not stop the others. The Actions tab keeps the result.

Quitting during a pull waits until Git is done, so no checkout is left half updated.
Press `q` again to stop it anyway.

Press `e` on a repository whose checks failed to read the errors and the end of each
log. `Esc` closes the view. The [dashboard guide](./dashboard.md#why-a-check-failed)
explains where the text comes from.

The footer keeps the startup guidance compact: `? help`, `Enter details`, `/
filter`, `r refresh` and `q quit`. Press `?` or `F1` for the complete, contextual
keyboard reference; `F1` also opens it from input and confirmation prompts.
Closing help returns to the interrupted prompt.

### Keyboard reference

The help modal is the source of truth and adapts to the current context. These
are the dashboard’s main shortcuts:

| Context | Keys | Action |
| --- | --- | --- |
| Navigation | `j` / `k`, Up / Down | Select a repository |
| Details | `h` / `l`, Left / Right | Previous / next detail tab |
| Details | `Tab` / `Shift-Tab`, `1`–`6` | Change detail tab |
| Details | PageUp / PageDown, `Esc` | Scroll or reset details |
| Repository | `a`, `d`, `c` | Add, remove, or check out a PR |
| Repository | `p` / `P` | Pull selected / all repositories in view |
| Repository | `r` / `R` | Refresh selected / all repositories |
| Repository | `e` | Show check errors and the end of the log |
| Repository | `o`, `t`, `/` | Open remote, open terminal, or filter |
| Accounts | `s` | Open provider account setup |
| Workspaces | `w`, `n`, `m` / `u` | Select, create, add, or remove membership |
| Prompts | `y` / Enter, `n` / Esc | Confirm or cancel |
| Help | `?` / `F1` | Open the full keyboard reference |
| Help | `j` / `k`, PageUp / PageDown | Scroll the help modal |
| Help | `Esc`, `?`, `F1`, `q` | Close the help modal |
| Any screen | Ctrl-C | Emergency quit |

The shortcuts shown in the modal are contextual: actions that are unavailable
without a selected repository or while another action is running are marked as
unavailable rather than silently doing nothing.

<p align="center">
  <img src="./screenshots/help-modal.gif" alt="Phrourion keyboard help modal with grouped shortcuts" width="840">
</p>

Use `j`/`k` or Up/Down to select repositories. Press `w` to open the workspace
picker; `All` is always the first option. When adding a checkout from a named
workspace, it is automatically added to that workspace. In the add prompt,
press Tab to complete directory paths relative to the directory where Phrourion
was started. In details, `h`/`l` and
Left/Right move to the previous or next tab, as do Shift-Tab/Tab. Confirmation
prompts accept `y` or Enter and cancel with `n` or Escape.

Named workspaces group repositories without moving or duplicating checkout
registrations. A repository can belong to multiple workspaces, and `All` is
always available:

```bash
phro workspace create AraneaDev
phro workspace add AraneaDev phrourion alpheus
phro workspace list
phro workspace repos AraneaDev
phro workspace remove AraneaDev alpheus
phro workspace delete AraneaDev
phro status --workspace AraneaDev
phro open-terminal phrourion
```

`phro list` includes workspace memberships. Workspace changes are stored in the
user registry alongside repository entries; deleting a workspace never deletes
a checkout.

## Pull from the command line

```bash
phro pull phrourion minos          # these repositories
phro pull --workspace AraneaDev    # every enabled repository of a workspace
phro pull --all --dry-run          # fetch and report, change no branch
phro pull --all --json             # for scripts
```

The command does not ask first. It follows the same rules as the dashboard, so a
checkout with local changes is skipped and named. It exits with 1 when a
repository failed, and with 0 when repositories were only skipped.

## List problems from the command line

```bash
phro problems                         # every enabled repository
phro problems theseus                 # one repository, with the end of the log
phro problems --workspace AraneaDev
phro problems --json                  # for scripts and agents, with the logs
```

It lists conflicts, diverged branches, failed checks and release workflows, and
errors of Git or the provider. Local changes, unpushed commits and incoming commits
are not problems.

```text
aranea-marketplace
  validate failed at Run npm test
    Error: a tagged pin requires a replacement tag
    src/bump-pins.ts:40
    https://github.com/…
```

Failed pipelines on GitLab and Bitbucket are not recognised yet; the command says so
when one of the repositories is there.

It exits with 0 when it could check everything, also when it found problems, and
with 1 when Git or a provider gave an error.
