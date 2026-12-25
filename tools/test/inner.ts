// SPDX-License-Identifier: MIT
// The core's own functions, for a test that needs one the api doesn't give: the harness module has them under the names of
// the TypeScript files they came from (core-rs/rust/src/api/bind). Values cross; nothing is shared with the api's module.
import { SohError } from '../../packages/core-rs/src/errors';
import { loadCoreSync, type CoreInstance } from '../../packages/core-rs/src/loader';
import { handleOf } from '../../packages/core-rs/src/wire';

let core: CoreInstance | null = null;
type Given = { readonly ok: unknown } | { readonly refusal: { readonly message: string } };

/** A design or companion of the api stands for one in the api's own module: it goes to this one as the plain value a copy of it is. */
const whole = (v: unknown): unknown => (v !== null && typeof v === 'object' && handleOf(v) ? { ...v } : v);

/** What `fn` (as 'state-parts.encodeTurret') gives for `args`. A refusal is thrown. */
export function inner<T>(fn: string, ...args: readonly unknown[]): T {
  core ??= loadCoreSync({ harness: true });
  const [r] = core.call(`h:${fn}`, { inputs: [args.map(whole)] } as never) as unknown as [Given];
  if ('refusal' in r) throw new SohError(r.refusal.message);
  return r.ok as T;
}
