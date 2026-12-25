// SPDX-License-Identifier: MIT
// What the core said where the page goes on without its answer (a row left out, a figure not shown): the log hears it, so
// that a fault can't hide behind an empty field. A selection or a pointer asks the same again and again, so each thing is
// logged once.
const said = new Set<string>();
const MOST = 500;

/** Logs that `what` had no answer because of `err`: a refusal of the core's as a warning, anything else as an error. */
export function noAnswer(what: string, err: unknown): void {
  const refused = err instanceof Error && err.name === 'SohError';
  const key = `${what}: ${err instanceof Error ? `${err.name}: ${err.message}` : String(err)}`;
  if (said.has(key)) return;
  if (said.size >= MOST) said.clear();
  said.add(key);
  if (refused) console.warn(`no answer from the core: ${key}`);
  else console.error(`no answer from the core: ${what}`, err);
}

/** For a promise's `catch`: logs as `noAnswer` does and gives null. */
export const orNull = (what: string) => (err: unknown): null => (noAnswer(what, err), null);
