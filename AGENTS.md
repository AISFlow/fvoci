This codebase is yours: what it's for and how it's built are your call, and you'll keep building on it.

Storybook은 Cloudflare Workers Builds가 지어 올린다(Worker `fvoci-web-storybook`, 누구나 열고 색인은 막는다): main은 `storybook.fvoci.dev`, 다른 브랜치는 그 아래 미리 보기 주소. 설정은 `apps/web/wrangler.jsonc`, 명령은 `apps/web/package.json`의 `storybook:site`·`storybook:deploy`·`storybook:preview`, 머리글과 CSP는 `apps/web/tools/storybook/site.ts`, 고정한 Wrangler는 자기 잠금 파일과 함께 `apps/web/tools/storybook/wrangler/`.

## 스킬

- Rust를 쓰거나 고칠 때: `rust-best-practices` (`.agents/skills/rust-best-practices/SKILL.md`), 리뷰할 때: `rust-review` (`.agents/skills/rust-review/SKILL.md`)
- Svelte(`.svelte`, `.svelte.ts`)를 쓰거나 고칠 때: `svelte-code-writer` (`.agents/skills/svelte-code-writer/SKILL.md`), `svelte-core-bestpractices` (`.agents/skills/svelte-core-bestpractices/SKILL.md`)
- 데이터베이스 스키마·마이그레이션·인덱스·RLS·쿼리(`crates/store/`)를 쓰거나 리뷰할 때: `supabase-postgres-best-practices` (`.agents/skills/supabase-postgres-best-practices/SKILL.md`), `postgres-database-migration` (`.agents/skills/postgres-database-migration/SKILL.md`). 단 이 저장소는 PostgreSQL 17–19 하나이고(18 기준, 한 판에만 있는 SQL은 쓰지 않으며 ID는 `fvoci_model::new_id()`로만 만든다), ID `uuid`·JSON `jsonb`, 시각은 timestamptz이며 부재 시각은 0 대신 NULL(`Time`·`OptTime`으로 묶고 `Row::time`·`opt_time`으로 읽는다), 표를 하나도 갖지 않는 서버 계정 `fvoci` 하나(`NOSUPERUSER NOBYPASSRLS`, 시험도 그 역할로 붙는다)와 `org_wall`(`org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid) OR (SELECT current_setting('fvoci.system', true)) = 'on'`), 조직의 표 사이 외래 키는 `(org_id, …)`로 시작하고 외래 키마다 그 조회를 받는 색인(그 열로 순서 없이 시작하거나, 그중 부모의 한 행을 홀로 정하는 열로 시작하는 색인, 부분 색인이면 `<열> IS NOT NULL`, `foreign_key_indexes.rs`), `Scope`·`SqlFragment`, `schema/postgres/`·`steps.rs`·`ORG_TABLES`를 따른다. 이주는 sqlx가 파일 하나를 트랜잭션 하나로 앞으로만 올리므로 그 안에 `CREATE INDEX CONCURRENTLY`·배치마다의 `COMMIT`·되돌리는 스크립트를 두지 않는다.

## 코드 찾기

LSP 도구로 찾는다. 위치는 줄·글자 모두 1부터. 첫 질의가 "찾지 못함"이면 색인 중이니 한 번 더 묻는다.

- Rust(rust-analyzer): `incomingCalls`·`outgoingCalls`(부르는 쪽·불리는 쪽), `findReferences`, `goToImplementation`, `goToDefinition`, `workspaceSymbol`(이름으로).
- 웹: `.ts`의 함수·메서드를 누가 부르나는 `incomingCalls`(`.svelte`에서 부르는 곳까지 나온다). `.ts`에서의 `findReferences`는 정의 한 줄만 돌려주니 쓰지 않는다. `.svelte`에서는 `findReferences`와 `goToDefinition`.
- 기기마다 한 번: `bash .agents/setup-lsp.sh`.

## 검증

- `cargo xtask test`는 단위(`libs`, `doc`, 통합 시험 하나하나) 하나가 떨어져도 끝까지 돌고, 끝에 떨어진 시험과 그것만 다시 돌리는 줄(`cargo xtask test [--s3] --unit … -- --exact …`)을 찍는다. 다시 돌려 통과한 시험은 "flaky"로 남는다. 시간은 `target/xtask-times.jsonl`, 나눠 돌리기는 `--part 2/4 --times <시간 파일>`. 웹 e2e는 `pnpm --filter web run e2e --last-failed`(`e2e:live`도 된다: first-use·desktop·sso의 실패는 그 셋을 통째로 다시 돈다; 다 통과한 뒤에는 "No tests found"로 끝난다). `FVOCI_TEST_CPUS=<수>`가 cargo test 스레드와 Vitest·Playwright 일꾼을 그 수의 기기처럼 맞춘다(`RUST_TEST_THREADS`·`--workers`가 있으면 그것이 이긴다).

## CI와 스택

- PR마다 `.github/workflows/ci.yml`이 `cargo xtask check`·`test`와 웹앱의 검증 전부를 GitHub의 실행기에서 같은 명령으로 돈다. main에서 갈라진 뒤 바뀐 파일(스택이면 그 층까지 모두)이 모두 `apps/web/`이면 Rust 시험을, 모두 `crates/`·`xtask/src/`의 `.rs`면 웹의 check·test·이야기·`e2e`·`e2e:apple`을 건너뛴다(`.github/scripts/plan.sh`). 볼 검사는 `ci-done` 하나다(작업 하나라도 실패·취소, 또는 그 규칙 밖의 건너뜀이면 빨강). 고치지 않은 곳의 시험으로 빨강이면 떨어진 작업만 한 번 다시 돌리고(`gh run rerun <실행> --failed`) 두 결과와 시험 이름을 보고한다. 묶음의 끝 검증은 PR의 `ci-done`이 갈음하고, 로컬에서는 고친 곳의 시험만 돌린다. `.github/`를 고친 PR이나 포크 PR은 합치기 전에 전체 diff를 직접 읽는다.
- 스택(`gh stack`)으로 올릴 때는 tracer-bullet 하나가 브랜치 하나, PR 하나다. 시작은 `gh stack init --base main fvoci/<묶음>-t1`, 올리기는 `gh stack submit --auto --open`(새 PR)과 `gh stack push`, 다음 세션은 `gh stack view`, `gh stack sync`(아래 층이 합쳐졌거나 GitHub에서 rebase됐으면 맞춘다), `gh stack top` 뒤에 `gh stack add fvoci/<묶음>-t2`(브랜치 `fvoci/<묶음>`이 있으면 `fvoci/<묶음>/t1`은 만들 수 없다). 아래 브랜치를 고치면 그 브랜치에 새 커밋을 얹고 `gh stack rebase --upstack`, `gh stack push`. main이 앞서면 `gh stack rebase`, `gh stack push`(합치기가 아니다). 모든 워크트리가 한 저장소를 함께 쓴다: 상태와 잠금은 공통 git 디렉터리(`git rev-parse --git-common-dir`)의 `gh-stack*`이고 트렁크는 로컬 `main`이다. `git rev-list --count origin/main..main`가 0이 아니면(합친 것이 아직 올라가지 않음) `init`·`rebase`·`sync`를 하지 않는다: 그 커밋이 PR에 든다. 로컬 `main`이 뒤처져 있으면 `rebase`·`sync`가 main 워크트리를(깨끗하면) 앞으로 당긴다. 충돌로 멈춘 `gh stack rebase`는 그것을 연 세션이 그 자리에서 `--continue`나 `--abort`로 끝낸다. 그동안 다른 워크트리의 변경 명령은 거절된다: 거절된 쪽은 남의 rebase를 `--abort`하지 않고 기다리거나 조율 세션에 알린다. `rerere`는 켜지 않는다(설정이 모든 워크트리에 걸린다).

## Review Guidelines

- P0–P2의 정확성·동시성·보안·경계 조건 결함은 미묘한 P2 논리·경합까지 모두 보고한다.
- 출시 전이다: 옛 와이어·JSON 필드를 지운 것, 옛 데이터베이스를 위한 호환 장치나 이주가 없는 것은 지적하지 않는다.
- 서버·스토어(`crates/`): `org_wall` RLS(`fvoci.org`)와 `Scope`·`SqlFragment`의 경계, 트랜잭션의 원자성과 TOCTOU 경합, 입력·질의의 상한, PostgreSQL 17·18·19에서 같은 뜻인지 본다.
- 개인 공간과 일기는 바깥으로 하나도 나가지 않는다: 외부 공유, AI, 웹훅, 공간을 건너는 읽기 어디로도. 예외는 하나, 개인 공간의 여행에서 사용자가 스스로 켠 `trip_settings.allow_external_geo`(기본 꺼짐)가 그 여행의 장소·경로 조회를 서버의 지도 대리(Google)로 보내는 것이다. 일기에는 지도 경로가 없다.
- 웹(`apps/web/`): 스토어 재조회와 WebSocket 이벤트 사이 요청의 순서와 늦게 온 응답, Svelte 5 `$state`·`$derived`·`$effect`의 정리와 경로·컨테이너를 옮길 때의 누수를 본다.
- 웹의 브라우저와 화면: WebKit·Safari의 `contenteditable`·포커스·선택 영역, 좁은 화면(390px) 모달·서랍의 `inert`와 키보드 갇힘을 본다.
