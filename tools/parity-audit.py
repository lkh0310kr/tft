#!/usr/bin/env python3
"""Web/Desktop shared-surface parity audit.

The hosts intentionally differ where the platform differs (Desktop windows,
OS apps, Drive, graph/canvas, terminal/browser). This audit fails on every
other divergence: a shared command missing from the Web host, or shared menu
support drifting between hosts.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def text(path: str) -> str:
    return (ROOT / path).read_text()


def quoted_block(source: str, name: str) -> set[str]:
    match = re.search(rf"pub const {name}[^=]*=\s*&\[(.*?)\];", source, re.S)
    if not match:
        raise SystemExit(f"could not find {name}")
    return set(re.findall(r'"([^"]+)"', match.group(1)))


def desktop_only(id: str) -> bool:
    return (
        id.startswith(("graph:", "radial-tree:", "canvas:", "terminal:", "browser:", "window:"))
        or id
        in {
            "workspace:new-window",
            "workspace:close-window",
            "workspace:move-to-new-window",
            "workspace:open-in-new-window",
            "editor:open-link-in-new-window",
            "editor:attach-file",
            "app:open-file",
        }
    )


def main() -> int:
    desktop = set(
        re.findall(
            r'"([^"]+)"',
            re.search(
                r"pub const RUNNABLE[^=]*=\s*&\[(.*?)\];",
                text("apps/desktop/src/workspace/commands.rs"),
                re.S,
            ).group(1),
        )
    )
    web = quoted_block(text("crates/commands/src/lib.rs"), "WEB_COMMANDS")

    missing = sorted(
        id for id in desktop - web if not desktop_only(id)
    )
    if missing:
        print("shared commands missing from Web:", ", ".join(missing))
        return 1

    # Both hosts consume the same support constants; the constants themselves
    # are the audited platform boundary.
    tab_menu = text("crates/app/src/tab_menu.rs")
    if "pub const DESKTOP" not in tab_menu or "pub const WEB" not in tab_menu:
        print("tab menu support constants are not shared")
        return 1
    if "TabMenuSupport::DESKTOP" not in text("apps/desktop/src/file_menu.rs"):
        print("Desktop does not use shared tab menu support")
        return 1
    if "TabMenuSupport::WEB" not in text("apps/web/src/render.rs"):
        print("Web does not use shared tab menu support")
        return 1

    if "FileActionSupport::WEB" not in text("apps/web/src/render.rs"):
        print("Web does not use shared file-tree support")
        return 1
    if "FileActionSupport::ALL" not in text("crates/app/src/file_tree_menu.rs"):
        print("Desktop file-tree default is not the shared support")
        return 1

    excluded = sorted(id for id in desktop - web if desktop_only(id))
    print(f"shared command parity: {len(desktop - set(excluded))} commands")
    print("platform-exclusive Desktop commands:", ", ".join(excluded))
    print("shared surface parity: OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
