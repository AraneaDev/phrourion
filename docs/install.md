# Install and discover checkouts

## Install

Install globally for your user with a current stable Rust toolchain:

```bash
cargo install --git https://github.com/AraneaDev/phrourion --locked --bin phro --bin phrourion
```

This installs both commands in Cargo's bin directory, usually
`~/.cargo/bin`. Add that directory to your shell's `PATH` if needed, then run
`phro` from any folder. No administrator access is required.

From a local checkout, install the current source with:

```bash
cargo install --path . --locked --bin phro --bin phrourion --force
```

Run the same command again to update an existing installation.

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
Both support `add`, `remove`, `list`, and `status`. Run `phro --help` for all
options.
