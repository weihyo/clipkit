# Verifying clipboard documentation

Run commands from the crate root with the development tools in the [README](../../../../README.md#verification).

- Resolve local links and heading anchors, including those in new files not yet tracked by Git. Check for stale references after moving a page. Review `git diff --check` and inspect untracked files separately.
- Run `make check` for lint and rustdoc warnings and `make test` for Rust examples and contracts. Cargo does not test README fences: compile changed examples in a temporary path-dependent consumer, without executing desktop operations.
- Check missing versus empty text, same-source reads, clipboard ownership and the exact write error stage against the appropriate tests. A successful write is not evidence of a paste. A sensitivity hint does not guarantee confidentiality.
- Use only private pasteboards or disposable, unsynchronized desktops for native tests. Name the platform, features and actual result. If access is unavailable, report the gap rather than inferring runtime support from Clippy or a fake source.

Do not relax tests to match prose. If implementation and documentation disagree, determine which contract should change before editing either.
