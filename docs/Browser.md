# Browser Pane

Desktop 전용 Browser를 **Terminal과 같은 독립 pane/tab**으로 포팅한다. Vault 문서가 아닌 leaf 하나이며,
주소·뒤로/앞으로·새로고침·제목·쿠키를 스스로 가진다.

- 선행 검증: [lkh0310kr/workspace-rust](https://github.com/lkh0310kr/workspace-rust) (`e53206e`) — gpui에
  브라우저를 임베딩하는 두 방식을 실제로 측정한 결과. 이 문서는 그 결과를 TFT 구조에 맞게 옮기는 계획이다.
- 핵심 결론: **CEF(Chromium) off-screen rendering(OSR) + CEF 156.0.31**을 쓴다. wry(WKWebView) child
  view는 gpui 위에 네이티브 뷰가 얹혀 z-order/클립/오버레이가 깨지고, 팝업·3rd-party 쿠키·Chrome UA도
  통과하지 못한다(`COMP`, `AUTH-004~007`).
- Browser는 **Desktop only**다. `apps/web`에는 Browser pane, command, notice를 넣지 않는다. 공유
  `ViewMode` 이름만 컴파일을 위해 유지하고 Web command palette/단축키에는 노출하지 않는다.

## 1. 목표와 비목표

목표

- Terminal처럼 `browser:open`으로 새 tab/leaf를 열고, split/popout/닫기/포커스가 기존 workspace 규칙을 따른다.
- 웹 콘텐츠는 gpui 씬 안의 이미지로 그려져 command palette, 메뉴, 모달, 툴팁이 웹 위에 정상적으로 뜬다.
- 주소 입력, back/forward, reload, 페이지 제목, 로딩 상태, 찾기, zoom, 새 창(`window.open`), `<select>` 팝업,
  다운로드, IME/한글 입력, 컨텍스트 메뉴가 동작한다.
- 로그인 세션(쿠키)과 localStorage/IndexedDB가 앱 재시작 후 유지된다.
- `workspace.json`에 Browser leaf의 URL/제목이 저장되어 vault를 다시 열 때 복원된다.

비목표 (이번 단계)

- Web(WASM)에서의 브라우저. CEF는 네이티브 전용이며 Web에는 어떤 Browser UI도 넣지 않는다.
- 브라우저 내부의 다중 탭. workspace tab 하나가 브라우저 인스턴스 하나다.
- 북마크/방문 기록 UI, 확장 프로그램, passkey.
- Linux/Windows 1차 구현. macOS를 먼저 끝내고 플랫폼 경계를 유지한 뒤 확장한다.

## 2. 왜 CEF OSR인가

workspace-rust의 실측 요약:

| 항목 | wry (WKWebView child NSView) | CEF 156 OSR |
|---|---|---|
| gpui 오버레이가 웹 위에 그려짐 | ❌ 네이티브 뷰가 위에 얹힘 | ✅ gpui 이미지 |
| 오버레이 클릭이 gpui로 전달 | ❌ | ✅ |
| 리사이즈/클립/라운드/숨김 | ❌ | ✅ |
| OAuth 팝업 / `target=_blank` / 3rd-party 쿠키 | ❌ | ✅ |
| Chrome UA·`window.chrome` | ❌ | ✅ (`AUTH-007`) |
| Google 로그인 | — | CEF 151 크래시, **156.0.31에서 통과** (`AUTH-009`) |
| 입력/IME/스크롤/클립보드 | — | ✅ (`INPUT-001~027`) |
| CEF 자체 한계 | — | passkey 🚫, HTTP Basic ❌, key repeat ❌, 핀치 줌 TODO |

따라서 제품 경로는 **CEF 156.0.31 바이너리 + cef-rs 156.7.0 + OSR** 하나로 정한다. Cargo 의존성은
`cef = "=156.7.0"`으로 고정한다.
`151.x`는 Google 로그인에서 프로세스가 크래시하므로 절대 쓰지 않는다.

## 3. TFT 구조에 놓기

Terminal과 동일한 pane 구조에, Chromium은 **별도 host 프로세스**로 둔다.

```
crates/browser          엔진 중립: URL 정규화, pane 상태, IPC 메시지/공유 frame header, 테스트
crates/cef-host         tft-cef-host: CEF 156 초기화/OSR/입력/쿠키, Unix socket + 공유 메모리
crates/browser-cef      GPUI client: host spawn, frame 읽기, BrowserView(toolbar/입력)
apps/desktop/src/workspace/browser.rs
                        BrowserPaneState, tab viewState(url/title), load/restore/close
apps/web                Browser 없음 (Desktop only)
```

- `crates/app`에는 pane의 **상태 전이**만 둔다: `ViewMode::Browser`, tab leaf 제목/아이콘 규칙,
  `browser:*` command 목록. CEF 타입은 절대 `crates/app`이나 wasm 대상에 들어오지 않는다.
- **왜 host 프로세스인가**: TFT의 Zed GPUI revision은 macOS `NSApplication`/event-loop lifecycle이
  workspace-rust의 `gpui 0.2.2`와 달라, 같은 프로세스에서 CEF browser host를 만들면
  `CreateBrowser`가 실패하거나 main frame/paint가 오지 않는다. host는 GPUI 없이 CEF만 돌리고,
  TFT는 socket과 shared frame만 다룬다. host의 helper 앱은 반드시 **host 실행 파일 이름**
  (`tft-cef-host Helper*`)으로 만들어야 CEF가 renderer/GPU/network 프로세스를 띄운다.
- `apps/desktop`는 Terminal pane과 같은 방식으로 session map을 소유한다:

```rust
struct BrowserPaneState {
    view: Option<Entity<BrowserView>>,      // 한 window의 host 연결
    subscription: Option<Subscription>,
}
```

- host는 workspace Browser tab마다 CEF `Browser`를 하나씩 만들고, tab id ↔ CEF browser id를 매핑한다.
  tab을 바꾸면 host의 active browser만 `was_hidden(false)`, 나머지는 `was_hidden(true)`다. 각 browser는
  자기 히스토리/스크롤/폼 상태를 유지하고, 닫으면 `close_browser`로 정리한다.
- `viewState`에는 안정적인 workspace tab id(`browser`)와 URL/제목을 저장한다. layout 복원 시 id가
  없으면 새로 발급한다.
- `browser:open` / `browser:new`는 `Tab::empty(ViewMode::Browser)`를 `place_new_tab`으로 넣고,
  `load_tab`이 view를 없으면 만든다. `browser:close`는 view를 drop해 CEF browser를 닫는다.
- `workspace.json` leaf type은 `"browser"`:

```json
{"id":"…","type":"leaf","state":{
  "type":"browser",
  "state":{"url":"https://example.com","title":"Example"},
  "icon":"lucide-globe","title":"Example"
}}
```

복원 시 `layout_read::tab_from_leaf`가 `ViewMode::Browser` + `view_state.url`로 tab을 만든다.
Terminal은 shell을 복원하지 않지만, Browser는 URL을 복원한다(사용자가 기대하는 동작).

## 4. CEF host 프로세스

### 4.1 시작/종료

1. TFT main은 `tft-cef-host`를 bundle 안에서 spawn하고, `TFT_CEF_SOCKET`/`TFT_CEF_FRAME`/
   `TFT_CEF_URL`을 넘긴다. GPUI는 CEF를 초기화하지 않는다.
2. host는 macOS bundle 안에서 `LibraryLoader`로 framework를 읽고(자신은 browser process),
   `--type=…`로 실행된 복사본(helper)은 helper 경로 해석을 쓴다.
3. `Settings { windowless_rendering_enabled: true, external_message_pump: true, no_sandbox: true }`.
4. host main loop에서 약 4ms마다 `do_message_loop_work()`를 호출한다. GPUI 프레임과 무관하게 돈다.
5. 종료 시 cookie flush + `cef_shutdown`. TFT가 사라지면 client는 `Shutdown`을 보내고 child를 정리한다.
6. host는 `CefAppProtocol` 패치가 필요 없다: GPUI의 `NSApplication`과 같은 프로세스에 있지 않다.

### 4.2 화면

- host는 OSR surface(BGRA)를 공유 파일에 쓴다. 메인은 `tft-cef-<pid>.frame`, popup은 `.popup`,
  `<select>` widget은 `.widget` 파일이다. header에는 magic/version/seq/width/height/generation이 있고,
  `seq`는 seqlock(홀수=쓰는 중)이다. 활성 tab의 paint는 메인 surface로 복사된다.
- BrowserView는 `memmap2`로 frame을 읽어 `RenderImage`로 올리고 `window.paint_image(bounds, …)`로
  그린다. generation이 바뀔 때만 복사한다.
- 리사이즈 직후 CEF의 첫 paint는 이전 viewport를 새 크기로 늘린 frame일 수 있다. 그래서 Resize 후
  50ms 동안은 새 frame을 `pending_image`로 보류하고, 조용해진 뒤 최신 frame만 보여 준다.
- 보류 중이거나 아직 새 frame이 오지 않았으면 이전 frame을 **원본 종횡비로** 그린다(부족한 쪽은
  crop). `bounds`에 그대로 늘려 그리면 드래그 중 페이지가 가로로 짜부된다(`COMP-014/015`).
  frame은 웹 영역에만 클립하고 popup/context menu 같은 overlay는 클립하지 않는다.
- surface는 활성 tab 1개 + popup(`window.open`) 1개 + widget(`<select>`) 1개. popup은 중앙 레이어,
  widget은 페이지 좌표에 gpui 이미지로 그리고, 입력은 popup이면 popup browser로, 아니면 page로 보낸다.
- 배경이 없는 페이지는 OSR 기본이 투명이므로 흰색으로 명시한다(spike `COMP-006`).
- 크기/scale factor 변경 시 CEF `was_resized`; DIP와 physical pixel을 분리한다. GPUI는 Resize를
  보낸 시각을 기록해 위의 frame 보류 창을 계산한다.
- 숨겨진 tab은 `was_hidden(true)`로 렌더를 멈추고, 보일 때 재개한다(spike `NAV-013`).

### 4.3 IPC

- Unix socket에 newline-delimited JSON. client→host: Navigate/Back/Forward/Reload/Stop/Find/Zoom/
  Resize/Mouse/Wheel/Key/Ime/Edit/Focus/NewTab/SelectTab/CloseTab/HideAll/FileDialogResult/Shutdown.
  host→client: Ready/State(url,title,loading,history,tabs,overlays)/Frame/FileDialog.
- 상태와 frame은 독립적이다: state는 작은 이벤트로 즉시, frame은 shared memory generation으로 전달한다.

### 4.4 입력/포커스

- `BrowserView`가 `Focusable + EntityInputHandler`를 구현하고 마우스/휠/키/IME를 CEF로 보낸다.
- 좌표는 window → view → CEF DIP 변환, zoom factor를 곱한다(spike `INPUT-024`).
- 키는 spike `keys.rs`의 규칙을 그대로 쓴다:
  - macOS 기능 문자를 함께 보내야 편집 키가 한 번만 동작한다.
  - `RAWKEYDOWN` 단독은 두 번 동작, Space는 CHAR 필요.
  - Cmd+←/→는 OSR로 전달되지 않아 Home/End로 매핑.
  - key repeat(`e.repeat`)은 CEF 156에서도 실패(spike `INPUT-031`) — P1에서 우회/업스트림 확인.
- DevTools는 host가 띄우는 loopback 포트(`127.0.0.1:<pid 기반 포트>`)의
  `/devtools/inspector.html`을 새 Browser 탭으로 연다. `remote-allow-origins`는 그 origin만 허용한다.
- 앱 단축키와의 경계: Browser pane이 포커스여도 TFT command(`cmd-p`, `cmd-\`, pane split 등)는 gpui가
  먼저 처리한다(spike `INPUT-008` 통과). Browser 전용 단축키는 `Browser` key context에 둔다:
  `cmd-l` 주소창, `cmd-r` reload, `cmd-[`/`cmd-]` back/forward, `cmd-f` 찾기, `cmd-shift-i` DevTools.
- 포커스가 주소창(TextInput)과 웹 콘텐츠 사이를 오갈 때 CEF `set_focus`/`was_focused`를 맞춘다
  (spike `INPUT-036` TODO — TFT에서 P0로 올려 검증).
- 주소창 자동완성은 디스크에 저장한 방문 기록(`TFT_BROWSER_HISTORY`, 기본
  `~/Library/Application Support/TFT/browser/history.json`)을 최근 순으로 최대 8개 보여 준다. 입력이 있으면 접두 일치를 먼저,
  부분 일치를 뒤에 두고, 입력이 비어 있으면 최근 6개를 보여 준다. 항목은 최대 620px(패널 폭에 맞춰 축소) 한 줄로 말줄임한다.
  ↑/↓는 하이라이트만 옮기고 입력 텍스트는 유지하며, Enter/클릭은 선택 항목으로 이동하고 Escape는
  현재 URL로 되돌린다. 주소창 포커스를 잃거나 페이지/다른 pane을 클릭하면 팝오버를 닫는다(ADDR-001~011).

### 4.5 팝업/다이얼로그/메뉴/다운로드

- `window.open`은 `on_before_popup`에서 허용하고, popup browser의 OSR surface를 gpui 중앙 레이어에 그린다.
  popup 클릭/키는 popup browser로 라우팅하고 opener 관계는 CEF가 유지한다(`COMP-009`, `NAV-009~011`).
- `<select>`는 CEF widget surface를 페이지 좌표에 얹고, 항목 클릭은 page 좌표로 전달한다(`COMP-007/008`).
- 인쇄는 `browser:print`가 CEF `print()`를 호출해 네이티브 인쇄 대화상자를 연다. PDF 저장은
  `browser:save-pdf`가 저장 경로를 받은 뒤 `print_to_pdf`를 호출한다.
- 다운로드는 진행률/완료 bar를 pane 아래에 표시하고, 진행 중 취소할 수 있다.
- JS alert/confirm/prompt와 HTTP Basic 인증(401)은 GPUI 모달로 처리한다. HTTP 인증은 실패한 요청을
  Authorization 헤더로 다시 보낸다.
- 파일 드래그&드롭은 GPUI의 외부 경로 drop을 CEF drag target으로 전달한다.
- 컨텍스트 메뉴는 네이티브 메뉴를 끄고 gpui로 그린다. 뒤로/앞으로/새로고침/복사/전체 선택에 더해
  링크 새 탭 열기·링크 복사·기본 브라우저 열기, 이미지 `Save Image`를 제공한다.
- CEF `on_cursor_change`를 state로 받아 링크는 손가락, 입력칸은 I-beam, 나머지는 화살표로 그린다.
- JS alert/confirm/prompt는 GPUI 모달로 띄우고 Enter/Escape/버튼으로 응답한다.
- `<input type=file>`은 `Event::FileDialog` → GPUI `prompt_for_paths` → `FileDialogResult`로 네이티브
  대화상자를 띄운다.
- 다운로드와 이미지 저장은 macOS 네이티브 저장 대화상자를 띄운다. 하네스는
  `TFT_CEF_DOWNLOAD_AUTO=1`로 `~/Downloads` 자동 저장을 쓴다(이름 충돌 시 ` (1)`). 진행률/취소 UI는 P1.
- 외부 프로토콜(`mailto:`, `tel:`)은 `cx.open_url`로 OS에 넘긴다.

## 5. 프로필/저장소

- CEF profile은 vault 밖에 둔다: `~/Library/Application Support/TFT/browser` (Linux는 XDG data).
- vault별 분리는 하지 않는다. 일반 브라우저처럼 하나의 프로필을 공유한다.
- 쿠키/캐시/localStorage/IndexedDB는 CEF profile이 관리하고, 주기적으로 cookie flush를 한다.
- `tft browser clear-data`(또는 설정 메뉴)로 프로필 초기화를 제공한다.
- Vault에는 URL/제목만 `workspace.json`에 저장한다. 페이지 내용은 저장하지 않는다.

## 6. 명령과 hotkey

`terminal:*`과 같은 모양으로 `crates/commands/data`에 등록한다.

| command | 동작 |
|---|---|
| `browser:open` | 현재 group에 Browser tab을 열고 주소창 포커스 |
| `browser:new` | 새 Browser tab (같은 group) |
| `browser:toggle` | Browser tab이 active면 직전 non-browser tab으로, 아니면 open |
| `browser:close` | active Browser tab 닫기 |
| `browser:back` / `browser:forward` / `browser:reload` | CEF navigation |
| `browser:focus-address` | 주소창 편집 |
| `browser:find` | 페이지 내 찾기 bar |
| `browser:find-next` / `browser:find-previous` | 다음 / 이전 match |
| `browser:zoom-in` / `browser:zoom-out` / `browser:zoom-reset` | 페이지 줌 (창 줌 아님) |
| `browser:devtools` | 활성 탭의 DevTools를 새 Browser 탭에 연다 |
| `browser:print` | CEF 인쇄 대화상자 |
| `browser:save-pdf` | 현재 페이지를 PDF로 저장 |
| `browser:open-external` | 시스템 기본 브라우저로 현재 URL 열기 |

기본 hotkey(TFT 선택, `hotkeys.json`으로 변경 가능):

| keys | command |
|---|---|
| `Mod+Shift+B` | `browser:open` (Workspace) |
| `Mod+L` | `browser:focus-address` (Browser) |
| `Mod+R` | `browser:reload` (Browser) |
| `Mod+[` / `Mod+]` | `browser:back` / `browser:forward` (Browser) |
| `Mod+F` | `browser:find` (Browser) |
| `Mod+G` / `Shift+Mod+G` | `browser:find-next` / `browser:find-previous` (Browser) |
| `Mod+=` / `Mod+-` / `Mod+0` | `browser:zoom-*` (Browser) |
| `Mod+Alt+I` | `browser:devtools` (Browser) |
| `Mod+P` | `browser:print` (Browser) |
| `Mod+Shift+S` | `browser:save-pdf` (Browser) |

Browser 전용 키는 `Browser` key context에 묶어 editor의 같은 단축키를 빼앗지 않는다. Browser pane의
루트가 `track_focus` + `key_context("Browser")`를 가져야 주소창(TextInput) 포커스에서도 동작한다.
찾기 bar는 toolbar 아래에 뜨고, 입력할 때마다 새 검색, Enter/↓는 다음, ↑는 이전, Escape는 닫고 web
포커스로 돌아간다. 매치 개수는 CEF `on_find_result`를 state로 받아 표시한다.

## 7. 구현 단계

### P0 — pane이 실제로 뜨고 쓸 수 있음

1. `crates/browser`: URL 정규화(`example.com` → https, 검색어 → 검색 URL), Browser 상태, toolbar/view,
   단위 테스트.
2. `crates/browser-cef`: cef 156.7.0 로드/초기화/서브프로세스, OSR surface, navigation,
   mouse/key/IME/scroll, popup/select, cookie flush, macOS CEFAppProtocol 패치.
3. Desktop 통합: `ViewMode::Browser`, `BrowserPaneState`, `browser:*` command, leaf persistence/restore,
   split/popout/close, view header 아이콘(`globe`). Web에는 노출하지 않는다.
4. 패키징: `TFT.app`에 CEF framework/helper/resources를 넣고 nested code signing. CEF는 저장소에
   커밋하지 않고 `CEF_PATH`(cef-rs `export-cef-dir`)에서 가져온다.
5. 테스트 사이트로 다음을 자동 검증(창 없는 모드 우선):
   `COMP-001~009`, `NAV-001~014`, `INPUT-001~027` 중 P0, `STORE-001~008`, `UI-001~005`.
   기존 control socket에 `browser.navigate/state/screenshot`을 추가해 자동화한다.

Acceptance

- `browser:open` → 주소 입력 → 페이지 표시. command palette와 메뉴가 웹 위에 뜨고 클릭된다.
- split/popout/탭 전환/닫기에서 CEF surface와 포커스가 따라간다.
- 앱 재시작 후 쿠키 세션과 `workspace.json`의 URL/제목이 복원된다.
- 로컬 테스트 사이트에서 위 P0 케이스가 통과한다.

### P1 — 일상 품질

- 컨텍스트 메뉴 전체 항목(이미지 저장 등), 핀치 줌, 다운로드 진행/저장 대화상자, 권한 프롬프트.
- DPI/다중 모니터, 창 비활성/활성 포커스, IME 후보 창 위치, key repeat 우회.
- 외부 로그인(GitHub/Apple/Microsoft/네이버/카카오)과 2단계 인증 수동 검증.
- DevTools 패널(두 번째 windowless browser) 또는 외부 DevTools.
- Linux CEF 빌드, Windows는 그다음.

### P2 — 제품화

- CEF sandbox 활성화(helper entitlements, 서명/노타리제이션), 프로필 clear-data UI.
- 브라우저 기록/북마크, 다운로드 관리, 인쇄/PDF.
- 앱 크기/첫 실행 시간 최적화(CEF lazy init, feature flag).

## 8. 패키징

- CEF 배포본은 크고(수백 MB) 저장소에 넣지 않는다. 빌드 머신에 `CEF_PATH`를 두고, 릴리즈 번들에만 포함한다.
- `bundle-cef-app tft-cef-host`가 만든 `tft-cef-host.app`의 framework와
  `tft-cef-host Helper*.app`을 `TFT.app/Contents/Frameworks`에 넣고, release `tft-cef-host`를
  `TFT.app/Contents/MacOS`에 둔다. helper 이름이 host 실행 파일 이름과 일치해야 한다.
- host는 CEF 초기화 뒤 `NSApplication.setActivationPolicy(.accessory)`를 호출한다(`become_accessory_app`).
  Chromium이 host에서 만드는 NSApplication이 TFT의 bundle id로 일반 앱 등록되면 Dock/앱 전환기에
  창 없는 두 번째 "TFT"(응답 없음)가 생긴다. accessory 정책은 메시지 루프는 유지하면서 Dock 타일과
  앱 전환기 항목만 없앤다(검증 `UI-023`).
- `tools/macos-install.sh`는 `CEF_PATH`와 `bundle-cef-app`이 있으면 이 단계를 수행한다.
  없으면 browser host 없이 앱을 만들고, Browser pane은 오류를 보여준다.
- `cargo run`처럼 bundle 밖에서 실행하면 같은 `target/`의 마지막 staged
  `target/macos/TFT.app/Contents/MacOS/tft-cef-host`를 쓴다(framework/helper가 그 bundle 안에 있으므로).
  다른 위치를 쓰려면 `TFT_CEF_HOST`로 host 실행 파일을 지정한다.
- host가 socket을 열기 전에 죽으면 pane 오류에 host stderr 마지막 줄과 로그 경로
  (`$TMPDIR/tft-cef-<pid>-<n>.log`)가 함께 표시된다.
- 서명은 ad-hoc이다. 먼저 bundle 전체를 `--deep`으로(런타임 플래그 없이) 서명하고, 마지막에
  바깥 `TFT.app`만 `--options runtime`으로 다시 서명한다. CEF framework/host/helper에 hardened
  runtime을 주면 host의 library validation이 ad-hoc framework를 "different Team IDs"로 거부하고,
  framework를 다시 봉인하면 CEF가 `icudtl.dat not found in bundle`로 죽는다. TFT 본체에는 runtime이
  필요하다(CoreText emoji SIGBUS, `tools/macos-run.sh`). 배포하려면 Developer ID + notarization과
  nested entitlements(`allow-jit`, `allow-unsigned-executable-memory`)가 필요하다.
- Linux/Windows는 host 프로세스와 helper 명명 규칙을 플랫폼별로 옮긴다.

## 9. 보안/개인정보

- Browser는 임의의 웹 콘텐츠를 실행한다. CEF 샌드박스를 P1에서 켠다. 그 전까지는 내부/테스트 용도로만
  쓰고, 배포 기본값으로 Browser를 켜지 않는다.
- DevTools는 `127.0.0.1`의 pid 기반 포트에 열리고 `remote-allow-origins`를 로컬 frontend origin으로
  제한한다. 페이지에 노출되는 브리지는 없다.
- 다운로드/파일 선택/카메라/마이크/알림/위치는 기본 거부 + 명시적 허용.
- 프로필 쿠키는 vault와 분리하고, clear-data를 제공한다.
- Browser 페이지 내용은 vault나 검색 인덱스에 들어가지 않는다.
- CEF 라이선스(BSD)와 Chromium 고지문을 앱 bundle에 포함한다.

## 10. 리스크

| 리스크 | 대응 |
|---|---|
| CEF 바이너리 크기/첫 실행 시간 | feature flag, lazy init, 릴리즈에만 포함 |
| macOS 서명/노타리제이션 복잡도 | nested signing 순서 고정, helper entitlements, `codesign --verify --deep --strict` gate |
| CEF 156 고정 | 업그레이드는 Google 로그인/입력 회귀를 포함해 재검증 |
| passkey 미지원 | 비밀번호/Try another way 안내 |
| HTTP Basic 실패(`UI-014/015`), key repeat(`INPUT-031`) | P1에서 upstream/우회 조사 |
| GPUIApplication CEF 프로토콜 패치 | macOS 전용 초기화 코드로 격리하고 시작 시 검증 |
| 메시지 펌프 CPU | 4ms 타이머, 유휴 시 backoff |
| Web과의 기능 차이 | Terminal과 같은 "Desktop only" 안내 leaf, command는 Web에서 비활성 |

## 11. 참고 파일

- Terminal pane 선례: `apps/desktop/src/workspace/terminal.rs`, `crates/terminal/`
- tab/leaf 저장/복원: `apps/desktop/src/workspace/layout_read.rs`, `layout_write.rs`, `groups.rs`
- shared pane mode/command: `crates/app/src/workspace.rs`, `crates/commands/data/`
- CEF 검증 코드: `crates/spike-cef/src/cef_adapter.rs`, `cefhost.rs`, `application.rs`, `keys.rs`, `ui.rs`, `macapp.rs`
- 검증 결과 표: workspace-rust `docs/VERIFICATION.md` (COMP/AUTH/INPUT/NAV/STORE/UI)
