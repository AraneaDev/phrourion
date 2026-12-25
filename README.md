<!-- aranea-top:start -->
<div align="center">

<h1><picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/media/banner-light.svg">
  <img src="docs/media/banner.svg" alt="Phrourion: Which repository needs you first?" width="100%">
</picture></h1>

[Install](#install) · [Documentation](https://phrourion.aranea.dev) · [Tool page](https://aranea.dev/tools/phrourion)

[![Release](https://img.shields.io/github/v/release/AraneaDev/phrourion?label=release&labelColor=191d26&color=00744a)](https://github.com/AraneaDev/phrourion/releases)
[![CI](https://img.shields.io/github/actions/workflow/status/AraneaDev/phrourion/ci.yml?branch=main&label=CI&labelColor=191d26)](https://github.com/AraneaDev/phrourion/actions/workflows/ci.yml)
[![Tested on Linux, macOS, Windows](https://img.shields.io/badge/tested%20on-Linux%20%7C%20macOS%20%7C%20Windows-5b3fe0?labelColor=191d26)](https://github.com/AraneaDev/phrourion/actions/workflows/ci.yml)
[![License](https://img.shields.io/github/license/AraneaDev/phrourion?label=license&labelColor=191d26&color=5b3fe0)](LICENSE)

</div>
<!-- aranea-top:end -->

Phrourion puts local changes, branch position, pull requests and checks in one terminal. A failed check moves a checkout to the top of the list and shows its error. You can update all your checkouts at once.

![Sixteen repositories ordered by attention needed, with a failed check at the top](docs/screenshots/dashboard.gif)

## Install

[Download the latest release](https://github.com/AraneaDev/phrourion/releases/latest) for Linux, macOS or Windows. To update, replace both executables. Your list of repositories stays as it is.

Install Git, [verify the checksum](docs/install.md#verify-the-download) and extract the archive. Put both `phro` and `phrourion` on your `PATH`. Both names run the same program.

To build from source with Rust 1.88 or newer, run

<!-- x-release-please-start-version -->
```sh
cargo install --git https://github.com/AraneaDev/phrourion --tag v1.2.0 --locked --bin phro --bin phrourion
```
<!-- x-release-please-end -->

## Review your repositories

Run these commands from the parent directory of the checkouts you want to monitor.

```sh
phro discover . --add
phro
```

Select a repository and press Enter to inspect its branch and local changes. Connect GitHub, Forgejo, GitLab or Bitbucket Cloud to include pull requests and remote checks.

## Pull everything and see what failed

Press `P` in the dashboard to pull every checkout that can safely be updated. Phrourion only fast-forwards, and names the checkouts it skips. Press `e` on a repository with a failed check to read the error and the end of the log.

The same works from the command line:

```sh
phro pull --all --dry-run
phro pull --all
phro problems
```

Errors come from GitHub and Forgejo. Failed GitLab and Bitbucket pipelines are not recognised yet.

[Pull and run other actions](docs/actions.md) · [Read the dashboard](docs/dashboard.md) · [Connect a provider](docs/providers.md)

<!-- aranea-end:start -->

---

[Documentation](https://phrourion.aranea.dev) · [Changelog](CHANGELOG.md) · [License](LICENSE)

See the other [Aranea tools](https://aranea.dev/tools).

<!-- aranea-end:end -->
