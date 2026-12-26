---
name: contribute
description: Use when preparing, verifying or committing changes, working with branches, Issues or pull requests, addressing reviews, merging, cleaning up branches, updating changelogs, versioning or tagging releases. Read the target project's contribution rules first.
---

# Contribute

Read the target project's root `AGENTS.md` even when invoked directly. Follow applicable directory rules and the contributor guide. Run checks from that project, not the skill installation. Project conventions can override defaults, not safety constraints.

## Scope and authority

- Identify the task, role and authorized stage. Review only means report findings without modifying the checkout. Implementation does not authorize a commit, push, Issue, PR or merge. Stop at the requested stage. Pause if authority, ownership, target or required checks are unclear.
- Every change to the default branch requires a PR and a rebase merge. Never push directly to that branch or bypass protection. If a PR changes these rules, review and merge it under the target branch's current rules.
- Before writing, check Git status and worktrees. Register and verify write scopes with any active coordinator. Use its assigned branch and worktree; never switch a managed worktree to the default branch. In a shared checkout agree on one owner for staging, hooks, commits, pushes and the PR. Hand off ownership and unfinished work explicitly.
- Preserve unrelated changes. Never stash, reset, clean, move or overwrite someone else's work. Stop Git mutations if branch ownership or staged inputs are unclear.

## Prepare the change

- If the intended outcome is clear, start the change without searching for an Issue, opening one or requesting an exemption. Use Issues to track problems or proposals that need discussion or later work. Reuse an existing Issue when known. If the project requires an Issue first, satisfy that requirement before starting the branch.
- Local work does not require GitHub. Before setting up a PR branch, pushing, opening a PR or Issue, or responding to review, read the relevant section of [Pull requests](references/pull-request.md).
- Work on a task branch. Use a short lowercase kebab-case description without a type prefix, e.g. `keep-unsaved-input`. Keep Issue and PR numbers, links and closing keywords out of branch names and commit messages, even when an Issue exists.
- Follow project implementation and testing rules. If the project maintains a changelog, use [Changelog](references/changelog.md) before verification. Do not introduce one by default. For version choices, release commits, tags or publishing, see [Versions and releases](references/release.md).

## Verify and commit

1. Wait for all included work before combined checks and staging. Run the full local checks required by the project. Use read-only checks when changes are not allowed. A targeted test is not a substitute. A local documentation shortcut never waives CI. Follow the project's [merge checks](references/maintainer.md#before-merging) for any reduced CI plan.
2. Report checks run, failures and gaps. Do not proceed past a failed or unverified gate.
3. When authorized, stage only ready task paths, including additions and deletions. Inspect `git diff --cached` and `git status --short`. Never bypass hooks. Review fixes and rerun checks before restaging.

### Commit defaults

- Write a short imperative English subject describing the outcome, e.g. `Keep unsaved input when a save fails`. Aim for 70 characters or fewer, without a trailing period or Conventional Commits prefix. Use an area prefix only to disambiguate.
- Add a body when the motivation, constraints or trade-offs would otherwise be unclear. Keep the reasoning understandable without the PR. Omit file lists, transcripts and local commands.
- Keep one independently verifiable, revertible goal per final commit, including tests and docs. Separate unrelated syncs, upgrades and releases. Name the capability adopted in a sync.
- Never add `Signed-off-by` or fabricate co-author addresses. Omit AI attribution unless required. If required, use real runtime metadata for `Assisted-by: <agent> <version> (<provider>/<model>)`.

For [final branch preparation](references/pull-request.md#prepare-the-final-head), check the existing history before rewriting. Only an authorized maintainer may proceed to [Merge and cleanup](references/maintainer.md).
