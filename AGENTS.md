# clipkit

A standalone Rust library for the regular system clipboard on macOS, Windows, X11 and Wayland. The source is public on [GitHub](https://github.com/weihyo/clipkit). Get explicit approval before committing, pushing, changing remotes or publishing to a registry. A stable version tag can publish to crates.io.

## Entry points

- [README](README.md) covers use, feature selection and native test prerequisites. Use the [project-doc skill](.agents/skills/project-doc/SKILL.md) when editing or reviewing documentation.
- [Cargo.toml](Cargo.toml) defines the minimum supported Rust version and features. Use rustup with [rust-toolchain.toml](rust-toolchain.toml). Run `cargo fetch --locked` to cache dependencies. Keep `Cargo.lock` in version control.
- [src/lib.rs](src/lib.rs) exposes the API. [src/backend.rs](src/backend.rs) defines the driver contract. Unit tests live beside the implementation; [tests](tests) exercises the public API and opt-in desktops.

## Working rules

- Read the relevant implementation and tests first. Preserve unrelated local changes. Update the manifest and lockfile together when changing dependencies.
- Use `make fmt` separately for formatting. Review changes after fixes; do not stage them automatically. Local lint exceptions need `#[expect(..., reason = "...")]`.
- Never replace the user's clipboard in a test. Follow [native test isolation](README.md#verification). Report which desktop tests ran; a cross-build does not verify native behavior.

## Contributions

For any change intended for commit, read [contribution-flow](.agents/skills/contribution-flow/SKILL.md) before starting. Keep the [pinned copy](.agents/contribution-flow.lock.json) unchanged between upgrades. Put project rules here.

- Target `main` by default. Write commits and PRs in English. Issues are optional. When one applies, reuse it and include `Closes #<issue>` in the commit and [PR template](.github/PULL_REQUEST_TEMPLATE.md).
- Run `make check`, `make test` and `hk check --all`. For documentation only, run `hk check --all` and follow [documentation verification](.agents/skills/project-doc/references/verification.md). Changes to `scripts/` or `.github/workflows/release.yml` also require `python3 -B -m unittest discover -s scripts -p test_check_crate_release.py`.
- Compare user-visible changes with the latest release tag for [the changelog](CHANGELOG.md): public Rust API, `image` and `wayland` features, error variants, platform read/write/watch contracts, resource limits and MSRV. Follow [Releases](#releases) for publication.
- Before merge, require every [CI](.github/workflows/ci.yml) job to pass on the latest PR head, including `Lint GitHub Actions` and the full Rust matrix on Ubuntu, macOS and Windows.

## Library boundaries

- Keep history, capture policy, GUI runtimes and automatic paste outside the crate. The default build must not require image codecs or Wayland.
- Read related representations from one source and validate it before returning owned data. Never log clipboard contents or paths.
- Preserve the distinction between rejected, partial and uncertain writes. Do not retry an operation that may already have changed the clipboard.

## Releases

- Publish only `clipkit` to crates.io. Run `make check`, `make test` and `python3 -B -m unittest discover -s scripts -p test_check_crate_release.py`. Review `cargo package --locked --list` and run `cargo publish --locked --registry crates-io --dry-run` on the clean release commit.
- After the first manual release, bind [release.yml](.github/workflows/release.yml) to the `crates-io` GitHub environment in [Trusted Publishing](https://crates.io/docs/trusted-publishing). Set the repository variable `CRATES_IO_PUBLISH` to `true` only after verifying the binding. Never store an API token in GitHub.
- For subsequent releases, push an annotated `vMAJOR.MINOR.PATCH` tag matching the package version on a verified commit from `main`. Pull requests and `main` pushes run [CI](.github/workflows/ci.yml). On failure, check the registry before retrying the same tag. The [release planner](scripts/check_crate_release.py) skips an existing version only if its archive, source commit and repository path match. Do not move release tags or retry a conflicting or yanked version.
