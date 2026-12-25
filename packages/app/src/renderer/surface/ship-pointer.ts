// SPDX-License-Identifier: MIT
// The open texture on the ship: it alone as it is and the rest as glass, with the chip that says so; what is lit, there too;
// and pointing at the ship, which lights the strip under the pointer and names it. It reads the open texture and tells the
// view. What the view draws of it is view/only-texture.ts. It works for the page: on whatever tab the pane is open, its rows
// light the ship, while the glass, the chip and pointing at the ship are Detailing's.
//
// The faces that show the texture are asked of the page's core (api.facesWhere), so the glass is there before the worker has
// measured anything; what is lit goes by the worker's answer (OpenTexture.use). While that is of an older design, the lit faces
// stay and their outline goes: its edges may have moved.
//
// It is told of every pick and step on every tab, and other tabs may have the view for themselves:
// what this file didn't put on the view it leaves alone.
import * as api from '@drydock-soh/core/api';
import { questions } from '../../shared/questions';
import { TEXT } from '../../shared/text';
import { noAnswer } from '../core-log';
import { buildPrograms } from '../view/build-programs';
import { FLY_MS, flyTo } from '../view/fly';
import { partHit } from '../view/landing';
import type { LitFaces } from '../view/only-texture';
import { kindWords as partKind } from '../view/part-names';
import { labelOf } from '../view/picking';
import type { WorkspaceContext } from '../workspaces';
import type { Looked, OpenTexture } from './open-texture';
import { listOf } from './paint/layer-rules';
import { litEdges } from './use-faces';
import { placeLabel } from './pane/strip-rows';
import { givenName, kindWords } from './use-words';

export interface ShipPointerDeps {
  readonly ctx: WorkspaceContext;
  readonly open: OpenTexture;
  /** The Surface tab shows and is on Detailing: only there the ship shows one texture alone, the chip stands, and pointing at the ship lights and names strips. */
  detailing(): boolean;
  /** The pane is open, on whatever tab: what is lit in it lights on the ship. */
  pane(): boolean;
  /** Faces or parts are picked: pointing at the ship then names, and nothing dims. */
  picking(): boolean;
  /** A tool that aims at faces runs, or a texture is dragged over the view: the whole ship shows until it ends. */
  aiming(): boolean;
}

type Px = readonly [number, number];
type Words = readonly [title: string, sub: string];

/** Show on Ship: this many times the faces' diagonal away, and no nearer or farther than that, in feet. */
const FLY_TIMES = 1.4;
const FLY_NEAR = 14;
const FLY_FAR = 150;

const NONE: ReadonlySet<number> = new Set();
const NO_LINES = new Float32Array(0);
/** A stored face as one number: a part's states have fewer faces each than that. */
const storedKey = (state: number, face: number): number => (state + 1) * 2 ** 24 + face;

/** Where the answer's faces are among the parts' stored ones: for each its first stored row, and by part and stored face its number. */
class Where {
  readonly rowOf: Int32Array;
  private readonly by = new Map<number, Map<number, number>>();
  /** The way each face looks, as far as it was asked. */
  readonly ways = new Map<number, api.Vec3 | null>();

  constructor(readonly use: api.TrimUse) {
    const s = use.storedRows;
    this.rowOf = new Int32Array(use.faceRows.length / 4).fill(-1);
    for (let i = 0; i < s.length; i += 4) {
      const face = s[i + 3]!;
      if (this.rowOf[face] === -1) this.rowOf[face] = i;
      let of = this.by.get(s[i]!);
      if (!of) this.by.set(s[i]!, (of = new Map()));
      of.set(storedKey(s[i + 1]!, s[i + 2]!), face);
    }
  }

  face(part: number, state: number, stored: number): number | undefined {
    return this.by.get(part)?.get(storedKey(state, stored));
  }
}

const sameLook = (a: Looked | null, b: Looked | null): boolean =>
  a === b || (a !== null && b !== null && a.place === b.place && (a.islands ?? []).join() === (b.islands ?? []).join());

export class ShipPointer {
  private readonly off: () => void;
  /** Follows the view's display mode, from the first texture shown alone on. */
  private offDisplay: (() => void) | null = null;
  /** The faces of the open texture, and what they were asked of. */
  private found: { readonly design: api.Design; readonly companion: api.Companion; readonly id: string; readonly faces: readonly api.UvSelection[] } | null = null;
  /** What the view was given last: the faces that show alone, and what is lit with what that was made of. */
  private alone: readonly api.UvSelection[] | null = null;
  private lit: { readonly faces: Uint8Array; readonly use: api.TrimUse; readonly behind: boolean; readonly given: LitFaces | null } | null = null;
  /** The worker's answer, and the design it is of. */
  private answer: { readonly use: api.TrimUse; readonly design: api.Design } | null = null;
  private places: Where | null = null;
  private chip: { readonly element: HTMLElement; readonly words: HTMLElement } | null = null;
  /** The face the pointer was on last, with its words, while neither the design nor the answer is another. */
  private under: { readonly part: number; readonly face: number; readonly design: api.Design; readonly use: api.TrimUse | null; readonly look: Looked | null; readonly words: Words } | null = null;
  /** The view's words at the pointer are this file's (ViewPane.pointed). */
  private says = false;
  /** The pointer on the ship lights something. */
  private pointing = false;
  private stopFlight: () => void = () => undefined;
  /** The design whose looks had the shaders of one texture alone built. */
  private builtFor: object | null = null;

  constructor(private readonly d: ShipPointerDeps) {
    this.off = d.open.onChange((what) => (what === 'lit' ? this.light() : this.changed()));
  }

  /** Something the four questions answer is another, or the design took a step (after `open.stepped()`). */
  changed(): void {
    const { ctx, open } = this.d;
    const { view } = ctx;
    if (open.use !== (this.answer?.use ?? null)) {
      this.answer = open.use && { use: open.use, design: ctx.session.host.design };
      this.places = null;
    }
    const alone = this.facesAlone();
    if (alone !== this.alone || (view.scene.onlyBy === 'texture') !== (alone !== null)) {
      this.alone = alone;
      view.scene.setOnly(alone, 'texture');
    }
    if (alone) this.offDisplay ??= view.scene.onDisplay(() => this.showChip(this.showsAlone));
    else this.buildAhead();
    this.showChip(this.showsAlone);
    const points = this.d.detailing() && !this.d.aiming() && open.id !== null;
    if (points || this.says) view.pointed = points ? this.pointed : null;
    this.says = points;
    // A click picks what the pointer was on: it is looked at no longer, whether the pointer moves on or not.
    if (!points || this.d.picking()) this.point(null);
    this.light();
  }

  /** Whether the ship shows the open texture alone now. The wireframe draws the whole ship all the same. */
  get showsAlone(): boolean {
    return this.alone !== null && this.d.ctx.view.scene.display.shading !== 'wireframe';
  }

  /** What is lit in the pane or on a card is lit on the ship: in Detailing, and wherever the pane is open. */
  private get shows(): boolean {
    return this.d.detailing() || this.d.pane();
  }

  /** Moves the view to `faces`, one number a face of `open.use` as `open.lit()` gives them (Show on Ship). */
  show(faces: Uint8Array): void {
    const { use } = this.d.open;
    if (!use) return;
    const min = [Infinity, Infinity, Infinity];
    const max = [-Infinity, -Infinity, -Infinity];
    for (let e = 0; 3 * e < use.edgeOf.length; e++) {
      if (!faces[use.edgeOf[3 * e]!]) continue;
      for (let k = 0; k < 6; k++) {
        const x = use.edgeAt[6 * e + k]!;
        min[k % 3] = Math.min(min[k % 3]!, x);
        max[k % 3] = Math.max(max[k % 3]!, x);
      }
    }
    if (!(min[0]! <= max[0]!)) return;
    const { view } = this.d.ctx;
    const middle = [0, 1, 2].map((k) => (min[k]! + max[k]!) / 2) as unknown as api.Vec3;
    const distance = Math.min(FLY_FAR, Math.max(FLY_NEAR, FLY_TIMES * Math.hypot(...max.map((x, k) => x - min[k]!))));
    this.stopFlight();
    // From here on the view no longer follows the window's size.
    view.cameraMoved();
    this.stopFlight = flyTo(view.viewport, { ...view.viewport.orbit, target: middle, distance }, FLY_MS, () => view.cameraMoved());
  }

  dispose(): void {
    const { view } = this.d.ctx;
    this.off();
    this.offDisplay?.();
    this.stopFlight();
    if (this.says) view.pointed = null;
    this.says = false;
    if (this.alone) view.scene.setOnly(null, 'texture');
    if (this.lit?.given) view.scene.setLit(null, 'texture');
    this.alone = this.lit = null;
    this.chip?.element.remove();
    this.chip = null;
  }

  // ---------------------------------------------------------------- the texture alone

  /**
   * The faces to show alone, or null for the whole ship: also for a texture that no face in the view shows, as nothing but glass would
   * be left. Walked spaces, barriers and jigs have faces that nobody sees.
   */
  private facesAlone(): readonly api.UvSelection[] | null {
    const { ctx, open } = this.d;
    const { id } = open;
    if (id === null || !open.only || !this.d.detailing() || this.d.aiming()) return null;
    const { design, companion } = ctx.session.host;
    const had = this.found;
    if (!had || had.design !== design || had.companion !== companion || had.id !== id) {
      let faces: readonly api.UvSelection[] = [];
      try {
        faces = api.facesWhere(design, companion, { texture: id });
        if (!faces.some((s) => ctx.view.scene.drawsItself(s.part))) faces = [];
      } catch (err) {
        noAnswer("a texture's faces", err);
      }
      this.found = { design, companion, id, faces };
    }
    return this.found!.faces.length ? this.found!.faces : null;
  }

  /** In Detailing with no texture shown alone yet, the shaders that takes are built aside, so that the first one opened doesn't wait for them. */
  private buildAhead(): void {
    const { view, session } = this.d.ctx;
    if (!view.viewport.webgl || this.builtFor === session.host || !this.d.detailing()) return;
    this.builtFor = session.host;
    view.viewport.buildAhead((renderer, camera, among) => {
      void buildPrograms(renderer, camera, view.scene.aloneAhead().map((what) => ({ what, target: false, among })), { hurry: false });
    });
  }

  private get textureName(): string {
    const { ctx, open } = this.d;
    return listOf(ctx.session.host)?.textures.find((t) => t.id === open.id)?.name ?? '';
  }

  private showChip(on: boolean): void {
    if (!on) {
      if (this.chip) this.chip.element.hidden = true;
      return;
    }
    const t = TEXT.surface.ship;
    if (!this.chip) {
      const element = document.createElement('div');
      element.className = 'only-chip';
      const words = document.createElement('span');
      const all = document.createElement('button');
      all.type = 'button';
      all.textContent = t.showAll;
      all.title = t.showAllTip;
      // The keys stay with the view.
      all.addEventListener('mousedown', (e) => e.preventDefault());
      all.addEventListener('click', () => (this.d.open.only = false));
      element.append(words, all);
      this.d.ctx.view.element.append(element);
      this.chip = { element, words };
    }
    this.chip.words.textContent = t.only(this.textureName);
    this.chip.element.hidden = false;
  }

  // ---------------------------------------------------------------- what is lit

  /** While something is picked only what the pane points at lights, so that the picked faces keep their looks. */
  private light(): void {
    const { ctx, open } = this.d;
    const { use } = open;
    const faces = use && this.shows && !this.d.aiming() && (open.hot !== null || !this.d.picking()) ? open.lit() : null;
    const was = this.lit;
    if (!use || !faces) this.lit = null;
    else {
      const behind = this.answer?.use !== use || this.answer.design !== ctx.session.host.design;
      if (was?.faces !== faces || was.use !== use || was.behind !== behind) this.lit = { faces, use, behind, given: this.litOnShip(use, faces, behind) };
    }
    const given = this.lit?.given ?? null;
    if (given || was?.given) ctx.view.scene.setLit(given, 'texture');
  }

  private whereOf(use: api.TrimUse): Where {
    return this.places?.use === use ? this.places : (this.places = new Where(use));
  }

  /** The view's number of a stored face of `part`, or -1 for one of a state it doesn't show. */
  private viewFace(part: number, state: number, stored: number): number {
    const { scene } = this.d.ctx.view;
    const runs = scene.faceRuns(part);
    const i = runs.findIndex((r) => r.state === state);
    if (i < 0) return -1;
    const at = runs[i]!.at + stored - runs[i]!.face;
    return at >= runs[i]!.at && at < (runs[i + 1]?.at ?? scene.drawnMaps(part)?.triCounts.length ?? 0) ? at : -1;
  }

  /** The faces `faces` of the answer as the view lights them; null when it draws none of them. */
  private litOnShip(use: api.TrimUse, faces: Uint8Array, behind: boolean): LitFaces | null {
    const { scene } = this.d.ctx.view;
    const { storedRows: rows, faceRows } = use;
    const by = new Map<number, Uint8Array>();
    for (let i = 0; i < rows.length; i += 4) {
      const face = rows[i + 3]!;
      if (!faces[face] || !faceRows[4 * face + 3]) continue;
      const part = rows[i]!;
      const at = this.viewFace(part, rows[i + 1]!, rows[i + 2]!);
      if (at < 0) continue;
      let of = by.get(part);
      if (!of) by.set(part, (of = new Uint8Array(scene.drawnMaps(part)!.triCounts.length)));
      of[at] = 1;
    }
    if (!by.size) return null;
    if (behind) return { faces: by, lines: NO_LINES };
    const where = this.whereOf(use);
    const edges = litEdges(use, faces);
    const lines = new Float32Array(6 * edges.length);
    const parts = new Int32Array(edges.length);
    const ways = new Float32Array(3 * edges.length);
    edges.forEach((e, k) => {
      const face = use.edgeOf[3 * e]!;
      const row = where.rowOf[face]!;
      lines.set(use.edgeAt.subarray(6 * e, 6 * e + 6), 6 * k);
      parts[k] = rows[row] ?? -1;
      let way = where.ways.get(face);
      if (way === undefined) where.ways.set(face, (way = row < 0 ? null : scene.faceWay(rows[row]!, this.viewFace(rows[row]!, rows[row + 1]!, rows[row + 2]!))));
      if (way) ways.set(way, 3 * k);
    });
    return { faces: by, lines, parts, ways };
  }

  // ---------------------------------------------------------------- pointing at the ship

  /** Lights what the pointer is on; while something is picked, nothing. */
  private point(l: Looked | null): void {
    const { open } = this.d;
    const next = l && !this.d.picking() ? l : null;
    if (!next && !this.pointing) return;
    this.pointing = next !== null;
    if (!sameLook(open.hot, next)) open.point(next);
  }

  /** ViewPane.pointed. */
  private readonly pointed = (px: Px | null): Words | null => {
    const { ctx } = this.d;
    const { view } = ctx;
    const hit = px && partHit(view.scene, view.viewport.ray(px), NONE);
    // Over glass alone the view names the part, which is what a click there takes.
    if (!hit || hit.face < 0 || (view.scene.only && view.scene.glass(hit.part, hit.face))) {
      this.under = null;
      this.point(null);
      return null;
    }
    const { design } = ctx.session.host;
    const { use } = this.d.open;
    const was = this.under;
    if (!was || was.part !== hit.part || was.face !== hit.face || was.design !== design || was.use !== use) {
      const found = this.at(hit.part, hit.face);
      this.under = found && { part: hit.part, face: hit.face, design, use, ...found };
    }
    this.point(this.under?.look ?? null);
    return this.under?.words ?? null;
  };

  /** What lies at the view's face `face` of part `part`: what of it lights, and the words for it. */
  private at(part: number, face: number): { look: Looked | null; words: Words } | null {
    const { ctx, open } = this.d;
    const host = ctx.session.host;
    const runs = ctx.view.scene.faceRuns(part);
    const run = [...runs].reverse().find((r) => r.at <= face);
    if (!run || Number.isNaN(run.state)) return null;
    const stored = run.face + face - run.at;
    const { use } = open;
    const n = use && this.whereOf(use).face(part, run.state, stored);
    const p = api.getPart(host.design, part);
    const type = p ? partKind(p.type, api.partTypeName(p.type)) : '';
    if (use && n !== undefined && n !== null) {
      const room = use.rooms[use.faceRows[4 * n + 2]!];
      const sub = room === undefined ? type : TEXT.surface.ship.where(type, room);
      const place = this.named(use, use.faceRows[4 * n]!);
      if (!place) return { look: null, words: [this.textureName, sub] };
      if (place.kind === 'piece') return { look: { place: place.id, islands: [use.faceRows[4 * n + 1]!] }, words: [placeLabel(use, place.id), sub] };
      const number = use.places.filter((x) => x.kind !== 'piece').indexOf(place) + 1;
      return { look: { place: place.id }, words: [givenName(place) ?? TEXT.surface.ship.strip(number, kindWords(place)), sub] };
    }
    const got = questions.faceRead({ design: host.design, companion: host.companion }, part, run.state < 0 ? null : run.state, stored);
    return { look: null, words: [got?.name || TEXT.surface.ship.noTexture, labelOf(host, part) ?? type] };
  }

  /** The strip or piece at `i` of the answer, where the pane shows it: not of a guess that was put away, nor the one or two strips found on what is a picture. */
  private named(use: api.TrimUse, i: number): api.PlaceUse | null {
    const place = use.places[i];
    if (!place) return null;
    if (this.d.open.sheet) return place;
    return !use.sheet && place.kind === 'piece' && !use.places.some((x) => x.kind !== 'piece') ? place : null;
  }
}
