// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import { GUIDE_STEPS } from '@drydock-soh/core/api';
import { contentsTools } from '../src/tools/contents';

describe('the tools for what stands in rooms', () => {
  it('are named in the guide page on what stands in a room', () => {
    const step = GUIDE_STEPS.find((s) => s.id === 'interior-contents')!;
    for (const t of contentsTools) expect(step.tools).toContain(t.name);
  });
});
