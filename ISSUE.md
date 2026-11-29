# ISSUE

Tags: [Workspace], [TreeView], [Markdown], [Terminal], [Browser], [Canvas], [Graph], [ETC], [Code]

1. [Workspace] 초반에 Indexing 화면 없애고 Intellij, Vscode 처럼 Background에서 Indexing하도록. 즉각적 로딩을 위해.
2. [Markdown] Properties 안정화
3. [Markdown] Table 안정화
4. [Graph] Graph View
5. [Canvas] Canvas
6. [Browser] Browser 구현 기획 (포팅)
7. [Terminal] 껐다 켜도 세션 유지되도록
8. [ETC] Radial Tree Explorer

---

## Browser

1. [x] `Cmd+A/C/X/V/Z` 페이지 전달 (포커스 루트에 키 리스너)
2. [x] 키바인딩: `Cmd+Shift+B`, `Cmd+L`, `Cmd+R`, `Cmd+[`/`Cmd+]`
3. [x] 찾기: `Cmd+F`, `Cmd+G`/`Shift+Cmd+G`, 결과 개수, Escape 닫기
4. [x] 페이지 줌: `Cmd+=`/`Cmd+-`/`Cmd+0` (창 줌과 분리)
5. [x] 커서 모양: 링크/텍스트/기본 커서를 CEF에서 따라가기
6. [x] 우클릭 컨텍스트 메뉴: 뒤로/앞으로/새로고침/복사/전체 선택/링크 열기
7. [x] `<select>` 드롭다운 surface 표시
8. [x] `window.open`/`target=_blank` 팝업 surface 표시 (OAuth 팝업)
9. [x] 다운로드: `~/Downloads` 저장
10. [ ] 다운로드 진행/완료 표시
11. [x] 파일 업로드 `<input type=file>` 네이티브 대화상자
12. [ ] JS alert/confirm/prompt UI
13. [ ] HTTP 인증 프롬프트
14. [x] 탭별 히스토리/스크롤 (host CEF browser per workspace tab)
15. [x] DevTools panel (`browser:devtools`)
16. [x] 저장 대화상자 (다운로드/이미지)
17. [x] 인쇄 (`browser:print`)
18. [ ] PDF 저장, 페이지 저장
19. [x] `mailto:`/`tel:` 외부 앱 연결
20. [ ] HTML5 전체화면, 권한 요청
21. [ ] 파비콘, 로딩 진행률, 보안 표시, 주소창 자동완성/방문기록
22. [x] `Cmd+클릭` 새 탭
23. [ ] 드래그 앤 드롭, 가운데 클릭, 마우스 뒤로·앞으로 버튼
24. [x] workspace-rust CEF 검증표 149케이스 대조 (`docs/BrowserVerification.md`, `tools/browser-verify.py`)

---

## Web

1. [Markdown] Table 렌더링 구현 및 실제 브라우저 스크린샷 검증
2. [Workspace] Splited pane일때 Split, X icon button 삭제. X버튼 눌러서 pane 닫으면 닫히도록 따로 x버튼이 중복적으로 있는게아니라.
3. [TreeView] item 우클릭 시 Native Browser Menu Context도 뜨는 문제 해결가능?
4. [TreeView] 질문. Release in Navigation 기능이 뭐지? 눌러도 작동을 안 하는데
5. [TreeView] Reveal in Navigation 밑에 divider가 두 개임.
6. [Workspace] 모바일용 반응형 UI 구현
7. [Code] refactor web module
