// SPDX-License-Identifier: MIT
// The Shift+Space tool menu without the DOM (renderer/view/tool-menu.ts), as Blender's: the tools at the pointer, each
// with the letter that picks it while the menu is open, Loft greyed where it can't open.
import { describe, expect, it } from 'vitest';
import { actionFor, effectiveKeymap, KEYMAP, shownOf, withKeys } from '../src/shared/keys';
import { choiceForKey } from '../src/renderer/view/floating-menu';
import { grayedBy, toolMenuAction, toolMenuChoices } from '../src/renderer/view/tool-menu';
import { TEXT } from '../src/shared/text';

describe('the tool menu', () => {
  it('opens with Shift+Space in both modes, and F1 lists its letters', () => {
    expect(actionFor({ code: 'Space', ctrl: false, shift: true, alt: false }, ['object', 'window'], KEYMAP)).toBe('tool.menu');
    expect(actionFor({ code: 'Space', ctrl: false, shift: true, alt: false }, ['edit', 'window'], KEYMAP)).toBe('tool.menu');
    expect(actionFor({ code: 'Space', ctrl: false, shift: false, alt: false }, ['object', 'window'], KEYMAP)).toBeNull();
    const b = KEYMAP.find((k) => k.action === 'tool.menu')!;
    expect(shownOf(b)).toBe(`${TEXT.keys.shift}+${TEXT.keys.named.space}`);
    // Its words list the letter that picks each tool in the menu, through the keymap.
    const what = withKeys(b.what, KEYMAP);
    for (const k of ['W', 'G', 'R', 'S', 'M', 'L']) expect(what).toMatch(new RegExp(`\\b${k}\\b`));
    const moved = withKeys(b.what, effectiveKeymap([{ action: 'tool.move', context: 'toolMenu', chords: [{ code: 'KeyV' }] }]));
    expect(moved).toMatch(/\bV\b/);
    expect(moved).not.toMatch(/\bG\b/);
  });

  it("F1's list of the menu's letters follows the tool rows: a rebound letter shows there", () => {
    const km = effectiveKeymap([{ action: 'tool.select', context: 'toolMenu', chords: [{ code: 'KeyQ' }] }]);
    const b = km.find((k) => k.action === 'tool.menu')!;
    const rebound = TEXT.keymap['tool.menu'].what.replace('{key:tool.select}', 'Q').replace('{key:tool.move}', 'G');
    expect(withKeys(b.what, km)).toBe(withKeys(rebound, KEYMAP));
    expect(shownOf(km.find((k) => k.action === 'tool.select')!)).toBe(`${TEXT.keymap['tool.select'].way}${TEXT.keys.orWay}Q${TEXT.keys.context.toolMenu}`);
  });

  it("the menu's own letters come from the keymap it is given, as F1's do: rebound, the new key picks; unbound, none (review M3)", () => {
    const km = effectiveKeymap([
      { action: 'tool.select', context: 'toolMenu', chords: [{ code: 'KeyQ' }] },
      { action: 'tool.measure', context: 'toolMenu', chords: [] },
    ]);
    const c = toolMenuChoices({ loft: true }, km);
    expect(c.find((x) => x.id === 'select')!.key).toEqual({ code: 'KeyQ', shown: 'Q' });
    expect(choiceForKey(c, 'KeyQ')?.id).toBe('select');
    expect(choiceForKey(c, 'KeyW')).toBeNull();
    expect(c.find((x) => x.id === 'measure')!.key).toBeUndefined();
    expect(choiceForKey(c, 'KeyM')).toBeNull();
  });

  it('holds Select, Move, Rotate, Scale, Measure, Annotate, Eraser and Loft, each with its letter but the sketch tools', () => {
    const c = toolMenuChoices({ loft: true }, KEYMAP);
    expect(c.map((x) => [x.id, x.label, x.key?.shown])).toEqual([
      ['select', TEXT.tools.select, 'W'],
      ['move', TEXT.tools.move, 'G'],
      ['rotate', TEXT.tools.rotate, 'R'],
      ['scale', TEXT.tools.scale, 'S'],
      ['measure', TEXT.measure.tool, 'M'],
      ['annotate', TEXT.sketch.tool, undefined],
      ['eraser', TEXT.sketch.eraser, undefined],
      ['loft', TEXT.loft.tool, 'L'],
    ]);
    expect(c.every((x) => x.enabled)).toBe(true);
    // outside the Model tab, or in edit mode, Loft is greyed and says why
    const off = toolMenuChoices({ loft: false }, KEYMAP).find((x) => x.id === 'loft')!;
    expect(off.enabled).toBe(false);
    expect(off.why).toBe(TEXT.frame.loftObjectMode);
  });

  it('without handles (the Surface tab) it leaves out Move, Rotate and Scale, and Select stays', () => {
    const c = toolMenuChoices({ loft: false, handles: false }, KEYMAP);
    expect(c.map((x) => x.id).filter((id) => ['select', 'move', 'rotate', 'scale', 'measure'].includes(id))).toEqual(['select', 'measure']);
    expect(choiceForKey(c, 'KeyG')).toBeNull();
    expect(toolMenuChoices({ loft: false, handles: true }, KEYMAP).some((x) => x.id === 'move')).toBe(true);
  });

  it("a letter picks its entry while the menu is open; a greyed entry's letter picks nothing", () => {
    const c = toolMenuChoices({ loft: false }, KEYMAP);
    expect(choiceForKey(c, 'KeyG')?.id).toBe('move');
    expect(choiceForKey(c, 'KeyW')?.id).toBe('select');
    expect(choiceForKey(c, 'KeyM')?.id).toBe('measure');
    expect(choiceForKey(c, 'KeyL')).toBeNull();
    expect(choiceForKey(c, 'KeyQ')).toBeNull();
    expect(choiceForKey(toolMenuChoices({ loft: true }, KEYMAP), 'KeyL')?.id).toBe('loft');
  });

  it('in object mode on the Model tab, ends with Duplicate, Duplicate Linked and Unlink, grayed as the Object menu grays them', () => {
    const c = toolMenuChoices({ loft: true, hull: 'object', object: { mode: 'object', parts: 1, picked: 0, linked: false } }, KEYMAP);
    const tail = c.slice(-3);
    expect(tail.map((x) => [x.id, x.label, x.enabled])).toEqual([
      ['object.duplicate', TEXT.menu.objectDuplicate, true],
      ['object.duplicateLinked', TEXT.menu.objectDuplicateLinked, true],
      ['object.unlink', TEXT.menu.objectUnlink, false],
    ]);
    expect(tail[0]).toMatchObject({ separator: true });
    expect(tail[2]).toMatchObject({ why: TEXT.menu.needsLinked });
    // Off the Model tab, or in edit mode, they are not listed.
    expect(toolMenuChoices({ loft: true }, KEYMAP).some((x) => x.id.startsWith('object.'))).toBe(false);
    expect(toolMenuChoices({ loft: false, hull: 'edit', object: { mode: 'edit', parts: 1, picked: 1, linked: true } }, KEYMAP).some((x) => x.id.startsWith('object.'))).toBe(false);
  });

  it("lists the current mode's hull tools after Loft, greyed outside the Model tab with the reason", () => {
    const c = toolMenuChoices({ loft: true, hull: 'object' }, KEYMAP);
    const hull = c.filter((x) => x.id.startsWith('hull.'));
    const H = TEXT.hullTools;
    expect(hull.map((x) => [x.id, x.label])).toEqual([
      ['hull.subdivideParts', H.subdivideParts],
      ['hull.slicePart', H.slicePart],
      ['hull.cutPart', H.cutPart],
      ['hull.addPlates', H.addPlates],
      ['hull.bridge', H.bridge],
      ['hull.decimateParts', H.decimateParts],
      ['hull.shellPart', H.shellPart],
      ['hull.deformPart', H.deformPart],
      ['hull.arrayPart', H.arrayPart],
      ['hull.symmetrizePart', H.symmetrizePart],
      ['hull.filletParts', H.filletParts],
      ['hull.conformToSurface', H.conformToSurface],
    ]);
    expect(hull[0]).toMatchObject({ enabled: true, separator: true });
    // Edit mode: the edit-mode tools, and Slice, Bridge and Conform to surface, which work in both modes
    const edit = toolMenuChoices({ loft: true, hull: 'edit' }, KEYMAP).filter((x) => x.id.startsWith('hull.'));
    expect(edit.map((x) => x.id)).toEqual(['hull.slicePart', 'hull.loopCut', 'hull.pushPull', 'hull.inset', 'hull.bevelEdges', 'hull.knifeCut', 'hull.bridge', 'hull.conformToSurface']);
  });

  it("each entry runs its action by id, and is grayed as the registry says where the registry answers", () => {
    expect(['select', 'measure', 'annotate', 'loft', 'hull.inset', 'object.unlink'].map((id) => toolMenuAction(id as never))).toEqual(['tool.select', 'tool.measure', 'tool.annotate', 'tool.loft', 'hull.inset', 'object.unlink']);
    const choices = toolMenuChoices({ loft: false, hull: 'object' }, KEYMAP);
    expect(choices.find((c) => c.id === 'loft')).toMatchObject({ enabled: false, why: TEXT.frame.loftObjectMode });
    const asked: string[] = [];
    const grayed = grayedBy(choices, (a) => {
      asked.push(a);
      return a === 'tool.loft' ? true : a === 'tool.measure' ? 'not now' : a === 'hull.slicePart' ? null : true;
    });
    expect(asked).toContain('tool.select');
    const loft = grayed.find((c) => c.id === 'loft')!;
    expect(loft.enabled).toBe(true);
    expect('why' in loft).toBe(false);
    expect(grayed.find((c) => c.id === 'measure')).toMatchObject({ enabled: false, why: 'not now' });
    // An entry the registry has nothing for keeps its own state; the keys stay.
    expect(grayed.find((c) => c.id === 'hull.slicePart')).toEqual(choices.find((c) => c.id === 'hull.slicePart'));
    expect(grayed.find((c) => c.id === 'select')?.key).toEqual(choices.find((c) => c.id === 'select')?.key);
  });
});
