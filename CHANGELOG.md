# Changelog

## [1.2.1](https://github.com/AraneaDev/phrourion/compare/v1.2.0...v1.2.1) (2026-12-26)


### Bug Fixes

* keep every ground grey in 256 colors ([#71](https://github.com/AraneaDev/phrourion/issues/71)) ([345efe9](https://github.com/AraneaDev/phrourion/commit/345efe9cc50e1ee996cb63ff88fbdc6a7c53f954))

## [1.2.0](https://github.com/AraneaDev/phrourion/compare/v1.1.2...v1.2.0) (2026-12-25)


### Features

* pull all repositories and show the exact error of failed checks ([#67](https://github.com/AraneaDev/phrourion/issues/67)) ([3f3854d](https://github.com/AraneaDev/phrourion/commit/3f3854d9cb5a1d6e790bd2dd783a49d4173c6f46))

## [1.1.2](https://github.com/AraneaDev/phrourion/compare/v1.1.1...v1.1.2) (2026-12-25)


### Bug Fixes

* give the panels room and say when details go on ([#64](https://github.com/AraneaDev/phrourion/issues/64)) ([876821f](https://github.com/AraneaDev/phrourion/commit/876821fda42f3632158c5abe23f1b0a4b30a1dcb))

## [1.1.1](https://github.com/AraneaDev/phrourion/compare/v1.1.0...v1.1.1) (2026-12-25)


### Bug Fixes

* take the colours from the shared AraneaDev UI kit ([#62](https://github.com/AraneaDev/phrourion/issues/62)) ([5883728](https://github.com/AraneaDev/phrourion/commit/58837288b89a0b16f358eaf90f4d833c90bfcac2))

## [1.1.0](https://github.com/AraneaDev/phrourion/compare/v1.0.0...v1.1.0) (2026-12-24)

### Features

- Give the dashboard a new look, shared with Nekyia: figure tiles, a sidebar with workspaces, a striped repository list that gets most of the screen, and the details in cards below it.
- Fit the layout to the window. Panes become single lines on smaller terminals, and terminals with sixteen colors get lines instead of backgrounds.
- Recognize true color in Windows Terminal, including WSL, and use a palette of its own for 256 colors.
- Show failed and running checks in their own color in the details.
- Open and quit at once: the startup and exit animations are gone.

### Bug Fixes

- Release the repository lock as soon as an action ends. A Git process starting at the same moment could keep it a little longer, so the next action failed with "Another Phrourion action is using this repository".

## [1.0.0](https://github.com/AraneaDev/phrourion/compare/v1.0.0-rc.1...v1.0.0) (2026-12-16)

- Replace RC.1 with rebuilt downloads that update the affected JSON, URL, TLS and networking dependencies and remove yanked versions from the lockfile.
- Check the lockfile against RustSec and reject yanked dependencies in the download workflow.
- Keep the same repository registry and command names. Replace both RC.1 executables before starting the dashboard.

## [1.0.0-rc.1](https://github.com/AraneaDev/phrourion/compare/v0.8.3...v1.0.0-rc.1) (2026-12-16)

- Package both command names for Linux, macOS and Windows and provide SHA-256 checksums.
- Test discovery and status from the extracted archive on each target.
- Correct the minimum Rust version for source builds to 1.88. The dashboard and registry format are unchanged from 0.8.3.

## [0.8.3](https://github.com/AraneaDev/phrourion/compare/v0.8.2...v0.8.3) (2026-12-13)


### Performance

* reduce provider polling across repositories and match Nekyia's terminal styling ([#47](https://github.com/AraneaDev/phrourion/issues/47)) ([f78e2f9](https://github.com/AraneaDev/phrourion/commit/f78e2f950f21b58ea1cd1a5d7515e523f3b96d7a))

## [0.8.2](https://github.com/AraneaDev/phrourion/compare/v0.8.1...v0.8.2) (2026-09-21)


### Bug Fixes

* cache keyring reads to stop hammering the Secret Service ([#42](https://github.com/AraneaDev/phrourion/issues/42)) ([70a58a6](https://github.com/AraneaDev/phrourion/commit/70a58a6f2e2d1c6cfa67874a660b0e1d2b432066))

## [0.8.1](https://github.com/AraneaDev/phrourion/compare/v0.8.0...v0.8.1) (2026-09-21)


### Bug Fixes

* persist keyring credentials and keep ahead/behind current ([#40](https://github.com/AraneaDev/phrourion/issues/40)) ([b3f99da](https://github.com/AraneaDev/phrourion/commit/b3f99dadae3396a8bcd28d0038be4d70a44a35e9))

## [0.8.0](https://github.com/AraneaDev/phrourion/compare/v0.7.0...v0.8.0) (2026-09-20)


### Features

* add deterministic animated screenshots ([#37](https://github.com/AraneaDev/phrourion/issues/37)) ([a92ee0d](https://github.com/AraneaDev/phrourion/commit/a92ee0d31a85fd36e70cd75d6a7894110461c930))

## [0.7.0](https://github.com/AraneaDev/phrourion/compare/v0.6.0...v0.7.0) (2026-09-20)


### Features

* **tui:** improve workspace and repository discovery ([#35](https://github.com/AraneaDev/phrourion/issues/35)) ([313df6c](https://github.com/AraneaDev/phrourion/commit/313df6c20f43c6b240700ab7c0437e3e113e27c5))

## [0.6.0](https://github.com/AraneaDev/phrourion/compare/v0.5.0...v0.6.0) (2026-09-20)


### Features

* add multi-provider authentication ([#33](https://github.com/AraneaDev/phrourion/issues/33)) ([2e1fd40](https://github.com/AraneaDev/phrourion/commit/2e1fd400bc68b79c011cc30ca8c439abc6b66068))

## [0.5.0](https://github.com/AraneaDev/phrourion/compare/v0.4.0...v0.5.0) (2026-09-20)


### Features

* **provider:** add GitLab and Bitbucket Cloud support ([#28](https://github.com/AraneaDev/phrourion/issues/28)) ([ab3256d](https://github.com/AraneaDev/phrourion/commit/ab3256d34239bf8fb3f9bbe5a5084a5c47eb20e2))

## [0.4.0](https://github.com/AraneaDev/phrourion/compare/v0.3.3...v0.4.0) (2026-09-19)


### Features

* **tui:** add keyboard help modal and keyboard-first controls ([#26](https://github.com/AraneaDev/phrourion/issues/26)) ([ab2ac05](https://github.com/AraneaDev/phrourion/commit/ab2ac054571c780029b7a9995880fb353f4d094a))

## [0.3.3](https://github.com/AraneaDev/phrourion/compare/v0.3.2...v0.3.3) (2026-09-18)


### Bug Fixes

* respect user-defined workspace catalogs ([#22](https://github.com/AraneaDev/phrourion/issues/22)) ([0e2cf8a](https://github.com/AraneaDev/phrourion/commit/0e2cf8a4ad86159236b1b95783e284029ac549e8))

## [0.3.2](https://github.com/AraneaDev/phrourion/compare/v0.3.1...v0.3.2) (2026-09-17)


### Bug Fixes

* stop showing unknown/errored for data that's actually known ([#18](https://github.com/AraneaDev/phrourion/issues/18)) ([5eeaa63](https://github.com/AraneaDev/phrourion/commit/5eeaa63d701b2be924f9c69a0054f174eaf42e29))

## [0.3.1](https://github.com/AraneaDev/phrourion/compare/v0.3.0...v0.3.1) (2026-09-17)


### Bug Fixes

* distinguish a disabled Forgejo repo feature from a fetch error ([#16](https://github.com/AraneaDev/phrourion/issues/16)) ([3620f42](https://github.com/AraneaDev/phrourion/commit/3620f42a7c73e4e7e53438ed0e3effccffc621ac))

## [0.3.0](https://github.com/AraneaDev/phrourion/compare/v0.2.0...v0.3.0) (2026-09-17)


### Features

* add a Forgejo/Gitea adapter ([#14](https://github.com/AraneaDev/phrourion/issues/14)) ([6b4f3cb](https://github.com/AraneaDev/phrourion/commit/6b4f3cb14baa5fd096fefd10fe7034bcd2a201f8))

## [0.2.0](https://github.com/AraneaDev/phrourion/compare/v0.1.3...v0.2.0) (2026-09-17)


### Features

* GitHub issues, review requests, PR checkout, and desktop attention alerts ([#12](https://github.com/AraneaDev/phrourion/issues/12)) ([32dec84](https://github.com/AraneaDev/phrourion/commit/32dec847f263af6d4885913f3c1f04f9b8ea6bf5))

## [0.1.3](https://github.com/AraneaDev/phrourion/compare/v0.1.2...v0.1.3) (2026-09-16)


### Bug Fixes

* size status columns to fit their content ([#10](https://github.com/AraneaDev/phrourion/issues/10)) ([dcf2fcb](https://github.com/AraneaDev/phrourion/commit/dcf2fcb99c000fa91e15fd5342107e7b90533b3e))

## [0.1.2](https://github.com/AraneaDev/phrourion/compare/v0.1.1...v0.1.2) (2026-09-16)


### Bug Fixes

* right-align table headers to match status columns ([#8](https://github.com/AraneaDev/phrourion/issues/8)) ([c86a2c7](https://github.com/AraneaDev/phrourion/commit/c86a2c7f875a8a15f719be5b44bae4c019a09023))

## [0.1.1](https://github.com/AraneaDev/phrourion/compare/v0.1.0...v0.1.1) (2026-09-16)


### Bug Fixes

* put footer status message on its own line ([#4](https://github.com/AraneaDev/phrourion/issues/4)) ([0f7879e](https://github.com/AraneaDev/phrourion/commit/0f7879e784f466f1132ea4dce5b9821f630b320e))
* register root package under packages in release-please config ([#6](https://github.com/AraneaDev/phrourion/issues/6)) ([070346d](https://github.com/AraneaDev/phrourion/commit/070346d88f9f0b0c9383da2041ac3451aeb7b8b7))
* widen branch column and right-align status columns ([#5](https://github.com/AraneaDev/phrourion/issues/5)) ([ccea66b](https://github.com/AraneaDev/phrourion/commit/ccea66b0094652465fc292a7e48efbdc188330b7))

## Changelog

## [1.1.0](https://github.com/AraneaDev/phrourion/compare/v1.0.0...v1.1.0) (2026-12-24)

### Features

- Give the dashboard a new look, shared with Nekyia: figure tiles, a sidebar with workspaces, a striped repository list that gets most of the screen, and the details in cards below it.
- Fit the layout to the window. Panes become single lines on smaller terminals, and terminals with sixteen colors get lines instead of backgrounds.
- Recognize true color in Windows Terminal, including WSL, and use a palette of its own for 256 colors.
- Show failed and running checks in their own color in the details.
- Open and quit at once: the startup and exit animations are gone.

### Bug Fixes

- Release the repository lock as soon as an action ends. A Git process starting at the same moment could keep it a little longer, so the next action failed with "Another Phrourion action is using this repository".

All notable changes to Phrourion are documented here.
