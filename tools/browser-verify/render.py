#!/usr/bin/env python3
"""Render docs/BrowserVerification.md from the TFT harness results.

    python3 tools/browser-verify/render.py /tmp/browser-verify.json

`reference.csv` is the case table carried over from the earlier embedding spike
(one row per case id) plus the TFT-only cases. The TFT status is the harness
result where one exists; otherwise it is the audit status recorded in
OVERRIDES below.
"""

from __future__ import annotations

import csv
import json
import sys
from collections import Counter
from datetime import date
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
REFERENCE = Path(__file__).with_name("reference.csv")
OUT = ROOT / "docs" / "BrowserVerification.md"

PASS = "✅ PASS"
FAIL = "❌ FAIL"
PARTIAL = "🟡 부분"
TODO = "⬜ TODO"
NA = "🚫 N/A"
INFO = "ℹ️ INFO"
MANUAL = "🧑 수동"
UNVERIFIED = "⬜ 미검증"

# Cases the automated harness does not cover. A note should say why the status
# is what it is, not merely restate the case.
OVERRIDES: dict[str, tuple[str, str]] = {
    # COMP
    "COMP-001": (PASS, "context menu(gpui)가 웹 위에 그려지고 클릭도 gpui가 받음 (UI-001/002와 동일 실측)"),
    "COMP-002": (PASS, "컨텍스트 메뉴 항목 클릭이 동작 (UI-002)"),
    "COMP-004": (NA, "TFT Browser pane은 둥근 모서리를 쓰지 않음"),
    "COMP-006": (PASS, "모든 스크린샷에서 OSR 배경이 불투명 흰색"),
    "COMP-010": (TODO, "리사이즈/스플리터 깜빡임 미검증"),
    "COMP-011": (TODO, "오버레이 밖으로 나가는 드롭다운 미검증"),
    "COMP-012": (TODO, "고DPI/다중 모니터 미검증"),
    "COMP-013": (TODO, "prefers-color-scheme 연동 없음"),
    # AUTH
    "AUTH-003": (INFO, "재시작 후 session cookie(ssid)=True (CEF 정책)"),
    "AUTH-008": (UNVERIFIED, "CEF 표에는 없는 wry 전용 케이스"),
    "AUTH-009": (MANUAL, "Google 로그인은 실계정 수동 확인 필요"),
    "AUTH-010": (MANUAL, "Google 비밀번호 로그인 수동 확인 필요"),
    "AUTH-011": (MANUAL, "Google 로그인 상태 재시작 유지 수동 확인 필요"),
    "AUTH-012": (NA, "passkey는 요구사항 아님(CEF 표와 동일 결정)"),
    "AUTH-013": (PASS, "종료/연결 끊김 시 flush_cookies 호출; 재시작 후 psid 유지(AUTH-002)"),
    "AUTH-014": (MANUAL, "GitHub/Apple/Microsoft/네이버/카카오 로그인 수동 확인 필요"),
    # STORE
    "STORE-002": (NA, "TFT에는 Rust cookie-manager API가 없음"),
    "STORE-003": (NA, "cookie 개별 삭제 API 없음"),
    "STORE-004": (NA, "cookie 전체 삭제 API 없음"),
    "STORE-005": (NA, "RequestContext별 프로필 격리를 노출하지 않음(단일 프로필 설계)"),
    "STORE-006": (NA, "프로필 컨텍스트 재생성 API 없음"),
    "STORE-007": (NA, "메모리 전용 컨텍스트 없음"),
    "STORE-009": (PASS, "localStorage/IndexedDB 재시작 유지 확인. SameSite 정책별 전송은 별도 미검증"),
    # INPUT
    "INPUT-002": (MANUAL, "NSTextInputClient 조합 시뮬레이션은 GPUI 입력 핸들러 경로라 자동화하지 않음"),
    "INPUT-026": (INFO, "RAWKEYDOWN+기능 문자 규칙을 keys.rs에 반영(참고 표와 동일)"),
    "INPUT-027": (MANUAL, "실제 한글 키보드 입력은 수동 확인 필요"),
    "INPUT-028": (TODO, "핀치 줌 미구현"),
    "INPUT-030": (TODO, "휠 정확도/관성/가로/중첩 스크롤 미검증"),
    "INPUT-031": (FAIL, "key repeat의 IS_REPEAT를 만들지 않음(참고 표도 FAIL)"),
    "INPUT-032": (TODO, "수식키 조합/이벤트 순서 미검증"),
    "INPUT-035": (FAIL, "드래그&드롭 미구현"),
    "INPUT-036": (PARTIAL, "주소창↔웹 포커스 이동은 확인(INPUT-008). 창 비활성/활성 캐럿은 미검증"),
    "INPUT-037": (TODO, "preventDefault wheel/key 충돌 미검증"),
    "INPUT-039": (TODO, "일본어/중국어 IME 및 후보 창 위치 미구현"),
    # ADDR
    "ADDR-011": (PASS, "주소창 자동완성 항목은 최대 620px 폭에서 한 줄 ellipsis로 표시(스크린샷 확인)"),
    # NAV
    "NAV-005": (PASS, "title/address 실측. favicon은 CEF 이벤트만 받고 UI에 노출하지 않음"),
    "NAV-011": (INFO, "on_before_popup 정책 훅은 존재(제스처 없는 팝업은 Chromium이 차단)"),
    "NAV-015": (PARTIAL, "workspace.json에 URL/제목만 복원; 히스토리/스크롤은 복원하지 않음"),
    "NAV-016": (FAIL, "mailto:/tel: 등 외부 프로토콜 핸드오프 없음"),
    "NAV-017": (PARTIAL, "CEF progress는 호스트가 기록하지만 pane에 표시하지 않음"),
    # UI
    "UI-003": (PASS, "alert/confirm/prompt가 자동 응답됨(confirm=true, prompt=''). UI는 없음"),
    "UI-010": (PARTIAL, "기본 항목(뒤로/앞으로/새로고침/복사/전체 선택/링크 열기)만 구현"),
    "UI-011": (PARTIAL, "이미지 우클릭 → Save Image와 네이티브 저장 대화상자. 진행/취소/재시도 UI 없음"),
    "UI-012": (FAIL, "카메라/마이크/위치/알림 권한 프롬프트 없음"),
    "UI-013": (FAIL, "HTTP 인증 콜백 원인 조사/프롬프트 없음"),
    "UI-015": (FAIL, "URL 자격 증명 인증 실패(참고 표와 동일)"),
    "UI-016": (TODO, "인증서 오류/혼합 콘텐츠 미검증"),
    "UI-018": (FAIL, "clipboard 읽기/이미지 붙여넣기 권한 처리 없음"),
    "UI-020": (PASS, "다운로드 저장 시 macOS 네이티브 Save 패널 확인"),
    "UI-021": (PARTIAL, "browser:print가 CEF 인쇄 대화상자를 연다. PDF 저장/내장 뷰어 없음"),
    "UI-022": (TODO, "접근성/스크린 리더 미검증"),
    # WEB
    "WEB-003": (FAIL, "비디오 전체화면/PiP 핸들러 없음. H.264/AAC 코덱도 없음"),
    "WEB-007": (TODO, "WebSocket/웹폰트 로딩 미검증"),
    "WEB-008": (PARTIAL, "이모지 붙여넣기/렌더는 확인(INPUT-038). 폰트 폴백 품질은 미측정"),
    "WEB-009": (PARTIAL, "Chrome UA와 ~/Downloads 저장은 확인. 언어/프록시 설정은 미검증"),
    # IPC / SEC: TFT has no page bridge.
    **{f"IPC-{n:03d}": (NA, "TFT에는 페이지↔Rust 브리지가 없음(host IPC는 앱 내부 전용)")
       for n in range(1, 9)},
    "SEC-001": (NA, "페이지↔Rust 브리지가 없어 해당 없음"),
    "SEC-002": (NA, "스킴 핸들러/로컬 서버를 노출하지 않음"),
    # PERF / STAB / PKG
    "PERF-003": (TODO, "프레임 파이프라인 비용 미측정"),
    "STAB-003": (TODO, "렌더러 무응답 처리 미검증"),
    "STAB-004": (TODO, "장시간 메모리 누수 미검증"),
    "STAB-005": (TODO, "악성/대용량 페이지 응답성 미검증"),
    "STAB-006": (INFO, "번들 삭제 후 재생성 + ad-hoc 재서명으로 서명 캐시 문제 회피"),
    "PKG-002": (TODO, "sandbox는 아직 끔(no_sandbox)"),
    "PKG-003": (TODO, "Developer ID 공증/엔타이틀먼트 미적용(ad-hoc)"),
    "PKG-004": (TODO, "Windows/Linux/Intel Mac 미지원"),
}

# The harness recorded the second audio run under WEB-003 by mistake; the
# reference WEB-003 is video/fullscreen. Keep the audio evidence on WEB-002.
IGNORED_AUTOMATED = {"WEB-003"}


def load_results(path: Path) -> dict[str, dict]:
    data = json.loads(path.read_text())
    out = {}
    for row in data:
        if row["id"].startswith("harness-") or row["id"] in IGNORED_AUTOMATED:
            continue
        out[row["id"]] = row
    return out


def status_for(case_id: str, reference: dict, results: dict) -> tuple[str, str]:
    if case_id in results:
        row = results[case_id]
        status = {
            "PASS": PASS,
            "FAIL": FAIL,
            "INFO": INFO,
            "PARTIAL": PARTIAL,
        }.get(row["status"], row["status"])
        return status, row.get("detail", "")
    if case_id in OVERRIDES:
        return OVERRIDES[case_id]
    ref = reference["reference_result"]
    if ref == "TODO":
        return TODO, "TFT에서 미구현/미검증"
    if ref == "PASS":
        return UNVERIFIED, "참고 표에서는 PASS, TFT에서는 자동 검증하지 않음"
    if ref == "INFO":
        return INFO, "측정/관찰 항목"
    if ref == "UNSUPPORTED":
        return NA, "지원하지 않음"
    return UNVERIFIED, f"참고 결과 {ref}"


def main() -> int:
    results_path = Path(sys.argv[1] if len(sys.argv) > 1 else "/tmp/browser-verify.json")
    results = load_results(results_path)
    auto_pass = sum(1 for r in results.values() if r["status"] == "PASS")
    auto_fail = sum(1 for r in results.values() if r["status"] == "FAIL")
    rows = list(csv.DictReader(REFERENCE.open()))
    lines: list[str] = []
    counts: Counter[str] = Counter()
    seen = set()
    current = None

    lines += [
        "# Desktop Browser 검증",
        "",
        f"- 날짜: {date.today().isoformat()}",
        "- 엔진: CEF 156.0.31 (cef-rs 156.7.0), GPUI client + `tft-cef-host` 프로세스",
        "- 참고: `tools/browser-verify/reference.csv` (선행 스파이크의 CEF 케이스에서 시작해 TFT 케이스를 더한 기준표, 174케이스)",
        f"- 자동 하네스: `tools/browser-verify.py` (control socket + CEF DevTools, {auto_pass} PASS / {auto_fail} FAIL)",
        "",
        "상태: ✅ 실측 PASS · ❌ 실측 FAIL · 🟡 부분 구현 · ⬜ TODO/미검증 · 🚫 N/A · ℹ️ INFO · 🧑 수동",
        "",
        "TFT는 workspace Browser 탭마다 호스트의 CEF browser를 따로 두고(히스토리/스크롤 독립, 숨김 탭은 "
        "`was_hidden`), `<select>` 위젯과 `window.open` 팝업 surface를 GPUI 이미지 레이어로 그린다. "
        "페이지↔Rust 브리지는 없으므로 IPC/SEC 케이스는 N/A다.",
        "",
    ]

    for row in rows:
        case_id = row["id"]
        if case_id in seen:
            continue
        seen.add(case_id)
        status, detail = status_for(case_id, row, results)
        counts[status] += 1
        category = row["category"]
        if category != current:
            current = category
            lines += ["", f"## {category}", "", "| ID | 케이스 | TFT | 근거/비고 | 참고(156) |", "|---|---|---|---|---|"]
        ref = row["reference_result"]
        if ref and row["engine_version"] and row["engine_version"] != "156.0.31":
            ref = f"{ref} ({row['engine_version']})"
        note = detail.replace("|", "\\|").replace("\n", " ")
        case = row["case"].replace("|", "\\|")
        lines.append(f"| {case_id} | {case} | {status} | {note} | {ref} |")

    summary = " · ".join(f"{status} {n}" for status, n in counts.most_common())
    lines += [
        "",
        "## 요약",
        "",
        summary,
        "",
        "## 재현",
        "",
        "```bash",
        "cargo run --release --manifest-path tools/browser-verify/testsite/Cargo.toml -- 18080 &",
        "python3 tools/browser-verify.py --app /Applications/TFT.app \\",
        "  --vault /tmp/tft-browser-verify --json /tmp/browser-verify.json",
        "python3 tools/browser-verify/render.py /tmp/browser-verify.json",
        "```",
        "",
        "DevTools는 앱이 항상 loopback(pid 기반 포트)에 열고, 그 frontend origin만 WebSocket을 허용한다.",
        "`TFT_CEF_DEBUG_PORT`는 하네스가 포트를 고정할 때만 쓴다. 결과 JSON은 체크인하지 않는다.",
        "",
    ]
    OUT.write_text("\n".join(lines))
    print(f"wrote {OUT} ({summary})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
