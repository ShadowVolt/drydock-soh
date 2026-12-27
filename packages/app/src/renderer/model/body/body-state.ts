// SPDX-License-Identifier: MIT
// What edit mode works on when the open part keeps its points, lines and areas (a net, the core's build/body): the body itself, or a body it was cut with. Edit
// mode owns the one BodyState (EditMode.body) and tells it of the part and of every step; it answers with the net, what is drawn of it and the topology that is
// picked on. While nothing is the subject, edit mode works on the part's faces, as it always did.
//
// - **The net itself is the companion's.** `shape` is it as the ship has it now, `ahead` a drag's copy, which no step has made yet.
// - **Whatever changes the subject goes out by `commits`.** To the body an edit goes as it is. A cutter isn't a part: its net is changed here and goes out as one
//   setCutter. So a tool, a button or a typed number needn't know which of the two it works on.
// - **No curve is worked out here.** New points and what a net looks like come from the core.
//
// - **A room's net is its record's** (room-net.ts). One that is still drawn as an outline or a path shows the net it would have, and the first change goes out with roomToBody
//   in front, as one step; undone, the room is drawn again and edit mode stays open on it.
// - **A form keeps no net of its own,** and is worked on by its faces. A body it was cut with is a subject all the same (`steps`).
// - **What of the part lies on it** (`stored` of the topology) is asked for when somebody wants it: a click, the pick as stored faces, the skin of a body with cuts.
import * as api from '@drydock-soh/core/api';
import type { Topology } from '../../../shared/packed-topology';
import { TEXT } from '../../../shared/text';
import { noAnswer } from '../../core-log';
import type { DocumentHost } from '../../document';
import type { StatusFn } from '../../status-message';
import { topologyOfPart } from '../edit-selection';
import { bodyTopology, cutEdges, skinInPart, storedOn } from './body-topology';
import { keptRoomOf, type KeptRoom } from './room-net';

/** The body that is worked on: the part's own, or the one that step `cut` cut it with. */
export interface BodySubject {
  readonly part: number;
  readonly cut: number | null;
}

/** What changed: another subject, or none; the net, by a step or an undo; a drag's copy. */
export type BodyChange = 'subject' | 'shape' | 'ahead';

/** The edits that have a way on a net (the core's build/body/tools.rs), so that a body keeps its lines through them, a drag can draw them and a cutter can be given them. */
const ON_NET: ReadonlySet<string> = new Set<api.EditOp>([
  'moveElements', 'slideElements', 'mergePoints', 'mergeByDistance', 'deleteElements', 'extrudeEdges', 'loopCut', 'knifeCut', 'dissolve', 'pushPull', 'inset', 'bevelEdges', 'bridge',
  'setPoints', 'setLines', 'setAreas', 'setBody',
]);
/** Whether edit `op` works on a body's points, lines and areas. It names areas by id then; any other goes by the part's stored faces. */
export const worksOnNet = (op: string): boolean => ON_NET.has(op);

/** A body as the companion has it, for one part. */
interface Read {
  readonly shape: api.BodyShape;
  readonly view: api.BodyView;
  /** The record it was read from, which stays the same one while no step changes the body, and where this part's copy of it stands. */
  readonly record: unknown;
  readonly matrix: string;
  /** Whether cuts, slices or plates were made on it. */
  readonly cut: boolean;
  /** The room whose walls the part shows. */
  readonly room?: KeptRoom;
}

export class BodyState {
  private subjectNow: BodySubject | null = null;
  /** The part that edit mode is open on. */
  private partNow: number | null = null;
  /** Its own body, whichever is the subject. */
  private own: Read | null = null;
  /** The cuts that the open form keeps, null for any other part. They go by their place in this list. */
  private steps: readonly unknown[] | null = null;
  private formRead: { readonly record: unknown; readonly matrix: string; readonly steps: readonly unknown[] } | null = null;
  /** The cutter that is the subject. */
  private cutter: { readonly shape: api.BodyShape; readonly view: api.BodyView } | null = null;
  private cutterRead: { readonly of: unknown; readonly cut: number; readonly value: { readonly shape: api.BodyShape; readonly view: api.BodyView } | null } | null = null;
  /** What the last `follow` read the body from: nothing is asked again while all of it is the same. */
  private readOf: readonly unknown[] | null = null;
  private aheadNow: { readonly shape: api.BodyShape; readonly view: api.BodyView | null } | null = null;
  private topologyNow: { readonly view: api.BodyView; readonly faces: unknown; readonly t: Topology } | null = null;
  private facesNow: { readonly design: api.Design; readonly drawings: unknown; readonly part: number; readonly on: api.BodyFaces | null } | null = null;
  private readonly listeners = new Set<(what: BodyChange) => void>();

  /** `enter` opens edit mode on a part, for `open`. */
  constructor(private readonly o: { host(): DocumentHost; enter?(part: number): void }) {}

  /** What is worked on, or null: the open part has no net, or was changed elsewhere since (api.formState), or none is open. */
  get subject(): BodySubject | null {
    return this.subjectNow;
  }
  /** Its net as the ship has it, in the ship's coordinates by its frame. */
  get shape(): api.BodyShape | null {
    return (this.cutter ?? this.own)?.shape ?? null;
  }
  /** The room that is shaped, while its own body is the subject. */
  get room(): KeptRoom | null {
    return this.cutter ? null : (this.own?.room ?? null);
  }
  /** What `shape` looks like. */
  get view(): api.BodyView | null {
    return (this.cutter ?? this.own)?.view ?? null;
  }
  /** The net as a drag would leave it; null while none runs. */
  get ahead(): api.BodyShape | null {
    return this.aheadNow?.shape ?? null;
  }
  set ahead(shape: api.BodyShape | null) {
    this.show(shape, null);
  }
  /** What `ahead` looks like, while a drag draws it. */
  get aheadView(): api.BodyView | null {
    return this.aheadNow?.view ?? null;
  }
  /** Takes a drag's copy of the net with what it looks like. */
  show(shape: api.BodyShape | null, view: api.BodyView | null): void {
    if (shape === this.ahead && view === this.aheadView) return;
    this.aheadNow = shape && { shape, view };
    this.tell('ahead');
  }
  /** What is picked on while there is a subject: its points, lines and areas. */
  get topology(): Topology | null {
    const { view, subjectNow: s } = this;
    if (!view || !s) return null;
    // Another list of stored faces lies on it when only the part's paint changed, say.
    const faces = this.faces(s.part);
    if (this.topologyNow?.view !== view || this.topologyNow.faces !== faces) this.topologyNow = { view, faces, t: this.topologyOf(view, s, faces) };
    return this.topologyNow.t;
  }

  /** Calls `fn` after each change; answers what stops it. */
  onChange(fn: (what: BodyChange) => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }
  private tell(what: BodyChange): void {
    for (const fn of [...this.listeners]) fn(what);
  }

  // ------------------------------------------------------------------ what is worked on

  /**
   * Edit mode opened on `part`, or left (null), or the ship went a step on, or back. Edit mode calls it before it asks for the topology. A cutter that is open stays open
   * while its step is there. A drag's copy goes with the net it was made of.
   */
  follow(part: number | null): void {
    let cut = part !== null && this.partNow === part ? (this.subjectNow?.cut ?? null) : null;
    const steps = part === null ? null : this.formSteps(part);
    // With another number of them the cut that is open may have another place.
    if (steps?.length !== this.steps?.length) cut = null;
    this.steps = steps;
    const was = this.shape;
    if (part === null) [this.own, this.readOf, this.facesNow] = [null, null, null];
    else if (!this.same(part)) this.own = this.read(part);
    this.partNow = part;
    this.aim(part !== null && (this.own || cut !== null) ? { part, cut } : null, was);
  }

  /** Makes `s` the subject, its cutter read anew, and says what changed since the net was `was`. */
  private aim(s: BodySubject | null, was: api.BodyShape | null): void {
    const before = this.subjectNow;
    this.cutter = s && s.cut !== null ? this.readCutter(s.part, s.cut) : null;
    this.subjectNow = s && (this.own || this.cutter) ? { part: s.part, cut: this.cutter ? s.cut : null } : null;
    if (this.shape !== was) this.show(null, null);
    if (before?.part !== this.subjectNow?.part || before?.cut !== this.subjectNow?.cut) this.tell('subject');
    else if (this.shape !== was) this.tell('shape');
  }

  /**
   * Works on `s`: a cutter of the open part, from a click on its wall or from the list of cuts, or the body itself again. A part that isn't open is opened. Whether it is
   * worked on now: not where the part keeps no net, or the step no body that can be opened.
   */
  open(s: BodySubject): boolean {
    if (this.partNow !== s.part) this.o.enter?.(s.part);
    if (this.partNow !== s.part || !(this.own || this.steps)) return false;
    if (s.cut !== null && !this.readCutter(s.part, s.cut)) return false;
    if ((this.subjectNow?.cut ?? null) !== s.cut) this.aim(s, this.shape);
    return true;
  }

  /** Whether nothing that a body is read from has changed since the last time. */
  private same(part: number): boolean {
    const { design, companion } = this.o.host();
    const of = [part, companion.drawings, companion.links, api.getPart(design, part), keptRoomOf(companion, part)?.record];
    const same = this.readOf !== null && of.every((x, i) => x === this.readOf![i]);
    this.readOf = of;
    return same;
  }

  private read(part: number): Read | null {
    const { design, companion } = this.o.host();
    const room = keptRoomOf(companion, part);
    if (room) return this.readRoom(room);
    // Most parts are of no drawing, and the core isn't asked for those.
    if (!Object.values(companion.drawings?.parts ?? {}).some((d) => d.kind === 'body')) return null;
    try {
      const found = api.drawingOf(companion, part);
      if (found?.drawing.kind !== 'body' || api.formState(design, companion, part) !== 'drawn') return null;
      const record = companion.drawings?.parts[String(found.part)];
      const matrix = found.matrix.join();
      if (this.own && this.partNow === part && this.own.record === record && this.own.matrix === matrix) return this.own;
      const { frame, points, lines, areas, plainLines, next, steps } = found.drawing;
      const shape: api.BodyShape = { frame: api.multiply(found.matrix, frame) as api.Mat4, points, lines, areas, plainLines, next };
      return { shape, view: api.bodyView(shape), record, matrix, cut: steps.length > 0 };
    } catch (err) {
      // It is worked on by its faces then, as a part without a net.
      noAnswer('the points, lines and areas of a body', err);
      return null;
    }
  }

  /** The cuts of a form, the same list as long as its record is the same. */
  private formSteps(part: number): readonly unknown[] | null {
    const { companion } = this.o.host();
    if (!Object.values(companion.drawings?.parts ?? {}).some((d) => d.kind === 'form')) return null;
    try {
      const found = api.drawingOf(companion, part);
      if (found?.drawing.kind !== 'form') return null;
      const record = companion.drawings?.parts[String(found.part)];
      if (this.formRead?.record !== record || this.formRead?.matrix !== found.matrix.join()) this.formRead = { record, matrix: found.matrix.join(), steps: [...found.drawing.steps] };
      return this.formRead!.steps;
    } catch (err) {
      noAnswer('the cuts of a form', err);
      return null;
    }
  }

  /** The net of a room, one that is still drawn too. */
  private readRoom(room: KeptRoom): Read | null {
    if (this.own?.room?.record === room.record) return this.own;
    try {
      const { design, companion } = this.o.host();
      const shape = api.netOfRoom(design, companion, room.key);
      const { seen } = room.record;
      return shape && { shape, view: api.bodyView(shape), record: room.record, matrix: '', cut: seen.kind === 'body' && seen.body.steps.length > 0, room };
    } catch (err) {
      noAnswer('the points, lines and areas of a room', err);
      return null;
    }
  }

  /** The body that step `cut` was made with; null where it kept none, or isn't there. The same one as long as the body it is kept in is the same. */
  private readCutter(part: number, cut: number): { readonly shape: api.BodyShape; readonly view: api.BodyView } | null {
    const of = this.own ?? this.steps;
    if (this.cutterRead?.of === of && this.cutterRead?.cut === cut) return this.cutterRead.value;
    let value: { readonly shape: api.BodyShape; readonly view: api.BodyView } | null = null;
    try {
      const shape = api.cutShape(this.o.host().companion, part, cut);
      value = shape && { shape, view: api.bodyView(shape) };
    } catch (err) {
      noAnswer('the body that a cut was made with', err);
    }
    this.cutterRead = { of, cut, value };
    return value;
  }

  // ------------------------------------------------------------------ the part it is in

  private faces(part: number): readonly api.Face[] {
    return api.facesOf(this.o.host().design, part) as readonly api.Face[];
  }

  /** What each stored face of the open part lies on; null where the core can't tell, or there is no net. */
  get onFaces(): api.BodyFaces | null {
    const [part, { design, companion }] = [this.partNow, this.o.host()];
    if (part === null || !this.own) return null;
    const k = this.facesNow;
    if (k && k.design === design && k.drawings === companion.drawings && k.part === part) return k.on;
    let on: api.BodyFaces | null = null;
    try {
      on = api.bodyFaces(design, companion, part);
    } catch (err) {
      noAnswer('what the faces of a body lie on', err);
    }
    this.facesNow = { design, drawings: companion.drawings, part, on };
    return on;
  }

  private topologyOf(view: api.BodyView, s: BodySubject, faces: readonly api.Face[]): Topology {
    const { design } = this.o.host();
    const cut = this.own?.cut === true && s.cut === null;
    const stored = (): readonly (readonly number[])[] => {
      const on = this.onFaces;
      return on ? storedOn(on, view.areaIds, s.cut) : Array.from(view.areaIds, () => []);
    };
    return bodyTopology(view, {
      of: s,
      stored,
      // Without the core's word on the faces the whole skin stands, over the openings too.
      ...(cut ? { skin: () => (this.onFaces ? skinInPart(faces, stored()) : { positions: view.positions, face: view.area }) } : {}),
      ...(cut ? { cuts: () => (this.onFaces ? cutEdges(topologyOfPart(design, s.part, faces), this.onFaces) : []) } : {}),
    });
  }

  // ------------------------------------------------------------------ what is made of it

  /** The net as `edits` would leave it, as api.handEdits gave them: the frame of a drag. Throws the core's refusal, or when there is no subject. */
  after(edits: readonly api.Edit[]): api.BodyShape {
    const { shape } = this;
    if (!shape) throw new Error('no body is worked on');
    return edits.reduce((x, e) => api.bodyAfter(x, e), shape);
  }

  /**
   * The edits that make `edits` a step, which are on the open part and come from api.handEdits: themselves, or, while a cutter is the subject, the one setCutter that
   * does the same to it. Every step in edit mode goes through here. Throws the core's refusal.
   */
  commits(edits: api.Edit[]): api.Edit[] {
    const s = this.subjectNow;
    // From its first change on a room is a body. The net's ids are the same before and after.
    const { room } = this;
    if (room && edits.length && room.record.seen.kind !== 'body') return [api.roomToBody(room.key), ...edits];
    if (!s || s.cut === null) return edits;
    return api.handEdits([api.setCutter(s.part, s.cut, this.after(edits))], this.o.host().companion);
  }

  /** The name of a step called `label`: a cutter's is a change of the cut, whatever was done to it. */
  step(label: string): string {
    if (this.room) return TEXT.interior.shapeRoom.label(label);
    return this.subjectNow && this.subjectNow.cut !== null ? TEXT.model.body.edit.cutStep : label;
  }

  /** `status` for the end of a drag: a refusal says that everything is back where it was, then why. As it is while no body is worked on. */
  putBack(status: StatusFn): StatusFn {
    if (!this.subjectNow) return status;
    return (text, kind, title) => status(kind === 'problem' ? TEXT.model.body.edit.putBack(text) : text, kind, title);
  }

  dispose(): void {
    this.listeners.clear();
    this.subjectNow = this.partNow = this.own = this.steps = this.formRead = this.cutter = this.cutterRead = this.readOf = this.aheadNow = this.topologyNow = this.facesNow = null;
  }
}
