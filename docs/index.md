---
layout: home
title: Phrourion documentation
titleTemplate: false
hero:
  name: Phrourion
  text: "Which repository needs you first?"
  tagline: "See conflicts, failed checks and outgoing commits across your Git checkouts. Open the repository that needs attention without losing sight of the others."
  actions:
    - theme: brand
      text: Install
      link: /install
    - theme: alt
      text: Explore the dashboard
      link: /dashboard
---

## Build your dashboard

After [installing Phrourion](./install.md), start in the parent directory of the repositories you want to register.

```sh
phro discover . --add
phro
```

<div class="kn-frame">
<img src="./screenshots/dashboard.gif" alt="A failed check moves a project up the attention list while the selected checkout stays selected.">
</div>
<div class="kn-caption">Refreshes can reorder the dashboard. Your selection stays on the same repository.</div>

## Triage a failed check

1. Look at **Attention** for the highest-priority reason a project moved up. A conflict or failed check ranks above ordinary uncommitted changes.
2. Press **Enter** to inspect the branch and working tree. Verify the provider is reachable before treating a stale status as current.
3. Read the error in the **State** tab, or press **e** for the end of the log. `phro problems` shows the same in your shell.
4. Press **T** to open a terminal in the checkout. The dashboard stays read-only until you choose an action.

[Connect a provider](./providers.md) to see remote checks and pull requests. The [dashboard guide](./dashboard.md) explains the columns, and the [action reference](./actions.md) covers shortcuts and pull confirmations.

[All Phrourion guides](./README.md)
