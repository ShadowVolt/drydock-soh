// SPDX-License-Identifier: MIT
// `soh help`, `soh --help` and `soh -h` print the usage to stdout and succeed; a command soh doesn't know still prints it
// to stderr and fails with 2.
import { describe, expect, it } from 'vitest';
import { soh } from './soh';

/** Every command the usage names, in the order it names them. */
const COMMANDS = ['info', 'check', 'paths', 'render', 'import', 'place', 'fit', 'roundtrip', 'gate'];

describe('soh help', () => {
  for (const ask of ['help', '--help', '-h']) {
    it(`soh ${ask} prints the usage to stdout and exits 0`, () => {
      const r = soh(ask);
      expect(r.code).toBe(0);
      expect(r.err).toBe('');
      expect(r.out).toMatch(/^usage: soh /);
      for (const c of COMMANDS) expect(r.out).toContain(`soh ${c} `);
      expect(r.out).toContain('gate --max <outdir>');
    });
  }

  it('a command soh does not know prints the usage to stderr and exits 2', () => {
    for (const args of [['frobnicate'], [], ['info']]) {
      const r = soh(...args);
      expect(r.code).toBe(2);
      expect(r.out).toBe('');
      expect(r.err).toMatch(/^usage: soh /);
    }
  });
});
