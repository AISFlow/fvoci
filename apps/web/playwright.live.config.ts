import { defineConfig, devices, type Project } from '@playwright/test';

/**
 * End-to-end tests against the real server: `pnpm --filter web run e2e:live`.
 *
 * tools/live-server.ts starts the server built in this checkout (`cargo
 * build -p fvoci-server --bins --examples`, which builds the fake OpenID
 * Connect provider beside it, on the next port, and the fake search server it
 * searches through, nine ports up) on a PostgreSQL database of its own, made on
 * the server of the tests (.github/scripts/test-services.sh `postgres`), with a
 * new data folder under `target/web-live/`, serving this app's build (`pnpm run
 * build` first). The server stops when the run ends, passed or failed, and its
 * database goes.
 *
 * `FVOCI_LIVE_PORT` moves it to another port (18510 by default), so that
 * two checkouts can run at once. The tests share the one server: each makes
 * the accounts and boards it needs, under names of its own.
 *
 * The servers and their tests come in two groups that share nothing, and
 * `FVOCI_LIVE_SUITE` runs one of them alone (the CI runs each on a machine of
 * its own): `first-use`, the server above and the tests of `first-use`, `desktop`
 * and `sso`; `orgs`, the open server four ports up and the one
 * that confirms registrations by mail eight up, and the tests of
 * `organizations` and `verifying`. Unset or empty, a run has both; any other
 * value stops it.
 */
const PORT = Number(process.env.FVOCI_LIVE_PORT ?? 18510);
/** The tests of the first use of a server (e2e-live/first-use.spec.ts). */
const FIRST_USE = /first-use\.spec\.ts$/;
/** The tests of the open server, which has no search server: its database is searched. */
const ORGANIZATIONS = /(organizations|search-database)\.spec\.ts$/;
/** The tests of a server that confirms the address of a registration by mail. */
const VERIFYING = /verify-email\.spec\.ts$/;

/** The tests that close the server's one organization to passwords. */
const SSO = /(^|\/)sso(-operator|-pending|-provider-move)?\.spec\.ts$/;

/** Tests, and the arguments of tools/live-server.ts for each server they run against. */
interface Suite {
  projects: Project[];
  servers: string[];
}

// The tests of the first use start on a server that nobody has used: they
// run first, and make the administrator the others work beside. The test
// that closes that administrator's organization to passwords runs after the
// others are done, whose passwords it would refuse meanwhile (alone:
// `e2e:live --project=sso --no-deps`).
const ONE_ORGANIZATION: Suite = {
  projects: [
    { name: 'first-use', testMatch: FIRST_USE, use: { ...devices['Desktop Chrome'] } },
    {
      name: 'desktop',
      testIgnore: [FIRST_USE, ORGANIZATIONS, SSO, VERIFYING],
      dependencies: ['first-use'],
      use: { ...devices['Desktop Chrome'] },
    },
    {
      name: 'sso',
      testMatch: SSO,
      dependencies: ['desktop'],
      use: { ...devices['Desktop Chrome'] },
    },
  ],
  servers: [`${PORT}`],
};

const ORGS: Suite = {
  projects: [
    {
      name: 'organizations',
      testMatch: ORGANIZATIONS,
      use: { ...devices['Desktop Chrome'], baseURL: `http://localhost:${PORT + 4}` },
    },
    {
      name: 'verifying',
      testMatch: VERIFYING,
      use: { ...devices['Desktop Chrome'], baseURL: `http://localhost:${PORT + 8}` },
    },
  ],
  servers: [`${PORT + 4} --organizations`, `${PORT + 8} --verifying`],
};

const SUITE = process.env.FVOCI_LIVE_SUITE ?? '';

/** The groups `FVOCI_LIVE_SUITE` asks for; a name it does not know stops the run. */
function suites(): Suite[] {
  switch (SUITE) {
    case '':
      return [ONE_ORGANIZATION, ORGS];
    case 'first-use':
      return [ONE_ORGANIZATION];
    case 'orgs':
      return [ORGS];
    default:
      throw new Error(
        `FVOCI_LIVE_SUITE is ${JSON.stringify(SUITE)}: it is first-use, orgs, or unset for both`,
      );
  }
}

const chosen = suites();

export default defineConfig({
  testDir: 'e2e-live',
  outputDir: 'test-results/live',
  forbidOnly: Boolean(process.env.CI),
  reporter: [['list']],
  // One server, one database: the tests run one after another.
  workers: 1,
  use: {
    baseURL: `http://localhost:${PORT}`,
    trace: 'retain-on-failure',
  },
  projects: chosen.flatMap((suite) => suite.projects),
  webServer: chosen
    .flatMap((suite) => suite.servers)
    .map((server) => ({
      command: `node tools/live-server.ts ${server}`,
      // No `url` or `port`: on this host a connection to a closed port hangs
      // instead of being refused (playwright.config.ts says more).
      wait: { stdout: /live: http/ },
      stdout: 'pipe',
      stderr: 'pipe',
      timeout: 60_000,
      gracefulShutdown: { signal: 'SIGTERM', timeout: 15_000 },
    })),
});
