// SPDX-License-Identifier: MIT
// The api's constants and tables stay TypeScript (src/api/constants.ts, tables.ts), so that a page can read them before a
// module is there. Rust has its own of the same values: here the two are compared, each by the harness's binding of the
// constant's name (h:<file>.<NAME>).
import { describe, expect, it } from 'vitest';
import * as constants from '../src/api/constants';
import * as tables from '../src/api/tables';
import { loadCoreSync } from '../src/loader';

const api = new Map<string, unknown>(Object.entries({ ...constants, ...tables }).filter(([n, v]) => /^[A-Z][A-Z_0-9]+$/.test(n) && typeof v !== 'function'));

/** Those Rust has no constant by the name for, each with where its values are instead. A new one goes here only with that. */
const NO_BINDING: Readonly<Record<string, string>> = {
  AMEND_STALE: 'words of the host (core/src/host)',
  EDIT_DOCS: 'the documents of the edits, TypeScript alone',
  EDIT_OPS: 'op_table.rs, by row',
  EDIT_SIGNATURES: 'op_table.rs, by row',
  FIT_DEFAULTS: 'interior/fit.rs: api.call gives it (the interior has no bindings)',
  FLOOR_CUT_ABOVE_FT: "a default of the app's floor view",
  GUIDE_STEPS: 'the guide, TypeScript alone',
  HOST_ONLY: "names of the api's exports",
  HULL_SHAPE_OPS: 'op_table.rs, by row',
  INTERIOR_CHECKS: 'interior/checks.rs: api.call gives it',
  LIBRARY_HASH_KEY: "a host's own name",
  MAX_IMAGE_PIXELS: 'h:image.IMAGE_CALL_PIXELS',
  NO_HULL_SHAPE_OPS: 'op_table.rs, by row',
  REFERENCE_VIEWS: 'h:reference.FIT_VIEWS',
  REPORT_SECTIONS: 'report_text.rs, by name',
  SCREEN_LAYOUTS: 'layouts.rs, by row',
  SCREEN_OPTION_SCHEMA: 'made of h:option-bags.SCREEN_OPTION_FIELDS',
  TEXTURE_OPTION_SCHEMAS: 'made of h:option-bags.TEXTURE_OPTION_FIELDS',
  TURNS_PER_PATCH_DEG: 'interior/costs.rs: api.call gives it',
};

describe("the api's constants", () => {
  const core = loadCoreSync({ harness: true });
  const bindings = new Map<string, string[]>();
  for (const op of core.ported()) {
    const name = /^h:[^.]+\.([A-Z][A-Z_0-9]+)$/.exec(op)?.[1];
    if (name && api.has(name)) bindings.set(name, [...(bindings.get(name) ?? []), op]);
  }

  it('are all bound but those named here', () => {
    expect([...api.keys()].filter((n) => !bindings.has(n)).sort()).toEqual(Object.keys(NO_BINDING).sort());
  });

  it("HULL_SHAPE_OPS are the table's, in any order", () => {
    const [ops] = core.call('api.call', { fn: 'HULL_SHAPE_OPS', args: [] }) as [string[]];
    expect([...ops].sort()).toEqual([...(api.get('HULL_SHAPE_OPS') as string[])].sort());
  });

  // Those the harness has no binding of, since nothing of the TypeScript core's is there to compare: from the api's own table.
  it.each(['EDIT_OPS', 'EDIT_SIGNATURES', 'FIT_DEFAULTS', 'INTERIOR_CHECKS', 'TURNS_PER_PATCH_DEG'])("%s is the table's", (name) => {
    expect(core.call('api.call', { fn: name, args: [] })).toEqual([api.get(name)]);
  });

  // A folder's index gives a constant of one of its files again, so a name may have two bindings: each must agree.
  it.each([...bindings].flatMap(([name, ops]) => ops.map((op) => [name, op] as const)))("%s is Rust's %s", (name, op) => {
    // A binding of the harness takes a batch of argument lists, and gives a result for each.
    expect(core.call(op, { inputs: [[]] })).toEqual([{ ok: api.get(name) }]);
  });
});
