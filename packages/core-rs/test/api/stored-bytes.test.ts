// SPDX-License-Identifier: MIT
// The bytes that the core's builders store, held to hashes taken of Drydock's TypeScript core, which the core in Rust took
// over: doors between rooms, the round shapes at the sizes in use and at each cap, lofts, an imported box, and a document
// through its history. A pin of a whole file is of one that core compressed (asFflatePacked). A change that is meant
// updates its pins and says why.
// The doors' pins and seven of the round shapes' are of the core in Rust, as our last release (e679c7df) has it too: its sines
// and cosines are the nearest a double can hold, where the engine's were off by the last digit, so a corner or a normal differs
// there and nowhere else.
import { describe, expect, it } from 'vitest';
import * as api from '../../src/api/index';
import { asFflatePacked, sha256, unpacked } from '../../../../tools/test/soh-file';

const fileHash = (d: api.Design): string => sha256(asFflatePacked(api.saveDesign(d)));
type Faces = Parameters<typeof api.replaceGeometry>[1];

/** A new ship with the streamlining the pins were taken with: new ships start Atmospheric now, and the file holds it. */
const unstreamlined = (name?: string): api.Design => api.applyEdit(api.newDesign('spacecraft', name), api.setDesignProperties({ streamlining: 'Unstreamlined' })).design;

/** The look the pins of Hull parts were taken with: a Hull's bare faces start in one flat color now, unless this is said. */
const ON_MATERIAL = { flatColor: false } as const;

it('a new Hull is in one flat color, or on the hull material when that is said', () => {
  const looks = (opts?: api.NewPartOptions): string[] => {
    const { parts } = api.applyEdit(unstreamlined(), api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [4, 2, 1]) }, {}, opts)).design;
    return [...new Set((parts[0] as unknown as { faces: readonly { attr: Uint8Array }[] }).faces.map((f) => f.attr.join()))];
  };
  const plain = ['8,1,255,255,168,169,168,169,168,169,0,0'];
  expect([looks(), looks({ flatColor: true }), looks(ON_MATERIAL)]).toEqual([plain, plain, ['2,1']]);
});

// ------------------------------------------------------------------ doors

const EMPTY = unstreamlined('Doors');
const room = (d: api.Design, b: [api.Vec3, api.Vec3], name: string): api.Design => api.applyEdit(d, api.addRoom({ box: b }, { name })).design;
const roomId = (d: api.Design, g: string): number => d.parts.find((p) => p.type === api.PART_TYPES.Room && p.header.group === g)!.id;
const hash = (d: api.Design): string => sha256(unpacked(api.saveDesign(d)).payload).slice(0, 16);

/** Every case's line: the walls' gap (or hull, or step), the options, the place, and the design's hash. */
function lines(): string[] {
  const out: string[] = [];
  const door = (d: api.Design, a: number, b: number, at: api.DoorAt, opts: api.DoorBetweenOptions = {}): string => hash(api.applyEdit(d, api.addDoorBetween(a, b, at, opts)).design);
  for (const gap of [0, 0.3, 1.5, 2 * 1.6404199475065617]) {
    let d = room(EMPTY, [[0, 0, 0], [20, 16, 12]], 'Bridge');
    d = room(d, [[20 + gap, 0, 0], [40 + gap, 16, 12]], 'Hold');
    for (const opts of [{}, { texIndex: 3 }]) {
      for (const at of [{ center: [20 + gap / 2, 8, 4] }, { center: [20 + gap / 2, 4, 4], width: 5, height: 7 }, { center: [20 + gap / 2, 2.0, 4] }] as api.DoorAt[]) {
        out.push(`${gap} ${JSON.stringify(opts)} ${JSON.stringify(at)} ${door(d, roomId(d, 'Bridge'), roomId(d, 'Hold'), at, opts)}`);
      }
    }
  }
  let h = room(EMPTY, [[0, 0, 0], [20, 16, 12]], 'Bridge');
  h = api.applyEdit(h, api.addPartOfType('Hull', { faces: api.box([-1, -1, -1], [21, 17, 13]) }, {}, ON_MATERIAL)).design;
  const hull = h.parts.find((p) => p.type === api.PART_TYPES.Hull)!.id;
  for (const at of [{ center: [20.5, 8, 4] }, { center: [20.5, 5, 4], width: 4.5, height: 7.5 }] as api.DoorAt[]) out.push(`hull ${JSON.stringify(at)} ${door(h, roomId(h, 'Bridge'), hull, at, { hull: true })}`);
  let s = room(EMPTY, [[0, 0, 0], [20, 16, 12]], 'Bridge');
  s = room(s, [[21.5, 0, 1], [41.5, 16, 12]], 'Hold');
  out.push(`step ${door(s, roomId(s, 'Bridge'), roomId(s, 'Hold'), { center: [20.75, 8, 4] })}`);
  return out;
}

const PINS: readonly string[] = [
  `0 {} {"center":[20,8,4]} 4e2e9aef4f11d0f0`,
  `0 {} {"center":[20,4,4],"width":5,"height":7} 95ac2e42123ef598`,
  `0 {} {"center":[20,2,4]} b55fb91f8be8240c`,
  `0 {"texIndex":3} {"center":[20,8,4]} 33ad9727a93c03c5`,
  `0 {"texIndex":3} {"center":[20,4,4],"width":5,"height":7} edbf791d18b992d3`,
  `0 {"texIndex":3} {"center":[20,2,4]} 2c5e263d6b3aaa78`,
  `0.3 {} {"center":[20.15,8,4]} 2f3d67d0a5506429`,
  `0.3 {} {"center":[20.15,4,4],"width":5,"height":7} 6b6bb7a893c36efe`,
  `0.3 {} {"center":[20.15,2,4]} 794c83843f166576`,
  `0.3 {"texIndex":3} {"center":[20.15,8,4]} aff8ee3844c3079e`,
  `0.3 {"texIndex":3} {"center":[20.15,4,4],"width":5,"height":7} afaa8bcc506fd805`,
  `0.3 {"texIndex":3} {"center":[20.15,2,4]} 61049962b428018c`,
  `1.5 {} {"center":[20.75,8,4]} 44ba68c26b472da2`,
  `1.5 {} {"center":[20.75,4,4],"width":5,"height":7} ed64aec9e2c2215f`,
  `1.5 {} {"center":[20.75,2,4]} 63d764a6a94264c4`,
  `1.5 {"texIndex":3} {"center":[20.75,8,4]} 7e39aee456fb5058`,
  `1.5 {"texIndex":3} {"center":[20.75,4,4],"width":5,"height":7} 5558a56e67cc95de`,
  `1.5 {"texIndex":3} {"center":[20.75,2,4]} b97937d33cf0923a`,
  `3.2808398950131235 {} {"center":[21.64041994750656,8,4]} 0b1459c7ba60e15e`,
  `3.2808398950131235 {} {"center":[21.64041994750656,4,4],"width":5,"height":7} 19387762c88222c3`,
  `3.2808398950131235 {} {"center":[21.64041994750656,2,4]} 646f5f65f8775b7b`,
  `3.2808398950131235 {"texIndex":3} {"center":[21.64041994750656,8,4]} 04d6da1994d52fcd`,
  `3.2808398950131235 {"texIndex":3} {"center":[21.64041994750656,4,4],"width":5,"height":7} 4ff5a192dd55a384`,
  `3.2808398950131235 {"texIndex":3} {"center":[21.64041994750656,2,4]} 550f2d92b5f6aa0f`,
  `hull {"center":[20.5,8,4]} b5bf777463ab6092`,
  `hull {"center":[20.5,5,4],"width":4.5,"height":7.5} 3f06f9c2473ea717`,
  `step 537fd85c2de2d261`,
];

it('27 doors between rooms, to the hull and across a step', () => {
  expect(lines()).toEqual(PINS);
});

// ------------------------------------------------------------------ shapes

const asMesh = (faces: Faces): string => fileHash(api.applyEdit(unstreamlined(), api.addPartOfType('Mesh', { faces })).design);
/** A closed profile of `n` corners round a circle of radius 1 centered 3 from the axis. */
const ringProfile = (n: number): [number, number][] =>
  Array.from({ length: n }, (_, k) => [3 + Math.cos((2 * Math.PI * k) / n), Math.sin((2 * Math.PI * k) / n)]);
it('the round shapes, at the sizes in use and at each cap', () => {
  const c: [number, number, number] = [0, 0, 0];
  const got = {
    sphere200x100: asMesh(api.sphere(c, 50, 200, 100)),
    cylinder32: asMesh(api.cylinder(c, 3, 10, 32)),
    sphere24: asMesh(api.sphere(c, 5, 24)),
    strut12: asMesh(api.cylinder([2, 2, 0], 0.4, 3, 12)),
    revolveTip16: asMesh(api.revolve([[0, 30], [1, 29], [4, 24], [5, 15], [5, 0], [0, 0]], 'y', 16)),
    defaults: asMesh([...api.cylinder(c, 1, 2), ...api.cone(c, 1, 2), ...api.sphere(c, 1), ...api.capsule(c, 1, 4), ...api.torus(c, 3, 1)]),
    sphereAtCaps: asMesh(api.sphere(c, 50, api.MAX_SEGMENTS, api.MAX_RINGS)),
    torusAtCaps: asMesh(api.torus(c, 30, 10, api.MAX_SEGMENTS, api.MAX_SIDES)),
    revolveAtCaps: asMesh(api.revolve(ringProfile(api.MAX_REVOLVE_POINTS), 'z', api.MAX_SEGMENTS)),
    capsuleAtCap: asMesh(api.capsule(c, 1, 4, api.MAX_SEGMENTS)),
  };
  expect(got).toEqual(SHAPES);
});
const SHAPES = {
  sphere200x100: '25b178e7c4b3c4cc40cc3d28277aab2d67d80ef89059658163bfa0781bbdb0b5',
  cylinder32: '08f664d86b15e9fed70d068323ba0cf8604ec42e3b5d2fac11eeb8a22932bc6a',
  sphere24: 'd83ad152a903a2ab51e835c7ddbc81b55adcd46792a574806555cc33b671be49',
  strut12: 'ab019bba72259193a1c5a3689aaee8c268d0fa7667f609e00d919a621e989b57',
  revolveTip16: '4b866859456a668cdad9e4e1be8cfb1d0a58b10d55323861f664c4f0a9a1066a',
  defaults: '7634b2b9fe82b1382873472ef2d0357a94ac05229feebe8a813a9a485b81a892',
  sphereAtCaps: '8af3435ceec4ddebee29619cf8e1c5d19e16f409294d1dab851c11d675dd2842',
  torusAtCaps: 'ca1094dec48491ec0671dfbd749aa482b1b0e8e83db02e95e260c720e2e34778',
  revolveAtCaps: 'd771733c9df98e59c9f8f5b82e0a889ac61ef2a4047e0d37e1ef8b6a3677ccaf',
  capsuleAtCap: '216ce744a5850386a63c74f14d8879d7ec48c1f00c8abfa840ecfb69c61360c3',
};

type Vec2 = [number, number];
const ring = (n: number, rx: number, ry: number): Vec2[] =>
  Array.from({ length: n }, (_, i): Vec2 => [rx * Math.cos((2 * Math.PI * i) / n), ry * Math.sin((2 * Math.PI * i) / n)]);
it('lofts', () => {
  const asHull = (faces: Faces): string => fileHash(api.applyEdit(unstreamlined('Hull test'), api.addPartOfType('Hull', { faces }, {}, ON_MATERIAL)).design);
  const square: Vec2[] = [[1, 0], [1, 1], [-1, 1], [-1, -1], [1, -1]];
  expect([
    asHull(api.loft([{ profile: ring(12, 2, 1.5), at: 0 }, { profile: ring(12, 2.5, 2), at: 4 }, { profile: ring(12, 1, 0.8), at: 9 }], 'y')),
    asHull(api.loft([{ profile: square, at: 0 }, { profile: square.map(([u, v]): Vec2 => [u * 2, v * 0.5]), at: -3 }], 'x', { shading: 'flat' })),
    asHull(api.loft([{ profile: ring(16, 1, 1), at: 0 }, { profile: ring(16, 0.5, 0.5), at: 8 }], 'z', { lengthwiseStrips: 'auto' })),
  ]).toEqual([
    '36398e96aa85521210b4d3553445e8c71a6da97dde3587582d531afd5e832559',
    '1ed02e446bdf1c13cce134962da47bc0a2cb1789eee17727ba2c5156425f6831',
    'ae3f6668c27d87403207e9c11cad32a1da9087d3cd36c434a4497b8dd62986d1',
  ]);
});

// ------------------------------------------------------------------ a file from outside, and a document

it('a box from an OBJ file, with its texture coordinates', () => {
  const corners = Array.from({ length: 8 }, (_, i) => `v ${i & 1 ? 4 : 0} ${i & 2 ? 3 : 0} ${i & 4 ? 2 : 0}`);
  const quads = [[0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6]].map((q) => `f ${q.map((i, k) => `${i + 1}/${k + 1}`).join(' ')}`);
  const obj = ['# test box', 'mtllib nothing.mtl', 'o Box', 'vt 0 0', 'vt 0.5 0', 'vt 0.5 0.25', 'vt 0 0.25', ...corners, 'usemtl Hull', 's 1', ...quads, ''].join('\n');
  const { design } = api.applyEdit(unstreamlined('Import test'), api.importMesh(new TextEncoder().encode(obj), { format: 'obj', unitsToFeet: 1, upAxis: 'z', target: 'hull' }));
  expect(fileHash(design)).toBe('71ee4e7f9c469cabc0af7d85a213bef721e299a5a09d663318f861d19420b89e');
});

describe('a document', () => {
  it('saves the same file after each step, undo and redo', () => {
    let d = api.applyEdit(unstreamlined('S'), api.addRoom({ box: [[0, 0, 0], [20, 20, 10]] }, { name: 'Bridge' })).design;
    const ids = [['StationHelm', 10], ['ConsoleHelm', 5]].map(([type, x]) => {
      const before = new Set(d.parts.map((p) => p.id));
      d = api.applyEdit(d, api.addPartOfType(type as string, { at: [x as number, 12, 2.4], facing: [0, 1, 0] })).design;
      return d.parts.find((p) => !before.has(p.id))!.id;
    });
    const doc = new api.DesignDocument(d as never), hashes: string[] = [];
    const saved = (): void => void hashes.push(sha256(asFflatePacked(doc.save())));
    const run = (e: api.Edit): void => { doc.apply(api.commandOf(e)); saved(); };
    saved();
    run(api.setDesignProperties({ name: 'Tender' }));
    run(api.deletePart(ids[1]!));
    run(api.deletePart(ids[0]!));
    for (const step of ['undo', 'undo', 'redo'] as const) { doc[step](); saved(); }
    run(api.setDesignProperties({ name: 'Tender' })); // no change: the same name
    expect(doc.redoLabel).toBe(`Delete part ${ids[0]}`);
    while (doc.canUndo) doc.undo();
    saved();
    const [empty, named, noConsole, neither] = [
      '613087ff1f9154420ad2ba065c9718128c4c7fad0ad911df188591b4d8e396bc', 'c7078fc90a9f3802bc243d3381c4cd951176c783f75aa308efc087daf4ff12ef',
      'c530993fe2d138ac713cb89a30449d39e4f1caef7aa8d03681c272e509ea78ba', '4a93690acbe0e27acf0981ea886bcfe0a428ec530080252f9f43da2962935149',
    ];
    expect(hashes).toEqual([empty, named, noConsole, neither, noConsole, named, noConsole, noConsole, empty]);
  });
});
