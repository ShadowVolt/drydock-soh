// SPDX-License-Identifier: MIT
// The item panel beside the 3D view: the selection's location, a move by an amount, a turn about Z, and, for one part
// whose faces all look one way, the way it faces; for a selected reference picture, its centre, a move, a turn and its
// width instead; in edit mode, the pick's median (Point, for one picked point) and a move by an amount, as Blender's
// Sidebar Item tab in edit mode; with one door selected, the door rows (model/door-rows.ts) in a Door group. Typing is how the user does exactly what the pointer does roughly; what an entry does
// lives in item-math (partEntries for parts, planeEntry for pictures, pickEntries for the pick), so this file only reads
// and writes fields. Laid out as the look brief's property rows (§5.2 to §5.4): labels on the left, fields on the right,
// one primary Apply.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { parseLength, toDisplay } from '../units';
import { commitEditsOrReport, reportRefusal, type WorkspaceContext } from '../workspaces';
import { planeOf } from '../model/reference-selection';
import { ElementPreview } from '../model/element-transform';
import { headingIn, pickScope, heldBack, locationOf, partEntries, pickEntries, planeEntry, shownBox, type Field, type PickField } from './item-math';
import { rowLabel } from './picking';
import { rowOf } from './part-rows';
import { movableIds } from './transform';
import type { DoorPreview } from './door-preview';
import { DoorRows, type DoorRowExtras } from '../model/door-rows';
import { ModuleRow } from '../systems/module-row';
import { BelongsRow } from './belongs-row';
import { RoomRow } from './room-row';
import { StationLinkRow } from './station-link-row';
import { TypeRow } from './type-row';
import { Follower } from '../interior/follow';
import { roomRefOf, type RoomListRow } from '../../shared/interior-protocol';
import { BothSidesRow } from './both-sides-row';
import { StandsOnRow } from './stands-on-row';
import { BodyParts, SizeRow } from '../model/body/body-parts';
import { PrimitiveCard } from '../model/primitive-card';
import { PieceRow } from './piece-row';
import { ModBehaviorsSection } from './mod-behaviors-section';
import { ModFeatureRegistry } from '../mods/feature-registry';

type Group = 'location' | 'moveBy' | 'turn' | 'heading' | 'width' | 'median' | 'pickMoveBy';
const AXES = ['X', 'Y', 'Z'] as const;
/** The order Apply takes the groups in: a turn about the centre first, then the moves, then the width. */
const APPLY_ORDER: readonly Group[] = ['turn', 'heading', 'location', 'moveBy', 'width', 'median', 'pickMoveBy'];
/** The groups typed as an amount, not a value: empty means none, and the same text again still applies. */
const AMOUNTS: ReadonlySet<Group> = new Set(['moveBy', 'turn', 'pickMoveBy']);
/** The rows for whole parts, hidden in edit mode, where the pick's rows show instead. */
const PART_ROWS: readonly Group[] = ['location', 'moveBy', 'turn', 'heading'];
// A plain number, as typed for a turn (no unit).
const NUMBER = /^\s*([+-]?(?:\d+(?:\.\d*)?|\.\d+))\s*$/;

interface Input {
  el: HTMLInputElement;
  group: Group;
  field: Field | { kind: 'width' } | PickField;
}

/** What the panel works on: movable parts, or one reference picture. */
type Snapshot =
  | { kind: 'parts'; ids: number[]; location: api.Vec3; heading: number | null }
  | { kind: 'plane'; plane: api.ReferencePlane; location: api.Vec3 }
  | { kind: 'points'; part: number; elements: api.MeshElements; location: api.Vec3; count: number };

export class ItemPanel {
  readonly element: HTMLElement;
  private readonly note: HTMLElement;
  private readonly rows = new Map<Group, HTMLElement>();
  private readonly inputs: Input[] = [];
  private readonly apply: HTMLButtonElement;
  private host: WorkspaceContext['session']['host'];
  private unsubHost: () => void;
  private readonly offs: (() => void)[] = [];
  private movable: number[] = [];
  private readonly unitSpans: HTMLElement[] = [];
  /** The Median row's label, which says Point when one point is picked. */
  private medianName: HTMLElement | null = null;
  private unsubPick: () => void = () => undefined;
  /** The pickScope of the last refresh. */
  private scope = '';

  /** The Door or Landing Gear group: the door rows while one door or landing gear is selected in object mode (door builder plan, Task 12). */
  private readonly doorRows: DoorRows | null;
  /** The module of one selected station, console or turret, and what fits it (systems/module-row.ts). */
  private readonly moduleRow: ModuleRow;
  /** What one selected panel, berth name or tied part belongs to (belongs-row.ts). */
  private readonly belongsRow: BelongsRow;
  /** Explicit station-set Attach/Detach controls (station-link-row.ts). */
  private readonly stationLinkRow: StationLinkRow;
  /** Categorized part-type picker (type-row.ts). */
  private readonly typeRow: TypeRow;
  private readonly roomRow: RoomRow;
  private readonly roomFollower: Follower<'rooms'>;
  private roomRowsNow: readonly RoomListRow[] = [];
  /** The hull form one selected part goes along with (stands-on-row.ts). */
  private readonly standsOnRow: StandsOnRow;
  /** Whether one selected part has its mirror image across the ship (both-sides-row.ts). */
  private readonly bothSidesRow: BothSidesRow;
  /** One part's width, length and height, typed (model/body/body-parts.ts). */
  private readonly sizeRow: SizeRow;
  /** Parametric Added primitive controls (model/primitive-card.ts). */
  private readonly primitiveCard: PrimitiveCard;
  /** The cuts that a body keeps, and what to do with one that was changed elsewhere. */
  private readonly bodyParts: BodyParts;
  /** With one turret selected: which piece G, R, S and the handles act on. */
  private readonly pieceRow: PieceRow;
  /** Structured Mod Behaviors inspector section for one selected part. */
  private readonly modBehaviors: ModBehaviorsSection;
  private modPartId: number | null = null;
  private readonly modRegistry: ModFeatureRegistry;

  /**
   * `door`: the page's door preview, what runs Play (Door › Play Door for a door), Door › Edit Motion… with whether it
   * can run, and the Stored row's step with whether it can run; the group shows while the preview shows a door or
   * landing gear.
   */
  constructor(
    private readonly ctx: WorkspaceContext,
    door?: { preview?: DoorPreview; play?(): void; editMotion?: DoorRowExtras['edit']; editGear?: DoorRowExtras['edit']; store?: DoorRowExtras['store']; onConvertToLoft?: (part: number) => void },
  ) {
    const t = TEXT.item;
    this.element = document.createElement('aside');
    this.element.id = 'item';
    const title = document.createElement('h2');
    title.textContent = t.title;
    this.note = document.createElement('p');
    this.note.className = 'note';
    this.element.append(title, this.note);

    this.element.append(this.row(t.location, 'location', [0, 1, 2].map((a) => ({ kind: 'location', axis: a as 0 | 1 | 2 }))));
    this.element.append(this.row(t.moveBy, 'moveBy', [0, 1, 2].map((a) => ({ kind: 'moveBy', axis: a as 0 | 1 | 2 }))));
    this.element.append(this.row(t.turn, 'turn', [{ kind: 'turn' }]));
    this.element.append(this.row(t.faces, 'heading', [{ kind: 'heading' }]));
    this.element.append(this.row(t.width, 'width', [{ kind: 'width' }]));
    this.element.append(this.row(t.median, 'median', [0, 1, 2].map((a) => ({ kind: 'median', axis: a as 0 | 1 | 2 }))));
    this.element.append(this.row(t.moveBy, 'pickMoveBy', [0, 1, 2].map((a) => ({ kind: 'moveBy', axis: a as 0 | 1 | 2 }))));
    this.sizeRow = new SizeRow(ctx);
    this.element.append(this.sizeRow.element);
    const foot = document.createElement('div');
    foot.className = 'prop';
    foot.append(document.createElement('span'));
    this.apply = document.createElement('button');
    this.apply.type = 'button';
    this.apply.className = 'primary';
    this.apply.textContent = t.apply;
    this.apply.title = t.applyTip;
    this.apply.dataset.apply = 'all';
    this.apply.addEventListener('click', () => void this.commit(null));
    foot.append(this.apply);
    this.element.append(foot);
    this.doorRows = door?.preview && door.play ? new DoorRows(door.preview, () => door.play!(), { edit: door.editMotion, editGear: door.editGear, store: door.store }) : null;
    if (this.doorRows) this.element.append(this.doorRows.element);
    this.pieceRow = new PieceRow(ctx.selection, () => this.host.design);
    this.moduleRow = new ModuleRow({ host: () => this.ctx.session.host, status: ctx.status });
    this.belongsRow = new BelongsRow(ctx);
    this.stationLinkRow = new StationLinkRow({
      host: () => this.ctx.session.host,
      status: ctx.status,
    });
    this.typeRow = new TypeRow({
      host: () => this.ctx.session.host,
      showGameParts: () => this.ctx.gameParts?.shown() ?? false,
      status: ctx.status,
    });
    this.roomRow = new RoomRow({
      host: () => this.ctx.session.host,
      rooms: () => this.roomRowsNow,
      onAssign: (ids, roomId) => {
        const label = roomId === null ? TEXT.interior.roomPart.removeFromRoom : TEXT.interior.roomPart.moveToRoom(this.roomRowsNow.find((r) => r.id === roomId)?.name ?? null);
        void commitEditsOrReport(this.ctx.session.host, label, [api.setPartRoom(ids, roomId === null ? null : roomRefOf(roomId))], this.ctx.status);
      },
    });
    this.roomFollower = new Follower<'rooms'>({
      host: () => this.ctx.session.host,
      ask: () => ({ kind: 'rooms' }),
      got: (view) => {
        this.roomRowsNow = view.rooms;
        this.roomRow.show(this.ctx.view.edit.part !== null ? [] : this.ctx.selection.ids);
      },
    });
    this.standsOnRow = new StandsOnRow(ctx);
    this.bothSidesRow = new BothSidesRow(ctx);
    this.primitiveCard = new PrimitiveCard(ctx, door?.onConvertToLoft);
    this.bodyParts = new BodyParts(ctx, door?.onConvertToLoft);
    this.modRegistry = ctx.modRegistry ?? new ModFeatureRegistry();
    this.modBehaviors = new ModBehaviorsSection({
      registry: this.modRegistry,
      status: ctx.status,
      onApplyGroup: (nextGroup) => {
        if (this.modPartId === null) return;
        void commitEditsOrReport(this.ctx.session.host, 'Mod Behaviors', [api.setPartGroup(this.modPartId, nextGroup || null)], this.ctx.status);
      },
    });
    if (!ctx.modRegistry) {
      void this.modRegistry.refresh().catch(() => undefined);
    }
    this.element.append(this.pieceRow.element, this.typeRow.element, this.moduleRow.element, this.roomRow.element, this.stationLinkRow.element, this.belongsRow.element, this.bothSidesRow.element, this.standsOnRow.element, this.primitiveCard.element, this.bodyParts.element, this.modBehaviors.element);

    this.host = ctx.session.host;
    this.unsubHost = this.bindHost();
    this.offs.push(
      ctx.session.onState(() => {
        if (ctx.session.host !== this.host) {
          this.unsubHost();
          this.host = ctx.session.host;
          this.unsubHost = this.bindHost();
          this.roomFollower.changed();
        }
        this.refresh(false);
      }),
      ctx.selection.onChange(() => this.refresh(true)),
      ctx.references.onChange(() => this.refresh(true)),
      ctx.view.onUnits(() => this.refresh(true)),
      ctx.view.steps.onCaughtUp(() => this.refresh(false)),
      ctx.view.edit.onChange(() => {
        this.bindPick();
        this.refreshPick();
      }),
    );
    this.bindPick();
    this.roomFollower.changed();
    this.refresh(true);
  }

  dispose(): void {
    this.doorRows?.dispose();
    this.pieceRow.dispose();
    this.moduleRow.dispose();
    this.roomFollower.stop();
    this.belongsRow.dispose();
    this.stationLinkRow.dispose();
    this.typeRow.dispose();
    this.standsOnRow.dispose();
    this.bothSidesRow.dispose();
    this.sizeRow.dispose();
    this.primitiveCard.dispose();
    this.bodyParts.dispose();
    this.modBehaviors.dispose();
    for (const off of this.offs) off();
    this.unsubHost();
    this.unsubPick();
    this.element.remove();
  }

  private bindHost(): () => void {
    return this.host.onChange(() => {
      this.roomFollower.changed();
      this.refresh(false);
    });
  }

  /** Follows edit mode's pick, whichever part it is on: a new pick rewrites the rows. */
  private bindPick(): void {
    this.unsubPick();
    this.unsubPick = this.ctx.view.edit.selection?.onChange(() => this.refreshPick()) ?? (() => undefined);
  }

  /** After a pick or edit-mode change: the typed text stays while the pick is still on the same part. */
  private refreshPick(): void {
    this.refresh(this.scopeNow() !== this.scope);
  }

  private scopeNow(): string {
    const edit = this.ctx.view.edit;
    return pickScope(edit.on, edit.selection?.part);
  }

  /**
   * One property row (§5.2): the label on the left, the fields on the right, a vector's three stacked with their axis
   * letter in its colour inside each field (§5.3).
   */
  private row(label: string, group: Group, fields: Input['field'][]): HTMLElement {
    const box = document.createElement('div');
    box.className = 'item-group';
    box.dataset.group = group;
    for (const [i, field] of fields.entries()) {
      const line = document.createElement('div');
      line.className = 'prop';
      const name = document.createElement('span');
      name.className = 'name';
      // Only a vector's first line carries the label, as Blender's N panel stacks X, Y and Z under it.
      name.textContent = i === 0 ? label : '';
      if (i === 0 && group === 'median') this.medianName = name;
      const axis = 'axis' in field ? AXES[field.axis] : null;
      const wrap = document.createElement('label');
      wrap.className = 'num';
      if (axis) {
        const letter = document.createElement('span');
        letter.className = `ax ax-${axis.toLowerCase()}`;
        letter.textContent = axis;
        wrap.append(letter);
        // The number keeps its X, Y or Z; the tooltip says which way it grows on the ship.
        wrap.title = TEXT.ship.axisTip((field as { axis: 0 | 1 | 2 }).axis);
      }
      const el = document.createElement('input');
      el.type = 'text';
      el.autocomplete = 'off';
      el.spellcheck = false;
      el.dataset.field = axis ? `${group}-${axis.toLowerCase()}` : group;
      el.setAttribute('aria-label', axis ? `${label} ${axis}` : label);
      el.addEventListener('input', () => this.unmark(el));
      el.addEventListener('keydown', (e) => {
        if (e.key === 'Enter') {
          e.preventDefault();
          void this.commit(group).then((ok) => ok && el.blur());
        } else if (e.key === 'Escape') {
          e.preventDefault();
          this.refresh(true);
          el.blur();
        }
      });
      const unit = document.createElement('span');
      unit.className = 'unit';
      if (group === 'turn' || group === 'heading') unit.textContent = '°';
      else this.unitSpans.push(unit);
      wrap.append(el, unit);
      line.append(name, wrap);
      box.append(line);
      this.inputs.push({ el, group, field });
    }
    this.rows.set(group, box);
    return box;
  }

  private unmark(el: HTMLInputElement): void {
    el.classList.remove('bad');
    el.removeAttribute('title');
    el.removeAttribute('aria-invalid');
  }

  /** The selection as the panel works on it: the parts that can be moved, else the selected picture; null for neither. */
  private snapshot(): Snapshot | null {
    if (this.ctx.view.edit.on) {
      const s = this.ctx.view.edit.selection;
      const elements = s?.elements();
      const location = s?.pivot();
      if (!s || !elements || !location) return null;
      return { kind: 'points', part: s.part, elements, location, count: s.pointIndices().length };
    }
    const plane = this.ctx.selection.ids.length === 0 ? planeOf(this.host.companion, this.ctx.references.id) : null;
    if (plane) return { kind: 'plane', plane, location: [...plane.origin] as unknown as api.Vec3 };
    const ids = this.movable;
    if (ids.length === 0) return null;
    // A part drawing nothing (landing gear stored Retracted, empty) is placed by its stored states' faces (shownBox).
    const box = this.ctx.view.scene.pickBox(ids) ?? shownBox(this.host.design, ids);
    if (!box) return null;
    return { kind: 'parts', ids, location: locationOf(box), heading: headingIn(this.host.design, this.ctx.selection.ids) };
  }

  /** Shows the selection. With `force` every field is rewritten; without it a field holding typed text that is not yet applied is left alone. */
  private refresh(force: boolean): void {
    this.scope = this.scopeNow();
    const d = this.host.design;
    const sel = this.ctx.selection.ids;
    const { ok, refused } = movableIds(d, this.ctx.selection.moving);
    this.movable = ok;
    const snap = this.snapshot();
    const units = this.ctx.units();
    const plane = snap?.kind === 'plane' ? snap.plane : null;
    const editing = this.ctx.view.edit.on;
    // Greyed out, with the reason as each field's tooltip: a locked picture.
    const why = snap ? heldBack(snap.kind, plane?.locked === true) : null;
    if (plane) this.note.textContent = TEXT.item.picture(plane.file);
    else if (why !== null) this.note.textContent = why;
    else if (editing) this.note.textContent = snap ? '' : TEXT.edit.nothingPicked;
    else if (sel.length === 0) this.note.textContent = TEXT.item.nothing;
    else if (ok.length === 0) {
      const p = rowOf(d, refused[0]!);
      this.note.textContent = p ? TEXT.cantMove(rowLabel(p, this.ctx.session.host.companion)) : TEXT.item.nothing;
    } else this.note.textContent = '';
    this.element.dataset.target = snap?.kind ?? 'none'; // read by the smoke test
    // A picture has no heading row; a part has no width row; in edit mode only the pick's rows show.
    for (const g of PART_ROWS) this.rows.get(g)!.hidden = editing;
    this.rows.get('heading')!.hidden = editing || !snap || snap.kind !== 'parts' || snap.heading === null;
    this.rows.get('width')!.hidden = !plane;
    this.rows.get('median')!.hidden = !editing;
    this.rows.get('pickMoveBy')!.hidden = !editing;
    // One point picked: its place, as Blender's N panel says Vertex; several: their median.
    const one = snap?.kind === 'points' && snap.count === 1;
    const label = one ? TEXT.item.point : TEXT.item.median;
    this.medianName!.textContent = label;
    this.medianName!.title = one ? TEXT.item.pointTip : TEXT.item.medianTip;
    for (const { el, group, field } of this.inputs) {
      if (group === 'median' && 'axis' in field) el.setAttribute('aria-label', `${label} ${AXES[field.axis]}`);
    }
    for (const [, row] of this.rows) {
      if (why !== null) row.title = why;
      else row.removeAttribute('title');
    }
    for (const { el, group, field } of this.inputs) {
      el.disabled = !snap || why !== null;
      if (why !== null) el.title = why;
      else if (!el.classList.contains('bad')) el.removeAttribute('title');
      let shown = '';
      if (snap && (group === 'location' || group === 'median') && 'axis' in field) shown = number(toDisplay(snap.location[field.axis], units), 3);
      else if (snap?.kind === 'parts' && group === 'heading' && snap.heading !== null) shown = number(snap.heading, 1);
      else if (plane && group === 'width') shown = number(toDisplay(plane.widthFt, units), 3);
      const typed = !force && el.value !== (el.dataset.shown ?? '');
      el.dataset.shown = shown;
      el.placeholder = AMOUNTS.has(group) ? '0' : '';
      if (typed) continue;
      el.value = shown;
      this.unmark(el);
      if (why !== null) el.title = why;
    }
    this.pieceRow.show(!editing);
    this.typeRow.show(editing ? [] : sel);
    this.moduleRow.show(editing ? [] : sel);
    this.roomRow.show(editing ? [] : sel);
    this.stationLinkRow.show(editing ? [] : sel);
    this.belongsRow.show(editing ? [] : sel);
    this.standsOnRow.show(editing ? [] : sel);
    this.bothSidesRow.show(editing ? [] : sel);
    this.sizeRow.show(editing || sel.length !== 1 ? [] : ok.filter((id) => id === sel[0]));
    this.primitiveCard.show(editing ? [] : sel);
    this.bodyParts.show(sel);
    const modPart = !editing && sel.length === 1 ? rowOf(d, sel[0]!) : null;
    this.modPartId = modPart ? modPart.id : null;
    this.modBehaviors.show(modPart ? (modPart.group ?? '') : null, modPart ? modPart.id : null);
    this.apply.disabled = !snap || why !== null;
    this.apply.title = why ?? TEXT.item.applyTip;
    for (const s of this.unitSpans) s.textContent = units;
  }

  /** The entries typed in `group` (every group, in APPLY_ORDER, with null), with the text of each. */
  private typed(group: Group | null): { input: Input; text: string }[] {
    const out: { input: Input; text: string }[] = [];
    for (const g of group === null ? APPLY_ORDER : [group]) {
      for (const input of this.inputs) {
        if (input.group !== g || this.rows.get(g)!.hidden) continue;
        const text = input.el.value.trim();
        if (text === '' || (!AMOUNTS.has(g) && text === input.el.dataset.shown)) continue;
        out.push({ input, text });
      }
    }
    return out;
  }

  private markBad(el: HTMLInputElement, text: string, angle: boolean): void {
    el.classList.add('bad');
    el.setAttribute('aria-invalid', 'true');
    el.title = angle ? TEXT.item.notAnAngle(text) : TEXT.units.notALength(text);
    this.ctx.status(el.title);
  }

  /**
   * Commits the typed entries of `group` (of every group with null: Apply) as one step. False when an entry could not
   * be read (the field is marked and nothing changes).
   */
  private async commit(group: Group | null): Promise<boolean> {
    const snap = this.snapshot();
    if (!snap || this.ctx.view.busy()) return false;
    if (heldBack(snap.kind, snap.kind === 'plane' && snap.plane.locked) !== null) return false;
    const units = this.ctx.units();
    const entries = this.typed(group);
    let bad = false;
    try {
      if (snap.kind === 'plane') {
        // Each entry on the plane as the one before left it, then one companion edit for them all.
        let p = snap.plane;
        for (const { input, text } of entries) {
          const angle = input.field.kind === 'turn';
          const value = angle ? numberOf(text) : parseLength(text, units);
          if (value === null) {
            bad = true;
            this.markBad(input.el, text, angle);
            continue;
          }
          // A move or turn of nothing is no change.
          if ((input.field.kind === 'turn' || input.field.kind === 'moveBy') && value === 0) continue;
          if (!bad) p = planeEntry(p, input.field as Field | { kind: 'width' }, value);
        }
        if (!bad && p !== snap.plane) await this.host.companionEdit(api.setReference(p));
      } else if (snap.kind === 'points') {
        bad = !(await this.commitPick(snap, entries));
      } else {
        // Each entry on the parts as the ones before it left them, so a Location typed with a Turn lands where typed.
        const parts = entries.filter((e): e is { input: Input & { field: Field }; text: string } => e.input.field.kind !== 'width' && e.input.group !== 'median' && e.input.group !== 'pickMoveBy');
        const r = partEntries(this.host.design, snap.ids, parts.map(({ input, text }) => ({ field: input.field, text })), units, snap.ids.filter((id) => !this.ctx.view.scene.drawsItself(id)), this.ctx.selection.ids);
        for (const i of r.bad) {
          const { input, text } = parts[i]!;
          bad = true;
          this.markBad(input.el, text, input.field.kind === 'turn' || input.field.kind === 'heading');
        }
        const { edits, label } = r;
        if (!bad && edits.length > 0) {
          const left = this.ctx.view.shown.watchLeft(snap.ids);
          await this.host.edit(label ?? 'Move', edits);
          const said = left();
          if (said) this.ctx.status(said, 'note');
        }
      }
    } catch (err) {
      // Core's refusal, from the step or from building it (commitPick's elementEdit on a linked copy turned to a slant).
      reportRefusal(err, this.ctx.status);
    }
    if (bad) return false;
    // The entries applied are done; text typed in the other groups waits for its own Enter or Apply.
    for (const { input } of entries) input.el.value = input.el.dataset.shown ?? '';
    this.refresh(false);
    return true;
  }

  /**
   * The edit-mode rows' entries on the pick, as one step named Move through elementEdit, as a confirmed G: live
   * symmetry and Correct UVs apply, and the pick follows its points through the step, its undo and its redo
   * (MoveMemory). False when an entry could not be read (the field is marked and nothing changes).
   */
  private async commitPick(snap: Extract<Snapshot, { kind: 'points' }>, entries: { input: Input; text: string }[]): Promise<boolean> {
    const edit = this.ctx.view.edit;
    const sel = edit.selection;
    // The pick moved to another part since the snapshot: nothing is applied, so the typed text stays.
    if (!sel || sel.part !== snap.part) return false;
    const pick = entries.filter((e): e is { input: Input & { field: PickField }; text: string } => e.input.group === 'median' || e.input.group === 'pickMoveBy');
    const r = pickEntries(pick.map(({ input, text }) => ({ field: input.field, text })), {
      part: snap.part,
      elements: snap.elements,
      median: snap.location,
      units: this.ctx.units(),
      live: edit.live(),
      links: edit.links(),
      uv: edit.correctUvs ? 'correct' : 'keep',
    });
    for (const i of r.bad) this.markBad(pick[i]!.input.el, pick[i]!.text, false);
    if (r.bad.length) return false;
    if (!r.edit) return true;
    const host = this.host;
    const before = host.mark;
    // Where the picked points go, so the pick follows them, as after G (the preview's own rule, seam and mirror kept).
    edit.moves.expect(new ElementPreview(sel.topology, sel.pointIndices(), edit.clip(), edit.mirror()).moves(api.translation(r.edit.by)), before);
    try {
      // While the body of a cut is open, the step is a change of the cut.
      await host.edit(edit.body.step(r.edit.label), edit.body.commits(r.edit.edits));
    } finally {
      // A refusal: no step came, so the record is dropped before another step from the same state could take it.
      if (host.mark === before) edit.moves.drop();
    }
    return true;
  }
}

/** A typed number of degrees, or null. */
function numberOf(text: string): number | null {
  const m = NUMBER.exec(text);
  return m ? Number(m[1]) : null;
}

/** A number as a field shows it: fixed decimals, never "-0.000". */
function number(v: number, digits: number): string {
  const s = v.toFixed(digits);
  return Number(s) === 0 ? (0).toFixed(digits) : s;
}
