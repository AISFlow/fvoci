# fvoci Maintainer Handoff & Release Runbook

> **Snapshot**: `2026-12-04` (converged through `PR #210` — Public Intake Forms for Boards)  
> **Companion guides**: [docs/handoff.md](docs/handoff.md) (server conventions & pitfalls), [apps/web/docs/handoff.md](apps/web/docs/handoff.md) (web tooling & ports), [docs/configuration.md](docs/configuration.md) (authoritative key/env table, test-verified against `crates/server/src/config.rs`), [docs/fvoci-cdn.md](docs/fvoci-cdn.md) (reverse proxy, Amazon CloudFront & Cloudflare CDN/WAF/Tunnel rules).

---

## 1. Architecture Map (Server Crates, Contracts & Svelte 5 Web App)

`fvoci` is a single-repository multi-tenant SaaS workspace platform (Rust Edition 2024, MSRV `1.100`, Svelte 5 + Vite 8 + Tailwind CSS v4). All server and web layers share one default branch (`main`) and one generated API contract.

### 1.1 Rust Workspace (`Cargo.toml`)

| Crate / Directory | Role & Architectural Boundaries |
|---|---|
| `crates/model` (`fvoci-model`) | Pure domain types, validation (`Refusals`), rich-text `Body` schema & sanitization, card property types, board forms (`board_form`), CSV formula hardening (`csv_cell`), OIDC/PIPA/AI/Geo value models. Zero I/O, zero database or HTTP dependencies. |
| `crates/store` (`fvoci-store`) | PostgreSQL 17–19 persistence layer (`sqlx` 0.9, `SQLX_OFFLINE` via `.sqlx/`), `0001_baseline.sql` schema & migration runner, tenant-scoped `Scope` enforcing `SET LOCAL fvoci.org`, cross-org directory lookups (`directory/`), object storage abstraction (`local` disk & S3/R2 via `object_store`), and `REPEATABLE READ READ ONLY` snapshot reads. |
| `crates/collab` (`fvoci-collab`) | Isolated Yjs CRDT collaborative body engine (`yrs = "=0.28.2"`). Untrusted client binary updates are pre-scanned by `scan.rs` before decoding and executed in dedicated child worker processes (`RLIMIT_AS`, no DB/socket/file access). |
| `crates/server` (`fvoci-server`) | Axum 0.8 HTTP + WebSocket API (`api/`), application services & authorization (`app/`), session/OIDC/API token/MCP authentication, embedded i18n templates (`assets/templates/`), OpenSearch (`nori`) / Meilisearch indexing, transactional mail (SMTP, Cloudflare, SES, OCI), AI assistant proxy (operator key + AES-256-GCM BYOK), Google Maps geo proxy, Prometheus `/metrics` listener, and Unix admin socket. |
| `xtask` | Automated quality gate (`cargo xtask check` — 9 zero-exception checks), container-managed integration runner (`cargo xtask test`), OpenAPI drift checker (`cargo xtask openapi [--write]`), and Docker compose smoke harness (`cargo xtask docker`). |
| `contracts/` | Generated OpenAPI spec (`openapi.json`: **300 paths**, **402 operations**, **25 tags**, **445 schemas**), WebSocket protocol spec (`websocket.md`, `websocket.json`), and shared cross-language conformance vectors (`*-vectors.json`). |

Strict workspace lints (`[workspace.lints]`) enforce `-D warnings`, `unwrap_used`, `panic_in_result_fn`, `as_conversions`, `missing_docs`, and zero-exception static gates in `xtask/src/{layers,lengths,names,banned}.rs` (file ceiling 500 lines, function ceiling 100 lines, zero `*exceptions*.txt` files).

### 1.2 Svelte 5 Web App (`apps/web/`)

- **Stack**: Svelte 5.59 (runes), TypeScript 6.0, Vite 8.4 (Rolldown), Tailwind CSS v4, Bits UI / shadcn-svelte, Tiptap 3.35 + Yjs 13.6, Paraglide i18n (`messages/en.json`, `messages/ko.json`), Playwright 1.65 (Chromium + WebKit) & Storybook 10.6.
- **API & Pre-auth Entry (`src/app/`, `src/lib/api/`)**:
  - `src/lib/api/contract.ts` is generated from `contracts/openapi.json` via `pnpm --filter web run api:types`.
  - Pre-auth routes (`/login`, `/register`, `/shared/...`, `/forms/...`) stay minimal via chunk isolation (`tools/build/chunk-isolation.ts` `LAZY_FEATURES`), keeping initial boot JS flat (~31.8 kB gzipped / ~406 kB total boot) and lazy-loading heavy studios, charts, viewers, and authenticated workspace modules on demand.
- **25 Feature Modules (`apps/web/src/lib/features/`)**:
  - Core shell & identity: `shell`, `account`, `organization`, `notifications`, `operator-admin`, `search`, `today`, `time`
  - Boards & knowledge: `views` (Kanban, Table, Gallery, Calendar, Gantt, Timeline), `view-header`, `card`, `board-import`, `board-insights`, `forms` (public intake forms), `wiki`, `graph`, `canvas`
  - Vertical modules: `course` (learning/exams/reviews), `trip` (itinerary/settlement/maps), `diary` (personal 3-year diary), `ai`
  - Browser-local zero-upload studios: `document-studio` (`@rhwp/core` 0.9.0 HWP/HWPX + DOCX/PPTX/PDF), `academic` (statistical tables & citations), `filing-compare` (structured filing diff), `academic-rnr` (peer-review response & revision matrix)

---

## 2. PostgreSQL 18 Baseline Schema (`0001_baseline.sql`)

All database state starts from a **single locked baseline migration**: `crates/store/schema/postgres/0001_baseline.sql` (**2,582 lines**; zero `0002+` incremental files). PostgreSQL **17, 18, and 19** are officially supported (PostgreSQL 16 and earlier are rejected at startup; SQLite is unsupported and rejected before touching disk).

### 2.1 Structural Summary

| Schema Element | Count | Enforcement Mechanism |
|---|---|---|
| Tables (`CREATE TABLE`) | **84** | Normalized `timestamptz` timestamps, UUIDv7 IDs, composite `(org_id, ...)` foreign keys across tenant tables |
| Row-Level Security (`org_wall`) | **67** | Every org-scoped table has both `ENABLE ROW LEVEL SECURITY` and `FORCE ROW LEVEL SECURITY` bound to `current_setting('fvoci.org', true)` / `fvoci.system` |
| Triggers (`CREATE TRIGGER`) | **20** | Cross-table invariants including `board_forms_of_shared_boards` (blocks forms on `Diary` / `personal` orgs) and immutable audit/PIPA ledger protections |
| Indexes (`CREATE [UNIQUE] INDEX`) | **180** | Verified by `crates/store/tests/store/foreign_key_indexes.rs` (every FK has a leading-column index) |
| Offline SQLx Cache (`.sqlx/`) | **5** | Compile-time `checked_select!` queries verified on PG 17, 18, and 19 without a live DB (`SQLX_OFFLINE=true`) |

### 2.2 Role & Isolation Model

- **Two-role separation**: Superuser (`postgres`, table owner) runs `fvoci-server --migrate`. The runtime server connects as unprivileged role **`fvoci`** (`NOSUPERUSER NOBYPASSRLS`, DML privileges only). Even a compromised app process cannot disable RLS or alter policies.
- **Organization kinds**: `organizations.kind` is `'shared'` (collaborative organizations) or `'personal'` (`My Space`, strictly isolated from org admins and `/admin`).
- **Single-writer advisory lock**: Each `fvoci-server` process acquires a session-level PostgreSQL advisory lock on a dedicated connection outside the pool (requiring direct PostgreSQL or session-mode pooling — never transaction-mode PgBouncer).
- **PIPA immutable ledgers**: `operator_audit_log` (2-year retention), `admin_privilege_log` (3-year retention), `privacy_destruction_log` (3-year de-identified proof), and `user_consent_log` (policy version/timestamp/IP/UA).

---

## 3. Clean-Room Boot, Verification & Production Runbook

### 3.1 Clean-Room Local Bootstrap & Full Verification

Prerequisites: Rust `1.100+`, Docker (for `postgres:18` and S3 test containers), Node `26`, `pnpm@12.23.0`, Playwright browsers (`chromium`, `webkit`), `cargo-deny`, and `sqlx-cli` `0.9.1` (only for step 5: `cargo install sqlx-cli --version 0.9.1 --locked --no-default-features --features postgres,rustls`).

```bash
# 1. Verify clean-room PG18 0001_baseline.sql bootstrap from an empty database
docker run -d --name fvoci-pg-clean -e POSTGRES_PASSWORD=fvoci-test -e POSTGRES_DB=fvoci -p 127.0.0.1:15434:5432 postgres:18
until docker exec fvoci-pg-clean pg_isready -U postgres -d fvoci; do sleep 1; done
docker exec -i fvoci-pg-clean psql -U postgres -d fvoci -v ON_ERROR_STOP=1 < crates/store/schema/postgres/0001_baseline.sql
docker rm -f fvoci-pg-clean

# 2. Rust static gate (9/9 steps: fmt, clippy -D warnings, unit tests, doc, names/banned, layers, lengths, OpenAPI, cargo-deny)
cargo xtask check

# 3. Full Rust + PostgreSQL 18 + S3 integration suite (auto-manages fvoci-test-postgres :15434 and fvoci-test-s3 :18333)
cargo xtask test
# Override container names/ports for isolated parallel runs:
# FVOCI_TEST_PG_CONTAINER=... FVOCI_TEST_PG_PORT=... FVOCI_TEST_S3_CONTAINER=... FVOCI_TEST_S3_PORT=... cargo xtask test

# 4. Install workspace JS dependencies once (required before `api:types` and all `pnpm --filter web` commands)
pnpm install --frozen-lockfile

# 5. Contract & SQLx regeneration (only when routes or checked queries change)
#    Note: `cargo xtask test` creates the unprivileged `fvoci` role inside `fvoci-test-postgres`
#    and stops the container on exit; start it before running `sqlx-prepare.sh` or `e2e:live`.
cargo xtask openapi --write
pnpm --filter web run api:types
docker start fvoci-test-postgres
until docker exec fvoci-test-postgres pg_isready -U postgres -d fvoci; do sleep 1; done
FVOCI_STORE_TEST_SUPERUSER_CONN_STRING="postgres://postgres:fvoci-test@127.0.0.1:15434/fvoci?sslmode=disable" \
  .github/scripts/sqlx-prepare.sh

# 6. Web app verification (typecheck, lint, prettier, licenses, i18n, lengths, Svelte autofixer, 3-TZ unit tests, build, E2E)
pnpm --filter web run check
pnpm --filter web run test            # runs Vitest across UTC, Asia/Seoul, Pacific/Kiritimati
pnpm --filter web run build
pnpm --filter web run e2e             # Chromium desktop + mobile
pnpm --filter web run e2e:apple       # WebKit Safari / iPhone / iPad
pnpm --filter web run test:storybook

# 7. Live full-stack E2E (requires built server binary + web dist + running `fvoci-test-postgres` with `fvoci` role)
cargo build -p fvoci-server --bins --examples
docker start fvoci-test-postgres
until docker exec fvoci-test-postgres pg_isready -U postgres -d fvoci; do sleep 1; done
FVOCI_STORE_TEST_CONN_STRING="postgres://fvoci:fvoci-test@127.0.0.1:15434/fvoci?sslmode=disable" \
FVOCI_STORE_TEST_SUPERUSER_CONN_STRING="postgres://postgres:fvoci-test@127.0.0.1:15434/fvoci?sslmode=disable" \
  pnpm --filter web run e2e:live
docker stop fvoci-test-postgres
```

### 3.2 CI Pipeline (`.github/workflows/ci.yml`)

Every PR and push to `main` runs `.github/scripts/plan.sh` followed by parallel shards:
- `cargo xtask check` + S3 tests + workflow lint (`actionlint`, `shellcheck`, `plan-verdict-tests.sh`, `zizmor`)
- `cargo xtask test (PostgreSQL)` split 3 ways (PG 18) + `crates/store/tests/store` on **PostgreSQL 17 and 19** (`sqlx --check`)
- `web check`, `web test` (3 time zones), `web build`, `web test:storybook`
- `web e2e` (4 Chromium shards), `web e2e:apple` (10 WebKit shards), `web e2e:live` (`first-use`, `orgs`)
- Aggregated by `ci-done` (must conclude `SUCCESS` before merge).

### 3.3 Production Docker Compose Deployment (`docker/compose.yaml`)

```bash
# 1. Configure secrets (never commit docker/.env)
cp docker/.env.example docker/.env
# Generate required secrets:
#   POSTGRES_PASSWORD      = openssl rand -hex 24
#   FVOCI_DB_PASSWORD      = openssl rand -hex 24
#   FVOCI_SECRET_KEY       = openssl rand -base64 32   (seals OIDC / BYOK keys; back up separately!)
#   FVOCI_SEARCH_PASSWORD  = openssl rand -hex 24
#   FVOCI_METRICS_TOKEN    = openssl rand -hex 32

# 2. Build & smoke-test full stack (server + web + PG18 + OpenSearch nori)
cargo xtask docker

# 3. Production boot with machine-sized Postgres override (see docs/configuration.md "PostgreSQL 컨테이너의 튜닝")
docker compose -f docker/compose.yaml -f override.yaml up -d --wait
# Optional profiles: --profile s3 (SeaweedFS), --profile mail (Mailpit),
#                    --profile tunnel (cloudflared), --profile observability (Prometheus on 127.0.0.1:9090)

# 4. Safe backup, offsite mirror (rclone), and zero-leak update
#    Local backup works out of the box; for `--offsite`, first copy `docker/offsite.conf.example`
#    to `~/.config/fvoci/offsite.conf` (`chmod 600`) and configure your destination bucket.
docker/backup.sh -f docker/compose.yaml -f override.yaml
# With `~/.config/fvoci/offsite.conf` configured:
# docker/backup.sh -f docker/compose.yaml -f override.yaml --offsite
# Before updating: place the release's updated `docker/` files and set `FVOCI_IMAGE`
# (and `FVOCI_SEARCH_IMAGE` if changed) in `docker/.env`; `--commit <sha>` verifies `/api/v1/ping` after pull/up.
docker/update.sh -f docker/compose.yaml -f override.yaml --commit <sha>

# 5. Clean-room restore into fresh volumes (refuses any existing fvoci container, non-empty DB, or non-empty volume):
#    First take a safety backup above if preserving an existing host, then tear down and remove project volumes
#    (`docker compose -f docker/compose.yaml -f override.yaml down` + remove `postgres-data` and `fvoci-data`),
#    place the matching `docker/.env` (same `FVOCI_SECRET_KEY`), and run:
docker/restore.sh -f docker/compose.yaml -f override.yaml <backup-folder>
#    When `FVOCI_FILE_STORAGE=s3` (e.g., Cloudflare R2), `restore.sh` restores only the database (not bucket
#    objects). If `files/reconcile` reports missing objects, copy them back without overwriting before re-checking:
# docker/offsite.sh -f docker/compose.yaml -f override.yaml restore-files
```

### 3.4 Key Environment Variables & Secrets (`docs/configuration.md`)

All runtime secrets in `docker/compose.yaml` are mounted as `/run/secrets/*` files (never plain container env vars):

| Category | Variables / Secret Files | Notes |
|---|---|---|
| Core HTTP & TLS | `FVOCI_SERVER_URL`, `FVOCI_BIND` (`127.0.0.1`), `FVOCI_HOST_PORT` (`8080`), `FVOCI_TRUSTED_PROXIES`, `FVOCI_ORG_CREATION` (`first_user_only` \| `open`) | `https://` activates `Secure` + `__Host-fvoci_session` cookie. Set `FVOCI_TRUSTED_PROXIES` behind Amazon CloudFront, Cloudflare CDN/WAF/Tunnel, or Nginx (`docs/fvoci-cdn.md`). |
| Database | `FVOCI_DATABASE_KIND=postgres`, `FVOCI_DATABASE_CONNECTION`, `PGPASSWORD_FILE`, `FVOCI_DATABASE_MAX_CONNECTIONS` (`20`) | `roles` creates `fvoci` role; `migrate` runs `fvoci-server --migrate` as `postgres` before `fvoci` starts. |
| Encryption & Metrics | `FVOCI_SECRET_KEY_FILE`, `FVOCI_METRICS_ADDRESS` (`0.0.0.0:9092`), `FVOCI_METRICS_TOKEN_FILE` | `FVOCI_SECRET_KEY` seals OIDC secrets & org BYOK AI/Geo keys (AES-256-GCM). |
| Object Storage | `FVOCI_FILE_STORAGE` (`local` \| `s3`), `FVOCI_FILE_STORAGE_S3_{ENDPOINT,BUCKET,REGION,HTTPS,KEY_PREFIX}`, `AWS_ACCESS_KEY_ID_FILE`, `AWS_SECRET_ACCESS_KEY_FILE` | Compatible with Cloudflare R2, AWS S3, OCI Object Storage, SeaweedFS/MinIO. Configure bucket lifecycle `AbortIncompleteMultipartUpload` (2 days). |
| Search | `FVOCI_SEARCH_ENGINE` (`opensearch` \| `meilisearch`), `FVOCI_SEARCH_URL`, `FVOCI_SEARCH_USERNAME`, `FVOCI_SEARCH_PASSWORD_FILE`, `FVOCI_SEARCH_CA_FILE` | Built-in `search` service runs OpenSearch with Korean `nori` + self-managed CA; falls back cleanly to DB search if disabled. |
| Mail | `FVOCI_MAIL_TRANSPORT` (`smtp` \| `cloudflare` \| `ses` \| `oci`), `FVOCI_MAIL_FROM`, `FVOCI_EMAIL_VERIFICATION`, provider secret file (`*_FILE`) | `FVOCI_EMAIL_VERIFICATION=true` requires an active transport (server refuses startup without one). |
| Optional AI & Geo | `FVOCI_ANTHROPIC_API_KEY_FILE`, `FVOCI_ANTHROPIC_DEFAULT_MODEL`, `FVOCI_AI_REQUESTS_PER_{USER,ORG}_HOUR`, org BYOK (`org_ai_settings`, `org_geo_settings`) | Optional. Never transmits `Diary` data under any setting. |
| Legal & Viewer Flags | `FVOCI_TERMS_URL`, `FVOCI_PRIVACY_URL`, `FVOCI_SECURITY_CONTACT`, `FVOCI_ALLOW_PUBLIC_LINKS`, `FVOCI_ALLOW_HWP_VIEWER` | Setting `TERMS_URL` or `PRIVACY_URL` enables age (14+) & policy consent gating at registration/invite accept. |

---

## 4. Shipped Capability Inventory (Through `PR #210`)

- **Identity, Multi-Tenancy & Security**:
  - Email-first login with auto-generated mutable `@handle`, Argon2id password hashing, optional email verification, password reset, email-change confirmation, 30-day grace account deletion with automatic hourly erasure & de-identification.
  - Organizations (`shared` + `personal`), Workspaces, Teams, Guests (scoped per-container invites & child links), OIDC SSO (with dual-provider migration grace window), scoped API tokens, and MCP server (`15` tools).
  - `/admin` SaaS operator console requiring Step-Up password confirmation + mandatory access reason logging into immutable PIPA ledgers (`operator_audit_log`, `admin_privilege_log`, `privacy_destruction_log`, `user_consent_log`), plus self-service JSON personal-data export.
- **Boards, Real-Time Collab & Analytics**:
  - 6 views (Kanban, Table, Gallery, Calendar with time-grid/DST handling, Gantt with cycle-safe auto-shift & milestones, Timeline), card hierarchy, comments/versions, emoji reactions, activity history, favorites, bulk edits, quick/compound filters, CSV/Markdown/archive import & export.
  - Real-time collaborative card/page bodies via sandboxed Yjs worker processes + WebSocket presence & notifications, plus body version history and diff/restore.
  - **Atomic Board Snapshot (`PR #209`)**: `GET /api/v1/w/{workspaceId}/boards/{boardId}/snapshot` executes in one `REPEATABLE READ READ ONLY` transaction behind `org_wall` (`6 -> 1` HTTP requests & DB txns on board open, `-38%` fully-named latency, `Sight::InWorkspace` guest anti-leak).
  - **Board Insights Studio (`PR #208`)**: Lazy-loaded analytics studio (KPIs, Bar/Donut, Assignee×Status workload, 6-bucket Deadline horizon, power-of-two rescaled numeric stats + R-7 IQR, drill-down view filtering, Markdown copy, standalone sRGB SVG export, read-only public `/shared/...` support).
  - **Public Intake Forms (`PR #210`)**: `board_forms` squashed into `0001_baseline.sql` with `org_wall` RLS and `board_forms_of_shared_boards` trigger; anonymous `/forms/{token}` intake creating board cards inside a single board-locked transaction, conditional fields, hidden defaults, OS CSPRNG uniform/balanced random assignment, constant-time token lookup, uniform `404`, `30/10m` per-IPv6-`/64` rate limit, `64 KiB` body cap, stale-property pruning, and zero boot-bundle growth (`+0 B`).
- **Wikis, Knowledge Graph & Cross-Module Navigation**:
  - Hierarchical Wikis (depth up to 10, up to 5,000 pages, backlinks, page versions, Markdown/ZIP import/export), interactive Knowledge Graph & Canvas, Unified `⌘K` Search (`PR #205`), and Workspace Entry / Today / Time tracking (`PR #206`).
- **Vertical Modules & Personal Space**:
  - **Courses (`Course/Unit`)**: Lectures, studies, meetings, attendance/progress (participant-scoped), quizzes/exams (class averages disclosed only after close with `>= 5` participants), spaced reviews, and study time logs.
  - **Trips (`Trip`)**: Multi-day itineraries, multi-currency expense settlement, built-in vector maps + optional server-proxied Google Maps Platform (zero client IP/cookie forwarding).
  - **Personal Space (`My Space`) & 3-Year `Diary`**: Multi-volume personal diaries with **5-way 0% isolation** (blocked from org admins, `/admin`, `.ics` feeds, external AI, and external map proxies; public links strictly forbidden).
- **File Viewers & 4 Browser-Local Studios**:
  - Sandboxed in-browser preview for HWP/HWPX (`@rhwp/core 0.9.0`, toggleable via `FVOCI_ALLOW_HWP_VIEWER`), DOCX, PPTX, PDF, and images, with up to 50 file versions.
  - 4 dedicated zero-upload local studios (`DocumentStudio`, `AcademicStudio`, `FilingCompareStudio` `#199`, `AcademicRnrStudio` `#200`) running 100% in browser memory until the user explicitly saves to a board or wiki.
- **Built-in AI Assistant**:
  - Card, wiki page, and course unit summarization/drafting/self-check quizzes via operator key or org-level AES-256-GCM sealed BYOK (`Diary` 0% excluded).

---

## 5. Known Operational Limits & Intentional Non-Goals

1. **Single-process writer per database**: Horizontal multi-replica server deployment against one PostgreSQL database is **not supported**. WebSocket fan-out, presence, rate limiters, mail queues, pending upload tracking, and collaborative Yjs worker routing live in server memory and are guarded by the PostgreSQL session advisory lock. Deployments must stop the old container before starting the new one (`Recreate`, handled automatically by `docker/update.sh`).
2. **PostgreSQL 17–19 only (no SQLite, no down-migrations)**: SQLite and PG `<= 16` are intentionally rejected. Schema upgrades are forward-only; rollback after a schema change uses `docker/restore.sh` from the pre-update `pg_dump -Fc` backup.
3. **In-memory mail queue & graceful shutdown**: Unsent emails remaining in memory past the 10-second shutdown grace window are dropped and counted in shutdown logs. Bounce/complaint webhooks (SES SNS / OCI Events / Cloudflare) are not yet wired.
4. **Release binary stack traces**: `[profile.release]` compiles with `lto = "thin"`, `codegen-units = 1`, and `strip = "symbols"` (~57 MB binary). Panic logs retain message, file, and line number, but symbol backtraces contain addresses only.
5. **Public Intake Forms (`PR #210`) intentional boundaries**:
   - Anonymous submissions are capped at `64 KiB` JSON and `30` attempts per 10 minutes per IPv6 `/64` (or IPv4).
   - Forms deliberately do **not** accept file uploads, person/user pickers, or cross-board relation links, and are blocked on `personal` organizations, `Diary`, and board templates.
   - Consent text versioning/digest attestation on wire submissions and automatic dropdown refresh when a select option is replaced mid-fill are intentionally deferred out of `#210` scope.
6. **Object storage without versioning (e.g., Cloudflare R2)**: Permanently deleted attachments are purged from object storage within 1 hour; point-in-time DB recovery requires running `docker/backup.sh --offsite` (`docker/offsite.sh` immutable file copy into a versioned secondary bucket with `>= 35`-day lifecycle).
7. **CDN / Reverse-Proxy requirements (`docs/fvoci-cdn.md`)**: Whether fronting with **Amazon CloudFront** or **Cloudflare CDN/WAF/Tunnel**, `/api/*` and `/ws` must disable caching and forward all viewer cookies/headers (`__Host-fvoci_session`, `Origin`), origin read timeout must be `>= 120s` for archive exports, WAF body-size rules must exempt 8 MiB chunked upload paths, and direct origin access must be firewalled.
8. **Browser / test coverage boundaries**: Automated E2E covers headless Chromium (desktop + mobile) and WebKit (Safari / iPhone / iPad viewports). Real physical mobile devices, Firefox, screen readers, Korean IME composition edge cases, and native Apple SwiftUI apps are outside the automated CI matrix.
9. **Pre-commercial sign-offs**: Before opening paid public SaaS registration, operators must populate corporate entity / CPO fields in legal policies, complete legal counsel review of PIPA/DPA/cross-border notices, verify font-metric redistribution licensing for `@rhwp/core` if shipping HWP editing commercially, and configure external billing/PG integration.
