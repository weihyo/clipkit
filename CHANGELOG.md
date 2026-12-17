# Changelog

## Unreleased

## [0.1.1]

### New features

- Add `ClipboardBatch::validated_png_with_limit` so callers can set an independent encoded-byte limit for cached static PNG writes while keeping pixel validation and Windows DIBV5 conversion.

## [0.1.0]

### New features

- Initial release for reading, writing, and watching the regular system clipboard on macOS, Windows, X11, and optional Wayland (`wayland` feature).
- Add same-source read closures, multi-format `ClipboardBatch` writes, sensitivity hints, configurable byte and pixel limits, and optional image decoding (`image` feature).
