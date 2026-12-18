#!/usr/bin/env bash
set -euo pipefail

CARGO="${CARGO:-cargo}"

case "${RUNNER_OS:-$(uname -s)}" in
  Linux) os="linux" ;;
  macOS | Darwin) os="macos" ;;
  Windows | MINGW* | MSYS* | CYGWIN*) os="windows" ;;
  *)
    echo "Unsupported OS: ${RUNNER_OS:-$(uname -s)}" >&2
    exit 2
    ;;
esac

case "${1:-}" in
  fmt)
    "$CARGO" fmt --all -- --check
    ;;
  lint)
    "$CARGO" clippy --locked --no-default-features --all-targets -- -D warnings
    "$CARGO" clippy --locked --all-features --all-targets -- -D warnings
    if [[ -n "${CI:-}" && "$os" == linux ]]; then
      python3 -B -m unittest discover -s scripts -p test_check_crate_release.py
      "$CARGO" package --locked --package clipkit
    fi
    ;;
  doc)
    RUSTDOCFLAGS="-D warnings" "$CARGO" doc --locked --no-deps --all-features
    ;;
  test)
    "$CARGO" test --locked --no-default-features
    "$CARGO" test --locked --features image
    if [[ "$os" == linux ]]; then
      "$CARGO" test --locked --features wayland
    fi
    "$CARGO" test --locked --all-features
    ;;
  *)
    echo "Usage: $0 <fmt|lint|doc|test>" >&2
    exit 2
    ;;
esac
