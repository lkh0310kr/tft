# TFT

Rust로 만든 PKMS(Personal Knowledge Management System)입니다. 단순한 지식 관리를 넘어 인간의 지식을 증강하고 관리하는 목적에서 프로젝트명을 TFT(Tools for Thought)라고 지었습니다. PKMS보다 더 확장된 개념을 사용한 것이죠.

## 개발 과정

기본적으로 Obsidian의 Markdown Editor, Canvas, Graph View 기능을 Rust GPUI로 포팅하는 작업에서 이 프로젝트는 시작되었습니다. 커스텀이 필요했거든요. 첫 번째로 한 작업은 둥근 UI나 일반 사용자 친화적인 불필요한 수많은 기능들을 최대한 삭제한 것입니다. 기능에 집중하도록 UI를 구성한 것입니다.

Terminal, Browser 기능을 내부에 임베드하여 문서작업을 하면서 AI Agent와 작업하거나 shell script를 실행할 수 있고 웹 탐색을 할 수 있습니다.

문서는 최대한 간결하고 정확하게 인간이 작성하려 노력합니다. 단순히 문서량과 파일 수를 늘리거나 AI Slop문서를 작성하는 행위를 최대한 지양합니다.

## 문서

- [docs/README.md](docs/README.md): TFT 프로젝트의 모든 문서입니다.
- [ISSUE.md](ISSUE.md): 각 기능별 안정화 상태와 이슈를 기록합니다.

## Run for development

vault 인자는 폴더, vault 안의 파일, 또는 `tft://` URI일 수 있습니다.

```sh
cargo run --release -p desktop -- /path/to/vault
cargo run --release -p desktop -- /path/to/vault/Note.md
cargo run --release -p desktop -- "/path/to/vault" --frame native
```

`tft --help`에 모든 flag가 있습니다. 한 vault 한 창, 두 번째 실행의 handover, `--control` socket 같은
동작은 [docs/Specification.md](docs/Specification.md) §8에 정리되어 있습니다.

## Install macOS app

release 바이너리를 `TFT.app` 번들로 만들어 `/Applications`에 덮어쓰고 다시 실행합니다.

```sh
tools/macos-install.sh # release build → /Applications/TFT.app → 앱 재실행
tools/macos-install.sh --no-launch # 설치만
TFT_APP_DIR="$HOME/Applications" tools/macos-install.sh
TFT_KEEP_RUNNING=1 tools/macos-install.sh # 다른 TFT 인스턴스를 닫지 않음
```

기존 앱과 다른 TFT 인스턴스(개발 빌드 등)를 먼저 종료하고, 번들을 ad-hoc 서명(hardened runtime)한
뒤 교체합니다.

## 빌드와 테스트

- [AGENTS.md](AGENTS.md): 빌드·테스트·clippy·wasm-check 명령
- [docs/Specification.md](docs/Specification.md): CommonMark corpus와 writer roundtrip 같은 호환성 기준

---

이 문서는 절대 AI가 편집하지 않는다.
