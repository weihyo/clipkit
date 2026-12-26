# Pull requests

## Set up a PR branch

Identify three separate destinations before changing Git state:

- **Base**: the repository receiving the PR and its actual target branch. Use the project's default branch for new work unless another base is intended.
- **Head**: the writable repository and source branch. For an external contributor this is normally their fork.
- **Fetch source for rebases**: the base repository's latest target branch, not a fork's copy.

Inspect `git remote -v` and the effective fetch and push URLs, including multiple push URLs. Do not infer ownership from remote names. Stop on ambiguity. For an ordinary clean, unoccupied checkout, fetch the confirmed base branch and create a new task branch from that fetched commit. Respect any coordinator assignment.

## Create a PR or Issue

For each new PR or Issue, prepare a separate body file with `mktemp`, retain its absolute path across shells and use `--body-file`. Delete only that file on success. On failure keep it and check the remote state before retrying.

### Publish a PR

Use the commit subject conventions for the title, without tracking numbers. Follow the project's template. Otherwise, use **Summary** for motivation and outcome and **Verification** for checks, results and gaps. Reuse a single commit's subject and body when they describe the whole change.

Link a relevant Issue in the PR body only. Use `Closes #42` when the PR fully resolves it and targets the default branch, or `Related to #42` for context. Omit the line if there is no Issue.

With authorization, push only the intended head ref. Set `pr_head` to the branch name for a same-repository PR or `OWNER:BRANCH` for a personal fork. Use the verified base repository and branch:

```sh
git push -u "$push_remote" "HEAD:refs/heads/$head_branch" &&
  gh pr create --repo "$base_repo" --base "$base_branch" \
    --head "$pr_head" --title "$subject" --body-file "$body"
```

Check the resulting PR's repository pair and branches, and report its URL and number.

### Track a problem

Never open an Issue just to accompany a PR. If the project requires an Issue first and none exists, pause before starting the branch unless authorized to create one. Before opening an Issue, check for duplicates and reuse any match, including for delegated work. Keep unrelated findings out of the current PR.

For Issue forms, answer every required field of the matching form in Markdown and apply its labels. Do not paste YAML. Specify the repository with `gh issue create --repo OWNER/REPO` and record the number.

## Respond to review

Before pushing review fixes, read the current PR from its base repository:

```sh
gh api "repos/$base_repo/pulls/$pr" \
  --jq '{base: [.base.repo.full_name, .base.ref], head: [.head.repo.full_name, .head.ref, .head.sha]}'
```

Match the base pair to the intended target and the head pair to the effective push URL and destination ref. Stop if the fork is missing, either pair changed or the remote head contains unreviewed work. A maintainer's checkout is not evidence of permission to push to a contributor's fork. Send authorized fixes as additional commits on that same branch. Do not rewrite during review without explicit authorization.

## Prepare the final head

After review, fetch the verified base branch again. Leave compliant history intact. With authorization, rebase onto the exact base tip if it is not already an ancestor of the head. Fold intermediate commits into their respective goals and correct messages only where needed. Stop on unresolved conflicts. Rerun the project gate on any rewritten tip.

Never use bare force. If an authorized rewrite requires a non-fast-forward push, first confirm that the remote tip is the exact pre-rewrite commit you reviewed and incorporated. Use an explicit lease, not a newly refreshed tracking ref:

```sh
git push --force-with-lease="refs/heads/$head_branch:$reviewed_tip" \
  "$push_remote" "HEAD:refs/heads/$head_branch"
```

If the lease fails, inspect the new work instead of refreshing the lease and retrying. Report the new head and outstanding checks. Preparing the branch does not authorize merging or deleting it.
