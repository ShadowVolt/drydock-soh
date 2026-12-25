// SPDX-License-Identifier: MIT
// Every name a design has, so that the diagnostics can take them out of error messages: the ones given, and whatever
// the companion keeps under `name` or `names`.
const MOST = 5000;

export function namesIn(given: readonly (string | null)[], companion: unknown): string[] {
  const out = new Set<string>(given.filter((n): n is string => typeof n === 'string' && n !== ''));
  const todo: { v: unknown; named: boolean }[] = [{ v: companion, named: false }];
  while (todo.length && out.size < MOST) {
    const { v, named } = todo.pop()!;
    if (typeof v === 'string') {
      if (named && v !== '') out.add(v);
    } else if (v !== null && typeof v === 'object' && !ArrayBuffer.isView(v)) {
      for (const [k, x] of Object.entries(v)) todo.push({ v: x, named: named || k === 'name' || k === 'names' });
    }
  }
  return [...out];
}
