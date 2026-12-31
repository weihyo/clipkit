# Merge and cleanup

## Before merging

Require maintainer permissions and explicit user authorization. “Merge when CI passes” includes waiting, not bypassing checks. Verify the PR against the target branch's current rules, including required approvals. Recheck Git status, active sessions and unfinished work. Defer if anyone still depends on the branch.

1. Confirm the base and head repositories, branches and latest head SHA. Verify that the latest base tip is an ancestor of the reviewed head and the final commits are atomic with compliant messages. If not, return to [branch preparation](pull-request.md#prepare-the-final-head).
2. Check every required job and gate on that head. For a change-based matrix, verify the selected plan against the target branch's policy, compare the actual jobs with the plan and require the gate and all planned jobs to pass. Never infer an exemption from filenames or runner availability. A partial list or a failed, cancelled, pending, missing or skipped required check is not success. Inspect failures with `gh run view --repo OWNER/REPO RUN_ID --log-failed`. If the project and host require no CI, do not invent a check.
3. Recheck the base tip, PR head and results immediately before merging. If either tip changed, repeat verification. Use rebase merge only. If it is unavailable, stop rather than switching methods. Guard the reviewed head:

```sh
gh pr merge "$pr" --repo "$base_repo" --rebase --match-head-commit "$reviewed_tip"
```

Do not request branch deletion as part of the merge. Confirm the PR actually reached `MERGED` at the reviewed head; queued is not merged. Record the merge commit.

## Local cleanup

After an authorized merge, clean up the local task branch by default unless asked to keep it. For managed worktrees use the coordinator's procedure. For an ordinary checkout, stop and retain the branch if any check fails:

- Require a clean worktree, no Git operation in progress and no other worktree or session depending on the branch or current HEAD. Never delete a base or default branch.
- Check `gh pr view "$pr" --repo "$base_repo" --json state,headRefOid` for `MERGED` at the exact local task tip. Fetch the confirmed base repository's target branch after the merge and record its commit as `base_tip`.
- Run `git cherry "$base_tip" "$task_branch"`. Require success with no output or only lines prefixed with `-`. If patch equivalence cannot be established, keep the branch.
- Switch to the confirmed local base branch only if it tracks the intended repository and can fast-forward to the fetched base tip. Fast-forward it to that tip. Recheck the task tip and usage before `git branch -d`. Only if Git refuses solely because rebase merge rewrote commit IDs, and all preservation and usage checks still pass, may you use `git branch -D` on that local task branch.

Check the live head repository (for example with `git ls-remote --heads` against the confirmed head remote or URL) before reporting a retained remote branch or asking to delete it; do not rely on cached `remotes/*` refs. Hosts with auto-delete on merge may already have removed the head branch. If it is gone, remove only the stale local remote-tracking ref for that merged branch (if present) and report it as removed by the host.

Deleting a remote branch that still exists needs separate explicit authorization, the same preservation and usage checks, confirmed ownership and an exact tip lease. Never delete another contributor's branch by default.

Report the PR URL, verification and CI status, reviewed head, merge commit, current branch and cleanup outcome separately. Distinguish remote branches removed by the host from retained branches, worktrees and blockers.
