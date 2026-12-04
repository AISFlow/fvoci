/**
 * The notices of the editor's local code formatter, `tidyrs-wasm`.
 *
 * Its npm package names MIT in `package.json` but ships no licence file, and
 * its WebAssembly (`tidy_bg.wasm`) compiles Rust crates under their own
 * permissive licences:
 *
 * - `tidy-wasm-license.txt`: the MIT `license` file from `lukeed/tidy` at the
 *   installed version;
 * - `tidy-wasm-crates.txt`: the Rust crate notices generated from `tidy`'s
 *   source (`crates/tidy_wasm/Cargo.toml`) against the repository's
 *   `about.toml` (exact `deny.toml` list, no extra exceptions).
 *
 * Both are listed in `THIRD_PARTY_NOTICES.txt` whenever `virtual:tidy-wasm` is
 * bundled into the app or one of its workers (tools/build/tidy-wasm.ts).
 *
 * After updating `tidyrs-wasm`, refresh `tidy-wasm-license.txt` and regenerate
 * `tidy-wasm-crates.txt` from the new tag (the build fails until the crates
 * file names the installed version):
 *
 *   git clone --depth 1 --branch v<version> https://github.com/lukeed/tidy.git target/tidy-whole
 *   cp target/tidy-whole/license apps/web/tools/licenses/tidy-wasm-license.txt
 *   RUSTUP_TOOLCHAIN=stable cargo about generate -m target/tidy-whole/crates/tidy_wasm/Cargo.toml \
 *     -c about.toml --target wasm32-unknown-unknown --locked --fail \
 *     apps/web/tools/licenses/tidy-wasm.hbs -o apps/web/tools/licenses/tidy-wasm-crates.txt
 *   rm -rf target/tidy-whole
 */
import { readFileSync } from 'node:fs';
import path from 'node:path';

import { packageDirectory, readPackageLicense, type PackageLicense } from './packages.ts';

const WASM_MODULE = 'virtual:tidy-wasm';
const LICENSE_FILE = path.join(import.meta.dirname, 'tidy-wasm-license.txt');
const CRATES_FILE = path.join(import.meta.dirname, 'tidy-wasm-crates.txt');

/** The licences of `tidyrs-wasm` (MIT text) and the Rust crates built into its WebAssembly. */
export function tidyWasmLicenses(bundledModules: readonly string[]): PackageLicense[] {
  if (!bundledModules.some((id) => id.includes(WASM_MODULE))) return [];
  const own = readPackageLicense('tidyrs-wasm');
  const directory = packageDirectory('tidyrs-wasm');
  const { version } = JSON.parse(readFileSync(path.join(directory, 'package.json'), 'utf8')) as {
    version: string;
  };
  const mitText = own.text || readFileSync(LICENSE_FILE, 'utf8').trim();
  if (!mitText) throw new Error(`${LICENSE_FILE} is empty`);
  const cratesText = readFileSync(CRATES_FILE, 'utf8').trim();
  if (
    !cratesText.includes(`\n  tidy ${version} `) ||
    !cratesText.includes(`\n  tidy_wasm ${version} `)
  ) {
    throw new Error(
      `${CRATES_FILE} is not for tidyrs-wasm ${version}: generate it again (see tidy-wasm.ts)`,
    );
  }
  const listed = /^Licenses: (.+)$/m.exec(cratesText)?.[1]?.split(' ') ?? [];
  if (listed.length === 0) throw new Error(`${CRATES_FILE}: no "Licenses:" line`);
  return [
    { ...own, text: mitText },
    {
      name: 'tidyrs-wasm WebAssembly (Rust crates)',
      version,
      identifier: listed.join(' AND '),
      text: cratesText,
    },
  ];
}
