// SPDX-License-Identifier: MIT
// Which presses pan the UV editor (Surface C Task 15): the 3D view's bindings read through mouse-map.ts, the middle
// button, Space with the left button, and the Pan button.
import { describe, expect, it } from 'vitest';
import { effectiveKeymap, KEYMAP } from '../src/shared/keys';
import { panRoles } from '../src/renderer/surface/uv-pan';

const none = { shift: false, ctrl: false, alt: false };
const off = { space: false, tool: false, keymap: KEYMAP, emulate: false };

describe('panRoles', () => {
  it('the middle and right drags pan, as the view orbits with them; a middle press with no binding still pans', () => {
    expect(panRoles({ button: 1, ...none }, off).drag).toBe('orbit');
    expect(panRoles({ button: 2, ...none }, off).drag).toBe('orbit');
    expect(panRoles({ button: 1, ...none, shift: true }, off).drag).toBe('pan');
    const bare = effectiveKeymap([{ action: 'nav.orbit', context: 'window', chords: [] }, { action: 'nav.pan', context: 'window', chords: [] }]);
    expect(panRoles({ button: 1, ...none }, { ...off, keymap: bare }).drag).toBe('pan');
    // The right button without a binding is nobody's.
    expect(panRoles({ button: 2, ...none }, { ...off, keymap: bare }).drag).toBeNull();
  });

  it("the user's own nav.pan and nav.orbit bindings count, a left chord included, and its click in place does nothing, as in the view", () => {
    const mine = effectiveKeymap([{ action: 'nav.pan', context: 'window', chords: [{ code: 'Mouse0', shift: true, gesture: 'drag' }] }]);
    const r = panRoles({ button: 0, ...none, shift: true }, { ...off, keymap: mine });
    expect([r.drag, r.click]).toEqual(['pan', null]);
    expect(panRoles({ button: 0, ...none }, { ...off, keymap: mine }).drag).toBeNull();
  });

  it('Emulate 3 Button Mouse makes Alt+left drag a pan, and without it Alt+left does not', () => {
    expect(panRoles({ button: 0, ...none, alt: true }, { ...off, emulate: true }).drag).toBe('orbit');
    expect(panRoles({ button: 0, ...none, alt: true }, off).drag).toBeNull();
  });

  it('Space makes a left press a pan with no click; the Pan button makes it a pan whose click selects; other buttons are as before', () => {
    expect(panRoles({ button: 0, ...none }, { ...off, space: true })).toEqual({ click: null, drag: 'pan' });
    expect(panRoles({ button: 0, ...none, shift: true }, { ...off, tool: true })).toEqual({ click: 'select', drag: 'pan' });
    expect(panRoles({ button: 0, ...none }, off).drag).toBeNull();
    expect(panRoles({ button: 2, ...none }, { ...off, space: true }).drag).toBe('orbit');
  });
});
