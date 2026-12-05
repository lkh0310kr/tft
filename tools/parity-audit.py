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

    desktop_src = "\n".join(
        p.read_text()
        for root in ("apps/desktop/src", "plugins/search/src")
        for p in (ROOT / root).rglob("*.rs")
    )
    web_src = "\n".join(p.read_text() for p in (ROOT / "apps/web/src").rglob("*.rs"))
    shared_uses = [
        ("core_command", "tft_app::workspace::core_command"),
        ("tab_command", "tft_app::workspace::tab_command"),
        ("workspace intent dispatch", "workspace_session::apply"),
        ("workspace effect executor", "apply_workspace_effects"),
        ("tab close intent", "WorkspaceIntent::CloseTab"),
        ("tab close many intent", "WorkspaceIntent::CloseTabs"),
        ("tab undo intent", "WorkspaceIntent::UndoClose"),
        ("editor_settings", "tft_app::editor_settings::apply"),
        ("editor focus guard", "editor_settings::editor_has_keys"),
        ("rename validation", "file_actions::renamed_path"),
        ("empty tab actions", "EMPTY_TAB_CORE_ACTIONS"),
        ("preview stack", "PreviewStack"),
        ("preview depth limit", "DEPTH_LIMIT"),
        ("preview placement", "page_preview::popover_left"),
        ("settings surface", "tft_app::settings_ui"),
        ("settings interaction", "settings_ui::SettingsEvent"),
        ("quick switcher state", "quick_switcher::QuickSwitcher"),
        ("quick switcher effects", "impl_quick_switcher_effects"),
        ("quick switcher event dispatch", "quick_switcher::handle_event"),
        ("quick switcher open", "quick_switcher::open"),
        ("quick switcher overlay", "quick_switcher::overlay"),
        ("settings row conversion", "settings_ui::rows_from_settings"),
        ("quick switcher collection", "file_switcher::candidates"),
        ("title editing", "inline_field::TitleEditing"),
        ("search result model", "FileResult"),
        ("search result execution", "file_result"),
        ("search settings", "SearchSettings"),
        ("search tags", "search_tags"),
        ("search highlights", "search_highlights"),
        ("search rows", "SearchRow"),
        ("search row rendering", "search_file_row"),
    ]
    missing_shared = [
        name
        for name, needle in shared_uses
        if needle not in desktop_src or needle not in web_src
    ]
    if missing_shared:
        print("core shared implementation not used by both hosts:", ", ".join(missing_shared))
        return 1
    if "page_preview::note_preview" not in desktop_src:
        print("Desktop preview eligibility is not the shared rule")
        return 1
    if "page_preview::is_previewable" not in web_src:
        print("Web preview eligibility is not the shared rule")
        return 1
    if "tft_app::tree_keys" not in desktop_src or "tree_keys::intent" not in web_src:
        print("tree key intents are not the shared rule")
        return 1
    if "copy_of_active_tab" not in desktop_src or "split_with_active_tab" not in web_src:
        print("split tab copy is not the shared rule")
        return 1
    if "transfer_tab_between_strips" not in desktop_src or ".transfer_tab(" not in web_src:
        print("tab transfer is not the shared rule")
        return 1
    if "sort_file_results" not in desktop_src or "compare_file_results" not in web_src:
        print("search result sorting is not the shared rule")
        return 1

    def code_lines(root: Path) -> list[str]:
        lines = []
        for file in root.rglob("*.rs"):
            lines.extend(
                line.strip()
                for line in file.read_text().splitlines()
                if line.strip() and not line.strip().startswith("//")
            )
        return lines

    def duplicated_blocks(window: int = 10) -> list[str]:
        desk_lines = code_lines(ROOT / "apps/desktop/src")
        web_lines = code_lines(ROOT / "apps/web/src")
        seen = {}
        for index in range(len(desk_lines) - window + 1):
            seen.setdefault(tuple(desk_lines[index : index + window]), index + 1)
        hits = []
        for index in range(len(web_lines) - window + 1):
            key = tuple(web_lines[index : index + window])
            if key in seen:
                hits.append(" / ".join(key[:2]))
        return sorted(set(hits))

    duplicates = duplicated_blocks()
    if duplicates:
        print("duplicated Web/Desktop code blocks:", "; ".join(duplicates))
        return 1

    excluded = sorted(id for id in desktop - web if desktop_only(id))
    print(f"shared command parity: {len(desktop - set(excluded))} commands")
    print(f"out-of-scope platform/plugin commands: {len(excluded)}")
    print("duplicated code blocks (10+ lines): 0")
    print("core Web/Desktop differences: none")
    return 0


if __name__ == "__main__":
    sys.exit(main())
