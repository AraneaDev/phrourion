<div align="center">

# Phrourion

<img src="docs/media/mark.svg" width="56" alt="">

**Which repository needs you first?**

[Install](#install) · [Documentation](https://araneadev.github.io/phrourion/) · [Tool page](https://aranea.dev/tools/phrourion)

[![Release](https://img.shields.io/github/v/release/AraneaDev/phrourion?label=release&include_prereleases)](https://github.com/AraneaDev/phrourion/releases)
[![CI](https://img.shields.io/github/actions/workflow/status/AraneaDev/phrourion/ci.yml?label=CI)](https://github.com/AraneaDev/phrourion/actions/workflows/ci.yml)
[![Tests](https://img.shields.io/badge/tests-232%20passing-2b8a3e)](tests/)
[![License](https://img.shields.io/github/license/AraneaDev/phrourion?label=license&color=yellow)](./LICENSE)
[![Language](https://img.shields.io/github/languages/top/AraneaDev/phrourion)](https://github.com/AraneaDev/phrourion)
[![Last commit](https://img.shields.io/github/last-commit/AraneaDev/phrourion?label=last%20commit)](https://github.com/AraneaDev/phrourion/commits/main)
[![Conventional Commits](https://img.shields.io/badge/commits-conventional-fe5196?logo=conventionalcommits&logoColor=white)](https://www.conventionalcommits.org/)
[![Status](https://img.shields.io/badge/status-pre--release-orange)](#install)
[![Website](https://img.shields.io/badge/website-aranea.dev-0b7285)](https://aranea.dev/tools/phrourion)

</div>

Phrourion puts local changes, branch position, pull requests and checks in one terminal. A failed check moves a checkout to the top of the list.

![Three repositories ordered by attention needed](docs/screenshots/dashboard.gif)

## Install

Pre-release. Use Git and Rust 1.85 or newer.

```sh
cargo install --git https://github.com/AraneaDev/phrourion --locked --bin phro --bin phrourion
```

## Review your repositories

Run these commands from the parent directory of the checkouts you want to monitor.

```sh
phro discover . --add
phro
```

Select a repository and press Enter to inspect its branch and local changes. Connect GitHub, Forgejo, GitLab or Bitbucket Cloud to include pull requests and remote checks.

[Read the dashboard](docs/dashboard.md) · [Connect a provider](docs/providers.md)

[License](LICENSE) · [Changelog](CHANGELOG.md)
