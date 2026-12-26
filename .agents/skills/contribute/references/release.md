# Versions and releases

- Follow [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html). From `1.0.0` onward, choose the highest bump required by changes to the public API: **MAJOR** for incompatible changes, **MINOR** for backward-compatible additions or deprecations, and **PATCH** for backward-compatible bug fixes. Reset lower components to zero when incrementing MAJOR or MINOR.
- During initial development (`0.x.y`), the public API may change incompatibly. Follow the project's compatibility and versioning policy.
- Prefix Git release tags with `v`, including prereleases (e.g. `v1.2.3`, `v1.2.3-rc.1`). The prefix is not part of the semantic version. Use `1.2.3` or `1.2.3-rc.1` in source and package metadata.
- Never replace the contents of a published version. Publish corrections under a new version.
- When switching from bare tags, finish the current release cycle first. Verify that release triggers, version checks, download URLs and update channels work with the new format and still resolve historical releases. Never rename or recreate published tags.
- For release commits, use `Release <tag>` (e.g. `Release v1.2.3`).
- Preparing a release does not authorize creating or pushing a tag or publishing a release.
