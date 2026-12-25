// SPDX-License-Identifier: MIT
// Surface's Faces level across parts (Surface B Task 4, design 2026-12-14 §4.1): faces of any number of parts in the
// state the view shows them. Edit mode stays open on one part, as in Model, and its pick is that part's faces here too,
// so the two tabs agree; the faces of other parts are kept beside it. A click on another part's face picks that face,
// Shift+click adds or takes it away, Ctrl takes it away, and a box picks the faces of the selected parts in sight.
// A click takes the whole face, however many triangles the file has for it. Leaving the tab, edit mode works on its part alone again: the other parts' faces drop, and the status line says so.
//
// Prior art: Blender's multi-object edit mode (each selected object's elements picked together, a click on another
// object's element picking it); the game's designer, whose texture pick spans the picked parts (DesignerPartObject
// Selection, OpenShoresMain@1c4a45c src/lib/designer/core/audesignertexturewrap.cpp:508-575).
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { questions } from '../../shared/questions';

type Px = readonly [number, number];

/** Edit mode as the pick reads and writes it: its part and its pick (the faces, in faces mode). */
export interface FacePickEdit {
  readonly on: boolean;
  readonly part: number | null;
  readonly selection: {
    readonly mode: string;
    readonly picked: readonly number[];
    setMany(is: readonly number[], how: 'replace' | 'add' | 'remove'): void;
    elementsAs(mode: 'faces'): api.MeshElements | null;
    /** The pick as the part's stored faces, and stored faces as the pick has them (EditSelection): of a body that keeps its lines it is areas. */
    storedFaces?(): number[];
    ofStored?(faces: readonly number[]): number[];
    /** Told on each change of the pick (EditSelection.onChange). */
    onChange?(fn: () => void): () => void;
  } | null;
  onChange(fn: () => void): () => void;
}

export interface FacePickDeps {
  design(): api.Design;
  edit: FacePickEdit;
  /** The part and the view's face under `px` (picking's partHit), or null. */
  hitAt(px: Px): { part: number; face: number } | null;
  /** The view's faces of `parts` in sight inside screen box `b`. */
  facesInBox(b: readonly [number, number, number, number], parts: readonly number[]): { part: number; face: number }[];
  /** The parts selected now: a box picks their faces. */
  parts(): readonly number[];
  /** Whether Ctrl (Cmd on a Mac) was held at the last press in the view. */
  ctrl(): boolean;
  status(text: string): void;
}

/** A part's face as an edit names it: its index in the part's mesh, or in its state's for a part with states. */
export interface FaceRef {
  part: number;
  state?: number;
  face: number;
}

/** The view's faces `hits` as faces of their meshes (a state's for a door, gear, lift or turret), null for one that is none: one question a part. */
export function faceRefsOf(d: api.Design, hits: readonly { part: number; face: number }[]): (FaceRef | null)[] {
  const out: (FaceRef | null)[] = hits.map(() => null);
  const byPart = new Map<number, number[]>();
  hits.forEach((h, i) => (byPart.get(h.part) ?? byPart.set(h.part, []).get(h.part)!).push(i));
  for (const [part, at] of byPart) {
    const got = questions.drawnFaces({ design: d, companion: api.EMPTY_COMPANION }, part, at.map((i) => hits[i]!.face));
    got.forEach((f, k) => {
      if (f) out[at[k]!] = { part, ...(f.state === null ? {} : { state: f.state }), face: f.face };
    });
  }
  return out;
}

/** The view's face `face` of `part` as a face of its mesh; null for none. */
export const faceRefOf = (d: api.Design, part: number, face: number): FaceRef | null => faceRefsOf(d, [{ part, face }])[0]!;

/** For each stored face of a mesh, the number of the face it is of (the core's one answer), kept while its design is. */
const numbered = new WeakMap<api.Design, Map<string, Uint32Array | null>>();
function numbersOf(d: api.Design, part: number, state: number | undefined): Uint32Array | null {
  const mine = numbered.get(d) ?? new Map<string, Uint32Array | null>();
  numbered.set(d, mine);
  const k = keyOf({ part, ...(state === undefined ? {} : { state }) });
  let n = mine.get(k);
  if (n === undefined) mine.set(k, (n = questions.topology({ design: d, companion: api.EMPTY_COMPANION }, part, state ?? null)?.face ?? null));
  return n;
}

/** The stored faces `faces` of a mesh with the rest of the faces they are of, ascending: what a click on one of them takes. */
export function wholeFacesOf(d: api.Design, part: number, state: number | undefined, faces: readonly number[]): number[] {
  const of = numbersOf(d, part, state);
  const named = new Set(faces);
  if (!of) return [...named].sort((a, b) => a - b);
  const on = new Set([...named].map((f) => of[f] ?? f));
  of.forEach((n, f) => on.has(n) && named.add(f));
  return [...named].sort((a, b) => a - b);
}

/** How many faces, as the user has them, these stored faces are of. */
export function countWhole(d: api.Design, part: number, state: number | undefined, faces: Iterable<number>): number {
  const of = numbersOf(d, part, state);
  return new Set([...faces].map((f) => of?.[f] ?? f)).size;
}

const keyOf = (r: { part: number; state?: number }): string => `${r.part}/${r.state ?? ''}`;

export class SurfaceFacePick {
  /** The faces of parts other than edit mode's, by part and state. */
  private readonly others = new Map<string, { part: number; state?: number; faces: Set<number> }>();
  private readonly listeners = new Set<() => void>();
  private readonly offEdit: () => void;
  private offSel: () => void = () => undefined;

  constructor(private readonly d: FacePickDeps) {
    // Edit mode opening, closing or changing select mode, and its pick changing, are changes of this one.
    this.offEdit = d.edit.onChange(() => {
      this.follow();
      this.changed();
    });
    this.follow();
  }

  /** Listens to the pick of the part edit mode is open on now (a new one each time it opens). */
  private follow(): void {
    this.offSel();
    const s = this.d.edit.selection;
    this.offSel = s?.onChange ? s.onChange(() => this.changed()) : () => undefined;
  }

  /** Edit mode's picked faces on its part, in faces mode as picked, else read as faces. */
  private editFaces(): number[] {
    const e = this.d.edit;
    const s = e.on && e.part !== null ? e.selection : null;
    if (!s) return [];
    if (s.storedFaces) return s.storedFaces();
    if (s.mode === 'faces') return [...s.picked].sort((a, b) => a - b);
    const as = s.elementsAs('faces');
    return as && 'faces' in as && Array.isArray(as.faces) ? [...(as.faces as number[])].sort((a, b) => a - b) : [];
  }

  /** The picked faces: edit mode's part first, then the others, each part and state once. */
  faces(): api.UvSelection[] {
    const out: api.UvSelection[] = [];
    const e = this.d.edit;
    const own = this.editFaces();
    if (e.on && e.part !== null && own.length) out.push({ part: e.part, faces: own });
    for (const x of this.others.values()) {
      if (!x.faces.size || (x.state === undefined && x.part === e.part)) continue;
      out.push({ part: x.part, ...(x.state === undefined ? {} : { state: x.state }), faces: [...x.faces].sort((a, b) => a - b) });
    }
    return out;
  }

  /** Puts the pick to `sel`: edit mode's part's faces through edit mode, the rest beside it. */
  set(sel: readonly api.UvSelection[]): void {
    const e = this.d.edit;
    this.others.clear();
    const own: number[] = [];
    for (const s of sel) {
      if (!Array.isArray(s.faces)) continue;
      if (e.on && s.part === e.part && (s.state === undefined || s.state === 'all')) own.push(...s.faces);
      else {
        const state = typeof s.state === 'number' ? s.state : undefined;
        this.others.set(keyOf({ part: s.part, ...(state === undefined ? {} : { state }) }), { part: s.part, ...(state === undefined ? {} : { state }), faces: new Set(s.faces) });
      }
    }
    this.setEdit(own, 'replace');
    this.changed();
  }

  /** Edit mode's faces as `how` says (its pick is in faces mode on Surface's Faces level). */
  private setEdit(faces: readonly number[], how: 'replace' | 'add' | 'remove'): void {
    const s = this.d.edit.on ? this.d.edit.selection : null;
    if (s && s.mode === 'faces') s.setMany(s.ofStored?.(faces) ?? faces, how);
  }

  onChange(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }

  private changed(): void {
    for (const fn of [...this.listeners]) fn();
  }

  /**
   * A click on `hit` (the view's face under the pointer, null for none). Edit mode's own part, or nothing, is edit
   * mode's click (false; a plain one drops the other parts' faces); another part's face is this pick's (true): plain
   * picks it alone, Shift adds or takes it away, Ctrl takes it away. A face is all of its stored faces.
   */
  click(hit: { part: number; face: number } | null, mods: { shift: boolean; ctrl: boolean }): boolean {
    const d = this.d.design();
    const e = this.d.edit;
    const ref = hit ? faceRefOf(d, hit.part, hit.face) : null;
    const own = ref !== null && e.on && ref.part === e.part && ref.state === undefined;
    const whole = (r: FaceRef): number[] => wholeFacesOf(d, r.part, r.state, [r.face]);
    if (mods.ctrl) {
      if (!ref) return true;
      if (own) this.setEdit(whole(ref), 'remove');
      else {
        const picked = this.others.get(keyOf(ref))?.faces;
        if (picked) for (const f of whole(ref)) picked.delete(f);
      }
      this.changed();
      return true;
    }
    if (!ref || own) {
      if (!mods.shift && this.others.size) {
        this.others.clear();
        this.changed();
      }
      return false;
    }
    if (!mods.shift) {
      this.others.clear();
      this.setEdit([], 'replace');
    }
    const k = keyOf(ref);
    const x = this.others.get(k) ?? this.others.set(k, { part: ref.part, ...(ref.state === undefined ? {} : { state: ref.state }), faces: new Set() }).get(k)!;
    const away = mods.shift && x.faces.has(ref.face);
    for (const f of whole(ref)) {
      if (away) x.faces.delete(f);
      else x.faces.add(f);
    }
    this.changed();
    return true;
  }

  /** A box let go: the other parts' faces in it (the view's, in sight), as `how` says; edit mode picks its own part's. */
  box(hits: readonly { part: number; face: number }[], how: 'replace' | 'add' | 'remove'): void {
    const e = this.d.edit;
    if (how === 'replace') this.others.clear();
    const d = this.d.design();
    // By mesh, so each is looked through once however many of its faces the box holds.
    const byMesh = new Map<string, { ref: FaceRef; faces: number[] }>();
    for (const ref of faceRefsOf(d, hits)) {
      if (!ref || (e.on && ref.part === e.part && ref.state === undefined)) continue;
      const k = keyOf(ref);
      (byMesh.get(k) ?? byMesh.set(k, { ref, faces: [] }).get(k)!).faces.push(ref.face);
    }
    for (const [k, { ref, faces }] of byMesh) {
      const whole = wholeFacesOf(d, ref.part, ref.state, faces);
      const had = this.others.get(k);
      if (how === 'remove') for (const f of whole) had?.faces.delete(f);
      else {
        const x = had ?? this.others.set(k, { part: ref.part, ...(ref.state === undefined ? {} : { state: ref.state }), faces: new Set() }).get(k)!;
        for (const f of whole) x.faces.add(f);
      }
    }
    this.changed();
  }

  /** What edit mode offers its clicks and boxes to while the Surface tab shows (EditMode.facePick). */
  hook(): { clickAt(px: Px, shift: boolean): boolean; boxPick(b: [number, number, number, number], how: 'replace' | 'add' | 'remove'): void } {
    return {
      clickAt: (px, shift) => this.click(this.d.hitAt(px), { shift, ctrl: this.d.ctrl() }),
      boxPick: (b, how) => {
        const parts = [...new Set([...this.d.parts(), ...[...this.others.values()].map((x) => x.part)])].filter((p) => p !== this.d.edit.part);
        this.box(parts.length ? this.d.facesInBox(b, parts) : [], how);
      },
    };
  }

  /** Back to edit mode on one part (the Model tab): the other parts' faces drop, and the status line says how many. Answers that count. */
  leave(): number {
    let n = 0;
    const d = this.d.design();
    for (const x of this.others.values()) if (!(x.state === undefined && x.part === this.d.edit.part)) n += countWhole(d, x.part, x.state, x.faces);
    this.others.clear();
    if (n) this.d.status(TEXT.surface.uv.otherPartsLeft(n));
    this.changed();
    return n;
  }

  /** Another design opened: the other parts' faces go without a word (their part ids are other parts now). */
  forget(): void {
    this.others.clear();
    this.changed();
  }

  dispose(): void {
    this.offEdit();
    this.offSel();
    this.listeners.clear();
  }
}
