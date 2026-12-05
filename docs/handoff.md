# 서버 개발 안내

서버는 저장소 루트(`crates/`, `xtask/`, `contracts/`, `docs/`), 웹앱은 `apps/web/`(그 안내는 `apps/web/docs/handoff.md`)에 있다.

- **브랜치와 푸시.** 일마다 `main`에서 브랜치를 갈라 PR로 합친다. 올라간 커밋은 고쳐 쓰지 않고(`amend`·`rebase`·`reset`·강제 푸시 없음) 새 커밋을 얹는다. 예외는 `gh stack`이 스택을 rebase해 `--force-with-lease`로 올리는 것뿐이다(`AGENTS.md`의 "CI와 스택").
- **설정.** 키를 더하면 같은 커밋에서 `docs/configuration.md`에 넣는다. `config.rs`의 테스트가 문서·코드·예시 파일(`docker/fvoci/config.json`)을 견준다.
- **내장 템플릿**은 `crates/server/assets/templates/`(그 폴더의 `README.md`)에서 고친다.

| 알고 싶은 것 | 있는 곳 |
|---|---|
| API의 계약 | `contracts/openapi.json`, WebSocket은 `contracts/websocket.md`·`websocket.json` |
| 설정의 키 | `docs/configuration.md` |
| CDN과 프록시 뒤에 둘 때 | `docs/fvoci-cdn.md` |
| 웹앱의 구조, 날짜 모델 | `apps/web/docs/notes.md` |

## 1. 검증

```bash
cargo xtask check    # 포맷, clippy, 단위 테스트, 문서, 이름, 층, 길이, 계약, 라이선스·권고. 외부 서비스 없음
cargo xtask test     # 컨테이너 준비 → 워크스페이스 전체(PostgreSQL 18) → S3 저장소 테스트. --s3 은 S3 것만
cargo xtask openapi  # contracts/openapi.json 이 서버가 내는 것과 다르면 실패. --write 가 고쳐 쓴다
cargo xtask guards   # check의 가드가 센 곳 전부, 꺼 둔 가드까지
```

- `check`는 아홉 단계 PASS다. 예외 목록은 없다: 규칙에 걸리는 코드는 나누거나 옮겨서 고친다. 가드는 실패한 자리마다 고치는 법 한 줄을 함께 찍는다.
- 요약에 `SKIP`이 있는 실행(`--skip-licenses`, `--s3`)과 `--part`·`--unit`으로 나눈 실행은 전체 통과가 아니다.
- 다른 PostgreSQL·S3·컨테이너 이름·포트를 주는 법은 `xtask/src/test.rs`와 `xtask/src/containers.rs`의 머리 주석. 시험은 서버처럼 아무것도 갖지 않은 역할로 붙는다. 슈퍼유저나 `BYPASSRLS`로 붙는 것은 그런 역할을 거절하는 시험과, 표를 바꾸거나 지워 실패를 만드는 시험의 그 문장뿐이다.
- 단계·빌드·단위의 시간은 `target/xtask-times.jsonl`(`jq -s . target/xtask-times.jsonl`).

### 회귀 스냅샷을 갱신하는 절차

스냅샷(`crates/server/tests/regression/golden/`)은 응답을 의도해서 바꿨을 때만 갱신한다. PostgreSQL은 2절의 컨테이너(`docker start fvoci-test-postgres`)와 `FVOCI_STORE_TEST_CONN_STRING`·`FVOCI_STORE_TEST_SUPERUSER_CONN_STRING`.

1. 먼저 비교로 돌려 무엇이 어긋나는지 읽는다: `cargo test -p fvoci-server --test regression`.
2. 기록한다: `FVOCI_REGRESSION_UPDATE=1 cargo test -p fvoci-server --test regression`(무엇이든 통과하니 검증이 아니다).
3. `git diff -- crates/server/tests/regression/golden`을 읽는다.
4. 변수 없이 다시 돌린다(`cargo xtask test --unit regression`). 다시 어긋나면 그 응답의 순서나 값이 실행에 달린 것이다.
5. 코드와 같은 커밋에 넣고, 무엇이 왜 바뀌었는지 커밋 메시지에 적는다.

- 목록은 온 순서대로 기록된다. 새 목록 라우트는 스토어의 쿼리에 순서를 넣고 `crates/store/tests/store/order.rs`에 테스트를 더한다.
- 시각·ID·`requestId`는 정규화되지만 문자열로 기록한 본문은 그렇지 않다: 관찰 단계는 JSON으로 기록한다.

### 계약을 고치는 절차

`contracts/openapi.json`은 손으로 고치지 않는다: 핸들러의 `#[utoipa::path]`와 문서 주석, 와이어 타입, `api/contract.rs`의 표(`SCHEMAS`, 목록의 순서 `ORDERS`)에서 나온다. 빠뜨린 것은 빌드나 테스트가 이름을 대며 실패한다. 요청의 모양이 답과 다르면 `api/contract/bodies.rs`에 문서 전용 타입을 두는데, 해석하는 타입과 맞는지는 검사가 없으니 사람이 본다. 고친 뒤 `cargo xtask openapi --write`, `git diff contracts/`, 같은 커밋에서 `pnpm --filter web run api:types`.

### 스키마를 고치는 절차

이주는 `crates/store/src/schema/steps.rs`의 `STEPS`이고 첫째가 기준선(`schema/postgres/0001_baseline.sql`)이다. 파일과 `STEPS`의 짝, 번호, 한 트랜잭션에 들지 못하는 문장은 `cargo xtask check`가, 조직의 행을 건드리는 이주의 첫 줄(`fvoci.system`)은 `schema.rs`의 시험이, 벽·외래 키·색인은 `crates/store/tests/store/`가 본다.

- 올라간 이주는 고치지 않는다: 체크섬이 달라진 데이터베이스는 열리지 않는다. 기준선이 다른 데이터베이스는 새로 만든다.
- 스키마나 검사하는 읽기(`checked_select!`)를 고치면 `.sqlx/`를 다시 만들어 함께 올린다: `.github/scripts/sqlx-prepare.sh`(sqlx-cli 0.9.1, PostgreSQL 18). CI가 17·19에서 `--check`로 본다.

### xtask에 넣지 않은 것

```bash
target/tools/bin/cargo-about generate --manifest-path crates/server/Cargo.toml -o NOTICE about.hbs   # 의존성이 바뀌었을 때
cargo xtask docker   # 이미지 둘(서버+웹앱, 검색 서버)을 빌드해 docker/compose.yaml로 띄워 가입~검색을 시험하고 내린다. GHCR에 올리는 명령은 --push-plan
```

- 의존성이 바뀐 커밋마다 `NOTICE`를 다시 만든다. `zstd-sys`가 넣는 C 라이브러리의 BSD 고지는 cargo-about이 보지 못해 `about.hbs`에 손으로 적었다.
- `cargo xtask check`의 마지막 단계는 `cargo-deny`가 있어야 돈다: `CARGO_TARGET_DIR=$PWD/target/tools/build cargo install cargo-deny --locked --root $PWD/target/tools`.

## 2. 시험 컨테이너와 빌드

`cargo xtask test`가 둘을 만들거나 시작하고, 그것을 쓰는 마지막 실행이 끝날 때(통과, 실패, Ctrl-C) 멈춘다. 손으로 띄운 것은 그대로 둔다. 값은 모두 시험 전용이다.

| 컨테이너 | 주소 | 접속 |
|---|---|---|
| `fvoci-test-postgres` (`postgres:18`) | `127.0.0.1:15434` | 역할 `fvoci`(`NOSUPERUSER NOBYPASSRLS`, xtask가 만든다)와 슈퍼유저 `postgres`, 비밀번호 `fvoci-test`, DB `fvoci`: `postgres://fvoci:fvoci-test@localhost:15434/fvoci?sslmode=disable`, `postgres://postgres:fvoci-test@localhost:15434/fvoci?sslmode=disable` |
| `fvoci-test-s3` (S3 호환) | `127.0.0.1:18333` | 인증 없음, 버킷 `fvoci-test` |

- 여러 묶음을 나란히 돌릴 때는 `FVOCI_TEST_PG_CONTAINER`·`FVOCI_TEST_PG_PORT`·`FVOCI_TEST_S3_CONTAINER`·`FVOCI_TEST_S3_PORT`를 묶음마다 다르게 준다.
- PostgreSQL 컨테이너는 내구성을 끈다. 기기가 정상 종료 없이 멈춘 뒤 뜨지 않으면 지운다: 다음 실행이 다시 만든다.
- `/tmp`가 RAM인 기기에서는 빌드 산출물과 큰 파일을 워크트리의 `target/` 아래에 둔다.
- **빌드 크기.** `[profile.dev]`의 `debug = "line-tables-only"`: 디버그 정보 전부보다 빌드가 빠르고 `target`과 서버 바이너리가 절반 아래다. 줄 번호는 남는다. `[profile.release]`(이미지의 빌드도 이것)는 `lto = "thin"`·`codegen-units = 1`·`strip = "symbols"`: 서버 바이너리가 기본값의 99 MB에서 57 MB로 줄고, 릴리스 빌드는 처음부터 5분에서 13분으로, 링크의 메모리는 1.1 GB에서 2.8 GB로 는다(32코어). 심볼이 없으니 패닉의 백트레이스는 함수 이름 없이 주소만 남는다: 메시지와 파일·줄은 남는다.

## 3. 요청 한도와 404 불변식

- **413을 바로 답하면 클라이언트가 못 받는다**(쓰는 중에 닫혀 broken pipe). 거절한 본문을 16 MiB·5초까지 읽어 버린 뒤 답하고(`api/limits.rs`의 `DISCARD_LIMIT`, `discard`), `Expect: 100-continue`면 읽지 않는다.
- **axum의 추출기 한도(2 MB)는 자기 형식의 평문 413을 낸다.** 라우터 묶음마다(관리 소켓 포함) `DefaultBodyLimit::disable()`과 우리 한도 미들웨어를 함께 둔다.
- **한도 미들웨어는 세션 검사보다 먼저 돈다.** 토큰 없는 요청은 64 KiB, 토큰이 있고 본문이 그보다 크면 세션을 먼저 확인해 없는 세션은 본문을 읽지 않고 401.
- **새 라우트는 `crates/server/tests/api/visibility.rs`의 표에 넣는다.** "숨겨진 것"과 "없는 것"의 답이 상태·코드·문구까지 같아야 한다. 문구에 요청의 ID를 되풀이하지 않는다.
- **클라이언트가 고른 ID 충돌에 409를 답하지 않는다.** 서버가 ID를 만들고, ID를 적은 요청은 존재 여부와 무관하게 같은 답으로 거절한다.
- **저장소 오류를 "없음"이나 "권한 없음"으로 뭉개지 않는다.** `App::container_access`는 `Result<Option<_>>`이고 `Err(_)`는 그대로 전파한다.
- **`AppError::context`는 로그로만 간다.** 클라이언트 메시지는 생성자에 적는다.
- **레코드 본문은 `decode_object`로 읽는다.** 목록이 본문인 라우트만 `decode_json`.

## 4. 웹앱과 맞닿는 것

- 웹앱의 타입 `apps/web/src/lib/api/contract.ts`는 `contracts/openapi.json`에서 만들고, 웹의 `check`가 최신인지 본다. WebSocket은 OpenAPI 밖의 `contracts/websocket.md`·`websocket.json`(본문을 함께 고치는 방은 그 6절).
- 바꾸는 요청은 `fetch`의 기본 방식(`cors`)으로 보낸다. 페이지가 `Referrer-Policy: no-referrer`라 다른 방식(`same-origin`, `no-cors`, 브라우저가 보내는 폼)의 요청은 `Origin: null`이 되어 403이다.
- API 밖의 주소는 `/ws`, `/static/…`, 웹앱의 화면뿐이다. `ready`와 `ping`도 `/api/v1` 아래에 있다.
