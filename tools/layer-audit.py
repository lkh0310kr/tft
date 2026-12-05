#!/usr/bin/env python3
"""Crate layering guard for the application-core migration.

Hosts may depend downward; shared crates may never depend on hosts, and the
UI-independent workspace model may not pull in GPUI/UI crates.
"""

from __future__ import annotations

import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def dependencies(manifest: Path) -> dict[str, str]:
    data = tomllib.loads(manifest.read_text())
    deps: dict[str, str] = {}
    for table in ("dependencies", "dev-dependencies", "build-dependencies"):
        for key, value in data.get(table, {}).items():
            if isinstance(value, dict):
                deps[key] = value.get("path", "")
            else:
                deps[key] = ""
    return deps


def check(manifest: Path, forbidden: set[str], forbidden_paths: tuple[str, ...]) -> list[str]:
    deps = dependencies(manifest)
    bad = []
    for key, path in deps.items():
        if key in forbidden:
            bad.append(f"{manifest}: forbidden dependency {key}")
        if path and any(part in path for part in forbidden_paths):
            bad.append(f"{manifest}: forbidden path dependency {key} -> {path}")
    return bad


def main() -> int:
    errors: list[str] = []
    errors += check(
        ROOT / "crates/workspace-model/Cargo.toml",
        {"gpui", "shared-ui", "document-ui", "app"},
        ("/apps/", "/plugins/"),
    )
    errors += check(
        ROOT / "crates/shared-ui/Cargo.toml",
        {"app", "document-ui"},
        ("/apps/", "/plugins/"),
    )
    errors += check(
        ROOT / "crates/document-ui/Cargo.toml",
        {"app"},
        ("/apps/", "/plugins/"),
    )
    errors += check(
        ROOT / "crates/app/Cargo.toml",
        {"desktop", "web"},
        ("/apps/",),
    )
    errors += check(
        ROOT / "apps/web/Cargo.toml",
        {"desktop"},
        ("/apps/desktop/",),
    )
    errors += check(
        ROOT / "apps/desktop/Cargo.toml",
        {"web"},
        ("/apps/web/",),
    )
    if errors:
        print("\n".join(errors))
        return 1
    print("layer dependency rules: OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
