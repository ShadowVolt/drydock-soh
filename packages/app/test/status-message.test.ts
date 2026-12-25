// SPDX-License-Identifier: MIT
// The status bar's message kinds (look brief §2.3, §9 item 6): a problem after the filled circle in --problem, a note
// after the ring, anything else plain.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { messageLook } from '../src/renderer/status-message';

describe('status bar messages', () => {
  it('a problem and a note each come with their glyph; a plain message with none', () => {
    expect(messageLook('problem')).toEqual({ glyph: 'problem', kind: 'problem' });
    expect(messageLook('note')).toEqual({ glyph: 'note', kind: 'note' });
    expect(messageLook('warning')).toEqual({ glyph: 'warning', kind: 'warning' });
    expect(messageLook('plain')).toEqual({ glyph: null, kind: 'plain' });
    expect(messageLook()).toEqual({ glyph: null, kind: 'plain' });
  });

  it('the page draws a problem message in --problem', () => {
    const html = readFileSync(join(__dirname, '..', 'index.html'), 'utf8');
    expect(html).toMatch(/#status-message\[data-kind='problem'\][^{]*\{[^}]*color: var\(--problem\)/);
  });
});
