# clipkit

A standalone Rust library for the regular system clipboard on macOS, Windows, X11 and Wayland. The source is public on [GitHub](https://github.com/weihyo/clipkit). Keep `publish = false` until a release is approved. Get explicit approval before committing, pushing, changing remotes or publishing to a registry.

## Entry points

- [README](README.md) covers use, feature selection and native test prerequisites. Use the [project-doc skill](.agents/skills/project-doc/SKILL.md) when editing or reviewing documentation.
- [Cargo.toml](Cargo.toml) defines the minimum supported Rust version and features. Use rustup with [rust-toolchain.toml](rust-toolchain.toml). Run `cargo fetch --locked` to cache dependencies. Keep `Cargo.lock` in version control.
- [src/lib.rs](src/lib.rs) exposes the API. [src/backend.rs](src/backend.rs) defines the driver contract. Unit tests live beside the implementation; [tests](tests) exercises the public API and opt-in desktops.

## Working rules

- Read the relevant implementation and tests first. Preserve unrelated local changes. Update the manifest and lockfile together when changing dependencies.
- Run `make check` and `make test` for Rust changes. Use `make fmt` separately for formatting. Review changes after fixes; do not stage them automatically. Local lint exceptions need `#[expect(..., reason = "...")]`.
- Never replace the user's clipboard in a test. Follow [native test isolation](README.md#verification). Report which desktop tests ran; a cross-build does not verify native behavior.

## Library boundaries

- Keep history, capture policy, GUI runtimes and automatic paste outside the crate. The default build must not require image codecs or Wayland.
- Read related representations from one source and validate it before returning owned data. Never log clipboard contents or paths.
- Preserve the distinction between rejected, partial and uncertain writes. Do not retry an operation that may already have changed the clipboard.
