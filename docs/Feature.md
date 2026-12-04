# TFT 프로젝트 명세

TFT는 Markdown 노트를 Vault에서 직접 다루는 Rust/GPUI 기반 지식 관리 앱입니다.
이 문서는 프로젝트가 구현하는 동작의 기준을 정의합니다. 이 명세와 관측된 동작이 다르면 관측을 우선하고 명세를 수정합니다.

## 1. 저장소 구조

```
apps/desktop        GPUI Desktop 앱
apps/desktop/cli    Desktop 인자/URI 처리와 단일 창 전달 (gpui-free)
apps/desktop/control Desktop control socket wire protocol/client (gpui-free)
apps/web            GPUI WebAssembly 앱
assets              아이콘과 폰트
crates/app          공유 application state/use case 및 WASM 호환 서비스
crates/audio        미디어 재생: 오디오 디코딩/재생, 비디오 헤더
crates/bench        합성 Vault 생성기, metadata 색인 시간 측정
crates/browser      Browser pane 상태와 주소창 입력 (엔진 비종속)
crates/browser-cef  TFT CEF host 프로세스용 GPUI client
crates/cache        CachedMetadata와 vault-wide link index/resolver
crates/canvas       Canvas viewport/geometry/hit-test/edit model
crates/cef-host     CEF host process
crates/commands     command ID, registry, 기본 hotkey
crates/domain       정본 VaultData 그래프, domain 식별자와 불변 조건
crates/drive-web    Google Drive browser adapter for web platform
crates/export       PDF 내보내기 (krilla), 이미지 내보내기 (tiny-skia)
crates/formats      디스크 형식: file kind, .tft config, JSON Canvas, Bases YAML
crates/graph        Graph document(.graph), vault graph data, force layout, tuning
crates/highlight    Prism tokenizer와 85개 언어 grammar
crates/markdown     CommonMark + GFM + TFT Markdown 확장, byte span을 포함한 단일 tree
crates/math         RaTeX 기반 TeX 조판 (KaTeX 호환)
crates/mermaid      Mermaid layout (engine: limu)
crates/paste        첨부 파일명, text/uri-list 디코딩
crates/pdf          PDF 페이지, outline, text, #page= 하위 경로 (hayro)
crates/radial-tree-explorer  radial focus tree engine과 GPUI renderer
crates/search       query 문법, matcher, fuzzy search, 제외 규칙
crates/suggest      completion trigger, 후보, 확정된 link 문자열
crates/terminal     Terminal pane: alacritty_terminal grid, portable-pty shell, GPUI view (native)
crates/text         Editor text model
crates/vault        Scan vault, 파일 종류, .tft 읽기/쓰기
```

`app`, `domain`, `markdown`, `formats`, `cache`, `text`, `search`, `suggest`, `canvas`, `graph`, `commands`, `highlight`, `paste`, `pdf`, `math`, `mermaid`, `export`, `drive-web`는 `wasm32-unknown-unknown`으로 빌드됩니다. 해당 경로는 `cargo wasm-check`로 검사합니다.
`vault`, `audio`, `terminal`, `browser`, `browser-cef`, `cef-host`, `bench`, `apps/desktop`, `desktop-cli`, `desktop-control`은 native 환경을 대상으로 합니다. Web 앱은 동일한 순수 crate를 사용합니다.

브라우저 뷰포트 안에서 동일한 `crates/app`의 design token과 치수, file tree, tab group, 실시간 렌더링 Editing, Editor 동작을 사용합니다. 브라우저 UI만 피할 수 없는 차이입니다. 공유 UI 데이터는 `crates/app`에 두고, DOM widget은 같은 명세를 따르는 두 번째 구현체이지 별개의 제품이 아닙니다.

**모듈 제약**

- **공유 crate에서 네이티브 플랫폼 API를 사용하지 않습니다.** GPUI 앱 진입점은 `apps/desktop`과 `apps/web`에 둡니다. `crates/app`과 `crates/domain`은 window에 종속되지 않으며 플랫폼 runner 없이 테스트할 수 있어야 합니다.
- **공통 동작과 UI는 `crates/app`에 모읍니다.** Desktop과 Web이 같은 의미로 쓰는 상태 전이, 화면 조각, command와 사용자 동작은 `crates/app`(필요하면 `crates/domain`)에 두고, 각 host는 창·파일시스템·브라우저·Drive 같은 플랫폼 경계와 callback/event 연결만 제공합니다. 같은 UI나 전이를 호스트별로 복사하지 않으며, 새 차이가 생기면 먼저 공유 경계로 옮길 수 있는지 확인합니다.

## 2. Vault와 설정

- Vault는 폴더입니다. `.tft/`이 있으면 읽고, 없으면 기본값을 사용합니다.
- 모델링한 config 파일의 알 수 없는 key를 모두 보존합니다. 설정을 쓸 때는 해당 동작으로 바뀐 key만 수정합니다.
- 모델링 대상 파일: `app.json`, `appearance.json`, `workspace.json`, `hotkeys.json`, `types.json`, `switcher.json`, `page-preview.json`, `canvas.json`.
- `app.json`의 `userIgnoreFilters`로 폴더·파일을 제외합니다. 항목은 대소문자를 무시하는 경로 prefix(`Archive/`) 또는 `/regex/`이고, Search·Graph·unlinked mentions·tag pane에서 빠지며 switcher에서는 뒤로 밀립니다. Files 트리에는 그대로 보입니다.
- `workspace.json`은 탭/분할 트리를 기록합니다. `"stacked": true`인 group은 가로 탭으로 읽고, 다음 저장 때 해당 key를 제거합니다.
- Theme은 dark/light 두 팔레트로 고정합니다. `theme.css`, community theme, snippet, accent, font, app icon 사용자 지정은 지원하지 않습니다. Appearance 페이지는 Light/Dark/System만 제공합니다.

## 3. 앱 셸

- 기본은 frameless window이며 TFT 자체 title row, window button, 창 이동/확대, window menu를 사용합니다. `--frame native`를 지정하면 Desktop의 native frame을 사용합니다.
- 왼쪽 **Sidebar**에는 **Files** 패널이 있고, 그 안의 트리를 **File tree**라고 부릅니다. Sidebar 아래의 Vault profile 영역은 **Sidebar footer**입니다. 앱 전체 하단 바나 status bar는 없습니다. 선택적 **Radial tree** 뷰가 있습니다.
- 메인 영역은 가로 스크롤이 가능한 tab strip과 새 탭 버튼, tab-list 메뉴로 구성합니다. 탭을 오른쪽/아래로 분할하고, 드래그하고, 고정하고, 별도 창으로 분리하고, `workspace.json`에서 복원할 수 있습니다. stacked tab은 지원하지 않으며 모든 group은 가로 탭입니다.
- **Files**는 폴더별 펼치기/접기와 파일 탐색을 제공합니다.
- Settings
- Notice
  - 잠시 표시됩니다.
- Search Tab
  - Search all files
  - Command: Mod + Shift + F

## 4. 앱의 핵심 기능

TFT의 메인 영역은 노트와 보조 뷰를 탭으로 보여 줍니다. 각 뷰의 목표는 Obsidian에서 하던 작업을 더 단순한 셸에서 끊김 없이 하는 것입니다.

### Files — File tree

Vault의 파일을 빠르게 찾고, 열고, 정리합니다. Sidebar의 Files 패널이며, 본문은 File tree입니다.

- 폴더 펼치기/접기, 키보드 탐색, 행에서 바로 이름 변경.
- 행 클릭은 선택, `Shift`+클릭/`Shift`+↑↓는 범위 선택, `Mod`+클릭은 선택 토글, `Mod+A`는 전체 선택입니다.
- 선택한 행에서 `Enter`/`F2`는 이름 변경, `Mod+Enter`는 파일 열기/폴더 펼치기입니다.
- 여러 행을 선택한 뒤 `Move to...`를 고르면 선택한 항목을 한 번에 옮깁니다.
- 파일·폴더·빈 영역 우클릭 메뉴는 같은 항목을 공유하고, 지금 대상에 쓸 수 없는 항목은 흐리게 표시합니다.
- New note/New folder/New canvas/New Graph와 Search in folder는 선택한 파일의 부모 폴더에서 실행됩니다.
- drag/drop으로 파일을 옮깁니다.

### Search — 메인 영역 검색

Vault 전체에서 내용·경로·태그·속성을 한 번에 찾습니다. Search는 Sidebar가 아니라 메인 영역 탭입니다.

- `Mod+Shift+F`로 Search 탭을 엽니다.
- `path:`, `file:`, `tag:`, `line:`, `section:`, `block:`, `task:`, regex, 대소문자/설명 옵션을 조합할 수 있습니다.
- 결과는 파일별로 묶이고 일치 부분이 강조됩니다. Copy search results로 결과를 복사합니다.
- 결과를 열어도 Search 탭은 유지됩니다.

### Quick switcher

손을 키보드에 둔 채 원하는 노트로 이동합니다.

- `Mod+P`(macOS `Cmd+P`).
- 파일 이름과 alias를 fuzzy 검색합니다.
- 없는 파일은 만들지 않습니다. "Not created yet" 대상에서 Enter를 눌러도 새 파일이 생기지 않습니다.

### Command palette

**목표**: 메뉴를 찾지 않고 필요한 명령을 실행합니다.

- `Mod+Shift+P`(macOS `Cmd+Shift+P`).
- 지금 실행할 수 있는 명령만 fuzzy 검색합니다.
- 빈 query에서는 이 세션에서 최근 실행한 명령부터 보여 주고, 각 행에 hotkey를 표시합니다.
- Slash commands popup과 같은 명령 목록을 씁니다.

### Terminal

**목표**: 노트를 보면서 셸과 AI 에이전트를 함께 사용합니다.

- `terminal:open`으로 탭을 열면 Vault root에서 login shell이 시작됩니다.
- 탭마다 별도 셸 세션이고, 탭을 닫으면 그 셸도 종료됩니다.
- VTE/ANSI, 16/256/24-bit 색, 커서 모양(block/beam/underline/hollow, blink), 스크롤백, 마우스 선택, 복사/붙여넣기, IME를 지원합니다.
- `Cmd+F`로 스크롤백을 검색하고, Cmd+클릭으로 링크를 엽니다.
- Kitty keyboard protocol, 애플리케이션 마우스 리포트(SGR/X10), OSC 8 링크, OSC 7 작업 디렉터리, OSC 0/2 탭 제목을 지원합니다.
- macOS 키는 Terminal.app/Zed를 따릅니다: `Cmd+←/→` 줄 시작/끝, `Option+←/→` 단어 이동, `Option+Backspace` 단어 삭제 등.
- 입력·붙여넣기·키 입력은 스크롤을 맨 아래로 되돌립니다.
- Terminal에 포커스가 있는 동안에는 편집/Graph 전환이 탭을 대체하지 않습니다.

### Graph View

**목표**: 노트 사이의 연결을 한눈에 보고 탐색합니다.

- Graph는 항상 `.graph` 파일입니다. `.tft/graph.json`은 읽지도 쓰지도 않습니다.
- `.graph` 파일이 놓인 폴더가 Graph의 root입니다. Vault root의 파일은 Vault 전체를, `Projects/Map.graph`는 `Projects/`만 보여 줍니다.
- Files의 context menu에서 **New Graph**를 고르면 그 행의 폴더에 `Graph.graph`를 만들고 엽니다. 이미 있는 `.graph` 파일을 열면 그 파일의 설정으로 뷰가 시작되고, 패널의 변경은 같은 파일에 다시 씁니다.
- filter, group, display, force로 표시를 조정합니다.
- local graph는 없습니다.
- 존재하지 않는 노트로 가는 링크는 노드로 만들지 않습니다.
- `graph:open`은 Vault의 첫 `.graph` 파일을 열고, 없으면 root에 `Graph.graph`를 만듭니다.
- Graph는 force graph만 보여 줍니다. 폴더 중심 탐색은 독립된 Radial tree 뷰입니다.

### Radial tree

- `.radial-tree` 파일이 하나의 저장된 뷰입니다.
- `radial-tree:open`은 Vault의 첫 `.radial-tree` 파일을 열고, 없으면 root에 `Radial tree.radial-tree`를 만듭니다.
- 뷰는 Vault의 폴더와 Markdown 노트를 방사형 트리로 그립니다.
- Graph와 문서·플러그인·단축키를 공유하지 않습니다.

### Canvas — 자유 배치

**목표**: 노트·이미지·PDF를 공간에 배치해 사고를 정리합니다.

- 이동/확대/선택/크기 조절, note/image/PDF card, label이 있는 edge, group, 정렬, undo.
- `.canvas`로 저장합니다.

### PDF — 문서 읽기

**목표**: Vault 안의 PDF를 앱에서 바로 읽고 인용합니다.

- 페이지 렌더링, toolbar, thumbnail, 검색, text 선택, spread.
- `![[x.pdf]]` embed와 `#page=` 링크를 지원합니다.

### Media — 오디오/비디오

**목표**: Vault에 첨부한 미디어를 앱 안에서 재생합니다.

- 오디오 재생과 비디오 header를 제공합니다.

### Math / Mermaid / Export

- **Math** — KaTeX 호환 display·inline 수식.
- **Mermaid** — diagram을 배치하고 그립니다.
- **Export** — PDF와 Canvas 이미지로 내보냅니다.

## 5. Markdown

모듈: `tft-markdown`

Markdown Specification:

- CommonMark
- GitHub Flavored Markdown
- Custom Markdown

- Embed·hover preview·이미지 표시: tree를 HTML로 렌더링
  - 회귀 기준: `crates/markdown/tests/corpus`의 측정 결과

## 6. Editor - Editing Mode

모듈: `tft-text`

- Find/replace, multiple cursor, 괄호와 Markdown 문법 자동 완성, 스마트 목록 이어쓰기, 폭 4의 tab 들여쓰기, 읽기 편한 줄 길이, heading/list 접기 기능을 제공합니다. 줄 번호는 끄고 들여쓰기 가이드는 켭니다. 오른쪽에서 왼쪽으로 쓰는 텍스트는 기본 비활성화합니다.
- Table: 셀 편집, 행/열 명령, 정렬, 드래그 handle을 제공합니다.
- Property는 노트 상단에 표시되는 편집 가능한 typed table입니다. 편집할 때 변경된 줄만 다시 씁니다. YAML type은 `types.json`에 저장합니다.
- 이름 변경/이동/복사 시 위에 정의한 shortest-path, wikilink, 업데이트 전 확인 규칙에 따라 link를 수정합니다.
- 자동 완성: `[[`, `![[`, `#`, slash command를 입력하면 파일, alias, heading, tag, block reference를 제안합니다.
- Paste/drop: 파일과 clipboard 이미지는 Vault root에 첨부 파일로 저장합니다.

## 7. 명령, 단축키, 자동화

### Command ID

- TFT command ID가 API입니다.
- `hotkeys.json`의 사용자 지정 binding은 기본 binding을 덮어쓰되, 파일은 원문 그대로 보존합니다.
- 제거된 기능의 command ID는 목록에서 제외합니다.

### Modifier 정책

`hotkeys.json`과 command 데이터는 `Mod`, `Ctrl`, `Alt`, `Shift`, `Meta` 표기를 씁니다.

- `Mod` = macOS `Cmd`, Windows/Linux `Ctrl`. 런타임 binding은 `crates/app/src/keymap.rs`에서 GPUI `secondary`로만 겁니다.
- 리터럴 `Ctrl`은 플랫폼과 무관하게 Ctrl인 키에만 남깁니다: `Ctrl+Tab`, `Ctrl+PageUp`, `Ctrl+PageDown`, 제안 팝업 `Ctrl+N`/`Ctrl+P`, 입력 필드 `Ctrl+E`/`Ctrl+U`.
- 단어 이동/삭제: macOS `Option`, 그 외 `Ctrl`.
- 줄 끝: `Home`/`End`, macOS `Cmd+←/→`.
- 문서 끝: macOS `Cmd+↑/↓`, 그 외 `Ctrl+Home`/`Ctrl+End`.
- wasm은 브라우저 OS를 알 수 없으므로 `Mod`를 `Cmd` 표기로도 함께 바인딩합니다.

### Command 목록

- 유지: `app:open-settings`, `workspace:new-tab`, 분할/포커스/탭 명령, 파일 작업, Editor 서식/표 명령, 검색/빠른 전환/Graph/Canvas/PDF 명령.
- Terminal 전용: `terminal:open`, `terminal:new`, `terminal:toggle`, `terminal:close`, `terminal:rename` (Obsidian에 없는 기능). Command Palette와 slash popup에 나열됩니다.
  - `terminal:new` — 새 탭과 새 세션.
  - `terminal:toggle` — Terminal 탭을 숨기거나(`Ctrl+backtick`) 새 세션을 엽니다.
  - `terminal:close` — 셸을 끝내고 탭을 닫습니다.
  - `terminal:rename` — 프롬프트에서 탭 이름을 고정합니다. 빈 이름은 셸 제목으로 돌아갑니다.
  - `Ctrl+Shift+backtick` — 새 세션.
  - Terminal 포커스에서는 `Cmd+F` 검색, `Cmd+K` clear가 Workspace의 같은 단축키보다 우선합니다.
  - 세션은 탭을 닫거나 앱이 종료되거나 vault를 바꿀 때 자식 셸과 함께 정리됩니다.
- 숨김: 탭 번호 이동(`workspace:goto-tab-*`), 표 편집(`editor:table-*`), 분할 포커스(`editor:focus-*`)는 기능과 단축키는 유지하되 command palette와 slash popup 목록에서는 숨깁니다(`PALETTE_HIDDEN`).

### CLI와 control socket

- CLI는 Vault, Vault 내 파일, `tft://` URI를 받을 수 있습니다.
- Vault 하나당 창 하나를 쓰며, 두 번째 실행은 기존 프로세스에 요청을 전달합니다.
- `--control <socket>`은 상태, 열기, mode, key, mouse, 파일, command, 종료를 다루는 newline-delimited JSON control socket을 노출합니다. 모든 플랫폼에서 Unix domain socket을 씁니다.
- 녹화도 이 인터페이스로 수행합니다.
- `apps/desktop/control`이 wire protocol과 client, `apps/desktop/src/control_server.rs`가 server입니다.

## 8. 테스트와 호환성

- `cargo test --workspace`는 unit, corpus, integration test를 실행합니다.
- Parser 회귀 기준: CommonMark 예제 652개와 1000개 노트 rendering corpus.
- Writer 회귀 기준: `TFT_ROUNDTRIP_VAULT=<vault> cargo test -p text --test writer_roundtrip`은 모든 노트를 열고 byte 단위로 동일하게 다시 저장하며 CRLF/BOM/frontmatter 사례도 검사합니다.
- `crates/*/tests/data`의 format fixture는 측정한 byte를 보관합니다. 정규화하지 마세요.
- 앱과 library는 Linux, Windows, macOS에서 빌드합니다. gpui는 Zed release commit으로 고정되어 있으며 버전을 올리기 전에 실제 GPU에서 검증해야 합니다.
