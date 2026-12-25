# Install and discover checkouts

## Download the latest release

Install Git and choose an archive from the [latest release](https://github.com/AraneaDev/phrourion/releases/latest).
To update from an earlier version, replace both executables. Your list of
repositories stays as it is. Rust is only needed for a source build.

| System | Archive name ends in |
| --- | --- |
| Linux on Intel or AMD, 64-bit | `x86_64-unknown-linux-gnu.tar.gz` |
| Linux on ARM64 | `aarch64-unknown-linux-gnu.tar.gz` |
| macOS on Apple silicon | `aarch64-apple-darwin.tar.gz` |
| macOS on Intel | `x86_64-apple-darwin.tar.gz` |
| Windows on Intel or AMD, 64-bit | `x86_64-pc-windows-msvc.zip` |

Linux archives target glibc and are built on Ubuntu 24.04. Build from source
if your distribution has an older runtime. Windows and macOS builds are unsigned.

### Verify the download

Download `SHA256SUMS` to the same folder as your archive, and check the archive
before you extract it. On Linux run

```sh
sha256sum --check --ignore-missing SHA256SUMS
```

It prints the name of your archive and `OK`. On macOS and Windows, compare the
full hash with the line for your archive in `SHA256SUMS`. Use `shasum -a 256`
followed by the archive name on macOS. In PowerShell use
`Get-FileHash .\phrourion-*-x86_64-pc-windows-msvc.zip -Algorithm SHA256`.

### Install, update or remove

Extract the archive into a new directory. Add that directory to your user
`PATH` and open a new terminal. Run `phro --version` and `phrourion --version`.
Both should show the version you downloaded. If an older version appears, check the order of
directories in `PATH`.

To try Phrourion with a separate registry, run these commands from the
parent directory of your checkouts. Choose a new configuration filename.

```sh
phro --config ./trial.toml discover . --add
phrourion --config ./trial.toml status
```

Avoid rolling back to RC.1. To uninstall the
archive, remove its directory from `PATH` and delete the extracted files.
The repository registry and OS keyring entries are stored separately.

## Build from source

Use Rust 1.88 or newer, Git and a native build toolchain. Install both commands
for your user with Cargo.

<!-- x-release-please-start-version -->
```sh
cargo install --git https://github.com/AraneaDev/phrourion --tag v1.2.0 --locked --bin phro --bin phrourion
```
<!-- x-release-please-end -->

Cargo installs both commands in its bin directory, usually `~/.cargo/bin`.
Use `cargo uninstall phrourion` to remove a Cargo installation.

## Connect a provider

The simplest interactive setup is the Accounts modal: start `phro`, press `s`,
enter the provider, host, and token, then press Enter. Tokens are masked and
stored in the operating system keyring; they are not written to `repos.toml`.
The same operation is available non-interactively:

```bash
printf '%s\n' "$TOKEN" | phro auth set --provider github --host github.com --token-stdin
phro auth list
phro auth test --host github.com --provider github
```

For headless environments, set an environment variable instead. Environment
credentials override keyring credentials and are never saved by Phrourion. The
full provider matrix, token scopes, self-hosted examples, and troubleshooting
are in [docs/providers.md](./providers.md).

## Use

Discover Git repositories below the current directory and add them to the
registry:

```bash
phro discover . --add
```

Start the dashboard:

```bash
phro
```

`phro` is the short command name. The full `phrourion` binary is installed too.
Both support `add`, `remove`, `list`, `status`, `pull` and `problems`. Run
`phro --help` for all options.
