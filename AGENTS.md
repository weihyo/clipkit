# clipkit

A standalone Rust library for the regular system clipboard on macOS, Windows, X11 and Wayland. The source is public on [GitHub](https://github.com/weihyo/clipkit). Get explicit approval before committing, pushing, changing remotes or publishing to a registry. A stable version tag can publish to crates.io.

## Entry points

- [README](README.md) covers use, feature selection and native test prerequisites.
- [Cargo.toml](Cargo.toml) defines the minimum supported Rust version and features. Follow [Verification](README.md#verification) to run `mise run setup` with rustup and [rust-toolchain.toml](rust-toolchain.toml). Run `cargo fetch --locked` to cache dependencies. Keep `Cargo.lock` in version control.
- [src/lib.rs](src/lib.rs) exposes the API. [src/backend.rs](src/backend.rs) defines the driver contract. Unit tests live beside the implementation; [tests](tests) exercises the public API and opt-in desktops.

## Working rules

- Read the relevant implementation and tests first. Preserve unrelated local changes. Update the manifest and lockfile together when changing dependencies.
- Use `mise run fmt` separately for formatting. Review changes after fixes and do not stage them automatically. Local lint exceptions need `#[expect(..., reason = "...")]`.
- Never replace the user's clipboard in a test. Follow [native test isolation](README.md#verification). Report which desktop tests ran; a cross-build does not verify native behavior.

## Documentation

- Write documentation in English for Rust developers; no translation or documentation site is required. Keep short usage notes in [README](README.md) and API contracts in public rustdoc instead of creating a second API reference. Do not edit generated rustdoc output.
- Check [Cargo.toml](Cargo.toml), [mise.toml](mise.toml), [src/lib.rs](src/lib.rs), [src/backend](src/backend) and [tests](tests) before changing behavioral claims. State prerequisites and failure handling before examples with side effects and use compiling `no_run` doctests for examples that require a desktop.
- `mise run test` does not execute Rust code fences in `README.md`. Compile changed README examples in a temporary path-dependent consumer without executing desktop operations. Verify relative links, heading anchors and `git diff --check` (and run `mise run check` when changing rustdoc).

## Contributions

For any change intended for commit, read [contribute](.agents/skills/contribute/SKILL.md) before starting. Keep the [pinned copy](.agents/contribute.lock.json) unchanged between upgrades. Put project rules here.

- Write PRs in English.
- Run `mise run verify` and `hk check --all`. For documentation only, run `hk check --all` and follow [Documentation](#documentation). Changes to `scripts/` or `.github/workflows/release.yml` also require `python3 -B -m unittest discover -s scripts -p test_check_crate_release.py`.
- Compare user-visible changes with the latest release tag for [the changelog](CHANGELOG.md): public Rust API, `image` and `wayland` features, error variants, platform read/write/watch contracts, resource limits and MSRV. Follow [Releases](#releases) for publication.
- Before merge, require the `CI` gate and every planned [CI](.github/workflows/ci.yml) job to pass on the latest PR head. Both plans require classification, Actions lint and all Linux checks, including release planner tests and crate packaging. Only `fast` PRs and `fast` pushes to `main` omit macOS and Windows. Code PRs, mise input changes, changes to `Cargo.lock` or `rust-toolchain.toml`, manual runs and weekly schedules run the full Linux-first 3-OS matrix. Releases verify full 3-OS coverage for the exact Git tree via `release-verify.yml@v2`.

## Library boundaries

- Keep history, capture policy, GUI runtimes and automatic paste outside the crate. The default build must not require image codecs or Wayland.
- Read related representations from one source and validate it before returning owned data. Never log clipboard contents or paths.
- Preserve the distinction between rejected, partial and uncertain writes. Do not retry an operation that may already have changed the clipboard.

## Releases

- Publish only `clipkit` to crates.io. Run `mise run verify` and `python3 -B -m unittest discover -s scripts -p test_check_crate_release.py`. Review `cargo package --locked --list` and run `cargo publish --locked --registry crates-io --dry-run` on the clean release commit.
- After the first manual release, bind [release.yml](.github/workflows/release.yml) to the `crates-io` GitHub environment in [Trusted Publishing](https://crates.io/docs/trusted-publishing). Set the repository variable `CRATES_IO_PUBLISH` to `true` only after verifying the binding. Never store an API token in GitHub.
- For subsequent releases, push an annotated `vMAJOR.MINOR.PATCH` tag matching the package version on a verified commit from `main`. Pull requests and `main` pushes run [CI](.github/workflows/ci.yml). On failure, check the registry before retrying the same tag. The [release planner](scripts/check_crate_release.py) skips an existing version only if its archive, source commit and repository path match. Do not move release tags or retry a conflicting or yanked version.
