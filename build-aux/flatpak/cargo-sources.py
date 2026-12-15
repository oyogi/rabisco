#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# ///
"""writes the crates in Cargo.lock as flatpak-builder sources, for an offline build.

usage: build-aux/flatpak/cargo-sources.py Cargo.lock > build-aux/flatpak/cargo-sources.json
"""

from __future__ import annotations

import json
import sys
import tomllib
from pathlib import Path


def main() -> None:
    with Path(sys.argv[1]).open("rb") as f:
        lock = tomllib.load(f)
    sources = []
    for package in lock["package"]:
        if not package.get("source", "").startswith("registry+"):
            continue
        name, version, checksum = (
            package["name"],
            package["version"],
            package["checksum"],
        )
        dest = f"cargo/vendor/{name}-{version}"
        sources.append(
            {
                "type": "archive",
                "archive-type": "tar-gzip",
                "url": f"https://static.crates.io/crates/{name}/{name}-{version}.crate",
                "sha256": checksum,
                "dest": dest,
            }
        )
        sources.append(
            {
                "type": "inline",
                "contents": json.dumps({"package": checksum, "files": {}}),
                "dest": dest,
                "dest-filename": ".cargo-checksum.json",
            }
        )
    sources.append(
        {
            "type": "inline",
            "contents": '[source.vendored-sources]\ndirectory = "cargo/vendor"\n\n'
            '[source.crates-io]\nreplace-with = "vendored-sources"\n',
            "dest": "cargo",
            "dest-filename": "config.toml",
        }
    )
    json.dump(sources, sys.stdout, indent=2)
    print()


if __name__ == "__main__":
    main()
