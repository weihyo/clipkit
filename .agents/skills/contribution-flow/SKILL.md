---
name: contribution-flow
description: Use for repository changes intended for commit, Issue and branch setup, changelogs, versioning, release tags, verification, commits, pull requests, review fixes, merge decisions and cleanup. Read the project's contribution rules first.
---

# Contribution flow

Read the root `AGENTS.md` of the project receiving the change, even when invoked directly. Follow its contribution policy, applicable directory rules and contributor guide. Run checks from that project, not from a skill installation. The project sets Issue requirements, verification, CI and changelog policy. Its explicit conventions override the defaults below, never the safety constraints.

## Scope and authority

- Identify the task, role (author, reviewer or maintainer) and authorized stage. For review only, report findings without modifying the checkout. Implementation does not authorize a commit, push, Issue, PR or merge. Stop at the requested stage. Pause the affected operation if authority, ownership, target or required checks are unclear.
- Use the rules already in force on the target branch to review and merge a PR changing these rules. Do not let a proposed change grant itself approval or remove its own checks.
- Before writing, inspect Git status and worktrees. If a coordinator is active, register and verify write scopes and use its assigned branch and worktree. Never switch a managed worktree to the default branch. In a shared checkout agree on one owner for staging, hooks, commits, pushes and the PR. Hand off the owner, Issue and unfinished work explicitly.
- Preserve unrelated changes. Never stash, reset, clean, move or overwrite someone else's work. Stop Git mutations if branch ownership or staged inputs are unclear.

## Prepare and verify

1. For an Issue, branch setup, push, PR or review response, read [Pull requests](references/pull-request.md) at the relevant stage. Default to a short lowercase kebab-case branch with no type prefix, prefixed with the Issue number when linked (e.g. `42-keep-unsaved-input`).
2. Follow project implementation and testing rules. If the project maintains a changelog, use [Changelog](references/changelog.md) before verification. Do not introduce one by default.
3. Run the complete local checks selected by project policy. Use read-only checks when changes are not allowed. A targeted test is not a substitute. A documentation shortcut is local only. Wait for all included work before combined checks and staging.
4. Report checks run, failures and gaps. Do not proceed past a failed or unverified gate.

## Versioning and release defaults

- Follow [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html). From `1.0.0` onward, choose the highest bump required by changes to the public API: **MAJOR** for incompatible changes, **MINOR** for backward-compatible additions or deprecations, and **PATCH** for backward-compatible bug fixes. Reset lower components to zero when incrementing MAJOR or MINOR.
- During initial development (`0.x.y`), the public API may change incompatibly. Follow the project's compatibility and versioning policy.
- Prefix Git release tags with `v`, including prereleases (e.g. `v1.2.3`, `v1.2.3-rc.1`). The prefix is not part of the semantic version. Use `1.2.3` or `1.2.3-rc.1` in source and package metadata.
- Never replace the contents of a published version. Publish corrections under a new version.
- When switching from bare tags, finish the current release cycle first. Verify that release triggers, version checks, download URLs and update channels work with the new format and still resolve historical releases. Never rename or recreate published tags.
- Preparing a release does not authorize creating or pushing a tag or publishing a release.

## Commit and PR title defaults

- Use English unless specified. Write an imperative subject describing the observable result, about 70 characters or fewer, without a trailing period. Prefer `Keep unsaved input when a save fails` to `fix bug`. No Conventional Commits type prefix. Use an area prefix only to disambiguate a focused change.
- Include a body only for substantial changes or non-obvious motivation. Use two to five sentences or bullets explaining why and any constraints, not a file list, transcript, discarded approaches or local commands.
- Keep one independently verifiable, revertible goal per final commit, including tests and docs. Separate unrelated syncs, upgrades and releases. Name the capability adopted in a sync. For release commits, use `Release <tag>` (e.g. `Release v1.2.3`).
- Never add `Signed-off-by` or fabricate co-author addresses. Omit AI attribution unless required. If required, use real runtime metadata for `Assisted-by: <agent> <version> (<provider>/<model>)`.

When authorized, stage only ready task paths including additions and deletions. Inspect `git diff --cached` and `git status --short`. Reference any linked Issue per policy. Never bypass hooks. Review fixes and rerun checks before restaging.

For review iterations and final branch preparation follow [Pull requests](references/pull-request.md). Only an authorized maintainer may proceed to [Merge and cleanup](references/maintainer.md).
