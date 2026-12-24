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
| Repository | `a`, `d`, `c`, `p` | Add, remove, check out a PR, or pull |
| Repository | `r` / `R` | Refresh selected / all repositories |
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
