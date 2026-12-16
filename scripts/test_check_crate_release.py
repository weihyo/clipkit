#!/usr/bin/env python3
"""Exercise release retries without credentials or registry writes."""

import hashlib
import io
import json
import runpy
import tarfile
import unittest
from unittest.mock import patch
from urllib.error import HTTPError

from check_crate_release import pending

VERSION = "1.2.3"
COMMIT = "a" * 40


def workspace(*names):
    return {
        "workspace_root": "/repo",
        "workspace_members": list(names),
        "packages": [
            {
                "id": name,
                "name": name,
                "version": VERSION,
                "publish": ["crates-io"],
                "manifest_path": f"/repo/crates/{name}/Cargo.toml",
            }
            for name in names
        ],
    }


def release(name, *, commit=COMMIT, dirty=False, path=None, yanked=False):
    vcs = {
        "git": {"sha1": commit, "dirty": dirty},
        "path_in_vcs": f"crates/{name}" if path is None else path,
    }
    payload = json.dumps(vcs).encode()
    data = io.BytesIO()
    with tarfile.open(fileobj=data, mode="w:gz") as archive:
        entry = tarfile.TarInfo(f"{name}-{VERSION}/.cargo_vcs_info.json")
        entry.size = len(payload)
        archive.addfile(entry, io.BytesIO(payload))
    record = {
        "name": name,
        "vers": VERSION,
        "yanked": yanked,
        "cksum": hashlib.sha256(data.getvalue()).hexdigest(),
    }
    return {
        f"https://index.crates.io/de/mo/{name}": json.dumps(record).encode(),
        f"https://static.crates.io/crates/{name}/{name}-{VERSION}.crate": data.getvalue(),
    }


class ReleaseTests(unittest.TestCase):
    def test_root_package_skips_unselected_members(self):
        metadata = workspace("demo-cli", "helper", "private")
        root, helper, private = metadata["packages"]
        root.update(manifest_path="/repo/Cargo.toml", publish=None)
        helper["publish"] = None
        private["publish"] = []
        registry = release("demo-cli", path="")
        self.assertEqual(
            pending(metadata, "demo-cli", VERSION, COMMIT, registry.__getitem__), []
        )
        with self.assertRaisesRegex(ValueError, "private"):
            pending(metadata, "private", VERSION, COMMIT, registry.__getitem__)

    def test_mixed_versions_fail_before_registry_access(self):
        metadata = workspace("demo-cli", "demo-core")
        metadata["packages"][1]["version"] = "1.0.0"
        with self.assertRaisesRegex(ValueError, "demo-core"):
            pending(metadata, "demo-cli", VERSION, COMMIT, self.fail)

    def test_resume_then_repeat(self):
        metadata = workspace("demo-cli", "demo-core")
        registry = release("demo-core")
        registry["https://index.crates.io/de/mo/demo-cli"] = (
            b'{"name":"demo-cli","vers":"1.2.2"}'
        )

        def output():
            def fetch(url, timeout):
                return io.BytesIO(registry[url])

            with (
                patch("urllib.request.urlopen", fetch),
                patch(
                    "sys.argv", ["check_crate_release.py", "demo-cli", VERSION, COMMIT]
                ),
                patch("sys.stdin", io.StringIO(json.dumps(metadata))),
                patch("sys.stdout", new_callable=io.StringIO) as stdout,
            ):
                runpy.run_module("check_crate_release", run_name="__main__")
            return stdout.getvalue()

        self.assertEqual(output(), "pending=demo-cli\n")
        registry.update(release("demo-cli"))
        self.assertEqual(output(), "pending=\n")

    def test_conflict_stops_the_entire_plan(self):
        for mismatch in [
            {"commit": "b" * 40},
            {"dirty": True},
            {"path": "crates/other"},
            {"yanked": True},
        ]:
            with self.subTest(mismatch=mismatch), self.assertRaises(ValueError):
                registry = release("demo-core", **mismatch)
                registry["https://index.crates.io/de/mo/demo-cli"] = (
                    b'{"name":"demo-cli","vers":"1.2.2"}'
                )
                pending(
                    workspace("demo-cli", "demo-core"),
                    "demo-cli",
                    VERSION,
                    COMMIT,
                    registry.__getitem__,
                )

    def test_wrong_bytes_are_not_accepted(self):
        registry = release("demo-cli")
        registry[
            f"https://static.crates.io/crates/demo-cli/demo-cli-{VERSION}.crate"
        ] += b"!"
        with self.assertRaisesRegex(ValueError, "checksum"):
            pending(
                workspace("demo-cli"), "demo-cli", VERSION, COMMIT, registry.__getitem__
            )

    def test_only_an_index_404_means_missing(self):
        metadata = workspace("demo-cli")
        registry = {}

        def fetch(url):
            if url in registry:
                return registry[url]
            error = HTTPError(url, status, "unavailable", {}, io.BytesIO())
            self.addCleanup(error.close)
            raise error

        status = 404
        self.assertEqual(
            pending(metadata, "demo-cli", VERSION, COMMIT, fetch), ["demo-cli"]
        )
        status = 503
        with self.assertRaises(HTTPError):
            pending(metadata, "demo-cli", VERSION, COMMIT, fetch)

        status = 404
        index = "https://index.crates.io/de/mo/demo-cli"
        registry[index] = release("demo-cli")[index]
        with self.assertRaises(HTTPError):
            pending(metadata, "demo-cli", VERSION, COMMIT, fetch)
