<h1 align="center">clipkit</h1>

<p align="center">
<a href="https://crates.io/crates/clipkit"><img src="https://img.shields.io/crates/v/clipkit" alt="crates.io"></a>
<a href="https://docs.rs/clipkit/"><img src="https://img.shields.io/docsrs/clipkit" alt="docs.rs"></a>
<a href="https://github.com/weihyo/clipkit/blob/main/LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="License"></a>
</p>

<p align="center">Read, write, and watch the regular system clipboard on macOS, Windows, X11, and Wayland—with no GUI, executor, or history database.</p>

See [how clipkit reads and publishes a selection](docs/architecture.md) for source consistency, platform ownership, and when a write can be retried.

## Getting started

Use Rust 1.100 or newer. Add the [crate](https://crates.io/crates/clipkit) to your application's `Cargo.toml`:

```toml
[dependencies]
clipkit = "0.1"
```

For image decoding and native Wayland access, use `clipkit = { version = "0.1", features = ["image", "wayland"] }` instead. To test a sibling checkout, replace the version with `path = "../clipkit"` in the table. See the [API documentation](https://docs.rs/clipkit/) for the full interface.

The examples below need a desktop session. The first one replaces the clipboard when called.

For plain text, use `clipboard.set_text("hello")?` and `clipboard.get_text()?` on a mutable `Clipboard`. Use a batch and a read closure when the formats belong to the same copy:

```rust
use clipkit::{Clipboard, ClipboardBatch};

fn copy_html(clipboard: &mut Clipboard) -> Result<(), Box<dyn std::error::Error>> {
    let batch = ClipboardBatch::new().text("hello").html("<b>hello</b>");
    clipboard.write(&batch)?;
    // On X11 the caller keeps the owner alive after this function returns.
    let (_text, _html) = clipboard.read(|access| {
        Ok((access.read_text()?, access.read_html()?))
    })?;
    Ok(())
}
```

Read related formats inside one closure. Only use the result after the outer call succeeds. A missing format returns `Ok(None)`; an empty string is `Ok(Some(String::new()))`. Reading a corrupt representation returns an error. By default, a read can fetch 64 MiB in total. For other budgets, adjust `Limits::default()` and pass the result to `Clipboard::with_limits` and `WatchOptions::with_limits`. Decode images after the closure releases its native resources.

Use `ClipboardBatch::sensitive()` to request exclusion from history and `access.is_sensitive()?` to inspect the platform hint. This uses the concealed pasteboard type on macOS, history and cloud exclusions on Windows, and the KDE password-manager hint on Linux. Other applications may ignore these hints. The library does not filter clipboard contents.

## Watch for changes

```rust
use clipkit::{ClipboardError, ClipboardWatcher, WatchEvent, WatchOptions};

fn watch() -> Result<(), ClipboardError> {
    let watcher = ClipboardWatcher::new(WatchOptions::default())?;
    let shutdown = watcher.shutdown_handle();
    watcher.run(|event| {
        if let WatchEvent::Changed(change) = event {
            if let Ok(Some(_text)) = change.read(|access| access.read_text()) {
                // Consume the owned text here. Stop after the first text selection.
                shutdown.stop();
            }
        }
    })
}
```

The watcher skips the initial selection by default. It reports clear events separately and does not filter its own writes. Intermediate copies already overwritten by the system may be lost. Calling `stop` wakes native event and Linux data waits; it does not interrupt user code. The watcher has finished when `run` returns.

## Features and platform limits

- Default: text, HTML, RTF, file lists, PNG bytes, custom byte formats and watching. On Linux this uses X11 with XFixes. The owner must remain alive to serve selection requests, including incremental transfers.
- `image`: decode PNG, TIFF, bitmap, JPEG and WebP bytes. Check `backend.capabilities().images` for the formats recognized on a particular desktop. Use `read_image()` for the preferred representation or `read_image_with_fallback()` to collect alternatives from the same read. The latter may transfer more data. It tries another decoder on invalid or unsupported data, not on a resource-limit error. Decoded pixels have a separate 256 MiB limit.
- Write decoded pixels with `ClipboardBatch::image`, or use `validated_png` to check a cached PNG up to 64 MiB and keep its original bytes. If conversion to PNG expands a compact source, bound the file read and pass that byte limit to `validated_png_with_limit(png, max_encoded_bytes)`. This changes neither the clipboard read budget nor the 256 MiB pixel limit. All three methods also prepare a compatible DIBV5 on Windows. For trusted, already encoded data, `png` checks only the signature and needs no codec.
- `wayland`: on Linux, prefer a named seat with regular data-control support. If unavailable, detection tries an accessible X11 display. Detect once with `Backend::detect` and pass clones to both constructors to keep a consistent choice. A Wayland event reads its own offer. The default Linux transfer timeout is one second. Receiving more chunks does not restart it. This does not bound every native API call, user callback or subsequent request by a paste target.
- macOS polls the pasteboard change count every 250 ms and checks it again after a read. Use `WatchOptions::polling(active, idle)` to double the interval on unchanged polls up to `idle`, resetting to `active` on change. Windows opens the clipboard once per read. X11 checks the owner and observes selection timestamps and notifications; it cannot detect a source that silently changes bytes without announcing a new selection.

A write supplies data, not proof that another application pasted it. Use `write_if` to check a cancellation flag just before submitting a queued write. This cannot undo a request already submitted to the system. Only `WriteError::NotWritten` guarantees the previous clipboard was not modified. Do not automatically retry `Partial` or `Unknown`. Use `clear` rather than writing an empty batch.

## Verification

For development, install [mise](https://mise.jdx.dev/), rustup and Bash (Git Bash on Windows). At the repository root, review [mise.toml](mise.toml), run `mise trust`, then `mise run setup` to select the [pinned toolchain](rust-toolchain.toml) with rustfmt and Clippy.

- `mise run verify` runs `check` and then `test` once each.
- `mise run check` checks formatting, lints minimal and full builds, and builds the API documentation with warnings treated as errors.
- `mise run test` tests minimal, image and full builds, plus Wayland on Linux. It does not use your general clipboard. On a clean Linux checkout with Python 3, run `CI=true mise run test` to include the release planner tests and crate packaging check.
- `mise run fmt` formats Rust sources in place.
- `mise tasks` lists individual tasks. You can also run Cargo directly, for example `cargo test --locked --features image`.

For local pre-commit checks, install hk 2.19 or newer, uv and Python 3, then run `hk install` in this repository. Workflow checks also need arbitre 3.1.0 and ShellCheck. Run `hk check --all` to check files and run `mise run check` without fixing files. The pre-commit hook stops after fixes so you can review and stage them.

### Native tests

Use these tests only in the environments specified below.

- macOS: `cargo test --locked --features image test_private_pasteboard -- --ignored` uses private AppKit pasteboards.
- Windows: the test **replaces the clipboard**. On a disposable desktop with clipboard synchronization disabled, set `CLIPKIT_TEST_DESKTOP=windows` and run `cargo test --locked --features image --test windows -- --ignored`.
- Linux: the test **replaces the selection**. Inside an isolated X11 server or a private Wayland compositor with XWayland disabled, set `CLIPKIT_TEST_DESKTOP` to `x11` or `wayland` and run `cargo test --locked --all-features --test desktop -- --ignored`.

## License

MIT — see [LICENSE](LICENSE).
