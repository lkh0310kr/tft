# ISSUE

Tags: `App`, `Text`, `Terminal`, `Browser`, `Canvas`, `Graph`, `ETC`, `Code`

- `App`: Stable
- `Text`: Stable
- `Terminal`: Stable
- `Browser`: Stable
- `Canvas`: Dev
- `Graph`: Dev
- `Web`: Dev
- `PWA`: Dev

## Desktop

1. `Text` Properties 안정화
2. `Text` Table 안정화
3. `Terminal` 껐다 켜도 세션 유지되도록
4. `Browser` 껐다 켜도 세션 유지되도록
5. `ETC` Radial Tree Explorer
6. `Code` Graph, Canvas, Editor 등 Feature 모듈화 고찰
7. 이미지 삽입 시 기본 저장 경로 설정 기능 - 모든 설정은 파일 기반으로 할까?
8. reopen해도 terminal session alive
9. `Graph` 파일 클릭했을때 file tree select 안되는 버그
10. `Graph` 리렌더링되서 state 초기화됨. (조건은 모르겠고 3~20s 마다 무작위로 됨.)
11. `Graph` node text를 보여주는 조건은? node size를 정하는 수식은?
12. `Text` bullet list가 계층적으로 많이 존재하는 markdown 파일에서 수정 시 100ms 가량 rendering이 raw로 표시됨
13. multi select -> move 가 안됨.
14. @crates/plugin-api/src/lib.rs 아니 중앙에서 graph, browser 코드가 있으면 안되지 이건 원칙인데. 코드베이스 검토
15. desktop이 왜 plugin을 구현하노 ㅜㅜ capability.rs

---

이 문서는 절대 AI가 편집하지 않는다.
