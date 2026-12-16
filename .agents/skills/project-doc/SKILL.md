---
name: project-doc
description: Write, review or reorganize clipkit's README, Rust API docs, platform notes and design proposals. Use only for this project.
---

# clipkit documentation

Follow [the project rules](../../../AGENTS.md). Write in English for Rust developers integrating a native clipboard. No translation or documentation site is required.

## Where facts belong

- [README](../../../README.md) is the entry point for using the crate, selecting features and running isolated desktop tests.
- Public Rust docs describe contracts and errors. Check [the API](../../../src/lib.rs), [access](../../../src/access.rs), [batches](../../../src/batch.rs), [options](../../../src/options.rs) and [watchers](../../../src/watch.rs) before changing a claim. Use [drivers](../../../src/backend) and [tests](../../../tests) for platform-specific limits and evidence.
- [Cargo.toml](../../../Cargo.toml) owns features, package metadata and minimum Rust. [Makefile](../../../Makefile) owns development commands. Do not edit generated rustdoc output.

## Workflow

1. Check the reader's task, current contract and affected links. For a new or moved page, follow [structure](references/structure.md).
2. State prerequisites and failure handling before examples with side effects. Use a Rust code fence in Markdown and a compiling `no_run` doctest for examples that need a desktop.
3. Distinguish a proposed change from implemented behavior and a compiled backend from a tested desktop. Record unresolved decisions in the proposal, not the usage guide.
4. Follow [verification](references/verification.md). Review the whole diff and report unverified platforms.
