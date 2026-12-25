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

Phrourion puts local changes, branch position, pull requests and checks in one terminal. A failed check moves a checkout to the top of the list.

![Sixteen repositories ordered by attention needed, with a failed check at the top](docs/screenshots/dashboard.gif)

## Install

[Download 1.1.0](https://github.com/AraneaDev/phrourion/releases/tag/v1.1.0) for Linux, macOS or Windows. To update, replace both executables. Your list of repositories stays as it is.

Install Git, [verify the checksum](docs/install.md#verify-the-download) and extract the archive. Put both `phro` and `phrourion` on your `PATH`. Both names run the same program.

To build from source with Rust 1.88 or newer, run

```sh
cargo install --git https://github.com/AraneaDev/phrourion --tag v1.1.0 --locked --bin phro --bin phrourion
```

## Review your repositories

Run these commands from the parent directory of the checkouts you want to monitor.

```sh
phro discover . --add
phro
```

Select a repository and press Enter to inspect its branch and local changes. Connect GitHub, Forgejo, GitLab or Bitbucket Cloud to include pull requests and remote checks.

[Read the dashboard](docs/dashboard.md) · [Connect a provider](docs/providers.md)

<!-- aranea-end:start -->

---

[Documentation](https://phrourion.aranea.dev) · [Changelog](CHANGELOG.md) · [License](LICENSE)

See the other [Aranea tools](https://aranea.dev/tools).

<!-- aranea-end:end -->
