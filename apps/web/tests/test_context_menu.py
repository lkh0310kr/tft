#!/usr/bin/env python3
"""Verify Web suppresses the native browser menu on right-click.

TFT draws its own context menus on the GPUI canvas. Without preventing the
DOM `contextmenu` default, right-clicking a tree row shows both TFT's menu
and Chrome's native menu.

    python3 apps/web/tests/test_context_menu.py   # after building dist
"""
import subprocess
import time
import urllib.request
from pathlib import Path

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[3]
DIST = ROOT / "apps/web/dist"
PORT = 8117
URL = f"http://127.0.0.1:{PORT}/"


def main() -> None:
    server = subprocess.Popen(
        ["python3", "-m", "http.server", str(PORT), "--directory", str(DIST)],
        cwd=DIST.parent,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.STDOUT,
    )
    try:
        deadline = time.time() + 30
        while time.time() < deadline:
            try:
                urllib.request.urlopen(URL, timeout=1).close()
                break
            except Exception:
                time.sleep(0.2)
        with sync_playwright() as p:
            browser = p.chromium.launch(
                channel="chrome", headless=True, args=["--enable-unsafe-webgpu"]
            )
            page = browser.new_page(viewport={"width": 1280, "height": 900})
            page.goto(URL, wait_until="domcontentloaded")
            page.locator("canvas").wait_for(timeout=30_000)
            # Bubble-phase listener runs after the page's capture-phase
            # preventDefault, so it records the final defaultPrevented value.
            page.evaluate(
                "window.__ctx=[];"
                "document.addEventListener('contextmenu',"
                "e=>window.__ctx.push(e.defaultPrevented))"
            )
            page.mouse.click(100, 60, button="right")
            page.wait_for_timeout(300)
            prevented = page.evaluate("window.__ctx")
            assert prevented, "right-click did not emit a contextmenu event"
            assert all(prevented), f"native menu was not prevented: {prevented}"
            page.screenshot(path="/tmp/tft-web-context-menu.png")
            browser.close()
        print("PASS native browser context menu is suppressed")
    finally:
        server.terminate()
        server.wait(timeout=10)


if __name__ == "__main__":
    main()
