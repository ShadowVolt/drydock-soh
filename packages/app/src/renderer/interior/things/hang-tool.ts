// SPDX-License-Identifier: MIT
// What is chosen on Furnish's shelf hangs at the pointer and shows where it would stand before the click: a piece of furniture, a prop, a shape, or parts that were just imported.
// A click puts it there as one step, and it hangs at the pointer again for the next; what was imported is there only once.
//
// - **It is made and put down by the edits a drag of it would send:** the one that makes it, then placeOn with its parts. Which numbers they get is asked of a trial first, as
//   core gives the lowest free ones and does the same again for the same design.
// - It is made outside the ship and carried in, so that no room's down turns it on the way.
// - A saved room or a prop with a door is made where it goes (whole.ts), and catches on nothing.
import * as api from '@drydock-soh/core/api';
import { isFound, roomRefOf } from '../../../shared/interior-protocol';
import { actionFor, withKeys } from '../../../shared/keys';
import { TEXT } from '../../../shared/text';
import { ADD_ROWS, addDefaults, addEdit, type AddKind, type AddOptions } from '../../model/add-shapes';
import { partTypeNow } from '../../model/new-part-choice';
import { isFurniture, makeLibrary } from '../../props/prop-panel';
import { openPropLibrary } from '../../props/prop-actions';
import { el, setText } from '../../systems/dom';
import { rowOf } from '../../view/part-rows';
import { bareMessage, reportRefusal } from '../../workspaces';
import { settingsSoFar } from '../app-settings';
import type { DocumentHost } from '../../document';
import { commitRooms } from '../room-edits';
import type { InteriorDeps, Px } from '../deps';
import { plus } from '../draw';
import { button, Choice, field } from '../fields';
import { RoomAim } from '../room-aim';
import { Snapper } from '../snaps';
import type { InteriorChange } from '../state';
import { ToolForm } from '../tool-form';
import type { InteriorTool } from '../tools';
import type { Landing } from './at-pointer';
import { boxFrom, caughtWords, sentences } from './drag-thing';
import { libraryNow, readLibrary, type LibrarySource } from './library';
import { Snug } from './snug';
import { frontOf, wholeAt, wholeEdit } from './whole';

/** What hangs: a piece of a library (`key`; left out, the one that was hung last), a shape, or parts that are in the ship already. */
export type Hanging = { readonly from: LibrarySource; readonly key?: string } | { readonly shape: AddKind } | { readonly parts: readonly number[] };

/** Kept while the window is open: the piece of each library and the size of each shape hung last, and how far things are turned. */
const lastKey = new Map<LibrarySource, string>();
const lastShape = new Map<AddKind, AddOptions>();
let turnDeg = 0;
const TURN_STEP = 15;
/** How far outside the ship a thing is made. */
const OUTSIDE_FT = 100;

interface Made {
  readonly word: string;
  /** The edits that make it at `start` for a place in `group`; none for parts that are there. */
  edits(start: api.Mat4, group: string | null): readonly api.Edit[];
  /** What tells it from others. */
  readonly key: string;
  /** Of what goes there whole: the matrix that puts it on a surface, and the edit with that. In place of `edits` and placeOn. */
  readonly whole?: { matrix(l: Landing): api.Mat4; edit(matrix: api.Mat4): api.Edit };
}

export class HangTool implements InteriorTool {
  readonly panel = el('div', 'hang-tool');
  private readonly aim: RoomAim;
  private readonly snug: Snug;
  private readonly snapper: Snapper;
  private form: ToolForm | null = null;
  private made: Made | null = null;
  /** The numbers of its parts in the design they were asked of, and its box on the surface it was last seen on. */
  private known: { readonly key: string; readonly mark: string; readonly ids: readonly number[] } | null = null;
  private box: { readonly key: string; readonly box: api.Box | null } | null = null;
  private placed: { readonly key: string; readonly edit: api.Edit } | null = null;
  private makes: { readonly key: string; readonly edits: readonly api.Edit[] } | null = null;
  private learning = false;
  private last: Px | null;
  private over = false;
  private readonly what: Hanging;
  private readonly offShown: () => void;
  /** What the preview asked for last is of. */
  private asked: Landing | null = null;

  constructor(private readonly d: InteriorDeps) {
    this.what = d.state.toolWith.thing ?? { from: 'furniture' };
    this.aim = new RoomAim(d);
    this.snug = new Snug(d);
    this.last = d.ctx.view.pointer;
    this.snapper = new Snapper(d, () => this.again());
    this.offShown = d.previews.onShown((a) => this.shown(a?.parts ?? null));
    if ('shape' in this.what) this.showShape(this.what.shape);
    else if ('parts' in this.what) {
      const { parts } = this.what;
      this.made = { word: TEXT.interior.things.imported, edits: () => [], key: `parts ${parts.join()}` };
      this.panel.append(el('p', 'what', this.made.word));
    } else void this.showLibrary(this.what.from, this.what.key);
    this.again();
  }

  prompt(): string {
    return this.made ? TEXT.interior.things.hanging(this.made.word) : '';
  }
  hover(px: Px): void {
    this.last = px;
    this.again();
  }
  left(): void {
    this.last = null;
    this.snug.clear();
    if (!this.aim.busy) this.aim.show(null);
  }
  /** The key that turns parts turns it by 15 degrees, with Shift the other way. */
  key(e: KeyboardEvent): boolean {
    if (!this.made || 'parts' in this.what) return false;
    if (actionFor({ code: e.code, ctrl: e.ctrlKey || e.metaKey, shift: false, alt: e.altKey }, ['window'], this.d.ctx.keymap()) !== 'transform.rotate') return false;
    turnDeg = (turnDeg + (e.shiftKey ? 360 - TURN_STEP : TURN_STEP)) % 360;
    this.changed();
    return true;
  }
  follows(): boolean {
    return this.made !== null;
  }
  click(px: Px): boolean {
    this.last = px;
    if (this.aim.busy || !this.made) return true;
    const put = this.placing(px);
    if (put === 'learning') void this.learn().then(() => void (!this.over && this.put(px)));
    else this.send(put);
    return true;
  }
  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('design')) {
      if ('parts' in this.what && !this.what.parts.every((id) => rowOf(this.d.host().design, id))) return this.d.state.openTool(null);
      this.aim.again();
    }
    if (what.has('design') || what.has('snap') || what.has('view')) this.again();
  }
  dispose(): void {
    this.over = true;
    // Once whoever closed it is done: where another tool opens in its place, that one has the pick it was opened with.
    queueMicrotask(() => this.pickDown());
    this.offShown();
    this.form?.dispose();
    this.snapper.dispose();
    this.snug.dispose();
    this.aim.dispose();
  }

  // ------------------------------------------------------------------ what hangs

  private async showLibrary(from: LibrarySource, key?: string): Promise<void> {
    const t = TEXT.interior.things;
    const title = t.buttons[from];
    this.panel.replaceChildren(el('div', 'tool-title', title), el('p', 'note', t.reading));
    const lib = (from === 'furniture' ? libraryNow(from) : null) ?? (await readLibrary(from));
    if (this.over) return;
    if (!lib || 'blocked' in lib || !lib.pieces.length) {
      const why = !lib ? t.unread : 'blocked' in lib ? lib.blocked.why : t.noPieces;
      this.panel.replaceChildren(el('div', 'tool-title', title), el('p', 'note', why), ...this.mending(lib && 'blocked' in lib ? lib.blocked.mend : null));
      return;
    }
    const now = [key, lastKey.get(from)].find((k) => lib.pieces.some((p) => p.key === k)) ?? lib.pieces[0]!.key;
    const pick = new Choice<string>((k) => this.hang(from, k));
    pick.show(lib.pieces.map((p) => ({ value: p.key, label: p.whole === 'room' ? TEXT.props.savedRoom(p.name) : p.name })), now);
    this.panel.replaceChildren(el('div', 'tool-title', title), field(t.which, pick.element), ...(lib.note ? [el('p', 'note', lib.note)] : []), this.turnAlone(), ...(from === 'prop' ? [this.others()] : []));
    this.hang(from, now);
  }
  private hang(from: LibrarySource, key: string): void {
    const lib = libraryNow(from);
    const piece = lib && !('blocked' in lib) ? lib.pieces.find((p) => p.key === key) : undefined;
    if (!lib || 'blocked' in lib || !piece) return;
    lastKey.set(from, key);
    const linked = !isFurniture(lib.lib);
    const front = piece.whole === 'door' ? frontOf(lib.lib, piece) : null;
    const whole: Made['whole'] = piece.whole === null ? undefined : { matrix: (l) => wholeAt(this.d, l, piece, front, turnDeg), edit: (m) => wholeEdit(this.d, lib.lib, piece, m) };
    this.made = { word: piece.name, key: `${from} ${key}`, edits: (matrix, roomGroup) => [api.placeProps(lib.lib, [{ prop: key, matrix, roomGroup }], linked)], ...(whole ? { whole } : {}) };
    this.changed();
    this.d.ctx.status(this.prompt());
  }
  /** What leads on where there is no library, or nothing in it. */
  private mending(mend: 'folder' | 'make' | 'open' | null): HTMLElement[] {
    const { ctx } = this.d;
    const t = TEXT.interior.things;
    if (mend === null) return [];
    if (mend === 'folder') return [button(TEXT.actions['file.openFolder'], () => void ctx.actions.run('file.openFolder', ctx.view.mode))];
    return [button(mend === 'make' ? t.makeLibrary : t.openLibrary, () => void (mend === 'make' ? makeLibrary(window.drydock, ctx.status) : openPropLibrary(window.drydock, ctx.status)))];
  }
  /** What Add > Prop's own panel has besides: a copy that follows no library, a mirrored room, and the rooms beside a door. */
  private others(): HTMLElement {
    const { ctx } = this.d;
    return button(TEXT.interior.things.moreChoices, () => void ctx.actions.run('add.prop', ctx.view.mode));
  }

  private showShape(kind: AddKind): void {
    const f = (this.form = new ToolForm(this.d, TEXT.add[kind]));
    const o = (): AddOptions => ({ ...(lastShape.get(kind) ?? addDefaults(kind)), type: partTypeNow(this.d.host()), look: settingsSoFar()?.newShapeLook ?? 'plain' });
    const set = (more: Partial<AddOptions>): void => {
      lastShape.set(kind, { ...o(), ...more });
      this.shape(kind, o());
    };
    const t = TEXT.interior.place;
    for (const row of ADD_ROWS[kind]) {
      if (row === 'sizeFt') ([t.width, t.length, t.height] as const).forEach((name, i) => f.length(name, () => o().sizeFt[i]!, (ft) => set({ sizeFt: o().sizeFt.map((x, k) => (k === i ? ft : x)) as unknown as api.Vec3 }), { least: 0.01 }));
      else if (row === 'radiusFt' || row === 'heightFt' || row === 'ringRadiusFt' || row === 'tubeRadiusFt') f.length({ radiusFt: TEXT.add.radius, heightFt: TEXT.add.height, ringRadiusFt: TEXT.add.ringRadius, tubeRadiusFt: TEXT.add.tubeRadius }[row], () => o()[row], (ft) => set({ [row]: ft }), { least: 0.01 });
    }
    this.turning(f);
    f.show();
    this.panel.append(f.element);
    this.shape(kind, o());
  }
  private shape(kind: AddKind, o: AddOptions): void {
    this.made = {
      word: TEXT.add[kind], key: `shape ${kind} ${JSON.stringify(o)}`,
      edits: (start, group) => {
        const e = addEdit(kind, o, [0, 0, 0]) as api.Edit & { readonly args: readonly [api.BodyShape, api.NewBodyOptions] };
        // It starts to one side of the ship's middle, so its two halves are its own.
        const { alike: _, ...opts } = e.args[1];
        return [api.addBody({ ...e.args[0], frame: api.multiply(start, e.args[0].frame) }, { ...opts, ...(group === null ? {} : { group }) })];
      },
    };
    this.changed();
  }

  /** The turn, to be typed; R does it by steps. Its rows are laid out as rows of a tool's form, so they stand in one. */
  private turning(f: ToolForm): void {
    f.degrees(TEXT.interior.place.turn, () => turnDeg, (deg) => {
      turnDeg = deg;
      this.changed();
    }, { most: 360 });
    f.words(() => withKeys(TEXT.interior.things.turnKey, this.d.ctx.keymap()));
    this.turned = () => f.show();
  }
  /** The same with nothing else to choose, under a list that has its own title. */
  private turnAlone(): HTMLElement {
    this.form?.dispose();
    const f = (this.form = new ToolForm(this.d, ''));
    f.element.children[0]!.remove();
    this.turning(f);
    f.show();
    return f.element;
  }
  private turned: () => void = () => undefined;
  private changed(): void {
    this.box = null;
    this.turned();
    this.again();
  }

  // ------------------------------------------------------------------ where it goes

  /** Where it is made: outside the ship, turned as it is to stand. */
  private start(): api.Mat4 {
    const b = this.d.ctx.view.scene.frameBox();
    const at: api.Vec3 = b ? [b.max[0] + OUTSIDE_FT, 0, b.min[2] - OUTSIDE_FT] : [OUTSIDE_FT, 0, -OUTSIDE_FT];
    return api.multiply(api.translation(at), api.rotation([0, 0, 1], turnDeg));
  }
  /** The group that lights a thing there, and lets people use it. */
  private groupAt(l: Landing): string | null {
    const { design, companion } = this.d.host();
    for (const off of [0.5, 2, 3.5]) {
      const g = api.roomGroupAt(design, plus(l.at, l.normal, off));
      if (g !== null) return g;
    }
    const r = l.room !== null && !isFound(l.room) ? companion.rooms?.rooms[roomRefOf(l.room)] : undefined;
    return r?.light[0]?.group ?? null;
  }
  private keyNow(): string {
    return `${this.made?.key ?? ''} ${turnDeg}`;
  }
  private ids(): readonly number[] | null {
    if ('parts' in this.what) return this.what.parts;
    return this.known?.key === this.made?.key && this.known?.mark === this.d.host().mark ? this.known!.ids : null;
  }

  /** The edits for a click at `px`; null over nothing; 'learning' until its parts' numbers are known. */
  private placing(px: Px): { readonly on: Landing; readonly edits: readonly api.Edit[]; readonly at: api.ContentsSurface; readonly words: string } | null | 'learning' {
    const leave = 'parts' in this.what ? this.what.parts : [];
    const l = this.aim.landing(px, leave);
    if (!l || !this.made) return null;
    if (this.made.whole) return this.placingWhole(l, this.made.whole);
    const ids = this.ids();
    if (!ids) return 'learning';
    const box = this.box?.key === this.boxKey(l) ? this.box.box : null;
    const s = this.snug.settle(l, box, leave, this.snapper.on());
    return { on: l, at: s.surface, words: caughtWords(s.caught), edits: [...this.making(this.groupAt(l)), api.placeOn(ids, s.surface)] };
  }
  private placingWhole(l: Landing, whole: NonNullable<Made['whole']>): { readonly on: Landing; readonly edits: readonly api.Edit[]; readonly at: api.ContentsSurface; readonly words: string } {
    const matrix = whole.matrix(l);
    const key = `${this.keyNow()} ${this.d.host().mark} ${matrix.join()}`;
    if (this.placed?.key !== key) this.placed = { key, edit: whole.edit(matrix) };
    return { on: l, at: l.surface, words: '', edits: [this.placed.edit] };
  }
  /** The edits that make it, kept while they are the same: those of a prop hold its whole library. */
  private making(group: string | null): readonly api.Edit[] {
    const key = `${this.keyNow()} ${this.d.host().mark} ${group ?? ''}`;
    if (this.makes?.key !== key) this.makes = { key, edits: this.made!.edits(this.start(), group) };
    return this.makes.edits;
  }
  private boxKey(l: Landing): string {
    return [this.keyNow(), l.room, l.on, ...l.normal.map((x) => x.toFixed(4)), ...l.up.map((x) => x.toFixed(4))].join(' ');
  }

  private again(): void {
    if (this.over || this.aim.busy) return;
    const put = this.last && this.made ? this.placing(this.last) : null;
    if (put === 'learning') return void this.learn().then(() => void (this.ids() && this.again()));
    if (!put) {
      this.snug.clear();
      this.asked = null;
      return this.aim.show(null);
    }
    this.asked = { ...put.on, at: put.at.at ?? put.on.at };
    // A library is far too long to compare: what hangs and where say it all.
    this.aim.show({ room: null, edits: put.edits }, `${this.keyNow()} ${this.d.host().mark} ${JSON.stringify(put.at)}`);
    if (put.words) this.d.ctx.status(sentences(put.words, this.prompt()));
  }

  /** Asks a trial which numbers its parts get. */
  private async learn(): Promise<void> {
    const { made } = this;
    if (this.learning || !made) return;
    this.learning = true;
    const host = this.d.host();
    const { mark } = host;
    try {
      const a = await host.preview(api.handEdits(made.edits(this.start(), null), host.companion), {});
      if (a.ok) this.known = { key: made.key, mark, ids: a.added };
      else if ('refused' in a) {
        this.made = this.made === made ? null : this.made;
        this.d.ctx.status(bareMessage(a.refused), 'warning');
      }
    } catch (e) {
      reportRefusal(e, this.d.ctx.status);
    } finally {
      this.learning = false;
    }
  }

  /** A preview is drawn: the box of the thing on that surface, which what it catches on goes by. */
  private shown(parts: readonly { readonly id: number; readonly positions: Float32Array }[] | null): void {
    const [l, ids] = [this.asked, this.ids()];
    if (!parts || !l || !ids || this.box?.key === this.boxKey(l)) return;
    const points = parts.filter((p) => ids.includes(p.id)).flatMap((p) => [...p.positions]);
    if (points.length) this.box = { key: this.boxKey(l), box: this.centred(l, points) };
  }
  /** Its box from the place it stands at. The preview may be of a place the pointer has left since, so it is taken from its own middle. */
  private centred(l: Landing, points: readonly number[]): api.Box | null {
    const b = boxFrom(this.d, l, points);
    if (!b) return null;
    const half = [0, 1].map((k) => (b.max[k]! - b.min[k]!) / 2) as [number, number];
    return { min: [-half[0], -half[1], 0], max: [half[0], half[1], b.max[2] - b.min[2]] };
  }

  /** What was put down last is picked when the tool is closed, as it is what G, R and Delete are meant for then: a thing, or a saved room. */
  private pickDown(): void {
    const { down, d } = this;
    this.down = null;
    if (!down || d.host() !== down.host || d.state.tool !== null || d.ctx.selection.ids.length || d.ctx.jobs.interior.now !== 'furnish') return;
    if (down.rooms.length) return d.state.pickRooms(down.rooms);
    const parts = down.parts.filter((id) => rowOf(down.host.design, id));
    if (parts.length) d.ctx.selection.set(parts);
  }
  /** What the last click put down. */
  private down: { readonly host: DocumentHost; readonly parts: readonly number[]; readonly rooms: readonly string[] } | null = null;

  private put(px: Px): void {
    const put = this.placing(px);
    if (put !== 'learning') this.send(put);
  }
  private send(put: Exclude<ReturnType<HangTool['placing']>, 'learning'>): void {
    const t = TEXT.interior.things;
    if (!put || !this.made) return this.d.ctx.status(t.nowhere, 'warning');
    const once = 'parts' in this.what;
    const label = once ? t.label.drag : t.label.place(this.made.word);
    const host = this.d.host();
    const before = { parts: new Set(host.design.parts.map((p) => p.id)), rooms: host.companion.rooms?.rooms ?? {} };
    void this.aim.sending(() => commitRooms(this.d, label, [], put.edits)).then((made) => {
      if (made) {
        this.down = {
          host, parts: 'parts' in this.what ? this.what.parts : host.design.parts.map((p) => p.id).filter((id) => !before.parts.has(id)),
          rooms: Object.keys(host.companion.rooms?.rooms ?? {}).filter((k) => !Object.hasOwn(before.rooms, k)),
        };
      }
      if (this.over) return this.pickDown();
      if (made && once) return this.d.state.openTool(null);
      this.again();
    });
  }
}

/** Import, and what comes of it hangs at the pointer: the panel is the one File > Import has. */
export function hangImport(d: InteriorDeps): void {
  const { ctx } = d;
  const host = d.host();
  /** The ship's parts as the import's own panel opened; null before that. */
  let before: ReadonlySet<number> | null = null;
  const offStep = host.onChange(() => {
    if (!before || !(Object.values(TEXT.importer.step) as readonly (string | null)[]).includes(host.undoLabel)) return;
    const parts = host.design.parts.map((p) => p.id).filter((id) => !before!.has(id));
    done();
    // After the panel has let go of the slot.
    if (parts.length) setTimeout(() => {
      if (d.host() === host && ctx.jobs.interior.now === 'furnish' && d.state.tool === null) d.state.openTool('thing', { thing: { parts } });
    });
  });
  // Called off at the file, or left for another tool, nothing is waited for.
  const offSlot = ctx.slot.onChange(() => {
    const now = ctx.slot.now?.id ?? null;
    if (now === 'import') before = new Set(host.design.parts.map((p) => p.id));
    else if (now !== null) done();
  });
  const done = (): void => {
    offStep();
    offSlot();
  };
  void ctx.actions.run('file.import', ctx.view.mode);
}
