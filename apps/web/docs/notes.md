# fvoci 웹앱 노트

`apps/web`의 구조, 규칙, 순수 로직의 규칙이다. 경로는 `apps/web` 기준이다. 도구, 화면을 띄우는 법과 포트는 `docs/handoff.md`. Q1–Q16은 "정렬, 필터, 검색, 계산의 규칙"의 번호다.

## 검증 명령

워크스페이스 루트에서 돌린다(패키지 이름 `web`).

```bash
pnpm install --frozen-lockfile
pnpm --filter web run check     # paraglide 컴파일 → svelte-check → eslint → prettier --check → 라이선스 → 키 집합 → 길이·autofixer·뷰포트·색·대화상자 검사
pnpm --filter web run test      # vitest를 TZ=UTC, Asia/Seoul, Pacific/Kiritimati 로 세 번
pnpm --filter web run build     # paraglide 컴파일 → 글꼴 도구 → vite build
pnpm --filter web run e2e       # Playwright. 먼저 build 가 있어야 한다
```

- `svelte-check`가 `tsconfig.json`의 `include` 전체(`.ts` 포함)를 검사하므로 `tsc`를 따로 두지 않는다. 한 번만 돌리는 단위 테스트는 `test:once`.
- `e2e`는 `FVOCI_E2E_URL`이 있으면 그 서버를, 없으면 `tools/preview.ts`(API 없음, 브라우저 안의 메모리 구현)를 대상으로 한다. 프로젝트는 `desktop`, `mobile`, `middle`(626×890, 터치).

## 구조 규칙

층과 가져오기의 규칙은 `src/lib/README.md`의 표이고 ESLint(`fvoci/layer-order`, `fvoci/feature-boundaries`, `fvoci/no-direct-server`, `tools/lint/layers.ts`)가 `check`에서 본다. 워크스페이스 구성원은 `apps/*`뿐이다.

## 고정한 판

판은 `package.json`과 `pnpm-lock.yaml`에 있다. `latest`를 쓰되 공개된 지 24시간이 안 된 판은 직전 판으로 내린다(`pnpm-workspace.yaml`의 `minimumReleaseAge`가 어기면 설치를 실패시킨다). 예외: `typescript`는 6.x의 최신이다. 7의 패키지에는 컴파일러 API가 없고 `svelte-check`, `typescript-eslint`, `openapi-typescript`가 7을 받지 않는다. 글꼴 원천과 유니코드 자료의 주소와 SHA-256은 `tools/fonts/sources.json`.

## 빌드 산출물

`dist/index.html` + `dist/static/`. 서버의 `web_app_path`를 `dist`로 두면 바로 서빙된다.

- **파일명의 해시는 16자리 16진수다**(`hashCharacters: 'hex'`). 서버(`crates/server/src/web.rs`의 `has_content_hash`)는 이름 조각 가운데 "8자 이상의 16진수이고 숫자가 하나 이상"인 것이 있어야 `immutable`을 붙인다. `static/` 아래에 그 조건을 못 맞춘 파일이 있으면 빌드가 실패한다(`tools/build/output.ts`).
- **base path를 빌드에 넣지 않는다.** `index.html`은 `{{.BaseURL}}/static/…`으로, 스크립트와 스타일시트끼리는 상대 경로로 참조한다(`experimental.renderBuiltUrl`).
- **사전 압축.** `static/`의 텍스트 파일마다 `.br`(brotli 11), `.zst`(zstd 19, 창 8 MB 이하), `.gz`(gzip 9). 수준과 창의 근거는 `tools/build/output.ts`, 보내는 순서의 근거는 `tools/build/encodings.ts`, 크기는 `node tools/build/sizes.ts`가 찍는다. woff2와 `index.html`(서버가 요청마다 치환)은 압축하지 않는다.
- **고지** `static/THIRD_PARTY_NOTICES.txt`는 이름에 해시가 없어 `no-cache`로 나간다(의도).
- Tailwind는 소스에 나오는 클래스를 모두 낸다(`src/lib/ui`의 것 포함). 화면별로 쪼개는 일과 번들 상한은 정하지 않았다.

## 디자인 토큰 (`src/styles/app.css`)

- 밝은 화면 `:root`, 어두운 화면 `.dark`. 생성기의 `neutral`에서 출발해 대비를 올렸고(`--input-border`, `--ring`, `--muted-foreground`, `--destructive`), `tests/tokens/contrast.test.ts`가 두 화면의 글자(4.5:1)·입력 테두리와 초점(3:1)·삭제 버튼의 옅은 바탕을 본다. 브랜드 색은 없다.
- 크기는 rem. UI 기본은 `--text-sm`(15px), 본문과 좁은 화면의 입력 칸은 `--text-base`(16px). 뷰포트 메타에 `maximum-scale`·`user-scalable`이 없다.
- 줄 높이는 `:lang(ko|ja|zh)`에서 높아지고, `@theme inline`이 변수 자체를 참조해 `lang`이 다른 하위 트리에도 맞는다. 글꼴 스택은 언어마다 전체를 정한다(`--font-sans-stack`).
- `--spacing-touch` 2.75rem은 손가락으로 누르는 대상의 최소 변이다.

## 글꼴 (`tools/fonts`)

`build`의 한 단계가 원본을 내려받아(SHA-256 검사, `target/web-fonts/src`에 캐시) family마다 "상용"과 "잔여" WOFF2를 만들고 `@font-face` 규칙을 쓴다. 산출물(`src/styles/fonts/`)은 커밋하지 않는다. 글자 집합의 정의는 `tools/fonts/charsets.ts`·`charsets/`·`families.ts`, 첫 화면이 받는 글꼴의 수와 바이트는 `e2e/fonts.spec.ts`가 고정한다.

- **사용자 결정(2026-11-10).** 한국어만 파일이 셋이다(KS X 1001의 2,350자, 나머지 현대 음절, 잔여): 드문 음절은 0.78 MB만 받는다. 한국어·일본어 화면은 자기 CJK 글꼴이 스택 맨 앞이라 상용 파일에 기본 라틴·라틴-1·일반 문장부호를 넣었다. 중국어 두 로케일은 라틴 글꼴이 앞이다(전각 따옴표가 영문 `it’s`를 벌린다).
- **한 family의 모든 파일은 `font-weight` 기술자가 같아야 한다.** Chromium은 기술자로 규칙 묶음을 먼저 고른 뒤 `unicode-range`를 본다. 다르면 상용 파일이 통째로 무시된다.
- **규칙이 굵기 구간마다 둘인 이유는 `local()`이다.** 설치된 굵기별 Noto가 있으면 600 이상은 설치된 Bold를 쓴다.
- **`unicode-range`는 파일끼리 겹치지 않게 정확히 적는다.** 겹치면 Chromium이 다음 규칙의 파일까지 받는다.
- 규칙 CSS가 커서(family당 88–187 KB) 라틴 family의 규칙만 주 스타일시트에 넣고 나머지는 `src/lib/fonts.ts`가 따로 받는다. 기호는 국가 문자 집합 기준으로 상용 파일에 넣는다(`※` 하나가 잔여 파일을 부르지 않게).

## 제3자 라이선스 (`tools/licenses`)

허용 목록은 루트 `deny.toml`의 `[licenses] allow`다(`policy.ts`). `check`는 설치된 전체를 보고(허용 밖은 `exceptions.json`의 `tooling`에 이유와 함께), 빌드는 번들에 든 것만 예외 없이 보고 `static/THIRD_PARTY_NOTICES.txt`를 쓴다. `exceptions.json`의 갈래: `tooling`, `stated`, `notShipped`, `vendored`, `derived`. 글꼴은 `notices.ts`가 OFL-1.1만 받는다.

## 순수 로직 (`src/lib/logic`)

화면 틀이나 상태 라이브러리에 기대지 않고 `window`·`document`를 읽지 않는다. 번역은 메시지를, 날짜 문구는 로케일과 현재 시각을 인자로 받는다. 속성 종류마다의 동작은 `PROPERTY_BEHAVIORS` 표 한 곳이다.

### 와이어 형식에 기대는 곳: `wire.ts` 하나

블록·카드·뷰·보드의 타입과 만드는 함수, 형식 없는 `fields`의 내용, 날짜 값과 날짜 필터 값의 저장 형식, `createId`, 패치의 모양은 `wire.ts`만 안다. 다른 모듈은 `cardProperty`·`setCardProperty`·`viewQuery` 같은 함수로만 읽고 쓴다. `tests/logic/wire-boundary.test.ts`가 `wire.ts` 밖의 `.fields`·`JSON.parse`·`JSON.stringify`를 막는다.

### 정렬, 필터, 검색, 계산의 규칙 (Q1–Q16)

번호는 코드와 테스트의 주석이 부르는 이름이다. 고정하는 테스트는 `rg 'Q<번호>' tests/logic`.

| #   | 무엇                                       | 지금의 동작                                                                                                                                                                                                                   |
| --- | ------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Q1  | 수동 순서에서 위치 없는 카드               | 위치 없는 카드는 항상 위치 있는 카드 뒤. 그 안에서는 만든 순서(같은 밀리초면 ID 순). 비교자는 순서 관계다                                                                                                                     |
| Q2  | 텍스트 필터의 대소문자                     | 제목과 모든 속성 종류에서 대소문자를 가리지 않는다. 비교는 `foldCase`(NFKC 정규화 뒤 소문자)로 하며 기기나 화면 언어에 따라 달라지지 않는다. 전각 영문과 풀어 쓴 한글 자모도 같게 본다. 값이 목록이면 항목 하나가 맞으면 된다 |
| Q3  | 검색의 일치 방식                           | 모든 종류가 부분 일치. 대소문자 처리는 Q2와 같은 `foldCase`                                                                                                                                                                   |
| Q4  | 사람별 그룹에서 사람 없는 카드             | ID가 빈 문자열인 "사람 없음" 그룹이 된다. 이름은 호출부가 주는 문구(선택 속성의 "값 없음" 열과 같은 함수). 맨 앞에 오고, 그런 카드가 없으면 그룹도 없다. 숨김 목록에 `''`가 있으면 다른 그룹처럼 숨는다                       |
| Q5  | 날짜의 `is` 필터                           | 달력 날짜로 비교한다. 시각이 붙은 값은 보는 사람의 시간대에서 그 시각이 속한 날로 본다. 범위는 양 끝을 포함한 모든 날에 맞는다                                                                                                |
| Q6  | 정렬 옵션이 둘 이상일 때                   | 적힌 순서대로 모두 적용한다. 첫 옵션이 순서를 정하고, 같으면 다음 옵션이 정한다. 모든 옵션에서 같으면 제목, 만든 순서, ID 순. 옵션마다 방향을 따로 뒤집는다. 없어진 속성의 옵션은 건너뛴다                                    |
| Q7  | 파일 이름 정리의 금지 문자                 | 전부 지운다                                                                                                                                                                                                                   |
| Q8  | base path가 있을 때 `buildURL`의 상대 결과 | 항상 사이트 루트에서 시작한다(`/base/test`)                                                                                                                                                                                   |
| Q9  | 체크박스 계산에서 "체크"                   | 저장된 값이 `true`일 때만 체크다                                                                                                                                                                                              |
| Q10 | 숫자만 적힌 날짜 값                        | 날짜 값의 모양이 아니므로 읽지 않는다. 필터·표시·정렬·계산 모두 빈 값으로 본다                                                                                                                                                |
| Q11 | 날짜만 있는 값의 저장                      | 날짜만 있는 값은 내부에서도 와이어에서도 달력 날짜(`2026-03-05`)다. 시각으로 꾸미지 않는다(아래 "날짜 속성 값의 와이어 모양")                                                                                                 |
| Q12 | CSV의 머리글 행                            | 머리글도 다른 텍스트 칸처럼 감싸고 따옴표를 겹쳐 쓴다                                                                                                                                                                         |
| Q13 | 필터의 속성을 사람 종류로 바꿨을 때의 조건 | 사람 종류는 선택지 종류와 같은 조건 넷을 유지한다                                                                                                                                                                             |
| Q14 | 버려도 되는 변경의 체크포인트              | 앞선 변경이 있으면 늘 그 체크포인트를 잇는다. 맨 처음이면 0                                                                                                                                                                   |
| Q15 | 카드가 없을 때의 체크 비율                 | 빈 문자열                                                                                                                                                                                                                     |
| Q16 | 생성·수정 시각 필터의 "하루"               | 보는 사람의 시간대의 달력 날짜다. 서울에서 7일 03:00에 만든 카드는 "7일"이다. 시간대는 필수 인자(`FilterContext.timeZone`, IANA 이름)다. 기기의 시간대로 떨어지는 기본값은 없다                                               |

그 밖의 규칙:

- 제목 없는 카드와 값 없는 카드는 정렬 방향과 무관하게 뒤다. 사람 속성은 사용자 이름순이다.
- 글자 순서는 `SortContext.locale`의 `Intl.Collator`다. 언어도 시간대처럼 필수 인자다.
- 체크박스의 "값 있음" 계열 계산은 `false`가 저장돼 있으면 값이 있다고 센다. 체크 여부를 묻는 네 계산만 Q9를 따른다.
- 날짜 속성의 earliest·latest·`dateRange`는 달력 날짜로 센다(5일–12일은 "8 days"). 시각 사이의 범위는 지나간 시간이다(72시간이면 "3 days").
- 실행 취소 관리자는 `undo`·`redo`가 예외를 던져도 멈추지 않는다(`edges.test.ts`).

### 날짜: 내부 표현과 규칙

- 달력 날짜(`CalendarDate`)는 `YYYY-MM-DD` 문자열이고 문자열 비교가 곧 날짜 비교다. 날짜 값(`DateValue`)은 `from`과 선택적 `to`, 각 끝은 `{ date }`이거나 `{ instant }`다.
- "하루"는 보는 사람의 시간대 기준이다(`dateOfInstant(instant, timeZone)`). 날짜만 있는 값은 누구에게나 같은 날이다.
- `is`는 값이 덮는 날들(양 끝 포함) 안인가, `isBefore`는 첫날이 앞인가, `isAfter`는 마지막 날이 뒤인가. 정렬은 첫날 순, 같으면 시간 없는 값이 앞.

### 보는 사람의 시간대: 계정 설정

- 보는 사람의 시간대는 기기에서 읽지 않는다: 계정 설정의 값이고 `lib/logic`의 모든 날짜·시각 함수가 IANA 이름을 필수 인자로 받는다. 변환은 `Intl.DateTimeFormat`(`timeZone` 지정)과 `@internationalized/date`의 `toZoned`. ESLint `fvoci/no-device-time`이 `lib/logic`에서 기기 시각을 묻는 API를 막는다.
- 설정 `RegionalSettings`(`src/lib/logic/regional.ts`)는 `timeZone`, `weekStart`, `hourCycle`이고 기본은 모두 `'auto'`다. `resolveRegional`이 "자동"을 푼다: 모르는 시간대는 브라우저의 것, 그것도 못 쓰면 UTC. 모르는 서버 값은 `'auto'`로 읽는다.
- 브라우저의 시간대를 읽는 곳은 `src/lib/regional.ts`의 `browserTimeZone()` 하나다. 서버가 모르는 시간대 이름을 거절하면 저장소가 되돌리고 알린다.

### 날짜 속성 값의 와이어 모양

- 날짜 속성의 값은 **JSON 객체**다. 달력 날짜는 `"2026-03-05"`, 시각은 UTC 밀리초 정수이고 JSON의 타입이 둘을 가른다: `{"from": "2026-03-05"}`, `{"from": "2026-03-05", "to": "2026-03-09"}`(`to` 포함), `{"from": 1772703000000}`. 두 끝은 같은 종류, `to`는 `from`보다 앞설 수 없고 같으면 적지 않는다. 날짜 필터의 값도 `"2026-03-05"`다.
- 읽을 때 서버가 검증하는 조건을 못 맞추면 빈 값이다(문자열에 담긴 JSON 포함). 쓸 때 두 끝이 같으면 `from`만, 거꾸로 된 범위는 뒤집는다.
- `calendarDate`·`parseCalendarDate`는 0001–9999년을 다룬다(`Date.UTC`는 1–99년을 1901–1999년으로 읽는다). 고정하는 테스트는 `tests/logic/wire-shapes.test.ts`.

## 화면과 데이터의 경계

화면은 `src/lib/state`의 인터페이스(`Backend`)만 부른다. 그 뒤에 서버를 부르는 구현(`src/lib/api`, `contract.ts`·`convert.ts`)과 브라우저 안의 메모리 구현(`src/lib/state/memory`)이 있고 `src/app/backend.ts`가 고른다. 화면은 `src/lib/features/<기능>/`, 공용 부품은 `src/lib/components/`(그 폴더의 `README.md`), 편집기·표시기·수식·다이어그램은 `src/lib/editor/`, 조립은 `src/app/`. 화면의 그림은 커밋하지 않는다: `FVOCI_SCREENS=1`로 찍으면 `target/screens/<화면>/`(`e2e/screens.ts`).

### 기기에 남는 것

`localStorage`의 다섯 키뿐이고(`fvoci:display`, `fvoci:memory-settings`, `fvoci:locale`, `fvoci:sidebar`, `fvoci:dev`), 읽고 쓸 때마다 try/catch로 감싸 없어도 화면이 그려진다. `fvoci:display`는 첫 그리기 전에 `index.html`의 스크립트가 읽는다.

### 다시 겪을 수 있는 함정

- **놓자마자 재는 코드.** "움직임 줄이기"를 켠 기기에서 페이지는 모든 전환을 0.01ms로 줄인다. 다이어그램 라이브러리는 노드를 놓자마자 크기를 재므로 그리는 자리에서는 전환을 끈다.
- **방문 기록.** 닫히는 시트는 자기 칸을 늦게 `history.back()`으로 돌려준다. 방문 기록에 쓰는 것은 우리가 낸 "뒤로"가 도착할 때까지 기다린다(`lib/layout/back.svelte.ts`의 `afterOwnSteps`).
- **수식의 글꼴.** 작은 글꼴이 `data:` 주소로 박히면 `font-src 'self'`에 걸린다. 그래서 `assetsInlineLimit: 0`이다.

### 본문 읽기 전용 표시기

편집기 없이 문서를 DOM으로 그린다(`src/lib/editor/render.ts`, `BodyView.svelte`, `drawing.ts`): 허용 목록의 노드와 마크만, 검증을 통과한 문서만, 글자는 텍스트 노드로만. `tests/ui/body-compare.test.ts`가 편집기가 그린 것과 정규화한 DOM을 견주고, `e2e/editor-attacks.spec.ts`가 적대적인 다이어그램과 수식이 다른 호스트·스크립트·처리기에 닿지 않는지 본다.

### 드래그와 화면 크기

- 드래그의 조정 값은 `src/lib/drag/settings.ts` 한 곳이다. 시작 방식은 너비가 아니라 누름마다 `pointerType`으로 갈리고, 창의 너비가 바뀌거나 높이가 120px 넘게 바뀌면 진행 중인 드래그를 취소한다.
- 화면 크기는 세 단계이고 쓸 수 있는 너비로 나눈다. 경계 값은 `src/styles/app.css`의 `@theme`, 부품은 컨테이너 쿼리로 자기 칸의 너비를 본다. 창 크기가 바뀌어도 편집기의 글·커서·초점은 그대로다(카드는 어느 단계에서나 대화상자 하나, `features/card/frame.ts`). 높이는 `dvh`, 안전 영역은 `viewport-fit=cover`와 함께 쓴다.

## 미결 사항

| 항목                                                             | 내용                                                                                                                           |
| ---------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| 중국어의 문장부호 글꼴                                           | 라틴 family가 앞이라 문장부호가 Noto Sans의 모양이다(전각 따옴표 때문)                                                         |
| 비 CJK 언어에서의 CJK 순서                                       | KR, JP, SC, TC 순이라 영어 화면의 일본어 글은 한자가 한국어 자형이다                                                           |
| 브랜드 색, 이탤릭, Noto Serif                                    | 무채색 그대로, 브라우저가 기울여 그림, 도구만 지원                                                                             |
| `OFL-1.1`을 `deny.toml`에 넣을지, 웹 고지와 서버 `NOTICE` 합치기 | 패키징 단계에서                                                                                                                |
| 확인하지 못한 것                                                 | `local()`의 이름이 실제 기기에서 맞는지, Firefox·Safari의 글꼴 동작, 다른 ICU 판의 시간대 차이, 중간 크기 단계를 실제 기기에서 |
