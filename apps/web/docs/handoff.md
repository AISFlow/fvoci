# 웹앱 개발 안내

경로는 따로 말하지 않으면 `apps/web` 기준이다. 공통 규칙(브랜치, 푸시, 서버 검증)은 저장소 루트의 `docs/handoff.md`, 구조와 규칙은 `docs/notes.md`, 공용 부품과 속성 편집기는 `src/lib/components/README.md`, 내장 템플릿은 저장소 루트의 `crates/server/assets/templates/README.md`.

## 검증

명령은 `docs/notes.md`의 "검증 명령". `stories/`·`.storybook/`·공용 컴포넌트를 바꾸면 `pnpm --filter web run test:storybook`도 돌린다(`check`에 없고 PR CI가 돈다).

## 도구

- Node v26, `pnpm`은 루트 `package.json`의 `packageManager`. 전역에 없으면 워크트리 루트에서:

  ```bash
  npm install --prefix target/tools/node pnpm@12.23.0
  export PATH=$PWD/target/tools/node/node_modules/.bin:$PATH
  ```

- 종단 테스트는 Playwright Chromium headless shell, `e2e:apple`·`e2e:live:apple`은 WebKit(데스크톱 Safari, iPhone, iPad 뷰포트).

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

여러 검증을 나란히 돌릴 때는 `FVOCI_E2E_PORT`·`FVOCI_LIVE_PORT`·`FVOCI_STORYBOOK_PORT`를 겹치지 않게 준다.

`e2e:live`:

- `unzip`이 있어야 하고, 저장소 루트에서 `cargo build -p fvoci-server --bins --examples`와 `pnpm --filter web run build`를 먼저 돌린다(지어 둔 `dist`를 쓴다).
- `FVOCI_STORE_TEST_CONN_STRING`(역할 `fvoci`)과 `FVOCI_STORE_TEST_SUPERUSER_CONN_STRING`(슈퍼유저)을 준다: 값은 저장소 루트 `docs/handoff.md`의 2절.
- `tools/live-server.ts`가 `FVOCI_LIVE_PORT`부터 연속 포트로 서버·가짜 OIDC·SMTP·검색을 띄우니 나란히 돌릴 때는 간격을 12 이상 둔다. 테스트는 `e2e-live/`, `workers: 1`.

`look`은 `build`, `build-storybook` 뒤 `tools/serve.ts`로 `/app/`(CSP·메모리 구현)과 `/storybook/`을 캐시 없이 서빙한다. `/app/?dev=1`은 창 너비와 단계를 보인다.

## 빌드·타입 규칙

- **Storybook 빌드**: `.storybook/main.ts`의 `viteFinal`이 앱 산출물 전용 플러그인(`fvoci:*`, `renderBuiltUrl`, 해시 파일명)을 뺀다.
- **날짜와 속성 값**: `PropertyValue`는 객체(날짜)를 담으므로 문자열을 기대하는 자리는 `plainPropertyValue`를 거친다. 연도 1–9999를 지키려고 `dates.ts`는 `setUTCFullYear`를 쓴다.
- **본문 스키마**: 저장할 때 `toStoredDoc`이 비텍스트 노드의 마크를 지우고, `validateDoc`은 어떤 입력에도 던지지 않는다(`tests/editor/schema.test.ts`).
- **생성물**: `src/lib/api/contract.ts` 같은 도구 생성물은 `.prettierignore`에 두고, 최신인지는 `check`가 본다. 무시되는 산출물은 `apps/web/.gitignore`.
