// SPDX-License-Identifier: MIT
// Where the module's file is. This is the source tree's answer: the package's core-rs.wasm, or the file $SOH_CORE_WASM
// names (a module just built, build/local.mjs --out, to try it without changing a committed file). In a bundle the app's
// build puts another in this file's place (packages/app/vite-core.ts): the copy beside the bundle, with its sha256, and
// no variable to change it.
const env = (globalThis as { process?: { env?: Record<string, string | undefined> } }).process?.env;

export const CORE_FILE: {
  /** For node:fs in Node, for `fetch` on a page. */
  readonly at: string | URL;
  /** The only content the loader takes from it; null: any. */
  readonly sha256: string | null;
} = { at: env?.['SOH_CORE_WASM'] || new URL('../core-rs.wasm', import.meta.url), sha256: null };
