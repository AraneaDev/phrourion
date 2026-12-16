# Development

```bash
cargo fmt -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
```

Install the repository hooks once so the dashboard screenshot stays current and
commit messages are checked for Conventional Commits:

```bash
git config core.hooksPath .githooks
```

See [the design notes](./design.md) for the architecture, safety model, and
provider boundary, and [the roadmap](./roadmap.md) for what's planned next.

## Release downloads

The Release downloads workflow runs on packaging and Cargo manifest changes.
It can also run manually on a release revision. Each native runner builds the
two commands with the lockfile, extracts the archive into a temporary directory
and checks both commands against a local Git fixture.

Download the artifacts from the validated revision. Verify each archive against
its adjacent `.sha256` file and combine those files into `SHA256SUMS`. Publish
the archives and checksum list together. Mark release candidates as prereleases.
