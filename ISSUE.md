# ISSUE

Tags: [Workspace], [TreeView], [Markdown], [Terminal], [Browser], [Canvas], [Graph], [ETC], [Code]

1. [Markdown] Properties 안정화
2. [Markdown] Table 안정화
3. [Graph] Graph View
4. [Canvas] Canvas
5. [Browser] Browser 구현 기획 (포팅)
6. [Terminal] 껐다 켜도 세션 유지되도록
7. [ETC] Radial Tree Explorer

---

## Browser

1. [x] 다운로드 진행/완료 표시 (취소/닫기 포함)
2. [x] JS alert/confirm/prompt GPUI 모달
3. [x] HTTP 인증 프롬프트 (401 fallback 재시도)
4. [x] PDF 저장 (`browser:save-pdf`, `Mod+Shift+S`)
5. [ ] 페이지 HTML 저장
6. [ ] HTML5 전체화면 (CEF OSR이 fullscreen 콜백을 주지 않음)
7. [ ] 권한 프롬프트 엔진 연동 (GPUI 모달은 구현, CEF 요청 발생 확인 필요)
8. [x] 로딩 진행률, 보안 표시, 주소창 자동완성/방문기록
9. [ ] 파비콘
10. [x] 외부 파일 드래그&드롭
11. [x] 마우스 뒤로/앞으로 버튼
12. [ ] 가운데 클릭 새 탭

---

## Web

2. [Workspace] Splited pane일때 Split, X icon button 삭제. X버튼 눌러서 pane 닫으면 닫히도록 따로 x버튼이 중복적으로 있는게아니라.
3. [x] [TreeView] item 우클릭 시 Native Browser Menu Context도 뜨는 문제 해결
4. [TreeView] 질문. Release in Navigation 기능이 뭐지? 눌러도 작동을 안 하는데
5. [TreeView] Reveal in Navigation 밑에 divider가 두 개임.
6. [Workspace] 모바일용 반응형 UI 구현
7. [Code] refactor web module
