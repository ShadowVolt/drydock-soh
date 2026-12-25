// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { ShipScene, type AlphaKind, type TextureSource } from '../src/renderer/view/ship-scene';
import { Selection, choosePick, hitsAt, partLabel, partLabelIn } from '../src/renderer/view/picking';
import { DEFAULT_DISPLAY } from '../src/shared/display-state';
// Test-only deep import: a real PNG for a palette slot (setPaletteSlot checks it).
import { encodePng } from '../../../tools/test/png';
import { sampleBytes } from './helpers/sample';
import { TEXT } from '../src/shared/text';

const noTextures: TextureSource = { texture: () => null, clear: () => {} };

function sampleScene(): ShipScene {
  const s = new ShipScene(noTextures);
  s.load(api.loadDesign(sampleBytes()));
  return s;
}

describe('choosePick', () => {
  it('clicking again in the same place takes the part behind, then wraps', () => {
    let r = choosePick([5, 9, 12], [100, 100], null);
    expect(r.id).toBe(5);
    r = choosePick([5, 9, 12], [101, 100], r.mem);
    expect(r.id).toBe(9);
    r = choosePick([5, 9, 12], [100, 101], r.mem);
    expect(r.id).toBe(12);
    r = choosePick([5, 9, 12], [100, 100], r.mem);
    expect(r.id).toBe(5);
    expect(choosePick([5, 9, 12], [120, 100], r.mem).id).toBe(5);
  });
  it('the same spot with other parts under it starts over at the nearest', () => {
    const r = choosePick([5, 9], [10, 10], null);
    expect(choosePick([5, 9], [10, 10], r.mem).id).toBe(9);
    expect(choosePick([7, 9], [10, 10], r.mem).id).toBe(7);
  });
  it('a click on nothing picks nothing and forgets the spot', () => {
    const r = choosePick([5, 9], [10, 10], null);
    expect(choosePick([], [10, 10], r.mem)).toEqual({ id: null, mem: null });
  });
  it('measures the spot from where the cycle began, so small drifts do not creep', () => {
    let r = choosePick([1, 2], [0, 0], null);
    r = choosePick([1, 2], [3, 0], r.mem);
    expect(r.id).toBe(2);
    r = choosePick([1, 2], [6, 0], r.mem); // 6 px from the start
    expect(r.id).toBe(1);
  });
});

describe('hitsAt', () => {
  it('a ray through the sample hits the hull from outside, not from inside', () => {
    const s = sampleScene();
    // From above the middle of the hull (part 1) straight down: enters the top face, leaves by the bottom (back-facing).
    const down = new THREE.Ray(new THREE.Vector3(0, 0, 50), new THREE.Vector3(0, 0, -1));
    expect(hitsAt(s, down)).toEqual([1]);
    // From inside the hull the ray sees only back faces, so it hits nothing.
    const inside = new THREE.Ray(new THREE.Vector3(0, 0, 0), new THREE.Vector3(0, 0, -1));
    expect(hitsAt(s, inside)).toEqual([]);
  });
  it('lists each part once, nearest first', () => {
    const s = sampleScene();
    // Along +x at y=0, z=0 from the left: the hull (x -10..10) first, then the fin (12..14).
    const along = new THREE.Ray(new THREE.Vector3(-50, 0, 0), new THREE.Vector3(1, 0, 0));
    expect(hitsAt(s, along)).toEqual([1, 2]);
    const back = new THREE.Ray(new THREE.Vector3(50, 0, 0), new THREE.Vector3(-1, 0, 0));
    expect(hitsAt(s, back)).toEqual([2, 1]);
  });
  it('a part hidden by hideParts (a tool preview stands in for it) is not hit; the one behind it is, until it shows again', () => {
    const s = sampleScene();
    const along = new THREE.Ray(new THREE.Vector3(-50, 0, 0), new THREE.Vector3(1, 0, 0));
    s.hideParts([1]);
    expect(hitsAt(s, along)).toEqual([2]);
    s.hideParts([1, 2]);
    expect(hitsAt(s, along)).toEqual([]);
    s.hideParts(null);
    expect(hitsAt(s, along)).toEqual([1, 2]);
  });
  it('hitsAt skips the parts it is told to, so the part behind takes the click', () => {
    const s = sampleScene();
    // The hull (part 1) is nearer along +x than the fin (part 2); skipped, the fin is first.
    const along = new THREE.Ray(new THREE.Vector3(-50, 0, 0), new THREE.Vector3(1, 0, 0));
    expect(hitsAt(s, along, new Set([1]))).toEqual([2]);
    expect(hitsAt(s, along, new Set([1, 2]))).toEqual([]);
    expect(hitsAt(s, along, new Set())).toEqual([1, 2]);
  });
  it('a part setShown leaves out is neither hit nor framed, and hideParts and setShown combine', () => {
    const s = sampleScene();
    const along = new THREE.Ray(new THREE.Vector3(-50, 0, 0), new THREE.Vector3(1, 0, 0));
    s.setShown(new Set([1]));
    expect(hitsAt(s, along)).toEqual([2]);
    // Frame All takes the shown parts only: the fin's box, the hull left out. The bow marker's box keeps every part.
    expect(s.frameBox(true)).toEqual({ min: [12, -2, -2], max: [14, 2, 2] });
    expect(s.frameBox()).toEqual({ min: [-10, -20, -5], max: [10, 20, 5] });
    // A tool preview hiding the fin while the hull is left out: neither is drawn; the preview gone, the hull stays out.
    s.hideParts([2]);
    expect(hitsAt(s, along)).toEqual([]);
    s.hideParts(null);
    expect(hitsAt(s, along)).toEqual([2]);
    s.setShown(new Set());
    expect(hitsAt(s, along)).toEqual([1, 2]);
  });
  it('in wireframe a click takes the part behind a back face the ray meets', () => {
    const s = sampleScene();
    // From inside the hull, looking down: only its bottom face's back is met.
    const inside = new THREE.Ray(new THREE.Vector3(0, 0, 0), new THREE.Vector3(0, 0, -1));
    expect(hitsAt(s, inside)).toEqual([]);
    s.setDisplay({ ...DEFAULT_DISPLAY, shading: 'wireframe' });
    expect(hitsAt(s, inside)).toEqual([1]);
    s.setDisplay({ ...DEFAULT_DISPLAY, xray: true });
    expect(hitsAt(s, inside)).toEqual([1]);
    // Face orientation alone draws back faces but picks as solid does.
    s.setDisplay({ ...DEFAULT_DISPLAY, faceOrientation: true });
    expect(hitsAt(s, inside)).toEqual([]);
    // Through faces, hidden and skipped parts still aren't taken.
    s.setDisplay({ ...DEFAULT_DISPLAY, xray: true });
    expect(hitsAt(s, inside, new Set([1]))).toEqual([]);
    s.setShown(new Set([1]));
    expect(hitsAt(s, inside)).toEqual([]);
  });
  it('a ray that misses everything gives an empty list', () => {
    expect(hitsAt(sampleScene(), new THREE.Ray(new THREE.Vector3(0, 100, 0), new THREE.Vector3(0, 0, 1)))).toEqual([]);
  });
});

describe('hitsAt through a see-through hull', () => {
  const PNG = encodePng(2, 2, new Uint8Array(12).fill(200));
  /** An invisible walk-through hull (slot 3 fully transparent) round a visible mesh. */
  function scene(kind: AlphaKind | null): ShipScene {
    const tex: TextureSource = { texture: () => new THREE.Texture(), clear: () => {}, alpha: () => kind };
    const d = api.applyEdits(api.newDesign('spacecraft', 'T'), [
      api.setPaletteSlot(3, { texLibId: 0, image: PNG, imageName: 'clear' }),
      api.addPartOfType('Hull', { faces: api.box([-5, -5, -5], [5, 5, 5]) }),
      api.addPartOfType('Mesh', { faces: api.box([-1, -1, -1], [1, 1, 1]) }),
      api.setFaceAttributes(1, 'all', { texIndex: 3 }),
    ]).design;
    const s = new ShipScene(tex);
    s.load(d);
    return s;
  }
  const down = new THREE.Ray(new THREE.Vector3(0.1, 0.2, 50), new THREE.Vector3(0, 0, -1));
  it('a fully transparent hull does not block a click on the part inside', () => {
    expect(hitsAt(scene('clear'), down)).toEqual([2]);
  });
  it('a hull whose image shows is still picked, nearest first', () => {
    expect(hitsAt(scene('opaque'), down)).toEqual([1, 2]);
    expect(hitsAt(scene('blend'), down)).toEqual([1, 2]);
    expect(hitsAt(scene(null), down)).toEqual([1, 2]);
  });
});

describe('Selection', () => {
  it("setMany replaces, adds or takes away a box's parts; the last added becomes active", () => {
    const s = new Selection();
    s.set([1, 2]);
    s.setMany([5, 6], 'replace');
    expect(s.ids).toEqual([5, 6]);
    expect(s.active).toBe(6);
    s.setMany([2, 5], 'add'); // 5 is already in: it moves to the end, so it is active
    expect(s.ids).toEqual([6, 2, 5]);
    expect(s.active).toBe(5);
    s.setMany([6, 9], 'remove');
    expect(s.ids).toEqual([2, 5]);
    expect(s.active).toBe(5);
    s.setMany([], 'add');
    expect(s.ids).toEqual([2, 5]);
    s.setMany([], 'replace');
    expect(s.ids).toEqual([]);
  });

  it('Shift-click adds and removes; click replaces; empty click clears', () => {
    const s = new Selection();
    let n = 0;
    s.onChange(() => n++);
    s.click(3);
    expect(s.ids).toEqual([3]);
    expect(s.active).toBe(3);
    s.shiftClick(5);
    expect(s.ids).toEqual([3, 5]);
    expect(s.active).toBe(5);
    s.shiftClick(3);
    expect(s.ids).toEqual([5]);
    expect(s.active).toBe(5);
    s.shiftClick(null);
    expect(s.ids).toEqual([5]);
    expect(n).toBe(3);
    s.shiftClick(5);
    expect(s.ids).toEqual([]);
    expect(s.active).toBeNull();
    s.click(4);
    s.click(null);
    expect(s.ids).toEqual([]);
  });
  it('an empty click and Select None say so where no part was picked too, so that picked rooms are let go of; a pick of parts by code does not', () => {
    const s = new Selection();
    let nothing = 0;
    const off = s.onNothing(() => void nothing++);
    s.click(null);
    s.click(3);
    s.set([]);
    expect(nothing).toBe(1);
    s.click(3);
    s.click(null);
    expect([nothing, s.ids]).toEqual([2, []]);
    off();
    s.click(null);
    expect(nothing).toBe(2);
  });

  it('removing the active part makes the last one added before it active', () => {
    const s = new Selection();
    s.click(1);
    s.shiftClick(2);
    s.shiftClick(3);
    s.shiftClick(3);
    expect(s.active).toBe(2);
  });
  it('clicking the one part already selected alone changes nothing and says nothing', () => {
    const s = new Selection();
    s.click(1);
    let n = 0;
    s.onChange(() => n++);
    s.click(1);
    s.click(null);
    s.click(null);
    expect(n).toBe(1);
  });
  it('parts gone after an undo leave the selection', () => {
    const s = new Selection();
    s.click(1);
    s.shiftClick(2);
    s.shiftClick(7);
    let n = 0;
    const off = s.onChange(() => n++);
    s.retain((id) => id !== 7);
    expect(s.ids).toEqual([1, 2]);
    expect(s.active).toBe(2);
    expect(n).toBe(1);
    s.retain(() => true);
    expect(n).toBe(1);
    off();
    s.retain((id) => id === 1);
    expect(n).toBe(1);
    expect(s.ids).toEqual([1]);
  });
});

describe('partLabel', () => {
  const part = (type: number, id: number, group: string | null = null): api.Part =>
    ({ type, id, header: { group } }) as unknown as api.Part;
  const typeOf = (name: string): number => {
    for (let t = 0; t < 200; t++) if (api.partTypeName(t) === name) return t;
    throw new Error(name);
  };
  it('labels read as words', () => {
    expect(partLabel(part(typeOf('StationHelm'), 12))).toBe(TEXT.parts.helm);
    expect(partLabel(part(typeOf('Mesh'), 2, 'Fin'))).toBe('Mesh');
    expect(partLabel(part(typeOf('ItemSpot'), 4))).toBe(api.PART_REFERENCE[typeOf('ItemSpot')]!.title);
    expect(partLabel(part(9999, 6))).toBe(TEXT.parts.unknown(6));
  });
  it('an acronym in a type name stays whole', () => {
    expect(partLabel(part(typeOf('PanelFTLDrive'), 7))).toBe(api.PART_REFERENCE[typeOf('PanelFTLDrive')]!.title);
  });
  it('no part type name reads as single letters in a row', () => {
    let seen = 0;
    for (let t = 0; t < 200; t++) {
      if (api.partTypeName(t) === '?') continue;
      seen++;
      const label = partLabel(part(t, 1)).replace(/ #\d+.*$/, '');
      expect(label, api.partTypeName(t)).not.toMatch(/(^| )[A-Za-z]( [A-Za-z])( |$)/);
    }
    expect(seen).toBeGreaterThan(80);
  });
  it('an empty group name adds nothing', () => {
    expect(partLabel(part(typeOf('Hull'), 1, ''))).toBe('Hull');
  });
  it('partLabel puts the name first and keeps the group', () => {
    expect(partLabel(part(typeOf('Hull'), 12, 'Fin'), 'Bridge')).toBe('Bridge');
    expect(partLabel(part(typeOf('Hull'), 12), 'Bridge')).toBe('Bridge');
    expect(partLabel(part(typeOf('Mesh'), 2, 'Fin'))).toBe('Mesh');
    expect(partLabel(part(typeOf('Mesh'), 2, 'Fin'), null)).toBe('Mesh');
    expect(partLabel(part(9999, 6), 'Odd')).toBe('Odd');
  });
  it('partLabelIn reads the name from the companion', () => {
    const c = { ...api.EMPTY_COMPANION, names: { '12': 'Bridge' } };
    expect(partLabelIn(part(typeOf('Hull'), 12, 'Fin'), c)).toBe('Bridge');
    expect(partLabelIn(part(typeOf('Hull'), 3), c)).toBe('Hull');
  });
  it('partLabelIn with { group: false } leaves the part\'s group out, and changes nothing else', () => {
    const c = { ...api.EMPTY_COMPANION, names: { '12': 'Bridge' } };
    const p = part(typeOf('Hull'), 12, 'Fin');
    expect(partLabelIn(p, c, { group: false })).toBe('Bridge');
    expect(partLabelIn(part(typeOf('Mesh'), 2, 'Fin'), api.EMPTY_COMPANION, { group: false })).toBe('Mesh');
    expect(p.header.group).toBe('Fin'); // the part itself is left alone
    expect(partLabelIn(p, c, { group: true })).toBe(partLabelIn(p, c));
  });
});
