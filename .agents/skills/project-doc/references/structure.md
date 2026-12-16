# Organizing clipkit documentation

Keep a short task in the [README](../../../../README.md) or the relevant public item's rustdoc. Do not create a second API reference.

- Usage: name the feature and desktop prerequisites, show the smallest working call, then explain missing data, validation and recovery.
- Platform guide: start with backend selection, then describe ownership, input formats, deadlines and termination. End with a safe reproduction and an observable result.
- Design proposal: state the problem, status, scope, trade-offs, open questions and acceptance criteria. Mark replaced decisions and point to the current contract after implementation.

Add a separate page only for a task that needs its own entry point. Link it from the README, maintain links in both directions when moving it and avoid absolute local paths. Check Markdown headings and relative links using GitHub conventions.
