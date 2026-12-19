# Pull requests

## Issue and branch

Reuse the task's Issue, including for delegated work. Check project policy before starting a branch. If an Issue is required but creating one is not authorized, stop and ask. Record any permitted exception as required by the project.

For a new Issue or PR, prepare a separate body file with `mktemp`, retain its absolute path across shells and use `--body-file`. Delete only that file on success. On failure keep it and check the remote state before retrying. For Issue forms, answer every required field of the matching form in Markdown and apply its labels. Do not paste YAML. Specify the Issue repository with `gh issue create --repo OWNER/REPO` and record the number.

Identify three separate destinations before changing Git state:

- **Base**: the repository receiving the PR and its actual target branch. Use the project's default branch for new work unless another base is intended.
- **Head**: the writable repository and source branch. For an external contributor this is normally their fork.
- **Fetch source for rebases**: the base repository's latest target branch, not a fork's copy.

Inspect `git remote -v` and the effective fetch and push URLs, including multiple push URLs. Do not infer ownership from remote names. Stop on ambiguity. For an ordinary clean, unoccupied checkout, fetch the confirmed base branch and create a new task branch from that fetched commit. Respect any coordinator assignment.

## Publish and review

With authorization, push only the intended head ref. Fill the repository's PR template or summarize motivation, result, linked Issue and verification. Specify the base repository, base branch and head explicitly. For example, for a personal fork with verified shell variables:

```sh
git push -u "$push_remote" "HEAD:refs/heads/$head_branch" &&
  gh pr create --repo "$base_repo" --base "$base_branch" \
    --head "$fork_owner:$head_branch" --title "$subject" --body-file "$body"
```

For a same-repository PR use the branch name alone as the head. Check the resulting PR's repository pair and branches, and report its URL and number.

Before pushing review fixes, read the current PR from its base repository:

```sh
gh api "repos/$base_repo/pulls/$pr" \
  --jq '{base: [.base.repo.full_name, .base.ref], head: [.head.repo.full_name, .head.ref, .head.sha]}'
```

Match the base pair to the intended target and the head pair to the effective push URL and destination ref. Stop if the fork is missing, either pair changed or the remote head contains unreviewed work. A maintainer's checkout is not evidence of permission to push to a contributor's fork. Send authorized fixes as additional commits on that same branch. Do not rewrite during review without explicit authorization.

## Prepare the final head

After review, fetch the verified base branch again and rebase onto its exact tip. Squash intermediate commits locally into one atomic commit per goal, with final messages following the skill's conventions. Stop on unresolved conflicts. Rerun the project gate on the rewritten tip.

Never use bare force. If an authorized rewrite requires a non-fast-forward push, first confirm that the remote tip is the exact pre-rewrite commit you reviewed and incorporated. Use an explicit lease, not a newly refreshed tracking ref:

```sh
git push --force-with-lease="refs/heads/$head_branch:$reviewed_tip" \
  "$push_remote" "HEAD:refs/heads/$head_branch"
```

If the lease fails, inspect the new work instead of refreshing the lease and retrying. Report the new head and outstanding checks. Preparing the branch does not authorize merging or deleting it.
