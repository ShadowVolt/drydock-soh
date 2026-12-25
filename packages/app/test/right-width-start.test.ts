// SPDX-License-Identifier: MIT
// The right panels' start width, shared by the Model, Surface and Systems tabs (--right-width): a share of the window's
// width within the panel's limits, set once when the page starts and never over a width the user dragged.
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { applyStartRightWidth, RIGHT_PANEL, startRightWidth } from '../src/renderer/model/model-workspace';

/** A page root that keeps its inline custom properties. */
function root() {
  const v = new Map<string, string>();
  return { style: { getPropertyValue: (k: string) => v.get(k) ?? '', setProperty: (k: string, x: string) => void v.set(k, x) }, v };
}

describe('the right panels\' start width', () => {
  it('is the widest at a 2560 px window, and less on smaller ones', () => {
    expect(startRightWidth(2560)).toBe(RIGHT_PANEL.max);
    expect(startRightWidth(1920)).toBe(360);
    expect(startRightWidth(1366)).toBe(256);
  });

  it('stays within the drag limits at any window width', () => {
    expect(startRightWidth(5120)).toBe(RIGHT_PANEL.max);
    expect(startRightWidth(800)).toBe(RIGHT_PANEL.min);
  });

  it('is set on the page when it starts, and a width already set (a drag) is not overwritten', () => {
    const r = root();
    applyStartRightWidth(r, 2560);
    expect(r.v.get('--right-width')).toBe('480px');
    r.v.set('--right-width', '300px'); // the user drags
    applyStartRightWidth(r, 1366);
    expect(r.v.get('--right-width')).toBe('300px');
    const s = root();
    applyStartRightWidth(s, 1920);
    expect(s.v.get('--right-width')).toBe('360px');
    const bad = root();
    applyStartRightWidth(bad, 0);
    expect(bad.v.size).toBe(0);
  });

  it('follows a window made large later, until the user drags', () => {
    const r = root();
    applyStartRightWidth(r, 1366);
    applyStartRightWidth(r, 1920);
    expect(r.v.get('--right-width')).toBe('360px');
    r.v.set('--right-width', '300px');
    applyStartRightWidth(r, 2560);
    expect(r.v.get('--right-width')).toBe('300px');
  });

  it('is applied by the page at its start, and index.html keeps a fallback', () => {
    const app = readFileSync(fileURLToPath(new URL('../src/renderer/app.ts', import.meta.url)), 'utf8');
    expect(app).toContain('applyStartRightWidth(document.documentElement, window.innerWidth)');
    const css = readFileSync(fileURLToPath(new URL('../index.html', import.meta.url)), 'utf8');
    expect(css).toMatch(new RegExp(`--right-width:\\s*${RIGHT_PANEL.start}px`));
  });
});
