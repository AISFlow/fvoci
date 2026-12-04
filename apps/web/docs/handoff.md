# 웹앱 개발 안내

경로는 따로 말하지 않으면 `apps/web` 기준이다. 서버와 웹앱은 `main` 브랜치에 함께 있으며, 공통 규칙(브랜치, 푸시, 서버 검증)은 저장소 루트의 `docs/handoff.md`에 있다.

## 어디에 무엇이 있는가

| 알고 싶은 것                            | 있는 곳                                                                                 |
| --------------------------------------- | --------------------------------------------------------------------------------------- |
| 구조와 규칙, 고정한 판, 글꼴, 순수 로직 | `docs/notes.md`                                                                         |
| 화면마다의 코드가 있는 곳               | `docs/notes.md`의 "화면과 데이터의 경계"                                                |
| 날짜 값의 와이어, 지역 설정의 값        | `docs/notes.md`의 "날짜 속성 값의 와이어 모양", "보는 사람의 시간대: 계정 설정"         |
| API 계약과 생성 타입                    | `contracts/openapi.json` → `src/lib/api/contract.ts`(`pnpm --filter web run api:types`) |
| 내장 템플릿                             | 저장소 루트의 `crates/server/assets/templates/`의 `README.md`                           |
| 속성 편집기                             | `src/lib/components/README.md`                                                          |
| 빌드의 `.zst`                           | `docs/build-notes.md`                                                                   |
| 화면의 그림                             | 커밋하지 않는다. `FVOCI_SCREENS=1`로 찍으면 `target/screens/<화면>/`(`e2e/screens.ts`)  |

## 검증

명령은 `docs/notes.md`의 "검증 명령"에 있다. `stories/`·`.storybook/`·공용 컴포넌트를 바꾼 변경은 `pnpm --filter web run test:storybook`을 함께 돌린다(`check`에는 포함하지 않으며 PR CI가 실행한다).

## 도구

- Node는 v26, `pnpm`은 루트 `package.json`의 `packageManager`(`12.23.0`)를 쓴다. 전역에 없으면 저장소 루트에서 한 번 설치해 `PATH`에 올린다.

  ```bash
  cd <워크트리 루트>
  npm install --prefix target/tools/node pnpm@12.23.0
  export PATH=$PWD/target/tools/node/node_modules/.bin:$PATH
  ```

- 종단 테스트는 Playwright Chromium headless shell을, `e2e:apple`·`e2e:live:apple`은 WebKit(데스크톱 Safari, iPhone, iPad 뷰포트)을 쓴다.

## 화면을 띄우는 법과 포트

| 무엇                          | 명령                              | 포트                          | 주소               |
| ----------------------------- | --------------------------------- | ----------------------------- | ------------------ |
| **앱과 Storybook을 한꺼번에** | `pnpm --filter web run look`      | 18410, 모든 인터페이스        | `/`가 목록이다     |
| 앱 개발 서버                  | `pnpm --filter web run dev`       | 5173                          | `/`                |
| 빌드 결과 미리 보기           | `pnpm --filter web run preview`   | 4173                          | `/`                |
| 앱 Playwright                 | `e2e`                             | 18310, `FVOCI_E2E_PORT`       | 스스로 띄우고 끈다 |
| 실제 서버의 Playwright        | `e2e:live`(아래)                  | 18510, `FVOCI_LIVE_PORT`      | 스스로 띄우고 끈다 |
| Storybook Playwright          | `test:storybook`                  | 18369, `FVOCI_STORYBOOK_PORT` | 스스로 띄우고 끈다 |
| Storybook 개발 서버           | `pnpm --filter web run storybook` | 6006                          | `/`                |

여러 검증을 병렬 실행할 때는 `FVOCI_E2E_PORT`·`FVOCI_LIVE_PORT`·`FVOCI_STORYBOOK_PORT`를 서로 겹치지 않게 준다.

`e2e:live`:

- 아카이브 검사에 `unzip`이 필요하다.
- 저장소 루트에서 `cargo build -p fvoci-server --bins --examples`와 `pnpm --filter web run build`를 먼저 실행한다.
- `FVOCI_STORE_TEST_CONN_STRING`(비특권 `NOSUPERUSER NOBYPASSRLS` 역할 `fvoci`)과 `FVOCI_STORE_TEST_SUPERUSER_CONN_STRING`(슈퍼유저, `docs/handoff.md` 2절 참고)을 넘겨 `pnpm --filter web run e2e:live`를 실행한다.
- `tools/live-server.ts`가 `FVOCI_LIVE_PORT`부터 연속 포트로 테스트 서버·가짜 OIDC·가짜 SMTP·가짜 검색 서버를 띄우므로 병렬 실행 시 `FVOCI_LIVE_PORT` 간격은 12 이상 띄운다. 테스트는 `e2e-live/`에 있으며 `workers: 1`로 실행된다.

`look`:

- `build`, `build-storybook` 뒤 `tools/serve.ts`로 `/app/`(CSP·메모리 구현)과 `/storybook/`을 서빙한다. 캐시하지 않으므로 재빌드 시 새로 고침만으로 갱신된다. `/app/?dev=1`은 창 너비와 단계를 표시한다.

## 빌드·타입 규칙

- **Storybook 빌드**: `.storybook/main.ts`의 `viteFinal`에서 앱 산출물 전용 플러그인(`fvoci:*`, `renderBuiltUrl`, 해시 파일명)을 제외한다.
- **글꼴 캐시**: 글꼴 산출물(`src/styles/fonts/`, `target/web-fonts/`)은 커밋하지 않으며 `tools/fonts/` 해시가 같으면 재빌드를 건너뛴다.
- **날짜와 속성 값**: `PropertyValue`는 객체(날짜)를 포함하므로 문자열 기대 자리는 `plainPropertyValue`를 거친다. 연도 1–9999 보존을 위해 `dates.ts`는 `setUTCFullYear`를 사용한다.
- **본문 스키마**: 저장 시 `toStoredDoc`이 비텍스트 노드의 마크를 제거하며, `validateDoc`은 어떤 입력에도 예외를 던지지 않는다(`tests/editor/schema.test.ts`).
- **생성물 포맷**: `src/lib/api/contract.ts` 등 도구 생성물은 `.prettierignore`에 두고 최신 여부는 `check`가 검증한다.

## 추적되지 않는 것

- 무시되는 산출물: `dist/`, `storybook-static/`, `test-results/`, `src/styles/fonts/`, `src/lib/i18n/paraglide/`, `.wrangler/`, `tools/storybook/wrangler/node_modules/`.
- 중간 산출물: `target/web-fonts/`, `target/web-live/`.
