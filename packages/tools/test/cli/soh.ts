// SPDX-License-Identifier: MIT
import { vi } from 'vitest';
import { main } from '../../src/cli/soh';

/** `soh <args>`: its exit code, and what it printed to stdout and stderr. */
export function soh(...args: string[]): { code: number; out: string; err: string } {
  let out = '', err = '';
  const spies = [
    vi.spyOn(console, 'log').mockImplementation((...x: unknown[]) => void (out += x.join(' ') + '\n')),
    vi.spyOn(console, 'error').mockImplementation((...x: unknown[]) => void (err += x.join(' ') + '\n')),
  ];
  try {
    return { code: main(args), out, err };
  } finally {
    for (const s of spies) s.mockRestore();
  }
}
