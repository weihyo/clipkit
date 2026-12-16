#!/usr/bin/env python3
"""Plan a single-package or lockstep crates.io release from Cargo metadata."""

import hashlib
import io
import json
import sys
import tarfile
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import urlopen


def fetch(url):
    with urlopen(url, timeout=30) as response:
        return response.read()


def published(name, version, commit, path, download):
    # Cargo's sparse index shards names by their first four lowercase characters.
    key = name.lower()
    if len(key) < 4:
        shard = str(len(key)) if len(key) < 3 else f"3/{key[0]}"
    else:
        shard = f"{key[:2]}/{key[2:4]}"
    try:
        index = download(f"https://index.crates.io/{shard}/{key}")
    except HTTPError as error:
        if error.code == 404:
            error.close()
            return False
        raise

    records = [json.loads(line) for line in index.splitlines()]
    if not records or any(record["name"] != name for record in records):
        raise ValueError(f"{name}: unexpected or empty registry index")
    matches = [record for record in records if record["vers"] == version]
    if not matches:
        return False
    package = f"{name}-{version}"
    if len(matches) != 1 or matches[0]["yanked"] is not False:
        raise ValueError(f"{package}: ambiguous or yanked version")

    archive = download(f"https://static.crates.io/crates/{name}/{package}.crate")
    if hashlib.sha256(archive).hexdigest() != matches[0]["cksum"]:
        raise ValueError(f"{package}: checksum does not match the index")
    with tarfile.open(fileobj=io.BytesIO(archive), mode="r:gz") as crate:
        member = crate.getmember(f"{package}/.cargo_vcs_info.json")
        if not member.isfile():
            raise ValueError(f"{package}: invalid VCS metadata")
        info = json.load(crate.extractfile(member))
    git = info["git"]
    if git["sha1"] != commit or git.get("dirty", False) is not False:
        raise ValueError(f"{package}: not published from clean commit {commit}")
    if info["path_in_vcs"] != path:
        raise ValueError(f"{package}: expected repository path {path}")
    return True


def pending(metadata, primary, version, commit, download=fetch):
    root = Path(metadata["workspace_root"])
    # A default publish policy is not consent to release unrelated workspace members.
    members = set(metadata["workspace_members"])
    packages = [
        p
        for p in metadata["packages"]
        if p["id"] in members
        and (
            p["publish"] == ["crates-io"]
            or (p["name"] == primary and p["publish"] is None)
        )
    ]
    if primary not in {p["name"] for p in packages}:
        raise ValueError(f"{primary}: missing or not enabled for crates.io")
    for package in packages:
        if package["version"] != version:
            raise ValueError(f"{package['name']}: expected release version {version}")
    missing = []
    for package in packages:
        name = package["name"]
        directory = Path(package["manifest_path"]).parent.relative_to(root)
        path = "" if directory == Path(".") else directory.as_posix()
        if published(name, version, commit, path, download):
            print(f"{name} {version} already published from {commit}", file=sys.stderr)
        else:
            missing.append(name)
    return missing


if __name__ == "__main__":
    primary, version, commit = sys.argv[1:]
    names = pending(json.load(sys.stdin), primary, version, commit)
    print("pending=" + " ".join(names))
