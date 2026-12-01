# ISSUE

Tags: [Workspace], [TreeView], [Markdown], [Terminal], [Browser], [Canvas], [Graph], [ETC], [Code]

- [Workspace]: Stable
- [TreeView]: Stable
- [Markdown]: Stable
- [Terminal]: Stable
- [Browser]: Stable
- [Canvas]: Stable
- [Graph]: Dev
- [Web]: Dev
- [PWA]: Dev

## Desktop

1. [Markdown] Properties 안정화
2. [Markdown] Table 안정화
3. [Graph] Graph View
4. [Canvas] Canvas
5. [Terminal] 껐다 켜도 세션 유지되도록
6. [ETC] Radial Tree Explorer
7. 램이 80기가로 폭주하는 현상 발견

---

## Web

2. [Workspace] 모바일용 반응형 UI 구현
3. [Code] refactor web module

## PWA (iOS)

iOS는 Safari 탭이 아니라 Home Screen에 추가한 PWA(standalone)로 사용합니다.

1. ~~Markdown Editor 클릭 시 Keyboard 입력창 떴다가 바로 사라짐~~ — GPUI Web의 hidden `<input>`이
   touch 기본 동작에서 포커스를 잃어 키보드가 닫히던 문제. `apps/web/patches/gpui-web-mobile-keyboard.patch`가
   editable 탭의 `pointerup`에서만 키보드를 열고 `touchend` 기본 동작을 취소합니다.
   `apps/web/tests/test_mobile_keyboard.py`가 Chrome touch 에뮬레이션으로 DOM 계약을 검증하며,
   실기기 iOS PWA 확인이 남아 있습니다.
