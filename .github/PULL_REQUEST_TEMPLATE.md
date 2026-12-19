<!--
PR title follows the commit rules in .agents/skills/contribution-flow/SKILL.md:
imperative observable outcome, no Conventional Commits type: prefix, ~70 chars max.
Example: Allow a separate size limit for validated PNG writes
-->

## Summary

<!-- Explain why this change is needed and its observable outcome. -->

## Linked Issue

<!-- Replace with Closes #<number>, or remove if no Issue applies. -->

Closes #

## Verification

<!-- Commands run, platforms tested, and key scenarios verified. -->

- [ ] Required local gate passes (`make check`, `make test`, `hk check --all`)
- [ ] Release script tests pass when `scripts/` or `.github/workflows/release.yml` changed (`python3 -B -m unittest discover -s scripts -p test_check_crate_release.py`)
- [ ] Native desktop test isolation followed (never replaces the user's general clipboard) and tested platforms reported

## Checklist

- [ ] PR title describes the observable outcome and follows repository commit rules
- [ ] Branch is rebased onto the latest commit of the PR target branch and intermediate commits are squashed into clean, atomic commit(s) before merge
- [ ] `CHANGELOG.md` updated under `## Unreleased` for user-visible changes (or N/A)
- [ ] No unrelated changes mixed in
