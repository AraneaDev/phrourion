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
