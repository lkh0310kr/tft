---
tags:
  - tft/meta
  - tft/plan
  - tft/architecture
---

# TFT Application Core 장기 아키텍처

> 상태: 장기 계획. 현재 진행 중인 10단계 작업은 이 계획의 초기 구간(약 2~3/10)에 해당합니다.
> 최종 수정: 2026-12-05

## 1. 목표

TFT의 애플리케이션 규칙과 상태 전이를 Rust의 공통 코어가 소유하고, 플랫폼별 런타임은 UI와
플랫폼 기능만 구현합니다. 같은 로직을 플랫폼마다 다시 작성하지 않는 것이 목표입니다.

지원 대상과 현재 상태:

| 플랫폼 | 런타임 | 상태 |
| --- | --- | --- |
| Desktop | GPUI (native Rust) | 현재 제품 |
| Web | GPUI WebAssembly (Rust) | 현재 제품 |
| iOS | SwiftUI + Rust core (UniFFI) | 장기 목표 |
| Android | Jetpack Compose + Rust core (UniFFI) | 장기 목표 |
| Web (native shell) | TypeScript + Rust core (WASM) | 검토 대상 |

현재 Web은 TypeScript가 아니라 Rust/GPUI WASM입니다. 장기적으로 TypeScript shell로 바꿀지,
GPUI WASM을 유지할지는 아직 결정하지 않았습니다. 어느 쪽이든 공유 대상은 UI가 아니라
Application Logic입니다.

## 2. 최종 구조

```text
                    Rust Application Core
               (domain + application rules)
                          │
             ┌────────────┼────────────┐
             │            │            │
           GPUI        UniFFI        WASM
             │            │            │
          Desktop     ┌───┴───┐     Web shell
                      │       │
                   SwiftUI  Compose
                      │       │
                     iOS   Android
```

코어는 다음을 소유합니다.

- Domain model과 불변 조건
- Workspace, tab, group, document의 상태 전이
- Intent/Event, Effect의 정의
- 저장, 충돌, 재시도, 닫기 같은 정책
- 호스트와 무관한 테스트

플랫폼 런타임은 다음을 소유합니다.

- UI와 UI 일시 상태 (focus, hover, scroll, 애니메이션)
- GPUI `Entity`/`View`/`Element` 또는 SwiftUI/Compose/TS 컴포넌트
- 파일시스템, 네트워크, Drive, OS API
- Effect 실행과 비동기 작업 수명

## 3. 핵심 결정

### 3.1 GPUI 런타임은 유지한다

GPUI의 `Entity`/`View`/`Element` 모델을 코어로 대체하지 않습니다. 코어는 GPU 렌더링,
포커스, 윈도우, IME, 에디터 버퍼의 소유자가 아닙니다.

### 3.2 Entity 내부의 결정만 순수하게 만든다

```text
GPUI Application
│
├── Workspace Entity
│   ├── Model
│   ├── Intent
│   ├── update()
│   └── Effects
│
├── Editor Entity
└── UI Components
```

호스트는 입력을 받아 사실(facts)을 모으고, 코어의 순수 전이를 호출하고, 반환된 효과를
실행합니다. `Render`는 상태를 element로 투영하는 GPUI의 기존 단계를 그대로 씁니다.

### 3.3 전역 Redux store를 만들지 않는다

단일 거대 store는 GPUI의 entity 단위 무효화를 selector 계층으로 재구현하게 만들고,
다중 창·popout·에디터 버퍼·포커스 수명과 충돌합니다. 코어 상태는 기능별 상태기계로
나누고, 호스트의 entity graph는 유지합니다.

### 3.4 에디터 버퍼는 호스트가 소유한다

에디터의 버퍼, 선택, IME, 스크롤, 폴드, 하이라이트는 고빈도·대용량 상태입니다.
키 입력마다 intent를 만들지 않고, 편집 디바운스·저장·탭 전환·로드 완료 같은 경계에서만
코어와 동기화합니다.

### 3.5 효과는 데이터, 실행은 호스트

효과는 “무엇을 해달라”만 담습니다. 재시도 여부, 충돌 처리, 닫기 차단 같은 정책은
코어가 결정합니다. 호스트는 효과를 실행하고 결과를 event로 되돌려줍니다.

### 3.6 코어는 GPUI에 의존하지 않는다

`crates/app`의 순수 로직과 domain/engine crate는 `gpui`를 import하지 않습니다.
GPUI 의존 코드는 `#[cfg(feature = "gpui-ui")]` 뒤나 호스트 crate에 둡니다.
`tools/layer-audit.py`가 이 방향을 검사합니다.

## 4. 데이터 흐름

```text
사용자 입력 / 플랫폼 이벤트
        │
        ▼
호스트가 사실(facts) 수집
        │
        ▼
core::update(state, intent, facts) -> (state', effects)
        │
        ├── 상태 변경
        └── 효과 목록
                │
                ▼
        호스트 Effect Executor
                │
                ▼
        파일 / 네트워크 / 윈도우 / 포커스
                │
                ▼
        완료 event (성공·충돌·실패)
                │
                └──────► update() 반복
```

규칙:

- 동기 상태 변경만 하는 intent는 효과를 반환하지 않습니다.
- 고빈도 입력(keystroke, mouse move, scroll)은 코어를 거치지 않습니다.
- 효과 완료는 “사실”만 담고, 정책 판단은 다시 코어가 합니다.
- 효과는 작은 workflow별 enum으로 나누고, 거대한 host trait로 만들지 않습니다.

## 5. 상태 소유권

| 관심사 | 소유자 | 비고 |
| --- | --- | --- |
| 탭, 그룹, 레이아웃, 닫힌 탭 기록 | Application Core | 직렬화 가능한 plain data |
| Quick switcher, settings, search, preview 상태 | Application Core | 호스트는 entity/effect만 |
| 에디터 버퍼, 선택, IME, 스크롤, 폴드 | 호스트 `Editor` entity | 경계에서만 스냅샷 |
| 문서 로드/저장 정책, generation, 충돌 | Application Core | 실제 I/O는 호스트 |
| 윈도우, popout, 포커스, z-order | 호스트 | OS/GPUI 수명 |
| 파일시스템, Drive, 네트워크, 클립보드 | 호스트 capability | Effect로 요청 |
| 애니메이션, hover, 드래그 중 임시 상태 | 호스트 UI | 코어에 두지 않음 |

“단일 진실”은 하나의 전역 atom이 아니라 **관심사별 소유권이 명확한 것**을 뜻합니다.
탭 구조는 코어, 편집 버퍼는 에디터, 저장된 텍스트는 vault/save 계층이 각각의 진실입니다.

## 6. Effect와 Capability Ports

코어가 정의하는 효과의 예:

```text
WorkspaceEffect   SyncGroup, FocusActiveTab, CloseGroupViews, Notify, PublishState
DocumentEffect    LoadText, WriteText, ReadBytes, ShowConflict, RetrySave
VaultEffect       CreateNote, CreateFolder, Rename, Delete
```

원칙:

- 효과는 경로, ID, 텍스트, revision 같은 데이터만 담습니다.
- `Entity`, `Window`, `FocusHandle`, `'static` 콜백을 코어 상태에 저장하지 않습니다.
- 호스트가 효과 실행 중 정책을 다시 결정하지 않습니다.
- 읽기 전용 capability가 꼭 필요할 때만 작은 trait를 쓰고, 광범위한 host trait는 피합니다.
- 효과 실행 결과는 `SaveFinished`, `TextLoaded`, `RenameFinished` 같은 event로 돌아옵니다.

## 7. 아키텍처 비교와 선택

| 아키텍처 | 핵심 역할 | TFT에서의 사용 |
| --- | --- | --- |
| Hexagonal | 코어와 외부 기술의 경계 | Effect/Adapter 경계 |
| Clean Architecture | 의존성 방향 통제 | 코어 ← 호스트 |
| Functional Core, Imperative Shell | 순수 로직과 부수 효과 분리 | 핵심 채택 |
| Elm Architecture | 상태 전이와 effect 흐름 | `update`/effect에만 부분 채택 |
| DDD | 도메인 개념과 규칙 모델링 | Workspace/Document domain |
| Crux | Rust core + native shell | 선택적 참고 사례, 필수 아님 |

최종 조합은 **Hexagonal Architecture + Functional Core, Imperative Shell + Elm의
update/effect 패턴**입니다. 전역 Elm 앱이 아니라, 호스트 entity 안쪽에 작은 순수
상태기계를 심는 방식입니다.

### Crux와의 관계

[Crux](https://github.com/redbadger/crux)는 Rust core가 Model/Event/Update/ViewModel/Effect를
소유하고 Swift/Kotlin/TypeScript shell이 UI와 Effect 실행을 맡는 구조입니다. TFT의 장기
방향과 개념적으로 겹치지만, **Crux 도입은 필수가 아닙니다.**

현실적인 판단:

- 현재 호스트는 GPUI(native Rust)와 GPUI WASM이라 Crux의 bridge/FFI 계층이 주는 이득이
  거의 없습니다.
- 미래의 SwiftUI/Compose shell은 UniFFI만으로도 Rust core를 공유할 수 있습니다.
- Crux는 자체 API, async/effect 모델, ViewModel 직렬화 규칙을 요구합니다. TFT의
  Workspace/Document 모델을 Crux 타입에 맞추는 비용이 이득보다 클 수 있습니다.
- 따라서 지금은 **패턴만 참고**하고, Stage 4에서 실제 다중 플랫폼 shell 요구가 생겼을 때
  UniFFI 직접 연결과 Crux 도입을 비용/이득으로 다시 비교합니다.
- Crux를 쓰지 않더라도 Model/Event/Update/Effect라는 우리 경계는 그대로 유지합니다.
  Crux는 이 경계를 구현하는 후보 중 하나일 뿐입니다.

## 8. 장기 로드맵

현재의 10단계 계획은 이 로드맵의 초기 구간입니다. 아래 단계는 고정된 일정이 아니라
의존성 순서입니다.

### Stage 1 — GPUI 하이브리드 (현재, 약 2~3/10)

- GPUI entity/view/element 런타임 유지
- 공유 상태(`WorkspaceState`)와 순수 전이 도입
- Web/Desktop 동작 차이와 데이터 유실 경로 제거
- 공유 상태: tabs, groups, closed tabs, quick switcher, settings, search, preview
- Gate: `cargo test --workspace`, wasm/clippy, layer/parity audit

멀티플랫폼은 유력한 방향이지만 Stage 1에서는 FFI/WASM 경계를 서두르지 않습니다. 대신
코어 모듈이 GPUI에 의존하지 않고, 호스트가 사실과 효과만 주고받도록 유지해 나중에
빠르게 이식할 수 있는 형태를 만듭니다.

현재 tactical plan(Phase 0~4)은 이 단계의 세부 계획입니다.

### Stage 2 — Application Logic 분리

- `crates/app`에서 GPUI 의존 로직을 호스트로 밀어내고 순수 모듈 경계를 확립
- WorkspaceModel/TabGroup/문서 정책을 호스트 런타임과 분리
- Desktop도 `WorkspaceState`/`WorkspaceModel`을 사용하도록 이관 (완료)
- tab 수명주기(닫기/되돌리기/핀/그룹 활성화)를 `Intent`/`Effect`로 정의
- 두 호스트가 같은 `workspace_session::apply`와 effect executor를 사용
- 순수 전이 테스트를 호스트 없이 실행

### Stage 3 — Effect Executor와 Capability Ports

- 파일, 네트워크, Drive, 윈도우, 포커스, 타이머를 effect executor로 분리
- 비동기 완료를 event로 되먹이는 표준 경로
- 다중 창/popout을 코어 상태에 어떻게 표현할지 확정
- 호스트별 adapter는 얇게 유지

### Stage 4 — 멀티플랫폼 경계

- UniFFI로 Swift/Kotlin에 코어 노출
- WASM으로 TypeScript shell에 코어 노출 (Web을 TS로 전환할 경우)
- 직렬화 가능한 Model/Event/Effect/ViewModel 경계 정의
- 플랫폼별 저장소·인증·파일 접근 adapter
- 이 단계에서 Crux 도입 여부를 실제 요구와 비용으로 재평가 (기본값은 미도입)

### Stage 5 — Native shells

- SwiftUI/Compose/TypeScript shell이 같은 코어를 소비
- GPUI는 Desktop shell 중 하나로 유지
- 플랫폼별 기능 차이는 plugin/command 지원 집합으로 표현
- 공통 UI는 각 플랫폼의 디자인 시스템으로 다시 구현

### Stage 6 — Plugin 경계 정리

- graph/canvas/terminal/browser 같은 플랫폼 전용 기능의 경계 유지
- Web에는 없는 기능을 억지로 동일화하지 않음
- 공유 대상은 기능 집합이 아니라 Application Logic과 계약

## 9. 현재 구현 지도 (2026-12-05)

공유 코어 후보:

- `crates/app/src/workspace_state.rs` — workspace 상태의 단일 소유자 (Desktop/Web 적용)
- `crates/app/src/workspace_session.rs` — workspace intent/effect: tab navigation, close, undo, pin, group activation. 두 호스트가 같은 executor를 사용
- `crates/app/src/tab_lifecycle.rs` — tab close/undo/close-all, group close 정책
- `crates/app/src/save_queue.rs` — 저장 generation과 in-flight/pending 큐
- `crates/app/src/save_session.rs` — dirty 스냅샷, 저장 결과, 최신 스냅샷 재시도,
  close-after-save 정책 (Web 적용)
- `crates/app/src/document_load.rs` — lazy 본문 요청/도착 상태. 빈 placeholder를
  loaded로 착각하지 않게 한다 (Web 적용)
- `crates/app/src/quick_switcher.rs`, `settings_ui.rs`, `search_results.rs`,
  `page_preview.rs` — 공유 상태와 UI 조각
- `crates/workspace-model`, `crates/text`, `crates/cache`, `crates/search` — GPUI 비의존 엔진

호스트:

- `apps/desktop` — GPUI entity와 플랫폼 경계
- `apps/web` — GPUI WASM 호스트
- `crates/app`은 host/UI crate에 의존하지 않음 (`tools/layer-audit.py`)

현재 남은 큰 구조 작업:

- 그룹/popout 닫기와 레이아웃 변경의 effect 경계 (현재 호스트가 layout/window를 소유)
- Web `activate_group` 경로도 intent로 통일 (현재는 모델 전이만 직접 호출)
- Desktop save/quit 경로의 `SaveSession` 적용 (현재는 `WriteOutcome`만 공유)
- Desktop SettingsView의 로컬 UI 상태 정리 (설정 창 자체 상태라 의도적으로 분리된 부분)
- 웹 전용 lazy vault와 Drive load의 코어 정책 분리

## 10. 열린 결정

- Crux를 직접 도입할지, 패턴만 참고할지 — 기본값은 패턴 참고, Stage 4에서 재평가
- Web을 GPUI WASM으로 유지할지, TypeScript shell로 전환할지
- Workspace/Editor/Document/Project 상태의 최종 소유권 분할
- 다중 창과 popout을 코어에서 어떤 ID/레이아웃 모델로 표현할지
- Application Model과 UI ViewModel을 어느 시점에 분리할지
- Effect 실행과 비동기 완료 event의 표준 API
- WASM core와 브라우저 저장소(IndexedDB/Drive)의 연결 방식
- iOS/Android에서 editor를 native로 둘지, 공유 text engine을 어디까지 쓸지

## 11. 원칙 요약

1. 런타임과 소유권은 GPUI(또는 각 플랫폼) 정석대로 둔다.
2. 결정과 정책은 Rust 코어의 순수 전이로 모은다.
3. 에디터 버퍼와 UI 일시 상태는 호스트가 소유한다.
4. 효과는 데이터로 표현하고, 실행은 호스트가 맡는다.
5. 효과 완료는 사실로 돌아오고, 판단은 코어가 다시 한다.
6. 전역 store를 만들지 않는다. 기능별 상태기계를 쓴다.
7. 공유 대상은 UI가 아니라 Application Logic이다.
8. 플랫폼 전용 기능은 억지로 동일화하지 않는다.

**Rust owns application logic. Each platform owns its runtime, UI, and platform-specific
capabilities.**
