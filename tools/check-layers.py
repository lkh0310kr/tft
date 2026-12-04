#!/usr/bin/env python3
"""Enforce the workspace layer boundaries in layers.json."""

import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CONFIG = ROOT / "layers.json"


def main() -> int:
    config = json.loads(CONFIG.read_text())
    layers = config["layers"]
    allowed = config["allowed"]

    package_layer = {}
    for layer, packages in layers.items():
        for package in packages:
            package_layer[package] = layer

    metadata = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--no-deps", "--format-version", "1"],
            cwd=ROOT,
        )
    )

    violations = []
    for package in metadata["packages"]:
        name = package["name"]
        layer = package_layer.get(name)
        if layer is None:
            violations.append(f"{name}: not assigned to a layer in layers.json")
            continue
        for dependency in package["dependencies"]:
            if dependency.get("kind") == "dev":
                continue
            dep = dependency["name"]
            dep_layer = package_layer.get(dep)
            if dep_layer is None:
                continue  # external crate
            if dep_layer not in allowed[layer]:
                violations.append(
                    f"{name} ({layer}) depends on {dep} ({dep_layer})"
                )

    if violations:
        print("layer violations:", file=sys.stderr)
        for violation in violations:
            print(f"  {violation}", file=sys.stderr)
        return 1

    print(f"layers ok: {len(metadata['packages'])} workspace crates")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
