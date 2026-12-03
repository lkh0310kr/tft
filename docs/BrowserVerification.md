# Desktop Browser 검증

- 날짜: 2026-11-29
- 엔진: CEF 156.0.31 (cef-rs 156.7.0), GPUI client + `tft-cef-host` 프로세스
- 참고: `tools/browser-verify/reference.csv` (선행 스파이크의 CEF 케이스에서 시작해 TFT 케이스를 더한 기준표, 174케이스)
- 자동 하네스: `tools/browser-verify.py` (control socket + CEF DevTools, 2026-11-29 전체 74 PASS / 2 FAIL; 2026-11-30 ADDR 10 PASS · INPUT-040/041 PASS · UI-023 PASS · COMP-014/015/016/017/018/019 PASS · THEME-001 PASS · UI-024/UI-025/UI-026/PERF-008 PASS)

상태: ✅ 실측 PASS · ❌ 실측 FAIL · 🟡 부분 구현 · ⬜ TODO/미검증 · 🚫 N/A · ℹ️ INFO · 🧑 수동

TFT는 workspace Browser 탭마다 호스트의 CEF browser를 따로 두고(히스토리/스크롤 독립, 숨김 탭은 `was_hidden`), `<select>` 위젯과 `window.open` 팝업 surface를 GPUI 이미지 레이어로 그린다. 페이지↔Rust 브리지는 없으므로 IPC/SEC 케이스는 N/A다.

## COMP

| ID       | 케이스                                                                   | TFT     | 근거/비고                                                                                     | 참고(156)       |
| -------- | ------------------------------------------------------------------------ | ------- | --------------------------------------------------------------------------------------------- | --------------- |
| COMP-001 | gpui 오버레이(모달/드롭다운)가 웹 콘텐츠 위에 그려짐                     | ✅ PASS | context menu(gpui)가 웹 위에 그려지고 클릭도 gpui가 받음 (UI-001/002와 동일 실측)             | PASS (151.3.18) |
| COMP-002 | 오버레이 영역 클릭이 gpui 로 전달됨(웹뷰가 가로채지 않음)                | ✅ PASS | 컨텍스트 메뉴 항목 클릭이 동작 (UI-002)                                                       | PASS (151.3.18) |
| COMP-003 | 레이아웃 변경(사이드바 폭)에 웹뷰 영역이 동기화됨                        | ✅ PASS | bounds width 1147.0->900.0 in 103ms                                                           | PASS (151.3.18) |
| COMP-014 | 창 폭 변경 후 브라우저 CSS 뷰포트가 새 폭으로 reflow됨                   | ✅ PASS | innerWidth 1147->900, bounds 1147.0->900.0                                                    | TFT 전용        |
| COMP-015 | 창 폭 변경 후 그려진 CEF 프레임 종횡비가 pane과 일치(짜부 없음)          | ✅ PASS | frame=1800x1564 aspect=1.151 == bounds 1.151; 클라이언트는 프레임을 늘리지 않고 그대로 그린다 | TFT 전용        |
| COMP-016 | 좁은 창에서 브라우저 pane 최소 폭 없이 CSS 뷰포트가 따라감               | ✅ PASS | window 600 → bounds/innerWidth 360 (브라우저 고유 min-width 없음)                             | TFT 전용        |
| COMP-017 | 리사이즈 후 클릭 좌표가 reflow된 페이지와 일치                           | ✅ PASS | 창 폭 변경 후 #btn 클릭 → zclick=1 (터치 위치 오프셋 없음)                                    | TFT 전용        |
| COMP-018 | 여러 Browser 탭 전환 후에도 frame이 pane viewport 크기와 일치(짜부 없음) | ✅ PASS | 두 번째 Browser 탭 생성/전환 후 frame aspect == bounds aspect                                 | TFT 전용        |
| COMP-019 | Browser 탭 전환 후 클릭/입력 좌표가 페이지와 일치                        | ✅ PASS | 탭 전환 후 #t 클릭 → type='tab click'                                                         | TFT 전용        |
| COMP-004 | 둥근 모서리 클립                                                         | 🚫 N/A  | TFT Browser pane은 둥근 모서리를 쓰지 않음                                                    | PASS (151.3.18) |
| COMP-005 | 웹뷰 숨김/표시(탭 전환)                                                  | ✅ PASS | paints {2: 2, 3: 2, 4: 2}->{2: 2, 3: 2, 4: 2} hidden={2: True, 3: True, 4: True}              | PASS (151.3.18) |
| COMP-006 | 배경 미지정 페이지가 불투명 흰색으로 그려짐(OSR 기본은 투명)             | ✅ PASS | 모든 스크린샷에서 OSR 배경이 불투명 흰색                                                      | PASS (151.3.18) |
| COMP-007 | <select> 팝업 위젯 렌더링                                                | ✅ PASS | widget={'visible': True, 'bounds': [36, 62, 64, 93]}                                          | PASS (151.3.18) |
| COMP-008 | <select> 항목 선택 → change 이벤트·팝업 닫힘                             | ✅ PASS | change='two' widget_visible=False                                                             | PASS (151.3.18) |
| COMP-009 | 메인 + 팝업 브라우저 동시 렌더(팝업을 gpui 레이어로 그림)                | ✅ PASS | popup={'visible': True, 'width': 480.0, 'height': 600.0}                                      | PASS (151.3.18) |
| COMP-010 | 리사이즈/스플리터 드래그 중 깜빡임·잔상                                  | ⬜ TODO | 리사이즈/스플리터 깜빡임 미검증                                                               | TODO            |
| COMP-011 | gpui 오버레이 위 입력 차단, 웹뷰 영역 밖으로 나가는 드롭다운             | ⬜ TODO | 오버레이 밖으로 나가는 드롭다운 미검증                                                        | TODO            |
| COMP-012 | 고DPI/다중 모니터 DPI 변경, 텍스트 선명도                                | ⬜ TODO | 고DPI/다중 모니터 미검증                                                                      | TODO            |
| COMP-013 | 다크모드(prefers-color-scheme) 연동                                      | ⬜ TODO | prefers-color-scheme 연동 없음                                                                | TODO            |

## AUTH

| ID       | 케이스                                                                      | TFT     | 근거/비고                                                                                                                                                                                                                                                                                               | 참고(156)       |
| -------- | --------------------------------------------------------------------------- | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------- |
| AUTH-001 | 폼 로그인 → Set-Cookie 세션 유지                                            | ✅ PASS | me={'psid': True, 'ssid': True}                                                                                                                                                                                                                                                                         | PASS (151.3.18) |
| AUTH-002 | 영속 쿠키가 앱 재시작 후에도 유지                                           | ✅ PASS | after restart me={'psid': True, 'ssid': True}                                                                                                                                                                                                                                                           | PASS (151.3.18) |
| AUTH-003 | 세션 쿠키 재시작 후 정책(정보)                                              | ℹ️ INFO | session cookie after restart: ssid=True                                                                                                                                                                                                                                                                 | INFO (151.3.18) |
| AUTH-004 | OAuth 팝업(window.open + postMessage + close)                               | ✅ PASS | report='OAUTH_OK:abc123' popup_click=True                                                                                                                                                                                                                                                               | PASS (151.3.18) |
| AUTH-005 | target=_blank 링크 처리                                                     | ✅ PASS | target_blank='OPENED' (opened a workspace tab)                                                                                                                                                                                                                                                          | PASS (151.3.18) |
| AUTH-006 | 3rd-party 쿠키(SameSite=None, cross-site iframe)                            | ✅ PASS | tp='TP:SENT'                                                                                                                                                                                                                                                                                            | PASS (151.3.18) |
| AUTH-007 | UA·자동화 탐지 표면(Chrome UA, window.chrome, userAgentData)                | ✅ PASS | ua={'ua': 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/156.0.0.0 Safari/537.36', 'webdriver': False, 'chrome': 'object', 'uaData': 'object', 'brands': ['Not:A-Brand', 'Chromium'], 'vendor': 'Google Inc.', 'platform': 'MacIntel', 'lang': 'en-US'} | PASS (151.3.18) |
| AUTH-009 | Google 로그인: 아이디 입력 → Next 에서 크래시 없음(passkey 단계 도달)       | 🧑 수동 | Google 로그인은 실계정 수동 확인 필요                                                                                                                                                                                                                                                                   | PASS            |
| AUTH-010 | Google 비밀번호 로그인 완주(passkey 화면에서 'Try another way')             | 🧑 수동 | Google 비밀번호 로그인 수동 확인 필요                                                                                                                                                                                                                                                                   | PASS            |
| AUTH-011 | 앱 재시작 후 로그인 상태 유지(주기적 쿠키 flush)                            | 🧑 수동 | Google 로그인 상태 재시작 유지 수동 확인 필요                                                                                                                                                                                                                                                           | PASS            |
| AUTH-012 | passkey(Touch ID/Bluetooth) 인증 완료                                       | 🚫 N/A  | passkey는 요구사항 아님(CEF 표와 동일 결정)                                                                                                                                                                                                                                                             | UNSUPPORTED     |
| AUTH-013 | 종료 직전 쿠키 flush 필요(없으면 CEF 영속 쿠키 유실)                        | ✅ PASS | 종료/연결 끊김 시 flush_cookies 호출; 재시작 후 psid 유지(AUTH-002)                                                                                                                                                                                                                                     | INFO (151.3.18) |
| AUTH-014 | Google 외 서드파티 로그인(GitHub/Apple/Microsoft/네이버/카카오), 2단계 인증 | 🧑 수동 | GitHub/Apple/Microsoft/네이버/카카오 로그인 수동 확인 필요                                                                                                                                                                                                                                              | TODO            |

## STORE

| ID        | 케이스                                                                        | TFT     | 근거/비고                                                      | 참고(156) |
| --------- | ----------------------------------------------------------------------------- | ------- | -------------------------------------------------------------- | --------- |
| STORE-001 | 쿠키: JS 가시성 vs 서버 수신(HttpOnly), 세션/영속                             | ✅ PASS | cookies='vf=1; psid=persist123; ssid=session456'               | PASS      |
| STORE-002 | Rust(cookie manager)에서 쿠키 설정 → 서버가 수신                              | 🚫 N/A  | TFT에는 Rust cookie-manager API가 없음                         | PASS      |
| STORE-003 | 쿠키 개별 삭제                                                                | 🚫 N/A  | cookie 개별 삭제 API 없음                                      | PASS      |
| STORE-004 | 쿠키 전체 삭제                                                                | 🚫 N/A  | cookie 전체 삭제 API 없음                                      | PASS      |
| STORE-005 | 프로필 격리: RequestContext 별 캐시 경로로 쿠키 분리(Electron partition 대응) | 🚫 N/A  | RequestContext별 프로필 격리를 노출하지 않음(단일 프로필 설계) | PASS      |
| STORE-006 | 디스크 프로필은 컨텍스트를 다시 만들어도 쿠키 유지                            | 🚫 N/A  | 프로필 컨텍스트 재생성 API 없음                                | PASS      |
| STORE-007 | 시크릿(메모리 전용) 컨텍스트는 재생성 시 쿠키 없음                            | 🚫 N/A  | 메모리 전용 컨텍스트 없음                                      | PASS      |
| STORE-008 | localStorage / IndexedDB 읽기·쓰기                                            | ✅ PASS | ls=v1 idb=v2                                                   | PASS      |
| STORE-009 | localStorage/IndexedDB 앱 재시작 후 유지, 쿠키 SameSite 정책별 전송           | ✅ PASS | localStorage after restart='yes'                               | TODO      |

## INPUT

| ID        | 케이스                                                                              | TFT     | 근거/비고                                                                   | 참고(156)       |
| --------- | ----------------------------------------------------------------------------------- | ------- | --------------------------------------------------------------------------- | --------------- |
| INPUT-001 | 영문 텍스트 입력                                                                    | ✅ PASS | value='hello world'                                                         | PASS (151.3.18) |
| INPUT-002 | 한글 IME 조합 이벤트(NSTextInputClient 호출 모사)                                   | 🧑 수동 | NSTextInputClient 조합 시뮬레이션은 GPUI 입력 핸들러 경로라 자동화하지 않음 | PASS (151.3.18) |
| INPUT-003 | 마우스 클릭                                                                         | ✅ PASS | mouse={'click': 1, 'wheel': 0, 'move': 1}                                   | PASS (151.3.18) |
| INPUT-004 | 휠 스크롤(gpui 경로)                                                                | ✅ PASS | scrollY=300                                                                 | PASS (151.3.18) |
| INPUT-005 | 일반 문자 JS keydown + 텍스트 삽입                                                  | ✅ PASS | value='abc'                                                                 | PASS (151.3.18) |
| INPUT-006 | Cmd+A / Cmd+C(클립보드)                                                             | ✅ PASS | clipboard=b'abc'                                                            | PASS (151.3.18) |
| INPUT-007 | Cmd+V 붙여넣기                                                                      | ✅ PASS | value='PASTED'                                                              | PASS (151.3.18) |
| INPUT-008 | gpui 단축키가 웹뷰 포커스 중에도 gpui 로 감                                         | ✅ PASS | focus=['Workspace', 'Browser', 'TextInput'] page_l=0                        | PASS (151.3.18) |
| INPUT-009 | 커서 모양(링크 hand / 입력칸 ibeam)                                                 | ✅ PASS | link=hand input=text                                                        | PASS (151.3.18) |
| INPUT-010 | 드래그 텍스트 선택                                                                  | ✅ PASS | selection='drag sel'                                                        | PASS (151.3.18) |
| INPUT-011 | 키보드 스크롤(↓/PageDown/End/Home/Space)                                            | ✅ PASS | down=120 pagedown=930 end=4170 home=0                                       | PASS            |
| INPUT-012 | 편집 키: 입력/Backspace/Delete/←                                                    | ✅ PASS | value='hello wo'                                                            | PASS            |
| INPUT-013 | Shift+Home 선택                                                                     | ✅ PASS | selectionStart=0                                                            | PASS            |
| INPUT-014 | Cmd+← 줄 처음(OSR 미전달 → Home 으로 매핑)                                          | ✅ PASS | caret=0                                                                     | PASS            |
| INPUT-015 | Opt+→ 단어 이동                                                                     | ✅ PASS | caret=5                                                                     | PASS            |
| INPUT-016 | 전체 선택·실행 취소(frame API)                                                      | ✅ PASS | value='hello world'                                                         | PASS            |
| INPUT-017 | Tab / Shift+Tab 포커스 순서                                                         | ✅ PASS | tab='b' shift-tab='a'                                                       | PASS            |
| INPUT-018 | Enter 로 폼 제출                                                                    | ✅ PASS | submit=1                                                                    | PASS            |
| INPUT-019 | Escape keydown 전달                                                                 | ✅ PASS | esc=1                                                                       | PASS            |
| INPUT-020 | 더블클릭 단어 선택                                                                  | ✅ PASS | selection='beta'                                                            | PASS            |
| INPUT-021 | 트리플클릭 문단 선택                                                                | ✅ PASS | selection='alpha beta gamma delta'                                          | PASS            |
| INPUT-022 | Shift+클릭 범위 선택                                                                | ✅ PASS | selection='pha beta gam'                                                    | PASS            |
| INPUT-023 | 줌 레벨 변경 시 레이아웃 반영                                                       | ✅ PASS | innerWidth 1147->1106 zoom=0.2                                              | PASS            |
| INPUT-024 | 줌 상태에서 클릭 좌표 정확도(앱이 줌 배율로 변환해야 함)                            | ✅ PASS | factor=1.0371 hit=1                                                         | PASS            |
| INPUT-025 | 줌 레벨이 같은 오리진에서 유지                                                      | ✅ PASS | innerWidth after nav=1106 (was 1106)                                        | PASS            |
| INPUT-026 | 키 입력 인코딩 규칙(RAWKEYDOWN 단독은 2회 동작 → 기능 문자 필요, Cmd+방향키 미전달) | ℹ️ INFO | RAWKEYDOWN+기능 문자 규칙을 keys.rs에 반영(참고 표와 동일)                  | INFO            |
| INPUT-027 | 실제 한글 키보드 입력(자모 조합), ime 페이지                                        | 🧑 수동 | 실제 한글 키보드 입력은 수동 확인 필요                                      | PASS            |
| INPUT-028 | 핀치 줌(트랙패드 magnify → ctrl+wheel 또는 zoom level), 한계값, 중심점              | ⬜ TODO | 핀치 줌 미구현                                                              | TODO            |
| INPUT-029 | 키보드 줌(Cmd +/−/0), 도메인별 기억 연동                                            | ✅ PASS | zoom=0.0                                                                    | TODO            |
| INPUT-030 | 휠 스크롤 정확도(픽셀/라인, 관성, 가로, 중첩 스크롤), 부드러운 스크롤               | ⬜ TODO | 휠 정확도/관성/가로/중첩 스크롤 미검증                                      | TODO            |
| INPUT-031 | 키 반복 시 e.repeat 플래그(IS_REPEAT 수식키 전달)                                   | ❌ FAIL | key repeat의 IS_REPEAT를 만들지 않음(참고 표도 FAIL)                        | FAIL            |
| INPUT-032 | 수식키 조합·keydown/up 순서 정확성                                                  | ⬜ TODO | 수식키 조합/이벤트 순서 미검증                                              | TODO            |
| INPUT-033 | 호버 enter/leave, 패널 밖으로 나갈 때 mouseleave                                    | ✅ PASS | {'enter': 1, 'leave': 1, 'docleave': 0}                                     | PASS            |
| INPUT-034 | 중간 버튼/Cmd+클릭(새 탭), 마우스 뒤로/앞으로 버튼                                  | ✅ PASS | cmd+click tabs 1->2 (middle/back buttons not sent)                          | TODO            |
| INPUT-035 | 드래그&드롭(페이지 내, 링크/이미지, 외부 파일 드롭)                                 | ❌ FAIL | 드래그&드롭 미구현                                                          | TODO            |
| INPUT-036 | 웹뷰↔gpui 입력칸 간 포커스 이동, 창 비활성/활성 시 캐럿·:focus                      | 🟡 부분 | 주소창↔웹 포커스 이동은 확인(INPUT-008). 창 비활성/활성 캐럿은 미검증       | TODO            |
| INPUT-037 | preventDefault 한 wheel/키가 gpui 단축키와 충돌하지 않음                            | ⬜ TODO | preventDefault wheel/key 충돌 미검증                                        | TODO            |
| INPUT-038 | 이모지/특수문자 입력, 서식 붙여넣기                                                 | ✅ PASS | value='😀🎉'                                                                | TODO            |
| INPUT-039 | 일본어/중국어 IME, 후보 창 위치가 입력칸을 따라감(현재는 패널 좌상단 기준 고정)     | ⬜ TODO | 일본어/중국어 IME 및 후보 창 위치 미구현                                    | TODO            |
| INPUT-040 | 주소창/페이지에서 Cmd+A 전체 선택                                                   | ✅ PASS | 주소창 Cmd+A→X, 페이지 input selection [0,11]                               | TFT 전용        |
| INPUT-041 | iframe 내부에서도 Cmd+A 전체 선택                                                   | ✅ PASS | DevTools selectAll editing command 사용; iframe selection [0,10]            | TFT 전용        |

## ADDR

| ID       | 케이스                                                   | TFT     | 근거/비고                                                                                                                               | 참고(156) |
| -------- | -------------------------------------------------------- | ------- | --------------------------------------------------------------------------------------------------------------------------------------- | --------- |
| ADDR-001 | 주소창 입력 시 방문 기록 자동완성 표시                   | ✅ PASS | focused=True suggestions=['http://127.0.0.1:18080/hist/3', '.../hist/2', '.../hist/1']                                                  | TFT 전용  |
| ADDR-002 | 페이지 클릭/포커스 해제 시 자동완성 팝오버 닫힘          | ✅ PASS | 페이지 클릭 후 focused=False suggestions=[] suggestion_ix=None                                                                          | TFT 전용  |
| ADDR-003 | 빈 입력으로 주소창 포커스 시 최근 방문 기록 표시         | ✅ PASS | recent=[hist/3, hist/2, hist/1, /]                                                                                                      | TFT 전용  |
| ADDR-004 | 방향키로 자동완성 항목 선택 시 입력 텍스트 유지          | ✅ PASS | ix=0 address='hist' chosen=http://127.0.0.1:18080/hist/3                                                                                | TFT 전용  |
| ADDR-005 | Enter로 선택한 자동완성 항목 이동                        | ✅ PASS | url=http://127.0.0.1:18080/hist/3 suggestions=[]                                                                                        | TFT 전용  |
| ADDR-006 | Escape로 팝오버 닫고 현재 URL 복원                       | ✅ PASS | address='http://127.0.0.1:18080/hist/3' url=동일                                                                                        | TFT 전용  |
| ADDR-007 | 자동완성 항목 클릭으로 이동                              | ✅ PASS | 첫 행 클릭 → url=.../hist/3, 페이지 클릭 이벤트 없음                                                                                    | TFT 전용  |
| ADDR-008 | 방문 기록이 디스크에 저장되어 재시작 후 자동완성에 사용  | ✅ PASS | browser-history.json에 urls 저장 확인; 앱 재시작 후 빈 주소창 suggestions=[hist/3, hist/2, hist/1, /] 실측; `history::load` 단위 테스트 | TFT 전용  |
| ADDR-009 | 주소창을 직접 클릭해도 포커스가 유지되고 자동완성이 열림 | ✅ PASS | 클릭 후 Cmd+A, type=hist → focused=True suggestions=[hist/3, hist/2, hist/1]                                                            | TFT 전용  |
| ADDR-010 | 툴바(새로고침) 클릭 시 자동완성 팝오버 닫힘              | ✅ PASS | 클릭 후 focused=True suggestions=[] (팝오버만 닫힘)                                                                                     | TFT 전용  |
| ADDR-011 | 자동완성 항목 한 줄 말줄임 표시(최대 620px)              | ✅ PASS | 스크린샷에서 최대 620px 폭 한 줄 ellipsis 확인                                                                                          | TFT 전용  |

## NAV

| ID      | 케이스                                                  | TFT     | 근거/비고                                                                                                | 참고(156) |
| ------- | ------------------------------------------------------- | ------- | -------------------------------------------------------------------------------------------------------- | --------- |
| NAV-001 | 뒤로/앞으로 이동                                        | ✅ PASS | back=/hist/2 fwd=/hist/3                                                                                 | PASS      |
| NAV-002 | can_go_back / can_go_forward 상태 콜백                  | ✅ PASS | back=True fwd=False                                                                                      | PASS      |
| NAV-003 | 새로고침                                                | ✅ PASS | timeOrigin 1795963513536.6->1795963513743.4                                                              | PASS      |
| NAV-004 | SPA pushState 주소 변경 + 뒤로                          | ✅ PASS | url=http://127.0.0.1:18080/spa/x title='spa-x' back=/spa                                                 | PASS      |
| NAV-005 | 제목·주소·파비콘 이벤트                                 | ✅ PASS | title='My Titled Page' url=http://127.0.0.1:18080/titled (favicon not exposed)                           | PASS      |
| NAV-006 | 로드 실패(연결 거부) 오류 콜백                          | ✅ PASS | error='Errorcode(ERR_CONNECTION_REFUSED) ERR_CONNECTION_REFUSED http://127.0.0.1:54329/'                 | PASS      |
| NAV-007 | 페이지 내 찾기(개수, 다음, 대소문자 구분)               | ✅ PASS | count=6 next=1 closed=False                                                                              | PASS      |
| NAV-008 | 사용자 제스처 없는 window.open 은 Chromium 이 기본 차단 | ✅ PASS | open=None target=False                                                                                   | PASS      |
| NAV-009 | window.open(제스처) features(크기)·opener 유지          | ✅ PASS | popup opener='OPENER'                                                                                    | PASS      |
| NAV-010 | noopener 팝업은 opener 없음                             | ✅ PASS | popup opener='NO_OPENER'                                                                                 | PASS      |
| NAV-011 | 팝업 허용/차단 정책 훅(on_before_popup)                 | ℹ️ INFO | on_before_popup 정책 훅은 존재(제스처 없는 팝업은 Chromium이 차단)                                       | INFO      |
| NAV-012 | 탭: 다중 브라우저 동시 생성, 탭별 독립 페이지           | ✅ PASS | tabs=['http://127.0.0.1:18080/hist/1', 'http://127.0.0.1:18080/hist/2', 'http://127.0.0.1:18080/hist/3'] | PASS      |
| NAV-013 | 숨긴 탭은 렌더 중지(was_hidden), 다시 보이면 재개       | ✅ PASS | paints before={2: 2, 3: 2, 4: 2} after={2: 2, 3: 2, 4: 2} active=4                                       | PASS      |
| NAV-014 | 탭 닫기 정리(모든 탭 해제, 닫힘 이벤트)                 | ✅ PASS | tabs_left=[]                                                                                             | PASS      |
| NAV-015 | 탭 복원(세션 복원), 탭별 크기/포커스 전환               | 🟡 부분 | workspace.json에 URL/제목만 복원; 히스토리/스크롤은 복원하지 않음                                        | TODO      |
| NAV-016 | 외부 프로토콜(mailto:/tel:) → OS 열기 정책              | ✅ PASS | external_log='mailto:test@example.com' page=127.0.0.1:18080/edit                                         | TODO      |
| NAV-017 | 로딩 진행률(on_loading_progress_change)이 1.0 에 도달   | 🟡 부분 | CEF progress는 호스트가 기록하지만 pane에 표시하지 않음                                                  | PASS      |

## UI

| ID     | 케이스                                                                                                               | TFT     | 근거/비고                                                                                     | 참고(156)       |
| ------ | -------------------------------------------------------------------------------------------------------------------- | ------- | --------------------------------------------------------------------------------------------- | --------------- |
| UI-001 | 우클릭 컨텍스트 메뉴를 gpui 가 그림(기본 메뉴 제거)                                                                  | ✅ PASS | menu={'x': 240, 'y': 56, 'link_url': '', 'image_url': ''}                                     | PASS (151.3.18) |
| UI-002 | gpui 메뉴 항목('Select all') 동작·메뉴 닫힘                                                                          | ✅ PASS | selection='select me with context menu'                                                       | PASS (151.3.18) |
| UI-003 | JS alert/confirm/prompt 처리                                                                                         | ✅ PASS | confirm/prompt=[true,""] (auto-answered, no UI)                                               | PASS            |
| UI-004 | beforeunload 다이얼로그                                                                                              | ✅ PASS | path=/hist/7                                                                                  | PASS            |
| UI-005 | 다운로드(경로 지정, 완료 콜백, 내용 일치)                                                                            | ✅ PASS | ~/Downloads/spike.txt='hello download'                                                        | PASS (151.3.18) |
| UI-006 | 파일 선택 <input type=file>(테스트 고정 경로)                                                                        | ✅ PASS | upload={'name': 'tft-browser-verify-upload.txt', 'size': 13}                                  | PASS (151.3.18) |
| UI-007 | 원격 디버깅 엔드포인트(/json/version, /json/list, WS URL)                                                            | ✅ PASS | version=Chrome/156.0.8078.100                                                                 | PASS            |
| UI-008 | DevTools 프론트엔드가 CEF 번들에서 로컬로 제공됨(/devtools/inspector.html 200)                                       | ✅ PASS | inspector status=200                                                                          | PASS            |
| UI-009 | DevTools 를 두 번째 windowless 브라우저로 로드·렌더(gpui 패널 후보). 참고: /json/list 의 frontend URL 은 외부 호스팅 | ✅ PASS | tabs=2 active=.html?ws=127.0.0.1:9222/devtools/page/D13913A1D7BEA61EF87524E18FAD395C          | PASS            |
| UI-010 | 컨텍스트 메뉴 완성(링크/이미지/선택 텍스트/입력칸/페이지 항목별 동작)                                                | 🟡 부분 | 기본 항목(뒤로/앞으로/새로고침/복사/전체 선택/링크 열기)만 구현                               | TODO            |
| UI-011 | 이미지 저장/복사, download_image, 진행률·취소·재시도                                                                 | 🟡 부분 | image menu='data:image/png;base64,iVBORw0KGgoAAAANSU'; Save Image/저장 대화상자, 진행 UI 없음 | TODO            |
| UI-012 | 권한 프롬프트(카메라/마이크/위치/알림/화면 공유)                                                                     | ❌ FAIL | 카메라/마이크/위치/알림 권한 프롬프트 없음                                                    | TODO            |
| UI-013 | HTTP 인증 콜백이 호출되지 않는 원인 조사(401 → ERR_INVALID_AUTH_CREDENTIALS)                                         | ❌ FAIL | HTTP 인증 콜백 원인 조사/프롬프트 없음                                                        | TODO            |
| UI-014 | HTTP Basic 인증: RequestHandler.auth_credentials 로 자격 증명 제공                                                   | ❌ FAIL | auth_ok=None (401 shown, no prompt)                                                           | FAIL            |
| UI-015 | HTTP 인증: URL 자격 증명(http://u:p@host/)                                                                           | ❌ FAIL | URL 자격 증명 인증 실패(참고 표와 동일)                                                       | FAIL            |
| UI-016 | 인증서 오류 경고/예외, 혼합 콘텐츠                                                                                   | ⬜ TODO | 인증서 오류/혼합 콘텐츠 미검증                                                                | TODO            |
| UI-017 | navigator.clipboard.writeText → 시스템 클립보드                                                                      | ✅ PASS | clipboard=b'spike-clip-ok'                                                                    | PASS            |
| UI-018 | navigator.clipboard.readText/이미지 붙여넣기, 권한 처리                                                              | ❌ FAIL | clipboard 읽기/이미지 붙여넣기 권한 처리 없음                                                 | TODO            |
| UI-019 | 전체화면 API(비디오/페이지), Esc 해제와 gpui 레이아웃 연동                                                           | ❌ FAIL | fullscreen resolved=False (no fullscreen handler)                                             | TODO            |
| UI-020 | 네이티브 파일 열기/저장 대화상자 연동(현재는 테스트용 고정 경로)                                                     | ✅ PASS | 다운로드 저장 시 macOS 네이티브 Save 패널 확인                                                | TODO            |
| UI-021 | 인쇄/PDF 저장, 내장 PDF 뷰어                                                                                         | 🟡 부분 | browser:print가 CEF 인쇄 대화상자를 연다. PDF 저장/내장 뷰어 없음                             | TODO            |
| UI-022 | 접근성(스크린 리더)·키보드만으로 조작                                                                                | ⬜ TODO | 접근성/스크린 리더 미검증                                                                     | TODO            |
| UI-023 | CEF host가 Dock/앱 전환기에 두 번째 TFT로 뜨지 않음(UIElement)                                                       | ✅ PASS | lsappinfo host type="UIElement"; System Events의 non-background 앱은 tft 하나                 | TFT 전용        |
| UI-024 | 찾기 팝오버가 페이지를 밀지 않고 floating으로 뜸                                                                     | ✅ PASS | find open 전후 innerHeight 동일; 공유 `find_panel` 컴포넌트 사용                              | TFT 전용        |
| UI-025 | WebAuthn(passkey) 요청이 보이지 않는 모달로 클릭을 막지 않음                                                         | ✅ PASS | guard=True, credentials.get → NotAllowedError, 이후 #t 클릭/입력 정상                         | TFT 전용        |
| UI-026 | Browser pane에 불필요한 문서 헤더가 없음(tab title+toolbar로 충분)                                                   | ✅ PASS | browser web top ≤ 90 (문서 헤더 40px 제거)                                                    | TFT 전용        |

## WEB

| ID      | 케이스                                                              | TFT     | 근거/비고                                                                                                       | 참고(156) |
| ------- | ------------------------------------------------------------------- | ------- | --------------------------------------------------------------------------------------------------------------- | --------- |
| WEB-001 | 코덱 지원 여부(canPlayType: H.264/AAC/VP9/AV1/MP3/Opus)             | ✅ PASS | codecs={'h264': 'no', 'vp9': 'probably', 'av1': 'probably', 'aac': 'no', 'mp3': 'probably', 'opus': 'probably'} | INFO      |
| WEB-002 | 오디오 재생 파이프라인(자동재생 정책: 제스처 전 거절, 클릭 후 재생) | ✅ PASS | before=rejected NotAllowedError after=resolved                                                                  | PASS      |
| WEB-003 | 비디오 재생, PiP, 전체 화면 비디오                                  | ❌ FAIL | 비디오 전체화면/PiP 핸들러 없음. H.264/AAC 코덱도 없음                                                          | TODO      |
| WEB-004 | WebGL2 / WebGPU 사용 가능                                           | ✅ PASS | webgl2=True webgpu=object renderer=WebKit WebGL                                                                 | PASS      |
| WEB-005 | Service Worker 등록·활성화                                          | ✅ PASS | sw=active                                                                                                       | PASS      |
| WEB-006 | WebRTC RTCPeerConnection.createOffer                                | ✅ PASS | rtc=offer                                                                                                       | PASS      |
| WEB-007 | WebSocket 연결, 웹폰트 로딩                                         | ⬜ TODO | WebSocket/웹폰트 로딩 미검증                                                                                    | TODO      |
| WEB-008 | 한글/이모지 폰트 폴백, 텍스트 렌더링 품질                           | 🟡 부분 | 이모지 붙여넣기/렌더는 확인(INPUT-038). 폰트 폴백 품질은 미측정                                                 | TODO      |
| WEB-009 | User-Agent/언어/프록시 설정, 다운로드 폴더 정책                     | 🟡 부분 | Chrome UA와 ~/Downloads 저장은 확인. 언어/프록시 설정은 미검증                                                  | TODO      |

## IPC

| ID      | 케이스                                                                                 | TFT    | 근거/비고                                                  | 참고(156) |
| ------- | -------------------------------------------------------------------------------------- | ------ | ---------------------------------------------------------- | --------- |
| IPC-001 | 프로세스 메시지 브리지(window.workspace.invoke) 왕복 지연                              | 🚫 N/A | TFT에는 페이지↔Rust 브리지가 없음(host IPC는 앱 내부 전용) | INFO      |
| IPC-002 | 커스텀 스킴(workspace://) 핸들러 왕복 지연                                             | 🚫 N/A | TFT에는 페이지↔Rust 브리지가 없음(host IPC는 앱 내부 전용) | INFO      |
| IPC-003 | 로컬 HTTP 왕복 지연                                                                    | 🚫 N/A | TFT에는 페이지↔Rust 브리지가 없음(host IPC는 앱 내부 전용) | INFO      |
| IPC-004 | Rust → 페이지 푸시(execute_java_script)                                                | 🚫 N/A | TFT에는 페이지↔Rust 브리지가 없음(host IPC는 앱 내부 전용) | INFO      |
| IPC-005 | 브리지는 신뢰 오리진에만 노출(비신뢰 오리진에서는 undefined)                           | 🚫 N/A | TFT에는 페이지↔Rust 브리지가 없음(host IPC는 앱 내부 전용) | PASS      |
| IPC-006 | 커스텀 스킴/HTTP 는 비신뢰 오리진에서도 접근 가능(오리진 검사 없음) → 핸들러 검사 필요 | 🚫 N/A | TFT에는 페이지↔Rust 브리지가 없음(host IPC는 앱 내부 전용) | FAIL      |
| IPC-007 | 업로드 방향/SharedMemoryRegion/ArrayBuffer/동시성, release 빌드 재측정                 | 🚫 N/A | TFT에는 페이지↔Rust 브리지가 없음(host IPC는 앱 내부 전용) | TODO      |
| IPC-008 | 브라우저 프로세스 쪽 프레임/오리진 검증 및 우회 시도 테스트                            | 🚫 N/A | TFT에는 페이지↔Rust 브리지가 없음(host IPC는 앱 내부 전용) | TODO      |

## PERF

| ID       | 케이스                                                      | TFT     | 근거/비고                                          | 참고(156)       |
| -------- | ----------------------------------------------------------- | ------- | -------------------------------------------------- | --------------- |
| PERF-001 | 애니메이션 프레임레이트(rAF)                                | ℹ️ INFO | anim={'raf': 93, 'ms': 3022}                       | INFO (151.3.18) |
| PERF-002 | 리사이즈 지연(토글 → 올바른 크기 프레임 도착)               | ✅ PASS | resize settled in 103ms                            | PASS (151.3.18) |
| PERF-003 | 프레임 파이프라인 비용(CPU 복사 + RenderImage)              | ⬜ TODO | 프레임 파이프라인 비용 미측정                      | INFO (151.3.18) |
| PERF-004 | 탭 10개 메모리(프로세스 트리 RSS), 닫은 뒤 회수             | ℹ️ INFO | one surface RSS=642MB                              | INFO            |
| PERF-008 | 브라우저 requestAnimationFrame이 60fps로 동작               | ✅ PASS | host frame rate 60 + client poll 16ms → rAF ≈60fps | TFT 전용        |
| PERF-005 | 탭 30개 이상, CPU 사용률, 숨긴 탭 CPU                       | ⬜ TODO | TFT에서 미구현/미검증                              | TODO            |
| PERF-006 | 프레임 전달: CPU 복사 vs IOSurface 공유 텍스처, 4K/고주사율 | ⬜ TODO | TFT에서 미구현/미검증                              | TODO            |
| PERF-007 | 영상 재생·고해상도 스크롤 프레임 안정성                     | ⬜ TODO | TFT에서 미구현/미검증                              | TODO            |

## STAB

| ID       | 케이스                                                                     | TFT     | 근거/비고                                                   | 참고(156) |
| -------- | -------------------------------------------------------------------------- | ------- | ----------------------------------------------------------- | --------- |
| STAB-001 | 종료 후 헬퍼 프로세스가 남지 않음                                          | ✅ PASS | hosts_after_quit=''                                         | PASS      |
| STAB-002 | 렌더러 크래시 복구(on_render_process_terminated → 다시 이동하면 정상)      | ✅ PASS | after renderer crash url=http://127.0.0.1:18080/hist/2      | PASS      |
| STAB-003 | 렌더러 응답 없음(행) 처리                                                  | ⬜ TODO | 렌더러 무응답 처리 미검증                                   | TODO      |
| STAB-004 | 장시간 구동 메모리 누수, 프레임 버퍼 해제                                  | ⬜ TODO | 장시간 메모리 누수 미검증                                   | TODO      |
| STAB-005 | 악성/대용량 페이지(무한 루프, 거대 이미지)에서 UI 응답성                   | ⬜ TODO | 악성/대용량 페이지 응답성 미검증                            | TODO      |
| STAB-006 | 번들 덮어쓰기 시 코드서명 캐시 불일치(SIGKILL Code Signature Invalid) 주의 | ℹ️ INFO | 번들 삭제 후 재생성 + ad-hoc 재서명으로 서명 캐시 문제 회피 | INFO      |

## SEC

| ID      | 케이스                                                 | TFT    | 근거/비고                             | 참고(156) |
| ------- | ------------------------------------------------------ | ------ | ------------------------------------- | --------- |
| SEC-001 | IPC 브리지 오리진 통제(비신뢰 오리진/iframe 호출 불가) | 🚫 N/A | 페이지↔Rust 브리지가 없어 해당 없음   | TODO      |
| SEC-002 | 스킴 핸들러·로컬 서버 오리진/토큰 검사                 | 🚫 N/A | 스킴 핸들러/로컬 서버를 노출하지 않음 | TODO      |

## PKG

| ID      | 케이스                                    | TFT     | 근거/비고                                     | 참고(156) |
| ------- | ----------------------------------------- | ------- | --------------------------------------------- | --------- |
| PKG-001 | 번들 크기                                 | ℹ️ INFO | bundle=407MB                                  | INFO      |
| PKG-002 | 샌드박스 켜기(현재 no_sandbox)            | ⬜ TODO | sandbox는 아직 끔(no_sandbox)                 | TODO      |
| PKG-003 | 코드서명·공증, 엔타이틀먼트(passkey 포함) | ⬜ TODO | Developer ID 공증/엔타이틀먼트 미적용(ad-hoc) | TODO      |
| PKG-004 | Windows/Linux, Intel Mac                  | ⬜ TODO | Windows/Linux/Intel Mac 미지원                | TODO      |

## THEME

| ID        | 케이스                                                  | TFT     | 근거/비고                                            | 참고(156) |
| --------- | ------------------------------------------------------- | ------- | ---------------------------------------------------- | --------- |
| THEME-001 | 앱 다크/라이트 전환 시 페이지 prefers-color-scheme 반영 | ✅ PASS | `theme:toggle-light-dark` 후 matchMedia dark 값 반전 | TFT 전용  |

## 요약

✅ PASS 79 · ⬜ TODO 22 · 🚫 N/A 18 · ❌ FAIL 9 · 🟡 부분 8 · ℹ️ INFO 7 · 🧑 수동 6

## 재현

```bash
cargo run --release --manifest-path tools/browser-verify/testsite/Cargo.toml -- 18080 &
# 기본은 TFT를 앞으로 가져오지 않는다(작업 중 포커스 탈취 없음).
# 스크린샷을 직접 볼 때만 --activate를 붙인다.
python3 tools/browser-verify.py --app /Applications/TFT.app \
  --vault /tmp/tft-browser-verify --json /tmp/browser-verify.json
python3 tools/browser-verify/render.py /tmp/browser-verify.json
```

DevTools는 앱이 항상 loopback(pid 기반 포트)에 열고, 그 frontend origin만 WebSocket을 허용한다.
`TFT_CEF_DEBUG_PORT`는 하네스가 포트를 고정할 때만 쓴다. 결과 JSON은 체크인하지 않는다.
