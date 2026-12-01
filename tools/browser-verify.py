#!/usr/bin/env python3
"""Drive the Desktop browser pane through the Browser verification cases.

The app is launched with the control socket and, optionally, a local DevTools
port (TFT_CEF_DEBUG_PORT) so this script can read page state that the pane does
not expose. Results are printed as JSON and can be rendered into a table.

    python3 tools/browser-verify.py --app /Applications/TFT.app \
        --site http://127.0.0.1:18080 --control /tmp/tft-verify.sock

    The app is launched in the background (open -g); it does not take focus.
    Pass --activate only when you want to watch or screenshot the run.
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import traceback
import urllib.request

try:
    import websocket
except ImportError:  # pragma: no cover - the harness is a dev tool
    print("browser-verify needs websocket-client (pip install websocket-client)", file=sys.stderr)
    raise


class App:
    def __init__(self, args: argparse.Namespace) -> None:
        self.args = args
        self.control = args.control
        self.app = os.path.abspath(args.app)
        self.site = args.site.rstrip("/")
        self.port = args.debug_port
        self.process: subprocess.Popen | None = None
        self.vault = args.vault
        self._started = False
        self._ws = None
        self._next_id = 0
        self.target_url = None

    # ---------------------------------------------------------------- process
    def start(self) -> None:
        os.makedirs(self.vault, exist_ok=True)
        with open(os.path.join(self.vault, "Home.md"), "w") as f:
            f.write("# Home\n")
        if os.path.exists(self.control):
            os.unlink(self.control)
        # LaunchServices is what gives the app a real window (and therefore
        # paint prepaint, which records the web bounds the harness clicks in).
        subprocess.run(["launchctl", "setenv", "TFT_CEF_DEBUG_PORT", str(self.port)], check=False)
        subprocess.run(
            ["launchctl", "setenv", "TFT_BROWSER_START", f"{self.site}/"],
            check=False,
        )
        self.upload_path = self.args.upload_path
        with open(self.upload_path, "w") as f:
            f.write("upload sample")
        subprocess.run(
            ["launchctl", "setenv", "TFT_CEF_UPLOAD_PATH", self.upload_path],
            check=False,
        )
        self.external_log = self.args.external_log
        with open(self.external_log, "w"):
            pass
        subprocess.run(
            ["launchctl", "setenv", "TFT_CEF_EXTERNAL_LOG", self.external_log],
            check=False,
        )
        subprocess.run(["launchctl", "setenv", "TFT_CEF_DOWNLOAD_AUTO", "1"], check=False)
        # Keep autocomplete history out of the developer's real profile.
        self.history_path = os.path.join(self.vault, "browser-history.json")
        subprocess.run(
            ["launchctl", "setenv", "TFT_BROWSER_HISTORY", self.history_path], check=False)
        open_flags = ["open", "-n"]
        if not getattr(self.args, "activate", False):
            open_flags.insert(1, "-g")
        subprocess.run(
            open_flags
            + [
                self.app,
                "--args",
                self.vault,
                "--new-window",
                "--control",
                self.control,
            ],
            check=True,
        )
        deadline = time.time() + 20
        while time.time() < deadline:
            if os.path.exists(self.control):
                try:
                    self.rpc("ping")
                    self._started = True
                    if getattr(self.args, "activate", False):
                        try:
                            self.rpc("window", activate=True)
                        except Exception:
                            pass
                    break
                except OSError:
                    pass
            time.sleep(0.2)
        else:
            raise RuntimeError("TFT did not open its control socket")
        # The vault restore can finish a beat after the socket appears.
        deadline = time.time() + 15
        while time.time() < deadline:
            try:
                state = self.rpc("state")
                groups = state.get("groups", {})
                items = groups.get("items") or []
                if state["vault"].get("loaded") and state["tabs"]["items"] and items:
                    return
            except Exception:
                pass
            time.sleep(0.2)

    def _hosts(self) -> str:
        prefix = os.path.realpath(self.app)
        out = subprocess.run(
            ["pgrep", "-f", f"{prefix}/Contents/MacOS/tft-cef-host"],
            capture_output=True, text=True)
        return out.stdout.strip()

    def quit(self) -> None:
        if self._started:
            try:
                self.rpc("quit")
            except Exception:
                pass
        # The next launch must own the CEF profile; wait for this host to die.
        deadline = time.time() + 10
        while time.time() < deadline:
            if not os.path.exists(self.control) and not self._hosts():
                break
            time.sleep(0.1)
        self._started = False
        if self._ws is not None:
            try:
                self._ws.close()
            except Exception:
                pass
            self._ws = None
        time.sleep(0.8)

    def restart(self) -> None:
        self.quit()
        self.start()
        self.open_browser()
        self.cdp_connect()

    def stop(self) -> None:
        self.quit()
        if self.args.kill_on_exit:
            subprocess.run(["pkill", "-f", f"{self.app}/Contents/MacOS/tft"], check=False)
        for key in ("TFT_CEF_DEBUG_PORT", "TFT_BROWSER_START", "TFT_CEF_UPLOAD_PATH", "TFT_CEF_EXTERNAL_LOG", "TFT_CEF_DOWNLOAD_AUTO", "TFT_BROWSER_HISTORY"):
            subprocess.run(["launchctl", "unsetenv", key], check=False)

    # ---------------------------------------------------------------- control
    def rpc(self, method: str, **params):
        request = json.dumps({"id": 1, "method": method, "params": params}) + "\n"
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
            s.settimeout(30)
            s.connect(self.control)
            s.sendall(request.encode())
            buf = b""
            while b"\n" not in buf:
                chunk = s.recv(1 << 20)
                if not chunk:
                    break
                buf += chunk
        reply = json.loads(buf.decode().splitlines()[0])
        if "error" in reply:
            raise RuntimeError(f"{method}: {reply['error']}")
        return reply.get("result")

    def browser(self) -> dict:
        state = self.rpc("state")
        return state.get("browser") or {}

    def bounds(self) -> tuple[float, float, float, float]:
        b = self.browser().get("bounds")
        if not b:
            raise RuntimeError("browser pane has no painted bounds")
        return b["x"], b["y"], b["width"], b["height"]

    def keys(self, *names: str):
        return self.rpc("keys", keys=list(names))

    def click(self, x: float, y: float, *, button: str = "left", count: int = 1, mods=None):
        params = {"x": round(x), "y": round(y), "button": button, "count": count}
        if mods:
            params["mods"] = mods
        return self.rpc("click", **params)

    def hover(self, x: float, y: float):
        return self.rpc("mouse", action="move", x=round(x), y=round(y))

    def command(self, id: str):
        return self.rpc("command", id=id)

    def open_browser(self) -> None:
        deadline = time.time() + 10
        while True:
            state = self.rpc("state")
            groups = state.get("groups", {})
            items = groups.get("items") or []
            if items:
                break
            if time.time() >= deadline:
                raise RuntimeError(f"workspace groups did not restore: {state.get('groups')}")
            time.sleep(0.2)
        gid = state["groups"].get("active")
        group = next((g for g in items if g.get("id") == gid), items[0])
        tabs = group["tabs"]
        active = tabs[group["active_tab"]] if 0 <= group["active_tab"] < len(tabs) else {}
        if not any(t["mode"] == "browser" for t in tabs):
            self.keys("cmd-shift-b")
        elif active.get("mode") != "browser":
            for _ in range(len(tabs)):
                self.command("workspace:next-tab")
                state = self.rpc("state")
                group = state["groups"]["items"][state["groups"]["active"]]
                tabs = group["tabs"]
                if tabs[group["active_tab"]]["mode"] == "browser":
                    break
        deadline = time.time() + 20
        while time.time() < deadline:
            if self.browser().get("bounds"):
                break
            time.sleep(0.2)
        if not self.browser().get("bounds"):
            raise RuntimeError("browser pane did not paint")
        time.sleep(0.5)

    # ------------------------------------------------------------------- CDP
    def cdp_connect(self) -> None:
        deadline = time.time() + 15
        target = None
        while time.time() < deadline:
            try:
                data = json.loads(
                    urllib.request.urlopen(
                        f"http://127.0.0.1:{self.port}/json/list", timeout=1
                    ).read()
                )
                pages = [t for t in data if t.get("type") == "page"]
                if pages:
                    target = pages[0]["webSocketDebuggerUrl"]
                    break
            except Exception:
                pass
            time.sleep(0.25)
        if not target:
            raise RuntimeError("CEF DevTools target did not appear")
        self.target_id = pages[0]["id"]
        self.target_url = pages[0].get("url")
        self._ws = websocket.create_connection(target, timeout=10)

    def ensure_cdp(self) -> None:
        active = self.browser().get("url") or ""
        if self._ws is not None and (not active or self.target_url == active):
            return
        deadline = time.time() + 5
        while time.time() < deadline:
            try:
                data = json.loads(
                    urllib.request.urlopen(
                        f"http://127.0.0.1:{self.port}/json/list", timeout=1
                    ).read()
                )
                pages = [t for t in data if t.get("type") == "page"]
                chosen = next((p for p in pages if p.get("url") == active), None)
                if chosen is None and len(pages) == 1:
                    chosen = pages[0]
                if chosen:
                    if self._ws is not None:
                        try:
                            self._ws.close()
                        except Exception:
                            pass
                    self.target_id = chosen["id"]
                    self.target_url = chosen.get("url")
                    self._ws = websocket.create_connection(
                        chosen["webSocketDebuggerUrl"], timeout=10)
                    return
            except Exception:
                pass
            time.sleep(0.2)

    def popup_target(self, contains: str, timeout: float = 5):
        deadline = time.time() + timeout
        while time.time() < deadline:
            try:
                data = json.loads(
                    urllib.request.urlopen(
                        f"http://127.0.0.1:{self.port}/json/list", timeout=1
                    ).read()
                )
                for target in data:
                    if (target.get("type") == "page"
                            and target.get("id") != getattr(self, "target_id", None)
                            and contains in target.get("url", "")):
                        return target
            except Exception:
                pass
            time.sleep(0.2)
        return None

    def clear_report(self, *names: str) -> None:
        for name in names:
            try:
                request = urllib.request.Request(
                    f"{self.site}/report?name={name}", data=b"", method="POST")
                urllib.request.urlopen(request, timeout=2).read()
            except Exception:
                pass

    def wait_popup_closed(self, timeout: float = 3.0) -> None:
        deadline = time.time() + timeout
        while time.time() < deadline:
            if not self.browser().get("overlays", {}).get("popup", {}).get("visible"):
                return
            time.sleep(0.1)

    def close_targets(self, contains: str) -> None:
        try:
            data = json.loads(
                urllib.request.urlopen(
                    f"http://127.0.0.1:{self.port}/json/list", timeout=1
                ).read()
            )
        except Exception:
            return
        for target in data:
            if target.get("type") != "page" or contains not in target.get("url", ""):
                continue
            try:
                ws = websocket.create_connection(target["webSocketDebuggerUrl"], timeout=3)
                ws.send(json.dumps({
                    "id": 1,
                    "method": "Runtime.evaluate",
                    "params": {"expression": "window.close()"},
                }))
                ws.send(json.dumps({"id": 2, "method": "Page.close"}))
                ws.close()
            except Exception:
                pass

    def click_in_target(self, target, selector: str) -> bool:
        ws = websocket.create_connection(target["webSocketDebuggerUrl"], timeout=5)
        try:
            ws.send(json.dumps({
                "id": 1,
                "method": "Runtime.evaluate",
                "params": {
                    "expression": "document.querySelector(%s)?.click(); true" % json.dumps(selector),
                    "returnByValue": True,
                },
            }))
            while True:
                message = json.loads(ws.recv())
                if message.get("id") == 1:
                    return True
        finally:
            ws.close()

    def cdp(self, method: str, params: dict | None = None):
        self.ensure_cdp()
        assert self._ws is not None
        self._next_id += 1
        ident = self._next_id
        self._ws.send(json.dumps({"id": ident, "method": method, "params": params or {}}))
        while True:
            message = json.loads(self._ws.recv())
            if message.get("id") == ident:
                if "error" in message:
                    raise RuntimeError(f"{method}: {message['error']}")
                return message.get("result")

    def js(self, expression: str, *, await_promise: bool = True, gesture: bool = False):
        self.ensure_cdp()
        result = self.cdp(
            "Runtime.evaluate",
            {
                "expression": expression,
                "returnByValue": True,
                "awaitPromise": await_promise,
                "userGesture": gesture,
            },
        )
        value = result.get("result", {})
        if result.get("exceptionDetails"):
            raise RuntimeError(json.dumps(result["exceptionDetails"])[:400])
        return value.get("value")

    def navigate(self, path_or_url: str, timeout: float = 10) -> None:
        url = path_or_url if path_or_url.startswith("http") else f"{self.site}{path_or_url}"
        self.cdp("Page.navigate", {"url": url})
        deadline = time.time() + timeout
        while time.time() < deadline:
            try:
                if self.js("document.readyState") == "complete":
                    time.sleep(0.15)
                    return
            except Exception:
                pass
            time.sleep(0.1)
        raise RuntimeError(f"navigation to {url} did not finish")

    def navigate_ui(self, path_or_url: str, settle: float = 1.3) -> None:
        if "://" in path_or_url or path_or_url.startswith(("mailto:", "tel:", "sms:", "facetime:", "maps:")):
            url = path_or_url
        else:
            url = f"{self.site}{path_or_url}"
        self.command("browser:focus-address")
        self.rpc("type", text=url)
        self.keys("enter")
        time.sleep(settle)

    def rect(self, selector: str) -> dict:
        return self.js(
            "(()=>{const e=document.querySelector(%s);if(!e)return null;"
            "const r=e.getBoundingClientRect();"
            "return {x:r.x,y:r.y,w:r.width,h:r.height};})()" % json.dumps(selector)
        )

    def click_css(self, selector: str, *, count: int = 1, mods=None, button: str = "left"):
        b = self.rect(selector)
        if not b:
            raise RuntimeError(f"no element {selector}")
        bx, by, _, _ = self.bounds()
        self.click(bx + b["x"] + b["w"] / 2, by + b["y"] + b["h"] / 2, button=button, count=count, mods=mods)

    def type_text(self, text: str) -> None:
        names = {" ": "space", "\n": "enter", "\t": "tab", "-": "minus", "=": "equals", ".": "period"}
        for ch in text:
            if ch.isalpha() and ch.islower():
                self.keys(ch)
            elif ch.isdigit():
                self.keys(ch)
            elif ch in names:
                self.keys(names[ch])
            else:
                raise RuntimeError(f"type_text: unsupported character {ch!r}")

    def report(self, name: str, timeout: float = 4, raw: bool = False):
        deadline = time.time() + timeout
        last = None
        while time.time() < deadline:
            try:
                data = json.loads(urllib.request.urlopen(f"{self.site}/reports", timeout=2).read())
                body = data.get(name)
                if body:
                    if raw:
                        return body
                    try:
                        return json.loads(body)
                    except Exception:
                        return body
                last = data
            except Exception:
                pass
            time.sleep(0.1)
        return None


RESULTS: list[dict] = []


def record(case_id: str, status: str, detail: str = "") -> None:
    RESULTS.append({"id": case_id, "status": status, "detail": detail})
    print(f"{case_id:10} {status:6} {detail}", file=sys.stderr)


def check(case_id: str, condition: bool, detail: str) -> None:
    record(case_id, "PASS" if condition else "FAIL", detail)


# --------------------------------------------------------------------- tests


def check_address(app: App) -> None:
    """Address-bar autocomplete: focus, ranking, keyboard, and dismissal."""

    def wait(predicate, timeout: float = 3.0):
        deadline = time.time() + timeout
        while time.time() < deadline:
            state = app.browser()
            if predicate(state):
                return state
            time.sleep(0.1)
        return app.browser()

    app.navigate("/hist/1")
    app.navigate("/hist/2")
    app.navigate("/hist/3")
    time.sleep(0.4)

    # Typing a query opens the popover while the address input is focused.
    app.command("browser:focus-address")
    app.rpc("type", text="hist")
    state = wait(lambda b: b.get("address_focused") and b.get("suggestions"))
    suggestions = state.get("suggestions") or []
    check("ADDR-001", bool(suggestions) and all("hist" in u for u in suggestions),
          f"focused={state.get('address_focused')} suggestions={suggestions}")

    # Clicking the page dismisses it: the address lost focus and nothing stays
    # painted over the page.
    bx, by, bw, bh = app.bounds()
    app.click(bx + bw / 2, by + bh * 0.75)
    state = wait(lambda b: not b.get("suggestions") and not b.get("address_focused"))
    check("ADDR-002", state.get("suggestions") == []
          and state.get("address_focused") is False
          and state.get("suggestion_ix") is None,
          f"focused={state.get('address_focused')} suggestions={state.get('suggestions')}")

    # Focusing with an empty input offers recent history (Chrome-like).
    app.command("browser:focus-address")
    app.keys("cmd-a", "backspace")
    state = wait(lambda b: b.get("address_focused") and b.get("suggestions"))
    check("ADDR-003", bool(state.get("suggestions")),
          f"recent={state.get('suggestions')}")

    # Down highlights without rewriting the query; Enter opens the highlighted
    # entry.
    app.command("browser:focus-address")
    app.rpc("type", text="hist")
    state = wait(lambda b: b.get("suggestions"))
    app.keys("down")
    state = wait(lambda b: b.get("suggestion_ix") is not None)
    ix = state.get("suggestion_ix")
    chosen = state.get("suggestions", [])[ix] if ix is not None else None
    check("ADDR-004", chosen is not None and state.get("address") == "hist",
          f"ix={ix} address={state.get('address')!r} chosen={chosen}")
    app.keys("enter")
    state = wait(lambda b: b.get("url") == chosen and not b.get("suggestions"))
    check("ADDR-005", state.get("url") == chosen,
          f"url={state.get('url')} chosen={chosen} suggestions={state.get('suggestions')}")

    # Escape closes the popover and restores the current URL.
    app.command("browser:focus-address")
    app.rpc("type", text="hist")
    wait(lambda b: b.get("suggestions"))
    app.keys("escape")
    state = wait(lambda b: not b.get("suggestions"))
    check("ADDR-006", state.get("suggestions") == [] and state.get("address") == state.get("url"),
          f"address={state.get('address')!r} url={state.get('url')!r}")

    # Clicking a row navigates to that entry without the page seeing the click.
    app.command("browser:focus-address")
    app.rpc("type", text="hist")
    state = wait(lambda b: b.get("suggestions"))
    chosen = (state.get("suggestions") or [None])[0]
    app.click(bx + 200, by + 15)
    state = wait(lambda b: b.get("url") == chosen and not b.get("suggestions"))
    check("ADDR-007", chosen is not None and state.get("url") == chosen,
          f"url={state.get('url')} chosen={chosen}")

    # Clicking the field itself focuses it; the root click-dismisser must not
    # swallow that click.
    bx, by, bw, bh = app.bounds()
    app.click(bx + bw / 2, by - 19)
    app.keys("cmd-a")
    app.rpc("type", text="hist")
    state = wait(lambda b: b.get("address_focused") and b.get("suggestions"))
    check("ADDR-009", state.get("address_focused") is True and bool(state.get("suggestions")),
          f"focused={state.get('address_focused')} suggestions={state.get('suggestions')}")
    app.keys("escape")
    time.sleep(0.3)

    # A toolbar click also dismisses the popover.
    app.command("browser:focus-address")
    app.rpc("type", text="hist")
    wait(lambda b: b.get("suggestions"))
    app.click(bx + 80, by - 19)
    state = wait(lambda b: not b.get("suggestions"))
    check("ADDR-010", state.get("suggestions") == [],
          f"focused={state.get('address_focused')} suggestions={state.get('suggestions')}")
    # The list is on disk, so a restarted pane can autocomplete from it.
    try:
        stored = json.load(open(app.history_path))
        urls = stored.get("urls") or []
    except Exception as error:
        urls = []
        detail = f"error={error}"
    else:
        detail = f"history={urls[:3]}"
    check("ADDR-008", any(u.endswith("/hist/3") for u in urls), detail)


def check_select_all(app: App) -> None:
    """Cmd+A selects in whichever GPUI field or page has focus."""
    app.navigate("/edit")

    app.command("browser:focus-address")
    app.rpc("type", text="abc")
    time.sleep(0.3)
    app.keys("cmd-a")
    time.sleep(0.2)
    app.rpc("type", text="X")
    time.sleep(0.3)
    address = app.browser().get("address")

    app.click_css("#t")
    app.rpc("type", text="hello world")
    time.sleep(0.3)
    app.keys("cmd-a")
    time.sleep(0.3)
    selection = app.js(
        "(()=>{const e=document.getElementById('t');"
        "return [e.selectionStart,e.selectionEnd,e.value]})()"
    )
    check("INPUT-040",
          address == "X" and selection == [0, 11, "hello world"],
          f"address={address!r} input-selection={selection!r}")

    # Google sign-in keeps the caret in an iframe. Cmd+A must select there too.
    app.js("""
    (() => {
      document.querySelectorAll('#cmd-a-frame').forEach((n) => n.remove());
      const f = document.createElement('iframe');
      f.id = 'cmd-a-frame';
      f.src = '/edit?cmd-a-frame=1';
      f.style = 'width:600px;height:300px';
      document.body.appendChild(f);
      return true;
    })()
    """)
    time.sleep(1.0)
    app.js("""
    (() => {
      const f = document.getElementById('cmd-a-frame');
      const e = f.contentDocument.getElementById('t');
      e.value = 'frame text';
      e.focus();
      e.setSelectionRange(3, 3);
      return true;
    })()
    """)
    time.sleep(0.2)
    app.keys("cmd-a")
    time.sleep(0.5)
    frame_selection = app.js("""
    (() => {
      const f = document.getElementById('cmd-a-frame');
      const e = f.contentDocument.getElementById('t');
      return [e.selectionStart, e.selectionEnd];
    })()
    """)
    check("INPUT-041", frame_selection == [0, 10],
          f"iframe selection={frame_selection!r}")
    app.js("document.getElementById('cmd-a-frame').remove(); true")


def check_theme(app: App) -> None:
    """The app's resolved appearance reaches the page's prefers-color-scheme."""
    app.navigate("/edit")
    before = app.js("matchMedia('(prefers-color-scheme: dark)').matches")
    app.command("theme:toggle-light-dark")
    deadline = time.time() + 4
    after = before
    while time.time() < deadline:
        time.sleep(0.15)
        after = app.js("matchMedia('(prefers-color-scheme: dark)').matches")
        if after is not before:
            break
    check("THEME-001", isinstance(before, bool) and after is not before,
          f"prefers-color-scheme dark {before}->{after}")
    app.command("theme:toggle-light-dark")
    time.sleep(0.5)


def check_webauthn(app: App) -> None:
    """Passkey requests must not leave an invisible modal blocking the page."""

    app.navigate("http://localhost:18080/edit")
    time.sleep(0.5)
    guarded = app.js("window.__tftWebAuthnGuard === true")
    app.js("""
    (() => {
      const b = document.createElement('button');
      b.id = 'fidobtn';
      b.textContent = 'FIDO';
      b.onclick = async () => {
        window.__fido = 'pending';
        try {
          const c = new Uint8Array(32);
          crypto.getRandomValues(c);
          await navigator.credentials.get({
            publicKey: { challenge: c, rpId: 'localhost', timeout: 5000 }
          });
          window.__fido = 'ok';
        } catch (e) {
          window.__fido = 'err:' + e.name;
        }
      };
      document.body.appendChild(b);
      return true;
    })()
    """)
    app.click_css('#fidobtn')
    time.sleep(0.8)
    fido = app.js("window.__fido") or ""
    app.click_css('#t')
    time.sleep(0.4)
    app.rpc("type", text="after fido")
    time.sleep(0.4)
    value = app.js("document.getElementById('t').value")
    check("UI-025", guarded and fido.startswith("err:") and value == "after fido",
          f"guard={guarded} fido={fido!r} value={value!r}")


def check_input(app: App) -> None:
    app.navigate("/edit")
    app.click_css("#t")
    app.type_text("hello world")
    time.sleep(0.5)
    value = app.js("document.getElementById('t').value")
    check("INPUT-001", value == "hello world", f"value={value!r}")

    app.keys("backspace", "backspace", "left", "delete")
    time.sleep(0.5)
    value = app.js("document.getElementById('t').value")
    check("INPUT-012", value == "hello wo", f"value={value!r}")

    app.js("var t=document.getElementById('t');t.value='hello world';t.setSelectionRange(11,11)")
    app.click_css("#t")
    app.keys("shift-home")
    time.sleep(0.4)
    caret = app.js("document.getElementById('t').selectionStart")
    check("INPUT-013", caret == 0, f"selectionStart={caret}")

    app.js("var t=document.getElementById('t');t.value='hello world';t.setSelectionRange(11,11)")
    app.keys("cmd-left")
    time.sleep(0.4)
    caret = app.js("document.getElementById('t').selectionStart")
    check("INPUT-014", caret == 0, f"caret={caret}")

    app.js("var t=document.getElementById('t');t.value='hello world';t.setSelectionRange(0,0)")
    app.keys("alt-right")
    time.sleep(0.4)
    caret = app.js("document.getElementById('t').selectionStart")
    check("INPUT-015", caret == 5, f"caret={caret}")

    app.js("var t=document.getElementById('t');t.value='hello world';t.setSelectionRange(11,11)")
    app.keys("cmd-a", "cmd-z")
    time.sleep(0.4)
    value = app.js("document.getElementById('t').value")
    check("INPUT-016", value in ("hello world", ""), f"value={value!r}")

    app.navigate("/forms")
    app.click_css("#a")
    app.keys("tab")
    time.sleep(0.4)
    tab1 = app.js("document.activeElement.id")
    app.keys("shift-tab")
    time.sleep(0.4)
    tab0 = app.js("document.activeElement.id")
    check("INPUT-017", tab1 == "b" and tab0 == "a", f"tab={tab1!r} shift-tab={tab0!r}")

    app.click_css("#a")
    app.keys("enter")
    time.sleep(0.6)
    submitted = app.report("submit")
    check("INPUT-018", str(submitted) == "1", f"submit={submitted!r}")

    app.keys("escape")
    time.sleep(0.5)
    escaped = app.report("esc")
    check("INPUT-019", str(escaped) == "1", f"esc={escaped!r}")

    # Paragraph clicks: double, triple, and shift-click.
    app.navigate("/edit")
    app.click_css("#w", count=2)
    time.sleep(0.4)
    double = app.js("getSelection().toString()")
    check("INPUT-020", "beta" in (double or ""), f"selection={double!r}")
    app.click_css("#w", count=3)
    time.sleep(0.4)
    triple = app.js("getSelection().toString()")
    check("INPUT-021", (triple or "").startswith("alpha"), f"selection={triple!r}")
    app.js("var p=document.getElementById('para');var r=p.getBoundingClientRect();"
           "document.getElementById('w').scrollIntoView()")
    app.navigate("/edit")
    para = app.rect("#para")
    bx, by, _, _ = app.bounds()
    start_x = bx + para["x"] + 20
    mid_y = by + para["y"] + para["h"] / 2
    app.click(start_x, mid_y)
    time.sleep(0.3)
    app.click(start_x + 180, mid_y, mods=["shift"])
    time.sleep(0.6)
    selected = app.js("getSelection().toString()") or ""
    check("INPUT-022", len(selected) > 3, f"selection={selected!r}")

    app.navigate("/ime")
    bx, by, bw, bh = app.bounds()
    app.click(bx + bw / 2, by + 160)
    time.sleep(0.5)
    click = app.report("mouse")
    check("INPUT-003", isinstance(click, dict) and click.get("click", 0) >= 1, f"mouse={click}")

    app.click_css("#i")
    app.keys("a", "b", "c")
    time.sleep(0.4)
    value = app.js("document.getElementById('i').value")
    check("INPUT-005", value == "abc", f"value={value!r}")

    # Clipboard: select all in the field, copy, then paste into a second field.
    subprocess.run(["pbcopy"], input=b"SENTINEL", check=False)
    app.click_css("#i")
    app.keys("cmd-a", "cmd-c")
    pasted = b"SENTINEL"
    for _ in range(10):
        time.sleep(0.2)
        pasted = subprocess.run(["pbpaste"], capture_output=True).stdout
        if pasted != b"SENTINEL":
            break
    check("INPUT-006", pasted == b"abc", f"clipboard={pasted!r}")
    app.click_css("#t")
    subprocess.run(["pbcopy"], input=b"PASTED", check=False)
    app.keys("cmd-v")
    time.sleep(0.4)
    value = app.js("document.getElementById('t').value")
    check("INPUT-007", value == "PASTED", f"value={value!r}")

    subprocess.run(["pbcopy"], input="😀🎉".encode(), check=False)
    app.click_css("#t")
    app.keys("cmd-a", "cmd-v")
    time.sleep(0.4)
    emoji = app.js("document.getElementById('t').value")
    check("INPUT-038", "😀" in (emoji or ""), f"value={emoji!r}")

    # A TFT shortcut still reaches TFT while the web has focus.
    app.js("window.__l=0;addEventListener('keydown',e=>{if(e.key==='l')__l++})")
    app.keys("cmd-l")
    time.sleep(0.3)
    focus = app.rpc("state")["focus"]
    check("INPUT-008", "TextInput" in focus.get("context_stack", []),
          f"focus={focus.get('context_stack')} page_l={app.js('window.__l')}")

    # Pointer cursor over a link, I-beam over an input.
    app.navigate("/cursor")
    b = app.rect("#l")
    bx, by, _, _ = app.bounds()
    app.hover(bx + b["x"] + 10, by + b["y"] + 10)
    time.sleep(0.4)
    hand = app.browser().get("cursor")
    b = app.rect("#i")
    app.hover(bx + b["x"] + 10, by + b["y"] + 10)
    time.sleep(0.4)
    ibeam = app.browser().get("cursor")
    check("INPUT-009", hand == "hand" and ibeam == "text", f"link={hand} input={ibeam}")

    # Drag selection.
    app.navigate("/drag")
    b = app.rect("#t")
    bx, by, _, _ = app.bounds()
    x0 = bx + b["x"] + 4
    y0 = by + b["y"] + b["h"] / 2
    app.rpc("mouse", action="down", x=round(x0), y=round(y0))
    for step in range(1, 6):
        app.rpc("mouse", action="move", x=round(x0 + step * 18), y=round(y0), button="left")
        time.sleep(0.03)
    app.rpc("mouse", action="up", x=round(x0 + 5 * 18), y=round(y0))
    time.sleep(0.5)
    selection = app.js("getSelection().toString()")
    check("INPUT-010", len(selection or "") > 4, f"selection={selection!r}")


def check_scroll(app: App) -> None:
    app.navigate("/scroll")
    app.js("document.body.focus()")
    app.keys("down", "down", "down")
    time.sleep(0.4)
    down = app.js("scrollY")
    app.keys("pagedown")
    time.sleep(0.6)
    pagedown = app.js("scrollY")
    app.keys("end")
    time.sleep(0.5)
    end = app.js("scrollY")
    app.keys("home")
    time.sleep(0.4)
    home = app.js("scrollY")
    check("INPUT-011", down > 0 and pagedown > down and end > pagedown and home == 0,
          f"down={down} pagedown={pagedown} end={end} home={home}")

    bx, by, bw, bh = app.bounds()
    app.rpc("scroll", x=round(bx + bw / 2), y=round(by + bh / 2), dx=0, dy=-300, unit="pixels")
    time.sleep(0.6)
    check("INPUT-004", (app.js("scrollY") or 0) > 0, f"scrollY={app.js('scrollY')}")


def check_hover(app: App) -> None:
    app.navigate("/hover")
    b = app.rect("#box")
    bx, by, _, _ = app.bounds()
    app.hover(bx + b["x"] + 20, by + b["y"] + 20)
    time.sleep(0.3)
    app.hover(bx + b["x"] - 40, by + b["y"] - 40)
    time.sleep(0.3)
    h = app.js("window.__h")
    check("INPUT-033", h and h.get("enter", 0) >= 1 and h.get("leave", 0) >= 1, f"{h}")


def check_nav(app: App) -> None:
    app.navigate("/hist/1")
    app.navigate("/hist/2")
    app.navigate("/hist/3")
    app.command("browser:back")
    time.sleep(0.6)
    back = app.js("location.pathname")
    app.command("browser:forward")
    time.sleep(0.6)
    fwd = app.js("location.pathname")
    check("NAV-001", back.endswith("/hist/2") and fwd.endswith("/hist/3"), f"back={back} fwd={fwd}")

    b = app.browser()
    check("NAV-002", b.get("can_go_back") is True and b.get("can_go_forward") is False,
          f"back={b.get('can_go_back')} fwd={b.get('can_go_forward')}")

    app.navigate("/spa")
    app.click_css("#go")
    time.sleep(0.5)
    spa_url = app.browser().get("url")
    spa_title = app.browser().get("title")
    app.command("browser:back")
    time.sleep(0.6)
    spa_back = app.js("location.pathname")
    check("NAV-004", spa_url.endswith("/spa/x") and spa_title == "spa-x" and spa_back.endswith("/spa"),
          f"url={spa_url} title={spa_title!r} back={spa_back}")

    app.navigate("/titled")
    time.sleep(0.4)
    b = app.browser()
    check("NAV-005", b.get("title") == "My Titled Page" and b.get("url", "").endswith("/titled"),
          f"title={b.get('title')!r} url={b.get('url')} (favicon not exposed)")

    app.navigate("/find")
    before_find = app.js("innerHeight")
    app.keys("cmd-f")
    time.sleep(0.4)
    after_find = app.js("innerHeight")
    check("UI-024", before_find == after_find,
          f"innerHeight while find is open={after_find} (was {before_find})")
    app.keys("n", "e", "e", "d", "l", "e")
    time.sleep(1.0)
    found = app.browser().get("find", {})
    app.keys("cmd-g")
    time.sleep(0.5)
    after = app.browser().get("find", {})
    app.keys("escape")
    time.sleep(0.3)
    closed = app.browser().get("find", {})
    check("NAV-007", found.get("count") == 6 and after.get("active", 0) >= 1 and closed.get("open") is False,
          f"count={found.get('count')} next={after.get('active')} closed={closed.get('open')}")

    # A refused port should surface the CEF load error. Navigate through the
    # address bar so this is a real user navigation, not an aborted CDP one.
    app.command("browser:focus-address")
    app.rpc("type", text="http://127.0.0.1:54329/")
    app.keys("enter")
    time.sleep(1.5)
    err = app.browser().get("error") or ""
    check("NAV-006", "CONNECTION_REFUSED" in err, f"error={err!r}")

    app.navigate("/edit")
    origin = app.js("performance.timeOrigin")
    app.command("browser:reload")
    time.sleep(1.0)
    reloaded = app.js("performance.timeOrigin")
    check("NAV-003", reloaded and reloaded != origin, f"timeOrigin {origin}->{reloaded}")

    # window.open without a gesture is blocked by Chromium before our handler.
    opened = app.js("window.open('/popchild?ng=1')")
    time.sleep(0.5)
    target = app.popup_target("/popchild?ng=1", timeout=1)
    check("NAV-008", opened is None and target is None, f"open={opened!r} target={bool(target)}")


def check_resize(app: App) -> None:
    app.navigate("/edit")
    old = app.bounds()
    old_inner = app.js("innerWidth")
    start = time.time()
    app.rpc("window", width=1200, height=900)
    deadline = time.time() + 4
    new = old
    while time.time() < deadline:
        time.sleep(0.1)
        new = app.bounds()
        if abs(new[2] - old[2]) > 20:
            break
    elapsed = (time.time() - start) * 1000
    check("COMP-003", abs(new[2] - old[2]) > 20, f"bounds width {old[2]}->{new[2]} in {elapsed:.0f}ms")
    check("PERF-002", elapsed < 2000, f"resize settled in {elapsed:.0f}ms")
    time.sleep(0.8)
    new_inner = app.js("innerWidth")
    expected = old_inner - (old[2] - new[2])
    check("COMP-014", abs(new_inner - expected) <= 40,
          f"innerWidth {old_inner}->{new_inner} expected~{expected:.0f} (bounds {old[2]}->{new[2]})")
    frame = app.browser().get("frame") or {}
    frame_aspect = (frame.get("width") or 0) / (frame.get("height") or 1)
    bounds_aspect = new[2] / new[3] if new[3] else 0
    check("COMP-015", frame_aspect > 0 and abs(frame_aspect - bounds_aspect) < 0.01,
          f"frame={frame.get('width')}x{frame.get('height')} aspect={frame_aspect:.3f} bounds={bounds_aspect:.3f}")
    # A browser pane has no minimum width of its own: a 600pt window leaves a
    # 360pt browser, and the page's CSS viewport follows.
    app.rpc("window", width=600, height=900)
    deadline = time.time() + 4
    narrow = app.bounds()
    while time.time() < deadline:
        time.sleep(0.1)
        narrow = app.bounds()
        if narrow[2] < 450:
            break
    time.sleep(0.5)
    narrow_inner = app.js("innerWidth")
    check("COMP-016", narrow[2] < 450 and abs(narrow[2] - narrow_inner) <= 40,
          f"narrow bounds={narrow[2]} innerWidth={narrow_inner}")

    # Hit testing stays aligned with the reflowed page after the resize.
    app.rpc("window", width=1000, height=900)
    time.sleep(0.6)
    app.navigate("/zoom")
    app.command("browser:zoom-reset")
    app.clear_report("zclick")
    time.sleep(0.3)
    btn = app.rect("#btn")
    bx, by, bw, bh = app.bounds()
    factor = bw / app.js("innerWidth")
    app.click(bx + (btn["x"] + btn["w"] / 2) * factor,
              by + (btn["y"] + btn["h"] / 2) * factor)
    time.sleep(0.5)
    hit = app.report("zclick")
    check("COMP-017", str(hit) == "1", f"resize click hit={hit!r} factor={factor:.3f}")
    app.rpc("window", width=1447, height=948)
    time.sleep(0.8)


def check_browser_tabs(app: App) -> None:
    """A visible CEF tab uses the pane viewport, not the popup size."""
    app.open_browser()
    app.navigate("/edit")
    app.command("browser:new")
    time.sleep(0.8)
    app.navigate("/find")
    time.sleep(0.6)
    app.command("workspace:previous-tab")
    time.sleep(0.8)
    b = app.browser()
    bounds = b.get("bounds") or {}
    frame = b.get("frame") or {}
    frame_aspect = (frame.get("width") or 0) / (frame.get("height") or 1)
    bounds_aspect = (bounds.get("width") or 0) / (bounds.get("height") or 1)
    inner = app.js("innerWidth")
    check("COMP-018",
          frame_aspect > 0 and abs(frame_aspect - bounds_aspect) < 0.01
          and abs(inner - (bounds.get("width") or 0)) <= 40,
          f"tab frame={frame.get('width')}x{frame.get('height')} "
          f"aspect={frame_aspect:.3f} bounds={bounds_aspect:.3f} inner={inner}")
    # The same viewport is what hit testing uses: a click on the switched-to
    # tab's page must land in its textarea.
    app.navigate("/edit")
    time.sleep(0.5)
    app.click_css("#t")
    time.sleep(0.4)
    app.rpc("type", text="tab click")
    time.sleep(0.4)
    value = app.js("document.getElementById('t').value")
    check("COMP-019", value == "tab click", f"tab click value={value!r}")
    # Remove the second browser tab so later groups start from one tab.
    app.command("workspace:next-tab")
    time.sleep(0.4)
    app.command("browser:close")
    time.sleep(0.6)


def check_zoom(app: App) -> None:
    app.navigate("/zoom")
    base = app.js("innerWidth")
    app.command("browser:zoom-in")
    app.command("browser:zoom-in")
    time.sleep(0.5)
    zoomed = app.js("innerWidth")
    level = app.browser().get("zoom")
    check("INPUT-023", zoomed < base, f"innerWidth {base}->{zoomed} zoom={level}")

    # Same-origin navigation keeps the level.
    app.navigate("/zoom?again=1")
    kept = app.js("innerWidth")
    check("INPUT-025", abs(kept - zoomed) <= 2, f"innerWidth after nav={kept} (was {zoomed})")

    # Click accuracy at zoom: map CSS pixels to the pane viewport.
    btn = app.rect("#btn")
    iw = app.js("innerWidth")
    bx, by, bw, bh = app.bounds()
    factor = bw / iw if iw else 1
    app.click(bx + (btn["x"] + btn["w"] / 2) * factor,
              by + (btn["y"] + btn["h"] / 2) * factor)
    time.sleep(0.5)
    hit = app.report("zclick")
    check("INPUT-024", str(hit) == "1", f"factor={factor:.4f} hit={hit!r}")

    app.command("browser:zoom-reset")
    time.sleep(0.3)
    check("INPUT-029", app.browser().get("zoom") == 0.0, f"zoom={app.browser().get('zoom')}")


def popup_rect(app: App):
    b = app.bounds()
    popup = app.browser().get("overlays", {}).get("popup", {})
    w = popup.get("width") or 480
    h = popup.get("height") or 600
    return b[0] + (b[2] - w) / 2, b[1] + (b[3] - h) / 2, w, h


def check_overlays(app: App) -> None:
    app.close_targets("/popchild")
    app.wait_popup_closed()
    app.navigate("/select")
    app.clear_report("select")
    app.click_css("#s")
    deadline = time.time() + 2
    while time.time() < deadline:
        overlay = app.browser().get("overlays", {})
        widget = overlay.get("widget", {})
        if widget.get("visible"):
            break
        time.sleep(0.1)
    check("COMP-007", widget.get("visible") and widget.get("bounds", [0, 0, 0, 0])[2] > 0,
          f"widget={widget}")
    x, y, w, h = widget.get("bounds", [0, 0, 0, 0])
    bx, by, _, _ = app.bounds()
    # "two" is the second row of the native-sized dropdown.
    app.click(bx + x + 20, by + y + 45)
    time.sleep(0.8)
    selected = app.report("select")
    closed = app.browser().get("overlays", {}).get("widget", {}).get("visible")
    check("COMP-008", selected == "two" and closed is False,
          f"change={selected!r} widget_visible={closed}")

    app.navigate("/oauth/start")
    app.clear_report("oauth_popup")
    app.close_targets("/oauth/provider")
    app.wait_popup_closed()
    app.click_css("#go")
    deadline = time.time() + 2
    popup = {}
    while time.time() < deadline:
        popup = app.browser().get("overlays", {}).get("popup", {})
        if popup.get("visible") and abs((popup.get("width") or 0) - 480) < 5:
            break
        time.sleep(0.1)
    check("COMP-009", bool(popup.get("visible")), f"popup={popup}")
    target = app.popup_target("/oauth/provider")
    hit = False
    if popup.get("visible") and target:
        ws = websocket.create_connection(target["webSocketDebuggerUrl"], timeout=5)
        try:
            ws.send(json.dumps({
                "id": 1,
                "method": "Runtime.evaluate",
                "params": {
                    "expression": "(()=>{const e=document.getElementById('ok');"
                                  "const r=e.getBoundingClientRect();"
                                  "return {x:r.x+r.width/2,y:r.y+r.height/2}})()",
                    "returnByValue": True,
                },
            }))
            while True:
                message = json.loads(ws.recv())
                if message.get("id") == 1:
                    point = message["result"]["result"]["value"]
                    break
        finally:
            ws.close()
        if point:
            ox, oy, _, _ = popup_rect(app)
            app.click(ox + point["x"], oy + point["y"])
            hit = True
    time.sleep(1.2)
    oauth = app.report("oauth_popup")
    check("AUTH-004", oauth == "OAUTH_OK:abc123",
          f"report={oauth!r} popup_click={hit}")
    app.close_targets("/oauth/provider")
    app.wait_popup_closed()


def close_all_browser_tabs(app: App) -> None:
    for _ in range(10):
        state = app.rpc("state")
        items = state["groups"]["items"]
        gid = state["groups"]["active"]
        group = next((g for g in items if g["id"] == gid), items[0])
        tabs = group["tabs"]
        if not any(t["mode"] == "browser" for t in tabs):
            return
        if tabs[group["active_tab"]]["mode"] != "browser":
            app.command("workspace:next-tab")
            time.sleep(0.4)
            continue
        app.command("browser:close")
        time.sleep(0.8)


def browser_tab_count(app: App) -> int:
    state = app.rpc("state")
    items = state["groups"]["items"]
    gid = state["groups"]["active"]
    group = next((g for g in items if g["id"] == gid), items[0])
    return sum(1 for t in group["tabs"] if t["mode"] == "browser")


def check_links(app: App) -> None:
    close_all_browser_tabs(app)
    app.open_browser()
    app.navigate_ui("/blank")
    before = browser_tab_count(app)
    bx, by, _, _ = app.bounds()
    app.click(bx + 25, by + 20, mods=["cmd"])
    time.sleep(1.5)
    after = browser_tab_count(app)
    check("INPUT-034", after == before + 1,
          f"cmd+click tabs {before}->{after} (middle/back buttons not sent)")
    close_all_browser_tabs(app)


def check_external(app: App) -> None:
    app.open_browser()
    app.navigate_ui("/edit")
    open(app.external_log, "w").close()
    app.navigate_ui("mailto:test@example.com", settle=1.0)
    try:
        logged = open(app.external_log).read().strip()
    except OSError:
        logged = ""
    still = app.browser().get("url", "")
    check("NAV-016", "mailto:test@example.com" in logged and still.endswith("/edit"),
          f"external_log={logged!r} page={still[-20:]}")


def check_dnd(app: App) -> None:
    app.open_browser()
    app.navigate_ui("/edit")
    app.js("window.__drop=0;addEventListener('drop',e=>{__drop++});addEventListener('dragover',e=>e.preventDefault());")
    bx, by, bw, bh = app.bounds()
    app.rpc("drop", paths=["/tmp/tft-harness-vault/Home.md"],
            x=round(bx + bw / 2), y=round(by + bh / 2))
    time.sleep(0.8)
    drops = app.js("window.__drop")
    check("INPUT-035", drops and drops >= 1, f"drop events={drops}")


def check_stability(app: App) -> None:
    app.open_browser()
    app.navigate_ui("/hist/1")
    try:
        app.cdp("Page.navigate", {"url": "chrome://crash"})
    except Exception:
        pass
    time.sleep(1.5)
    app.navigate_ui("/hist/2")
    time.sleep(1.2)
    url = app.browser().get("url", "")
    check("STAB-002", url.endswith("/hist/2"), f"after renderer crash url={url}")


def check_http_auth(app: App) -> None:
    app.open_browser()
    app.clear_report("auth_ok")
    app.navigate_ui("/auth", settle=1.5)
    deadline = time.time() + 4
    while time.time() < deadline:
        if (app.browser().get("dialog") or {}).get("kind") == "auth":
            break
        time.sleep(0.1)
    dialog = app.browser().get("dialog")
    if not dialog:
        check("UI-014", False, "no auth prompt")
        return
    app.rpc("type", text="u")
    app.keys("tab")
    app.rpc("type", text="p")
    app.keys("enter")
    time.sleep(1.5)
    auth_ok = app.report("auth_ok", timeout=3)
    check("UI-014", auth_ok is not None, f"auth_ok={auth_ok!r}")


def check_devtools(app: App) -> None:
    close_all_browser_tabs(app)
    app.open_browser()
    app.navigate_ui("/edit")
    before = len(app.browser().get("tabs", []))
    app.command("browser:devtools")
    time.sleep(3.0)
    state = app.browser()
    tabs = state.get("tabs", [])
    active = state.get("url", "")
    check("UI-009", len(tabs) == before + 1 and "devtools/inspector.html" in active,
          f"tabs={len(tabs)} active={active[-70:]}")
    close_all_browser_tabs(app)


def check_multitab(app: App) -> None:
    close_all_browser_tabs(app)
    app.open_browser()
    app.navigate_ui("/hist/1")
    app.command("browser:new")
    time.sleep(1.5)
    app.navigate_ui("/hist/2")
    app.command("browser:new")
    time.sleep(1.5)
    app.navigate_ui("/hist/3")
    time.sleep(0.8)
    state = app.browser()
    tabs = state.get("tabs", [])
    urls = [t["url"] for t in tabs]
    check("NAV-012", len(tabs) == 3
          and urls[0].endswith("/hist/1")
          and urls[1].endswith("/hist/2")
          and urls[2].endswith("/hist/3"),
          f"tabs={urls}")

    before = {t["id"]: t["paints"] for t in tabs}
    active = state.get("active_tab")
    time.sleep(1.0)
    after = {t["id"]: t["paints"] for t in app.browser().get("tabs", [])}
    hidden_quiet = all(after.get(i, 0) == before.get(i, 0) for i in before if i != active)
    check("NAV-013", hidden_quiet, f"paints before={before} after={after} active={active}")

    paints_before = {t["id"]: t["paints"] for t in app.browser().get("tabs", [])}
    app.command("workspace:goto-tab-1")
    time.sleep(1.2)
    paints_after = {t["id"]: t["paints"] for t in app.browser().get("tabs", [])}
    hidden = {t["id"]: t["hidden"] for t in app.browser().get("tabs", [])}
    check("COMP-005", paints_before == paints_after,
          f"paints {paints_before}->{paints_after} hidden={hidden}")
    app.command("workspace:goto-tab-4")
    time.sleep(0.8)

    # Close every browser tab, activating one first if a markdown tab is up.
    for _ in range(6):
        state = app.rpc("state")
        items = state["groups"]["items"]
        gid = state["groups"]["active"]
        group = next((g for g in items if g["id"] == gid), items[0])
        tabs = group["tabs"]
        if not any(t["mode"] == "browser" for t in tabs):
            break
        if tabs[group["active_tab"]]["mode"] != "browser":
            app.command("workspace:next-tab")
            time.sleep(0.5)
            continue
        app.command("browser:close")
        time.sleep(1.0)
    left = app.browser().get("tabs", [])
    check("NAV-014", len(left) == 0, f"tabs_left={left}")
    close_all_browser_tabs(app)


def check_popups(app: App) -> None:
    app.navigate("/popups")
    app.clear_report("popchild")
    app.click_css("#pb")
    time.sleep(1.5)
    opener = app.report("popchild")
    check("NAV-009", opener == "OPENER", f"popup opener={opener!r}")
    app.close_targets("/popchild")
    app.wait_popup_closed()

    app.navigate("/popups")
    app.clear_report("popchild")
    app.click_css("#pb2")
    time.sleep(1.5)
    noopener = app.report("popchild")
    check("NAV-010", noopener == "NO_OPENER", f"popup opener={noopener!r}")
    app.close_targets("/popchild")
    app.wait_popup_closed()

    app.navigate("/blank")
    app.clear_report("target_blank")
    app.click_css("#lnk")
    time.sleep(1.2)
    blank = app.report("target_blank")
    check("AUTH-005", blank == "OPENED", f"target_blank={blank!r} (opened a workspace tab)")
    app.close_targets("/popchild")
    app.wait_popup_closed()

    # COMP-009/AUTH-004 drive the painted popup in check_overlays.


def check_storage(app: App) -> None:
    app.navigate("/setcookie?name=vf&value=1")
    app.navigate("/cookies?tag=vf")
    cookies = app.report("cookies_vf")
    check("STORE-001", cookies and "vf=1" in cookies, f"cookies={cookies!r}")

    app.navigate("/web")
    web = app.report("web", timeout=6)
    check("WEB-001", isinstance(web, dict) and web.get("codecs", {}).get("vp9") == "probably"
          and web.get("codecs", {}).get("h264") == "no",
          f"codecs={web.get('codecs') if isinstance(web, dict) else web}")
    check("STORE-008", isinstance(web, dict) and web.get("ls") == "v1" and web.get("idb") == "v2",
          f"ls={web.get('ls') if isinstance(web, dict) else None} idb={web.get('idb') if isinstance(web, dict) else None}")
    check("WEB-004", isinstance(web, dict) and web.get("webgl2") is True and web.get("webgpu") == "object",
          f"webgl2={web.get('webgl2')} webgpu={web.get('webgpu')} renderer={web.get('renderer')}")
    check("WEB-005", isinstance(web, dict) and web.get("sw") == "active", f"sw={web.get('sw')}")
    check("WEB-006", isinstance(web, dict) and web.get("rtc") == "offer", f"rtc={web.get('rtc')}")

    # Autoplay: rejected before a gesture, resolved after one.
    app.close_targets("/popchild")
    app.wait_popup_closed()
    app.clear_report("audio")
    app.js("window.__audio()")
    audio_before = app.report("audio", timeout=4)
    bx, by, bw, bh = app.bounds()
    app.click(bx + bw / 2, by + bh / 2)
    time.sleep(0.4)
    app.clear_report("audio")
    app.js("window.__audio()", gesture=True)
    audio_after = app.report("audio", timeout=5)
    check("WEB-002",
          isinstance(audio_before, dict)
          and "NotAllowedError" in str(audio_before.get("play"))
          and isinstance(audio_after, dict)
          and audio_after.get("play") == "resolved",
          f"before={audio_before.get('play') if isinstance(audio_before, dict) else audio_before} "
          f"after={audio_after.get('play') if isinstance(audio_after, dict) else audio_after}")


def check_auth(app: App) -> None:
    app.navigate("/login")
    app.click_css("button")
    time.sleep(1.2)
    me = app.report("me")
    check("AUTH-001", isinstance(me, dict) and me.get("psid") and me.get("ssid"), f"me={me}")

    app.navigate("/tp?port=18080")
    time.sleep(2.0)
    tp = app.report("third_party_cookie")
    check("AUTH-006", tp in ("TP:SENT", "TP:BLOCKED"), f"tp={tp!r}")

    app.navigate("/ua")
    ua = app.report("ua")
    check("AUTH-007", isinstance(ua, dict) and "Chrome/156" in ua.get("ua", "")
          and ua.get("chrome") == "object" and ua.get("uaData") == "object",
          f"ua={ua}")


def check_ui(app: App) -> None:
    app.navigate("/ctx")
    # Right-click is not a TFT action in the Browser pane and is not forwarded
    # to the page either, so no menu opens.
    app.click_css("#t", button="right")
    time.sleep(0.5)
    check("UI-026", app.browser().get("menu") is None,
          f"right-click menu={app.browser().get('menu')}")

    # The pane's actions live in the toolbar's vertical ellipsis menu.
    bx, by, bw, _ = app.bounds()
    app.click(bx + bw - 20, by - 20)
    time.sleep(0.5)
    menu = app.browser().get("menu")
    check("UI-001", bool(menu) and menu.get("x") is not None, f"menu={menu}")

    # Menus render inside the page; click Select All (5th row) and read the selection.
    if menu:
        app.click(bx + menu["x"] + 40, by + menu["y"] + 4 + 4 * 28 + 14)
        time.sleep(0.5)
        selection = app.js("getSelection().toString()")
        check("UI-002", "select me" in (selection or ""), f"selection={selection!r}")

    # JS dialogs: GPUI modal, accepted with Enter; prompt text comes from the
    # focused text field.
    app.navigate("/edit")
    app.js("window.__js={};setTimeout(()=>{__js.c=confirm('C?')},80);true", await_promise=False)
    deadline = time.time() + 4
    while time.time() < deadline:
        if (app.browser().get("dialog") or {}).get("kind") == "confirm":
            break
        time.sleep(0.1)
    app.keys("enter")
    time.sleep(0.5)
    confirm = app.js("window.__js.c")
    app.js("setTimeout(()=>{__js.p=prompt('P?','DEF')},80);true", await_promise=False)
    deadline = time.time() + 4
    while time.time() < deadline:
        if (app.browser().get("dialog") or {}).get("kind") == "prompt":
            break
        time.sleep(0.1)
    app.keys("cmd-a")
    app.rpc("type", text="hello")
    app.keys("enter")
    time.sleep(0.5)
    prompt = app.js("window.__js.p")
    check("UI-003", confirm is True and prompt == "hello",
          f"confirm={confirm} prompt={prompt!r}")

    # Download.
    downloads = os.path.expanduser("~/Downloads")
    target = os.path.join(downloads, "spike.txt")
    try:
        os.unlink(target)
    except FileNotFoundError:
        pass
    app.navigate("/download")
    time.sleep(1.5)
    content = None
    try:
        with open(target) as f:
            content = f.read()
    except OSError:
        pass
    check("UI-005", content == "hello download", f"~/Downloads/spike.txt={content!r}")

    # DevTools endpoint.
    try:
        version = json.loads(urllib.request.urlopen(
            f"http://127.0.0.1:{app.port}/json/version", timeout=2).read())
        check("UI-007", "Browser" in version, f"version={version.get('Browser')}")
    except Exception as e:
        check("UI-007", False, f"devtools error={e}")

    # Clipboard write needs a user gesture.
    subprocess.run(["pbcopy"], input=b"SENTINEL", check=False)
    app.navigate("/clip")
    app.click_css("#b")
    time.sleep(1.0)
    clip = subprocess.run(["pbpaste"], capture_output=True).stdout
    check("UI-017", clip == b"spike-clip-ok", f"clipboard={clip!r}")

    # beforeunload is auto-confirmed (no dialog UI), so navigation proceeds.
    app.navigate("/edit")
    app.click_css("#t")
    app.js("addEventListener('beforeunload',e=>{e.preventDefault();e.returnValue='leave?'})")
    app.command("browser:focus-address")
    app.rpc("type", text=f"{app.site}/hist/7")
    app.keys("enter")
    deadline = time.time() + 4
    while time.time() < deadline:
        if (app.browser().get("dialog") or {}).get("kind") == "beforeunload":
            break
        time.sleep(0.1)
    app.keys("enter")
    time.sleep(1.0)
    check("UI-004", (app.js("location.pathname") or "").endswith("/hist/7"),
          f"path={app.js('location.pathname')}")

    # File chooser: the host cancels when no upload path is configured.
    app.navigate("/upload")
    app.click_css("#f")
    time.sleep(0.8)
    upload = app.report("upload", timeout=2)
    check("UI-006", isinstance(upload, dict) and upload.get("size") == 13,
          f"upload={upload!r}")

    # DevTools frontend resource is in the CEF bundle.
    try:
        inspector = urllib.request.urlopen(
            f"http://127.0.0.1:{app.port}/devtools/inspector.html", timeout=2)
        check("UI-008", inspector.status == 200, f"inspector status={inspector.status}")
    except Exception as e:
        check("UI-008", False, f"inspector error={e}")

    # HTTP auth has no prompt and no credentials.
    app.navigate("/auth")
    time.sleep(0.6)
    check("UI-014", app.report("auth_ok", timeout=1) is not None,
          f"auth_ok={app.report('auth_ok', timeout=1)!r} (401 shown, no prompt)")

    # Fullscreen API is not handled and no layout change is expected.
    fs = app.js("document.documentElement.requestFullscreen().then(()=>true,()=>false)")
    check("UI-019", fs is True, f"fullscreen resolved={fs} (no fullscreen handler)")

    # Animation frame rate (INFO in the reference table).
    app.navigate("/anim")
    time.sleep(3.4)
    anim = app.report("anim")
    record("PERF-001", "INFO", f"anim={anim}")
    if isinstance(anim, dict) and anim.get("ms"):
        fps = anim.get("raf", 0) / (anim["ms"] / 1000)
        check("PERF-008", fps >= 50, f"requestAnimationFrame {fps:.1f} fps")


def check_persistence(app: App) -> None:
    app.navigate("/edit")
    app.js("localStorage.setItem('tft-persist','yes')")
    app.restart()
    app.navigate("/me")
    time.sleep(0.8)
    me = app.report("me")
    check("AUTH-002", isinstance(me, dict) and me.get("psid") is True, f"after restart me={me}")
    record("AUTH-003", "INFO", f"session cookie after restart: ssid={me.get('ssid') if isinstance(me, dict) else None}")
    # Process-tree RSS for the one browser surface.
    out = subprocess.run(
        ["ps", "-axo", "rss=,command="], capture_output=True, text=True).stdout
    rss = sum(int(line.split()[0]) for line in out.splitlines()
              if f"{app.app}/Contents/MacOS/tft-cef-host" in line or
              "tft-cef-host Helper" in line)
    record("PERF-004", "INFO", f"one surface RSS={rss / 1024:.0f}MB")
    app.navigate("/edit")
    persisted = app.js("localStorage.getItem('tft-persist')")
    check("STORE-009", persisted == "yes", f"localStorage after restart={persisted!r}")


def check_dock(app: App) -> None:
    """The separate CEF host must be a UIElement, not a second Dock app."""
    app.open_browser()
    time.sleep(1.2)
    bounds = (app.browser().get("bounds") or {})
    y = bounds.get("y", 999)
    check("UI-026", y <= 90, f"browser web top={y} (no document header)")
    out = subprocess.run(["lsappinfo", "list"], capture_output=True, text=True).stdout
    marker = f'executable path="{app.app}/Contents/MacOS/tft-cef-host"'
    ix = out.find(marker)
    entry = out[ix:ix + 400] if ix >= 0 else ""
    pid_line = next((line.strip() for line in entry.splitlines() if "type=" in line), "missing")
    check("UI-023", ix >= 0 and 'type="UIElement"' in entry, f"host={pid_line}")


def check_remaining(app: App) -> None:
    # Shared surface: closing the only browser tab leaves the host running.
    app.command("browser:close")
    time.sleep(1.0)
    hosts = subprocess.run(
        ["pgrep", "-f", f"{app.app}/Contents/MacOS/tft-cef-host"],
        capture_output=True, text=True)
    check("NAV-014", hosts.returncode != 0, f"hosts_after_close={hosts.stdout.strip()!r}")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--app", default="/Applications/TFT.app")
    parser.add_argument("--site", default="http://127.0.0.1:18080")
    parser.add_argument("--control", default="/tmp/tft-browser-verify.sock")
    parser.add_argument("--debug-port", type=int, default=9222)
    parser.add_argument("--vault", default=None)
    parser.add_argument("--kill-on-exit", action="store_true")
    parser.add_argument("--json", default=None)
    parser.add_argument("--upload-path", default="/tmp/tft-browser-verify-upload.txt")
    parser.add_argument("--external-log", default="/tmp/tft-browser-verify-external.log")
    parser.add_argument("--activate", action="store_true",
                        help="bring TFT to the front (needed only for interactive screenshots)")
    parser.add_argument("--only", default="")
    args = parser.parse_args()
    if not args.vault:
        args.vault = tempfile.mkdtemp(prefix="tft-browser-verify-")

    app = App(args)
    try:
        app.start()
        app.open_browser()
        app.cdp_connect()
        groups = [
            ("address", check_address),
            ("select", check_select_all),
            ("theme", check_theme),
            ("webauthn", check_webauthn),
            ("input", check_input),
            ("scroll", check_scroll),
            ("hover", check_hover),
            ("nav", check_nav),
            ("resize", check_resize),
            ("tabs", check_browser_tabs),
            ("zoom", check_zoom),
            ("popups", check_popups),
            ("overlays", check_overlays),
            ("storage", check_storage),
            ("auth", check_auth),
            ("ui", check_ui),
            ("multitab", check_multitab),
            ("links", check_links),
            ("dnd", check_dnd),
            ("http-auth", check_http_auth),
            ("dock", check_dock),
            ("stability", check_stability),
            ("external", check_external),
            ("devtools", check_devtools),
            ("persistence", check_persistence),
        ]
        only = {g for g in args.only.split(",") if g}
        for name, group in groups:
            if only and name not in only:
                continue
            try:
                group(app)
            except Exception as error:
                record(f"harness-{name}", "FAIL", f"{error}\n{traceback.format_exc()}")
    except Exception as error:
        print(f"harness error: {error}", file=sys.stderr)
        RESULTS.append({"id": "harness", "status": "FAIL", "detail": str(error)})
    finally:
        app.stop()

    hosts = subprocess.run(
        ["pgrep", "-f", f"{app.app}/Contents/MacOS/tft-cef-host"],
        capture_output=True, text=True)
    check("STAB-001", hosts.returncode != 0, f"hosts_after_quit={hosts.stdout.strip()!r}")
    size = subprocess.run(["du", "-sk", app.app], capture_output=True, text=True).stdout.split()
    if size:
        record("PKG-001", "INFO", f"bundle={int(size[0]) / 1024:.0f}MB")

    passed = sum(1 for r in RESULTS if r["status"] == "PASS")
    failed = sum(1 for r in RESULTS if r["status"] == "FAIL")
    print(f"\n{passed} passed, {failed} failed", file=sys.stderr)
    payload = json.dumps(RESULTS, indent=2)
    if args.json:
        with open(args.json, "w") as f:
            f.write(payload + "\n")
    print(payload)
    return 0 if failed == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
