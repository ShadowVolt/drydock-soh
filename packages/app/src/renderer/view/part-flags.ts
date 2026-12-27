// SPDX-License-Identifier: MIT
// Hide, show and lock in object mode, on the game's own part flags (core's setPartFlags: BIT_Hide and BIT_Lock in each
// part's header, so a design opens as the game's designer left it), and what they reach in the view. Drydock follows
// the flags' stated meaning: a hidden part isn't drawn, picked or snapped to; a locked part is drawn and stays a snap
// target, as in Blender, but a click or a box can't pick it. (The game's designer itself lets a locked part be selected
// and only refuses to change it: OpenShoresMain@ae5f268 src/lib/data/designs/audesign.cpp:1448 and
// OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:922.)
// Selection-based actions skip hidden parts; whole-design edits (transform_design, scale_ship) and the checks still
// take every part. Local view (local-view.ts) leaves the parts outside it out of the drawing the same way, as view
// state only.
//
// The parts of the game's side (game-parts.ts) are out of sight while View › Show Game Parts is off: not drawn, landed on,
// or taken by a click. Three sets say what may be done with what:
// - `unpickable`: what pointing passes over: hidden, locked, outside local view, and the game's side while off;
// - `snapSkip`: what isn't drawn: hidden, outside local view, and the game's side while off, but for what is peeked at;
// - `setAside` and `putAway`: the same two with the user's own choices alone. What acts on a whole thing (the ship by Select
//   All, a prop, a door with its helpers, copies, the clipboard, an export) goes by these, so that the part of it nobody sees comes
//   along and is never left behind. A selection can so hold parts out of sight, though never those alone, and the status bar
//   says how many. What takes many parts and not all (a box, Invert, Select Linked, a range in the list) takes what is in
//   sight, and with it the parts out of sight that nothing left behind touches (along.ts). What still stays behind when
//   something is moved, copied or deleted is said after the step (watchLeft).
//
// Prior art: Blender's Object › Show/Hide (H, Shift+H, Alt+H, which selects what it reveals) and its Disable Selection
// toggle, which keeps an object drawn and snappable but out of clicks and boxes.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../document';
import type { StatusFn } from '../status-message';
import { commitEditsOrReport } from '../workspaces';
import type { Orbit } from './camera-math';
import { LocalView } from './local-view';
import type { Selection } from './picking';
import type { ShipScene } from './ship-scene';
import { ThemedNotes } from './view-notes';
import { ownBox, partRows, rowOf } from './part-rows';
import { goAlong, leftInside, sameBox, touching } from './along';
import type { Things } from './things';
import { GameSide, gameKinds, HIDDEN_KINDS, onKindsLearned } from './game-parts';
import type { GamePartsControl } from '../workspaces';

/** The landing gear with pieces taken out: the view draws none of it, as the pieces are there as parts of their own. */
export function gearWithPiecesOut(c: api.Companion): number[] {
  return Object.entries(c?.folding ?? {})
    .filter(([, f]) => (f.out ?? []).some((o) => 'piece' in o))
    .map(([id]) => Number(id));
}

/** The parts of `d` hidden with the game's flag. */
export function hiddenParts(d: api.Design): Set<number> {
  return new Set(partRows(d).filter((p) => p.hidden).map((p) => p.id));
}

/** The parts of `d` locked with the game's flag. */
export function lockedParts(d: api.Design): Set<number> {
  return new Set(partRows(d).filter((p) => p.locked).map((p) => p.id));
}

/** The parts of `d` outside local view `local` (none while it is off). */
function outside(d: api.Design, local: ReadonlySet<number> | null): number[] {
  return local === null ? [] : partRows(d).filter((p) => !local.has(p.id)).map((p) => p.id);
}

/** The parts nothing takes, not Select All either: hidden, locked, and outside local view. */
export function unpickable(d: api.Design, local: ReadonlySet<number> | null): Set<number> {
  return new Set([...hiddenParts(d), ...lockedParts(d), ...outside(d, local)]);
}

/**
 * The parts the view doesn't draw, and the measure tool's Ctrl doesn't snap to: hidden, and outside local view. Built
 * from those two directly, so a part both hidden and locked is in it; a part only locked stays drawn and snappable.
 */
export function snapSkip(d: api.Design, local: ReadonlySet<number> | null): Set<number> {
  return new Set([...hiddenParts(d), ...outside(d, local)]);
}

const NONE: ReadonlySet<number> = new Set();
/** How often a switch turned in the middle of a drag looks whether the drag is over, in ms. */
const WHEN_FREE_MS = 150;

/**
 * H's or Shift+H's edit: `how` 'selected' hides `selection`; 'unselected' hides the parts of `all` (the shown parts)
 * not in it. Null when that leaves nothing to hide.
 */
export function hideEdits(selection: readonly number[], all: readonly number[], how: 'selected' | 'unselected'): api.Edit | null {
  const chosen = new Set(selection);
  const ids = how === 'selected' ? [...chosen] : all.filter((id) => !chosen.has(id));
  return ids.length ? api.setPartFlags(ids, { hidden: true }) : null;
}

/** Alt+H's edit: every hidden part of `d` shown again but those in `leave`, and their ids (to select). Null when none is hidden. */
export function showAllEdit(d: api.Design, leave: ReadonlySet<number> = NONE): { edit: api.Edit; shown: number[] } | null {
  const shown = [...hiddenParts(d)].filter((id) => !leave.has(id));
  return shown.length ? { edit: api.setPartFlags(shown, { hidden: false }), shown } : null;
}

/**
 * One part's eye or lock (the Outliner's, Task 10): the same edit and undo label as H and Lock Selected, through the
 * same path. Null when the part is already as asked.
 */
export function flagEdit(d: api.Design, id: number, flag: 'hidden' | 'locked', on: boolean): { label: string; edit: api.Edit } | null {
  const p = rowOf(d, id);
  if (!p || (flag === 'hidden' ? p.hidden : p.locked) === on) return null;
  return { label: stepLabel(flag, on), edit: api.setPartFlags([id], { [flag]: on }) };
}

/** The undo step's name for a flag set or cleared. */
function stepLabel(flag: 'hidden' | 'locked', on: boolean): string {
  if (flag === 'hidden') return on ? TEXT.menu.hideStep : TEXT.menu.showStep;
  return on ? TEXT.menu.lockStep : TEXT.menu.unlockStep;
}

/** What ShownParts needs of the view. */
export interface ShownView {
  readonly scene: Pick<ShipScene, 'load' | 'setShown'> & Partial<Pick<ShipScene, 'boxesOf' | 'inSight' | 'themedFaces' | 'overlays' | 'clipPlanes' | 'setGameDrawer' | 'drawGame'>>;
  readonly viewport: { orbit: Orbit; frameSelected(ids: readonly number[]): void; invalidate(): void };
  readonly selection: Selection;
  /** What belongs to what (things.ts); left out, nothing. */
  readonly things?: Things;
  /** Whether the camera sits on a named view (numpad). */
  readonly onNamedView: boolean;
  /** The user moved the camera: the worker is told; `named` sets onNamedView. */
  cameraMoved(named?: boolean): void;
  /** Edit mode: the part it is open on, and Tab. */
  readonly edit?: { readonly part: number | null; toggle(): void };
  /** Whether a move, turn or resize runs. */
  busy?(): boolean;
}

/**
 * The view's side of hiding and locking: after every design change the drawing leaves out the hidden parts and those
 * outside local view, and the selection drops what can't be picked; the hide, show and lock actions and local view
 * run here, each hand action one undo step (local view none).
 */
export class ShownParts {
  readonly local = new LocalView();
  private readonly listeners = new Set<() => void>();
  /** The themed-faces note: once an open document (its host), when it opens with themed faces or a step brings the first ones. */
  private readonly themed = new ThemedNotes();

  /** The app's switch for the game's side (followGame); null: it is off. */
  private game: GamePartsControl | null = null;
  /** The switch as the view has it: a turn in the middle of a drag waits for its end. */
  private gameOn = false;
  private side: GameSide | null = null;
  /** The parts out of sight that are drawn for now (peek). */
  private peeked: ReadonlySet<number> = NONE;
  /** The selection changing in the same turn as a peek is part of it, and doesn't end it. */
  private peeking = false;
  /** Picked parts that a step made the game's (a hull whose last face went see-through): they stay in sight until they are let go of. */
  private lingering: ReadonlySet<number> = NONE;
  /** The selection as it was at its last change. */
  private had: readonly number[] = [];
  /** What each picked part was when the pick or the design last changed, to tell a number that another part has taken. */
  private types: ReadonlyMap<number, number | undefined> = new Map();
  /** A step is being taken in: what leaves the selection now went with the step, and is no choice of the user's. */
  private settling = false;
  /** The game's side of the design as it was last drawn. */
  private lastKinds: ReadonlyMap<number, unknown> = new Map();

  constructor(private readonly o: { host(): DocumentHost; pane: ShownView; status: StatusFn }) {}

  private get design(): api.Design {
    return this.o.host().design;
  }

  /** The parts a click or a box can't take now: unpickable's, and the game's side while it is out of sight. */
  unpickable(): Set<number> {
    return join(this.setAside(), this.outOfSight());
  }

  /** The parts not drawn now, which the measure tool doesn't snap to: snapSkip's, and the game's side while it is out of sight. */
  snapSkip(): Set<number> {
    return join(this.putAway(), this.outOfSight(), this.peeked);
  }

  /** The parts the user keeps from being picked: hidden, locked, and outside local view. */
  setAside(): Set<number> {
    return unpickable(this.design, this.local.ids);
  }

  /** The parts the user took out of the view: hidden, and outside local view. */
  putAway(): Set<number> {
    return snapSkip(this.design, this.local.ids);
  }

  /**
   * The parts not drawn and not pointed at: the game's side while the switch is off, those peeked at among them, and
   * landing gear whose pieces are out (put it back to see it). That gear stays the user's part: what goes along, what
   * is left behind and what is let go of go by gameOut.
   */
  outOfSight(): ReadonlySet<number> {
    const gear = gearWithPiecesOut(this.o.host().companion);
    if (this.gameOn) return gear.length ? new Set(gear) : NONE;
    const out = new Set(this.kinds().keys());
    for (const id of this.lingering) out.delete(id);
    for (const id of gear) out.add(id);
    return out;
  }

  /** The parts of the game's side that are out of sight: outOfSight without the landing gear whose pieces are out. */
  gameOut(): ReadonlySet<number> {
    const gear = gearWithPiecesOut(this.o.host().companion);
    if (!gear.length) return this.outOfSight();
    const out = new Set(this.outOfSight());
    for (const id of gear) out.delete(id);
    return out;
  }

  // ------------------------------------------------------------ taking much at once

  /** Every part of the ship but those set aside, in file order: what Select All takes, drawn or not. */
  whole(): number[] {
    const off = this.setAside();
    return [...new Set(partRows(this.design).map((p) => p.id))].filter((id) => !off.has(id));
  }

  /** The parts out of sight that go along when the parts `ids` are taken at once (along.ts). */
  along(ids: readonly number[]): number[] {
    const x = this.sides(ids);
    return x ? goAlong(x.out, x.picked, x.others, x.boxes, x.group) : [];
  }

  /** `ids` with what goes along put first, so that the last of `ids` is still the active one. */
  withAlong(ids: readonly number[]): number[] {
    const has = new Set(ids);
    return [...this.along(ids).filter((id) => !has.has(id)), ...ids];
  }

  /** The see-through hull parts out of sight that aren't set aside: Select Linked says how many share a material. */
  clearHull(): Set<number> {
    const [out, off] = [this.outOfSight(), this.setAside()];
    return new Set([...this.kinds()].filter(([id, k]) => k === 'clearHull' && out.has(id) && !off.has(id)).map(([id]) => id));
  }

  /** How many of the picked parts can't be seen: the game's side while it is off, and those nothing draws. */
  unseenPicked(): number {
    const { scene, selection } = this.o.pane;
    const out = this.outOfSight();
    return selection.ids.filter((id) => out.has(id) || scene.inSight?.(id) === false).length;
  }

  /**
   * Asked before parts `ids` are moved, changed or deleted (`how` 'changed') or copied: the answer, called once that is
   * done, gives the line about the parts out of sight inside them that stayed as they were, or null for none.
   */
  watchLeft(ids: readonly number[], how: 'changed' | 'copied' = 'changed'): () => string | null {
    // Read before the step: parts of a group taken whole that are hidden or locked stay, and that is said.
    const group = this.o.pane.things?.leftOfGroups(ids, how) ?? null;
    const x = this.sides(ids);
    const host = this.o.host();
    const before = host.design;
    const with_ = (line: string | null): string | null => [group, line].filter(Boolean).join(' ') || null;
    if (!x) return () => (how === 'copied' || host.design !== before ? group : null);
    const on = this.gameOn;
    const has = new Set(ids);
    const left = leftInside(x.out.filter((id) => !has.has(id)), x.picked, x.others, x.boxes, x.group);
    const said = (n: number): string | null => (n ? TEXT.interior.gameParts.left(n, how, on) : null);
    if (how === 'copied') return () => with_(said(left.length));
    if (!left.length) return () => (host.design !== before ? group : null);
    // Read now, while the design is the one the module holds.
    const were = new Map(left.map((id) => [id, ownBox(before, id)]));
    return () => {
      const now = host.design;
      if (now === before) return null;
      // Core takes some along by itself: a door's space and path.
      return with_(said(left.filter((id) => {
        const [a, b] = [were.get(id), ownBox(now, id)];
        return a && b && sameBox(a, b);
      }).length));
    };
  }

  /** The parts out of sight that can be taken, those of `ids` that aren't the game's, the user's other parts, hidden ones too, and the box of each; null with nothing out of sight, or no drawing to measure. */
  private sides(ids: readonly number[]): { out: number[]; picked: number[]; others: number[]; boxes: ReadonlyMap<number, NonNullable<ReturnType<typeof ownBox>>>; group: (id: number) => string } | null {
    const { scene } = this.o.pane;
    if (!ids.length || !scene.boxesOf) return null;
    const [game, off, has] = [this.gameOut(), this.setAside(), new Set(ids)];
    // Gear with its pieces out is drawn by nothing and is no game part: it counts only when it is picked itself.
    const gear = new Set(gearWithPiecesOut(this.o.host().companion));
    const all = [...new Set(partRows(this.design).map((p) => p.id))].filter((id) => !gear.has(id) || has.has(id));
    // A part nothing draws, picked in the list, is one the user took.
    const away = new Set(all.filter((id) => game.has(id) || (!off.has(id) && !has.has(id) && scene.inSight?.(id) === false)));
    if (!away.size) return null;
    const seen = all.filter((id) => !away.has(id));
    return { out: all.filter((id) => away.has(id) && !off.has(id)), picked: seen.filter((id) => has.has(id)), others: seen.filter((id) => !has.has(id)), boxes: scene.boxesOf(all), group: (id) => rowOf(this.design, id)?.group ?? '' };
  }

  private kinds(): ReturnType<typeof gameKinds> {
    return gameKinds(this.design, this.o.host().companion);
  }

  // ------------------------------------------------------------ the game's side

  /** Follows the app's switch, from now on. Answers what stops it. */
  followGame(c: GamePartsControl): () => void {
    this.game = c;
    const offs = [c.onChange(() => this.gameTurned()), onKindsLearned(() => this.kindsChanged()), this.o.pane.selection.onChange(() => this.picked())];
    if (c.shown()) {
      this.gameOn = true;
      this.redrawGame();
      this.told();
    }
    return () => {
      for (const off of offs) off();
      this.game = null;
    };
  }

  /**
   * Draws those of `ids` that are out of sight, until something else is picked, another peek or another design: what a
   * problem is about can be looked at with the switch off. They can't be picked meanwhile. Answers which of them those are.
   */
  peek(ids: readonly number[]): readonly number[] {
    const out = this.outOfSight();
    const now = ids.filter((id) => out.has(id));
    this.setPeek(new Set(now));
    if (now.length) {
      this.peeking = true;
      queueMicrotask(() => (this.peeking = false));
    }
    return now;
  }

  private setPeek(ids: ReadonlySet<number>): void {
    if (ids.size === 0 && this.peeked.size === 0) return;
    this.peeked = ids;
    this.redrawGame();
    this.o.pane.viewport.invalidate();
  }

  /** The switch was turned, here or in another window. */
  private gameTurned(): void {
    if (this.gameOn === (this.game?.shown() ?? false)) return;
    // Parts being dragged stay as they are until they are let go.
    if (this.o.pane.busy?.()) return void setTimeout(() => this.gameTurned(), WHEN_FREE_MS);
    this.gameOn = !this.gameOn;
    this.peeked = this.lingering = NONE;
    let said = this.gameOn ? this.shownNow() : '';
    if (!this.gameOn) {
      const out = this.gameOut();
      const { edit, selection } = this.o.pane;
      if (edit?.part != null && out.has(edit.part)) {
        edit.toggle();
        said = TEXT.interior.gameParts.leftEdit;
      }
      // With something in sight picked too they stay picked: letting go of them would leave pieces of a whole ship behind.
      const n = selection.ids.length;
      if (n && selection.ids.every((id) => out.has(id))) {
        this.settle(() => selection.set([]));
        said ||= TEXT.interior.gameParts.dropped(n);
      }
      // Local view on them alone would leave an empty view.
      if (this.local.ids !== null && [...this.local.ids].every((id) => out.has(id))) this.leaveLocal();
    }
    this.redrawGame();
    this.told();
    if (said) this.o.status(said);
  }

  /** What came into sight, by kind and number. */
  private shownNow(): string {
    const n = new Map<string, number>();
    for (const k of this.kinds().values()) n.set(k, (n.get(k) ?? 0) + 1);
    const t = TEXT.interior.gameParts;
    const list = HIDDEN_KINDS.flatMap((k) => (n.has(k) ? [t.many[k](n.get(k)!)] : []));
    return list.length ? t.shown(list.join(', ')) : t.none;
  }

  /** A hull turned out to be one nobody sees. */
  private kindsChanged(): void {
    this.linger([]);
    this.redrawGame();
    this.told();
  }

  /** Keeps in sight the picked parts that are the game's only now, and says so; `added` came with the step. */
  private linger(added: readonly number[]): void {
    const kinds = this.kinds();
    const now = this.o.pane.selection.ids.filter((id) => kinds.has(id) && !this.lastKinds.has(id) && !added.includes(id));
    this.lastKinds = kinds;
    // A step that gave one a face to see (an undo, say) made it the user's again.
    this.lingering = new Set([...this.lingering, ...now].filter((id) => kinds.has(id)));
    if (now.length && !this.gameOn) this.o.status(TEXT.interior.gameParts.lingers);
  }

  /** The drawing of the game's side as the switch, the peek and the design have it, and what is left out of the view. */
  private redrawGame(): void {
    const { scene } = this.o.pane;
    if (!this.side && (this.gameOn || this.peeked.size) && scene.overlays && scene.clipPlanes && scene.setGameDrawer && scene.drawGame) {
      this.side = new GameSide(scene as ConstructorParameters<typeof GameSide>[0], () => this.o.host().companion);
    }
    this.side?.show(this.gameOn, this.peeked);
    this.side?.showSwitches(this.design, this.snapSkip());
    scene.setShown(this.snapSkip());
  }

  /** The selection changed: a peek is over, and parts out of sight aren't kept without one that shows. */
  private picked(): void {
    if (this.peeked.size && !this.peeking) this.setPeek(NONE);
    if (this.lingering.size) {
      const { ids } = this.o.pane.selection;
      const still = new Set([...this.lingering].filter((id) => ids.includes(id)));
      if (still.size < this.lingering.size) {
        this.lingering = still;
        this.redrawGame();
        this.told();
      }
    }
    const was = this.had;
    this.had = this.o.pane.selection.ids;
    if (!this.settling) this.letGo(was);
    this.dropUnseen();
    this.had = this.o.pane.selection.ids;
    this.noteTypes(this.design);
  }

  private noteTypes(d: api.Design): void {
    this.types = new Map(this.o.pane.selection.ids.map((id) => [id, rowOf(d, id)?.type]));
  }

  /** Parts in sight were taken out of the pick `was`: those out of sight that go with them leave it too. */
  private letGo(was: readonly number[]): void {
    const { selection, scene } = this.o.pane;
    const { ids } = selection;
    if (!scene.boxesOf || !ids.length || ids.length >= was.length) return;
    const out = this.gameOut();
    if (!ids.some((id) => out.has(id))) return;
    const [before, now] = [new Set(was), new Set(ids)];
    const gone = was.filter((id) => !now.has(id) && !out.has(id));
    if (!gone.length || !ids.every((id) => before.has(id))) return;
    const unseen = ids.filter((id) => out.has(id));
    const near = touching(unseen, gone, scene.boxesOf([...unseen, ...gone]));
    if (!near.size) return;
    for (const id of this.along(ids)) near.delete(id);
    if (near.size) selection.retain((id) => !near.has(id));
  }

  private settle(fn: () => void): void {
    this.settling = true;
    try {
      fn();
    } finally {
      this.settling = false;
    }
  }

  private dropUnseen(): void {
    const { selection } = this.o.pane;
    if (this.gameOn || !selection.ids.length) return;
    const out = this.gameOut();
    if (!selection.ids.every((id) => out.has(id))) return;
    const n = selection.ids.length;
    selection.set([]);
    if (!this.settling) this.o.status(TEXT.interior.gameParts.cantPick(n));
  }

  /** The parts local view shows, for the worker (render_view's as_user); null while it is off. */
  get localIds(): number[] | null {
    const ids = this.local.ids;
    return ids === null ? null : [...ids];
  }

  /** Calls `fn` when local view turns on or off, or the game's side comes into sight or leaves it. */
  onLocal(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }

  /** A new, opened or reloaded design `d`: drawn afresh, local view off. */
  load(d: api.Design): void {
    const was = this.local.ids !== null;
    this.local.reset();
    this.peeked = this.lingering = NONE;
    this.lastKinds = this.kinds();
    this.o.pane.scene.load(d);
    this.redrawGame();
    if (was) this.told();
    const note = this.themed.opened(this.o.pane.scene.themedFaces?.() ?? 0, this.o.host());
    if (note) this.o.status(note);
  }

  /**
   * After change `e` to design `d` is drawn: local view takes in new parts and lets go of gone ones (ending, camera
   * back, when none is left); the drawing leaves out what isn't shown; the selection drops what can't be picked.
   */
  changed(d: api.Design, e: api.ChangeEvent): void {
    if (e.kind === 'parts') this.local.follow(e.added);
    if (this.local.drop((id) => rowOf(d, id) === null)) this.leaveLocal();
    // A part of the game's that has a picked part's number, and is another thing than that was, is a new one: deleting a
    // hull can leave its number to a barrier made in the same step. It is neither kept in sight nor picked.
    const kinds = this.kinds();
    const taken = new Set([...this.types].filter(([id, type]) => type !== undefined && kinds.has(id) && rowOf(d, id)?.type !== type).map(([id]) => id));
    this.linger([...(e.kind === 'parts' ? e.added : []), ...taken]);
    this.redrawGame();
    // Parts out of sight stay picked with the thing they belong to.
    const off = this.setAside();
    this.settle(() => this.o.pane.selection.retain((id) => rowOf(d, id) !== null && !off.has(id) && !taken.has(id)));
    this.noteTypes(d);
    const note = this.themed.stepped(this.o.pane.scene.themedFaces?.() ?? 0, this.o.host());
    if (note) this.o.status(note);
  }

  /** The shown parts: neither hidden nor outside local view. */
  private shownIds(): number[] {
    const skip = this.snapSkip();
    return [...new Set(partRows(this.design).map((p) => p.id))].filter((id) => !skip.has(id));
  }

  /**
   * The picked parts H and Lock Selected take: while the game's side is out of sight, none of it, as Alt+H and Unlock All
   * would leave it hidden or locked, and the next Select All would pass it over.
   */
  private flagged(): number[] {
    const out = this.outOfSight();
    return this.withAll().filter((id) => !out.has(id));
  }

  /**
   * The picked parts with all that belongs to them, the locked too: what is hidden or shown in local view stays with
   * its hull or station, as neither takes it up nor moves it.
   */
  private withAll(): number[] {
    const { selection, things } = this.o.pane;
    if (selection.alone || !things) return [...selection.whole];
    return [...new Set([...things.linesOf(selection.ids), ...things.setOf(selection.ids), ...selection.whole])];
  }

  /** Parts `ids` with the panel lines that nothing in sight would be left under, once these are hidden. */
  private withLines(ids: readonly number[]): number[] {
    if (this.o.pane.selection.alone) return [...ids];
    return [...new Set([...ids, ...(this.o.pane.things?.linesOf(ids, hiddenParts(this.design)) ?? [])])];
  }

  /** H (`selected`) or Shift+H (`unselected`): one undo step; the selection empties as the parts go (changed). */
  hide(how: 'selected' | 'unselected'): void {
    // Lines over several hulls stay in sight as long as one of these does.
    const chosen = how === 'selected' ? this.withLines(this.flagged()) : [...this.flagged(), ...this.linesTouching()];
    const e = hideEdits(chosen, this.shownIds(), how);
    if (!e) return this.o.status(how === 'selected' ? TEXT.menu.needsParts : TEXT.flags.nothingToHide, 'problem');
    void commitEditsOrReport(this.o.host(), TEXT.menu.hideStep, [e], this.o.status);
  }

  /**
   * Alt+H: every hidden part shown, as one undo step, and added to the selection as Blender's Reveal does (those still
   * locked or outside local view not); what was selected stays.
   */
  async showHidden(): Promise<void> {
    const out = this.outOfSight();
    const s = showAllEdit(this.design, out);
    if (!s) return this.o.status([...hiddenParts(this.design)].some((id) => out.has(id)) ? TEXT.interior.gameParts.hiddenOnly : TEXT.flags.nothingHidden);
    const host = this.o.host();
    const r = await commitEditsOrReport(host, TEXT.menu.showStep, [s.edit], this.o.status);
    if (r !== null || this.o.host() !== host) return;
    const off = this.unpickable();
    const sel = this.o.pane.selection;
    sel.setMany(s.shown.filter((id) => !off.has(id)), 'add');
  }

  /** Lock Selected: one undo step; the selection empties as the parts can no longer be picked (changed). */
  lock(): void {
    const ids = this.flagged();
    if (!ids.length) return this.o.status(TEXT.menu.needsParts, 'problem');
    void commitEditsOrReport(this.o.host(), TEXT.menu.lockStep, [api.setPartFlags(ids, { locked: true })], this.o.status);
  }

  /** Unlock All: every locked part unlocked, as one undo step. */
  unlockAll(): void {
    const out = this.outOfSight();
    const all = [...lockedParts(this.design)];
    const ids = all.filter((id) => !out.has(id));
    if (!ids.length) return this.o.status(all.length ? TEXT.interior.gameParts.lockedOnly : TEXT.flags.nothingLocked);
    void commitEditsOrReport(this.o.host(), TEXT.menu.unlockStep, [api.setPartFlags(ids, { locked: false })], this.o.status);
  }

  /** The panel lines that lie on a picked hull, on others too or not: Hide Unselected leaves them. */
  private linesTouching(): number[] {
    const { things, selection } = this.o.pane;
    return !things || selection.alone ? [] : things.linesTouching(selection.ids);
  }

  /**
   * One part's eye or lock (the Outliner's): flagEdit's edit through the same path as H and Lock Selected, one undo
   * step. Nothing happens when the part is already as asked.
   */
  setFlag(id: number, flag: 'hidden' | 'locked', on: boolean): void {
    const f = flagEdit(this.design, id, flag, on);
    if (f) this.flagAll([id], flag, on);
  }

  /** The same of several parts, a group's say. */
  flagAll(ids: readonly number[], flag: 'hidden' | 'locked', on: boolean): void {
    // A hull's panel lines and a station's set go with it, as its row stands for them all.
    const { things } = this.o.pane;
    // Lines over several hulls go out of sight with the last of these, and come back once every one is in sight again.
    const gone = flag !== 'hidden' ? undefined : on ? hiddenParts(this.design) : this.inSightAfterShowing();
    const with_ = things ? [...things.linesOf(ids, gone), ...things.setOf(ids)] : [];
    void commitEditsOrReport(this.o.host(), stepLabel(flag, on), [api.setPartFlags([...ids, ...with_], { [flag]: on })], this.o.status);
  }

  /** The parts that aren't hidden: beside those being shown, the hulls whose shared lines can be shown with them. */
  private inSightAfterShowing(): Set<number> {
    const hidden = hiddenParts(this.design);
    return new Set(partRows(this.design).map((p) => p.id).filter((id) => !hidden.has(id)));
  }

  /**
   * Numpad / (View › Local View): on, the selected parts alone, framed; again, back to the view from before. No undo
   * step and nothing saved. With nothing selected it doesn't turn on (the action's availability says why).
   */
  toggleLocal(): void {
    const v = this.o.pane;
    if (this.local.ids !== null) return this.leaveLocal();
    const ids = this.withAll();
    if (!ids.length) return;
    this.local.enter(ids, v.viewport.orbit, v.onNamedView);
    v.scene.setShown(this.snapSkip());
    v.viewport.frameSelected(ids);
    v.cameraMoved(false);
    this.told();
  }

  /** Local view off: every shown part drawn again, the camera back where it was. */
  private leaveLocal(): void {
    const named = this.local.named;
    const back = this.local.exit();
    const v = this.o.pane;
    v.scene.setShown(this.snapSkip());
    if (back) v.viewport.orbit = back;
    // Back on the camera from before, the named view it was on (numpad) comes back too.
    v.cameraMoved(back ? named : v.onNamedView);
    this.told();
  }

  private told(): void {
    this.o.pane.viewport.invalidate();
    for (const fn of [...this.listeners]) fn();
  }
}

/** `a` with `b`, but for `less`. */
function join(a: Set<number>, b: ReadonlySet<number>, less: ReadonlySet<number> = NONE): Set<number> {
  for (const id of b) if (!less.has(id)) a.add(id);
  return a;
}
