// SPDX-License-Identifier: MIT
// The Claude tools doc's route table is the guide's steps as they are in the core, so it can't drift from them.
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { GUIDE_STEPS } from '@drydock-soh/core/api';

const DOC = join(dirname(fileURLToPath(import.meta.url)), '..', '..', '..', 'docs', 'claude-tools.md');

/** The table docs/claude-tools.md shows between its route-table markers. */
export function routeTable(): string {
  const cell = (s: string): string => s.replaceAll('|', '/');
  return [
    '| Step | Id | Route | Why |',
    '|---|---|---|---|',
    ...GUIDE_STEPS.map((s) => `| ${cell(s.title)} | \`${s.id}\` | ${s.route} | ${cell(s.routeWhy)} |`),
  ].join('\n');
}

describe('docs/claude-tools.md', () => {
  it('shows the guide\'s route table exactly as the guide has it', () => {
    const text = readFileSync(DOC, 'utf8').replaceAll('\r\n', '\n');
    const m = /<!-- route-table:start -->\n([\s\S]*?)\n<!-- route-table:end -->/.exec(text);
    expect(m, 'docs/claude-tools.md has no route-table markers').not.toBeNull();
    expect(m![1]).toBe(routeTable());
  });
});
