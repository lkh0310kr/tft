# testsite

Desktop Browser 검증 하네스(`tools/browser-verify.py`)가 사용하는 로컬 테스트 사이트입니다.
선행 임베딩 스파이크에서 쓰던 fixture를 포팅 후 이관했습니다.

```bash
cargo run --release --manifest-path tools/browser-verify/testsite/Cargo.toml -- 18080
```

`127.0.0.1:PORT`와 `localhost:PORT`를 서로 다른 site로 써서 3rd-party 쿠키를 검사하고,
페이지가 결과를 `POST /report?name=...`로 보고합니다. `GET /reports`로 수집된 값을 읽습니다.
