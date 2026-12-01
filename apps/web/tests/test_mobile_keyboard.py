#!/usr/bin/env python3
"""Checks the touch keyboard gating applied by the GPUI Web mobile patch.

The OS keyboard itself cannot be observed from a desktop browser. This test
instead asserts the DOM contract the patch relies on: the hidden input is
disarmed at boot, an editable touch tap arms it and cancels `touchend`, and a
non-editable tap disarms it again.
"""

import json
import os
import subprocess
import time
import urllib.request
from pathlib import Path

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[3]
POC = ROOT / "apps/web"
URL = os.environ.get("TFT_POC_URL", "http://127.0.0.1:8090/")


def wait_for_server(proc):
    deadline = time.time() + 240
    while time.time() < deadline:
        if proc and proc.poll() is not None:
            raise RuntimeError("test server exited during startup")
        try:
            urllib.request.urlopen(URL, timeout=1).close()
            return
        except Exception:
            time.sleep(0.5)
    raise TimeoutError(f"web app did not start at {URL}")


def input_state(page):
    return page.evaluate(
        """() => {
          const input = document.querySelector('body > input');
          return input && {
            inputmode: input.getAttribute('inputmode'),
            readOnly: input.readOnly,
            focused: document.activeElement === input,
            spellcheck: input.getAttribute('spellcheck'),
          };
        }"""
    )


def main():
    server = None
    if not os.environ.get("TFT_POC_URL"):
        subprocess.run([str(POC / "build-web.sh"), "--features", "browser-test"], cwd=POC, check=True)
        port = URL.rsplit(":", 1)[-1].rstrip("/")
        server = subprocess.Popen(
            ["python3", "-m", "http.server", port, "--directory", str(POC / "dist")],
            cwd=POC,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.STDOUT,
        )
    errors = []
    try:
        wait_for_server(server)
        with sync_playwright() as p:
            browser = p.chromium.launch(channel="chrome", headless=True, args=["--enable-unsafe-webgpu"])
            context = browser.new_context(
                viewport={"width": 1280, "height": 900},
                has_touch=True,
                is_mobile=True,
                color_scheme="light",
            )
            page = context.new_page()
            page.on("pageerror", lambda error: errors.append(str(error)))
            page.goto(URL, wait_until="domcontentloaded")
            page.locator("canvas").wait_for()
            page.wait_for_function("window.__tftEditorBooted", timeout=30000)
            page.wait_for_timeout(400)

            cdp = context.new_cdp_session(page)
            page.evaluate(
                """() => {
                  window.__tftTouchEnd = { count: 0, prevented: null };
                  document.addEventListener('touchend', (event) => {
                    window.__tftTouchEnd.count += 1;
                    window.__tftTouchEnd.prevented = event.defaultPrevented;
                  });
                }"""
            )

            def tap(x, y, hold_ms=140):
                cdp.send(
                    "Input.dispatchTouchEvent",
                    {
                        "type": "touchStart",
                        "touchPoints": [{"x": x, "y": y, "id": 1, "radiusX": 5, "radiusY": 5, "force": 1}],
                    },
                )
                page.wait_for_timeout(hold_ms)
                cdp.send(
                    "Input.dispatchTouchEvent",
                    {
                        "type": "touchEnd",
                        "touchPoints": [],
                        "changedTouchPoints": [{"x": x, "y": y, "id": 1}],
                    },
                )
                page.wait_for_timeout(250)

            initial = input_state(page)
            assert initial is not None, "GPUI hidden input is missing"
            assert initial["inputmode"] == "none", f"keyboard should start disarmed: {initial}"
            assert initial["readOnly"] is False, f"hidden input must stay editable: {initial}"
            assert initial["focused"] is True, f"hidden input must own key events: {initial}"
            assert initial["spellcheck"] == "false", f"spellcheck must be off: {initial}"
            print("PASS hidden input starts disarmed and focused")

            tap(700, 400)
            armed = input_state(page)
            touch_end = page.evaluate("window.__tftTouchEnd")
            assert armed["inputmode"] == "text", f"editable tap must arm the keyboard: {armed}"
            assert armed["readOnly"] is False, f"editable tap must allow input: {armed}"
            assert touch_end["count"] == 1 and touch_end["prevented"] is True, (
                f"editable tap must cancel touchend: {touch_end}"
            )
            print("PASS editable tap arms the keyboard and cancels touchend")

            tap(150, 80)
            disarmed = input_state(page)
            assert disarmed["inputmode"] == "none", f"non-editable tap must disarm the keyboard: {disarmed}"
            assert disarmed["readOnly"] is True, f"non-editable tap must stop edits: {disarmed}"
            assert disarmed["focused"] is True, f"hidden input must keep key events: {disarmed}"
            print("PASS non-editable tap disarms the keyboard without losing focus")

            tap(700, 500)
            rearmed = input_state(page)
            assert rearmed["inputmode"] == "text", f"returning to the editor must rearm: {rearmed}"
            assert rearmed["readOnly"] is False, f"returning to the editor must allow input: {rearmed}"
            print("PASS returning to the editor re-arms the keyboard")

            if errors:
                raise AssertionError(f"page errors: {json.dumps(errors)}")
            print("PASS no page errors")
            browser.close()
    finally:
        if server is not None:
            server.terminate()


if __name__ == "__main__":
    main()
