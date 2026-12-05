This codebase is yours: what it's for and how it's built are your call, and you'll keep building on it.

Storybook은 Cloudflare Workers Builds가 지어 올린다(Worker `fvoci-web-storybook`, 누구나 열고 색인은 막는다): main은 `storybook.fvoci.dev`, 다른 브랜치는 그 아래 미리 보기 주소. 설정 `apps/web/wrangler.jsonc`, 명령 `apps/web/package.json`의 `storybook:*`, 머리글과 CSP `apps/web/tools/storybook/site.ts`, 고정한 Wrangler `apps/web/tools/storybook/wrangler/`.

## 스킬

- Rust를 쓰거나 고칠 때 `rust-best-practices`, 리뷰할 때 `rust-review` (`.agents/skills/<이름>/SKILL.md`).
- Svelte(`.svelte`, `.svelte.ts`)를 쓰거나 고칠 때 `svelte-code-writer`, `svelte-core-bestpractices`.
- 여섯 스킬은 이 저장소에 맞게 줄여 둔 것이다: 상류가 새 판을 내면(`npx skills update`) 그대로 받지 말고 다시 줄인다. `skills-lock.json`의 해시는 상류 원문의 것이다.
- 스키마·이주·색인·RLS·쿼리(`crates/store/`)를 쓰거나 리뷰할 때 `supabase-postgres-best-practices`, `postgres-database-migration`. 이 저장소에서는:
  - PostgreSQL 17–19 하나(18 기준): 한 판에만 있는 SQL은 쓰지 않는다. ID는 `uuid`이고 `fvoci_model::new_id()`로만 만든다. JSON은 `jsonb`, 시각은 `timestamptz`이고 없는 시각은 0이 아니라 NULL(`Time`·`OptTime`, `Row::time`·`opt_time`).
  - 조직의 표는 `org_wall` 하나로 막고 질의는 `Scope`·`SqlFragment`로 짓는다. 벽·외래 키·색인·서버 역할의 규칙은 `crates/store/tests/store/`의 `tenancy_tables.rs`·`foreign_key_indexes.rs`가 카탈로그로 보고, 이주 파일과 `steps.rs`의 짝과 트랜잭션은 `cargo xtask check`(가드 "migrations and STEPS")가 본다.

## 코드 찾기

LSP 도구로 찾는다(위치는 줄·글자 모두 1부터, 첫 질의가 "찾지 못함"이면 색인 중이니 한 번 더). 기기마다 한 번 `bash .agents/setup-lsp.sh`.

- Rust: `incomingCalls`·`outgoingCalls`, `findReferences`, `goToImplementation`, `goToDefinition`, `workspaceSymbol`.
- 웹: `.ts`의 함수를 누가 부르나는 `incomingCalls`(`.svelte`의 호출까지 나온다). `.ts`의 `findReferences`는 정의 한 줄만 돌려주니 쓰지 않는다. `.svelte`에서는 `findReferences`와 `goToDefinition`.

## 검증

- `cargo xtask check`(외부 서비스 없음)와 `cargo xtask test`. test는 단위 하나가 떨어져도 끝까지 돌고 그것만 다시 돌리는 줄을 찍는다. 나눠 돌리기 `--part 2/4 --times target/xtask-times.jsonl`. 꺼 둔 가드가 센 곳은 `cargo xtask guards`.
- 웹 e2e의 실패만 다시: `pnpm --filter web run e2e --last-failed`(`e2e:live`도 된다). `FVOCI_TEST_CPUS=<수>`가 cargo test·Vitest·Playwright의 일꾼 수를 맞춘다.

## CI와 스택

- PR마다 `.github/workflows/ci.yml`이 로컬과 같은 명령을 돈다. 무엇을 건너뛰는지는 `.github/scripts/plan.sh`의 머리 주석. 볼 검사는 `ci-done` 하나다. 고치지 않은 곳의 시험으로 빨강이면 떨어진 작업만 한 번 다시 돌리고(`gh run rerun <실행> --failed`) 두 결과와 시험 이름을 보고한다. 로컬에서는 고친 곳의 시험만 돌리고 끝 검증은 `ci-done`이 갈음한다. `.github/`를 고친 PR과 포크 PR은 합치기 전에 diff 전체를 직접 읽는다.
- 스택(`gh stack`): tracer-bullet 하나가 브랜치 하나, PR 하나. `gh stack init --base main fvoci/<묶음>-t1`, `gh stack add fvoci/<묶음>-t2`(`fvoci/<묶음>`이 있으면 `fvoci/<묶음>/t1`은 못 만든다), `gh stack submit --auto --open`, `gh stack push`, `gh stack view`, `gh stack sync`. 아래 층을 고치면 그 브랜치에 새 커밋 → `gh stack rebase --upstack` → `gh stack push`. main이 앞서면 `gh stack rebase`(합치기가 아니다).
- 모든 워크트리가 스택 상태와 잠금(`git rev-parse --git-common-dir`의 `gh-stack*`)과 트렁크(로컬 `main`)를 함께 쓴다. `git rev-list --count origin/main..main`가 0이 아니면 `init`·`rebase`·`sync`를 하지 않는다(그 커밋이 PR에 든다). 충돌로 멈춘 `gh stack rebase`는 연 세션이 `--continue`나 `--abort`로 끝내고, 그동안 거절된 다른 세션은 남의 rebase를 `--abort`하지 않고 기다리거나 조율 세션에 알린다. `rerere`는 켜지 않는다(모든 워크트리에 걸린다).

## Review Guidelines

- P0–P2의 정확성·동시성·보안·경계 조건 결함은 미묘한 P2 논리·경합까지 모두 보고한다.
- 출시 전이다: 옛 와이어·JSON 필드를 지운 것, 옛 데이터베이스를 위한 호환 장치나 이주가 없는 것은 지적하지 않는다.
- 서버·스토어(`crates/`): `org_wall` RLS(`fvoci.org`)와 `Scope`·`SqlFragment`의 경계, 트랜잭션의 원자성과 TOCTOU 경합, 입력·질의의 상한, PostgreSQL 17·18·19에서 같은 뜻인지 본다.
- 개인 공간과 일기는 바깥으로 하나도 나가지 않는다: 외부 공유, AI, 웹훅, 공간을 건너는 읽기 어디로도. 예외는 하나, 개인 공간의 여행에서 사용자가 스스로 켠 `trip_settings.allow_external_geo`(기본 꺼짐)가 그 여행의 장소·경로 조회를 서버의 지도 대리(Google)로 보내는 것이다. 일기에는 지도 경로가 없다.
- 웹(`apps/web/`): 스토어 재조회와 WebSocket 이벤트 사이 요청의 순서와 늦게 온 응답, Svelte 5 `$state`·`$derived`·`$effect`의 정리와 경로·컨테이너를 옮길 때의 누수를 본다.
- 웹의 브라우저와 화면: WebKit·Safari의 `contenteditable`·포커스·선택 영역, 좁은 화면(390px) 모달·서랍의 `inert`와 키보드 갇힘을 본다.
