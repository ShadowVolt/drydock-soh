// SPDX-License-Identifier: MIT
// The card of a picked thing in a room, in the place of the room's. First what matters of it in a line: whether people walk through it, and for a station whether somebody can work
// there, or why not. Then all there is to set: how people meet it, the room it stands in, its module and who works it (../people-panel.ts), and Put On and Arrange
// (../contents-panel.ts). For a single Window part it shows a dedicated Window card (Edit Shape, Opacity, Room, and live Cut hull toggle).
import * as api from '@drydock-soh/core/api';
import { isFound, roomRefOf, type RoomListRow } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import { el, setText } from '../../systems/dom';
import { rowOf } from '../../view/part-rows';
import { RoomRow } from '../../view/room-row';
import { StationLinkRow } from '../../view/station-link-row';
import { TypeRow } from '../../view/type-row';
import { drawingFor } from '../../view/drawn-forms';
import { formTools } from '../../model/form/form-pane';
import { commitEditsOrReport } from '../../workspaces';
import { ContentsPanel } from '../contents-panel';
import { pickedThings, roomOfThing } from '../contents';
import { button, Check, field } from '../fields';
import { cutOutOfRoom, roomToCut } from './cut-out';
import { FiringRow, fireControl } from './firing-row';
import type { InteriorDeps, InteriorPanel } from '../deps';
import { operatorOf } from '../operator-place';
import { PeoplePanel } from '../people-panel';
import { findCanopyRecord } from '../canopy-marks';
import type { InteriorChange } from '../state';
import { meets } from './drag-thing';
import { ModBehaviorsSection } from '../../view/mod-behaviors-section';
import { ModFeatureRegistry } from '../../mods/feature-registry';

const RAW_GROUP_PREFIX = '__group:';

/** Whether Window part `id` is currently tracked as a live hull cutter in `companion.rooms.extra.canopyCuts`. */
function hasCanopyCut(companion: api.Companion, id: number): boolean {
  return findCanopyRecord(companion, id) !== null;
}

/** Reads opacity (0..1) from the Window part's first face; defaults to 1 when unset or 0.25 if it has no faces. */
function windowOpacityOf(design: api.Design, id: number): number {
  const faces = api.facesOf(design, id);
  if (!faces.length) return 0.25;
  return api.faceAttributes(faces[0]!).opacity ?? 1;
}

/** Resolves the game part group name that lights a room. */
function roomGroupName(design: api.Design, companion: api.Companion, row: RoomListRow): string {
  for (const want of [api.PART_TYPES.Room, api.PART_TYPES.RoomVoid]) {
    for (const partId of row.own) {
      const r = rowOf(design, partId);
      if (r && r.type === want && r.group) return r.group;
    }
  }
  if (row.key !== null) {
    const rec = companion.rooms?.rooms[row.key];
    const primary = rec?.light.find((l) => !l.fix && l.group)?.group ?? rec?.light.find((l) => l.group)?.group;
    if (primary) return primary;
  }
  return row.name;
}

export class ThingCard implements InteriorPanel {
  readonly element = el('div', 'thing-card');
  private readonly walk = el('p', 'note');
  private readonly work = el('p', 'worker');
  private readonly shapeActions = el('div', 'buttons');
  /** What it takes up becomes a part of its room. */
  private readonly cut = button('', () => void cutOutOfRoom(this.d, this.d.ctx.selection.ids[0]!));
  /** Turns a selected Hull or Mesh part into a 3D canopy Window. */
  private readonly makeWin = button(TEXT.interior.windowCard.makeWindow, () => void this.makeWindowFromSelected());
  /** Dedicated card shown when a single Window part is selected. */
  private readonly windowCard = el('div', 'window-card');
  private readonly windowBadge = el('span', 'kind-badge');
  private readonly cutHullCheck: Check;
  private readonly styleSelect = el('select');
  private readonly styleRow: HTMLElement;
  private readonly editShape: HTMLButtonElement;
  private readonly opacityInput = el('input');
  private readonly opacityText = el('span', 'unit');
  private readonly roomSelect = el('select');
  private readonly roomRow: RoomRow;
  private readonly stationLinkRow: StationLinkRow;
  private readonly typeRow: TypeRow;
  private readonly detachBtn: HTMLButtonElement;
  private readonly people: PeoplePanel;
  private readonly contents: ContentsPanel;
  private readonly firing: FiringRow;
  private readonly modBehaviors: ModBehaviorsSection;
  private modPartId: number | null = null;
  private readonly modRegistry: ModFeatureRegistry;
  private readonly offs: (() => void)[];

  constructor(protected readonly d: InteriorDeps) {
    this.people = new PeoplePanel(d);
    this.contents = new ContentsPanel(d);
    this.firing = new FiringRow(d);
    this.modRegistry = d.ctx.modRegistry ?? new ModFeatureRegistry();
    this.modBehaviors = new ModBehaviorsSection({
      registry: this.modRegistry,
      status: d.ctx.status,
      onApplyGroup: (nextGroup) => {
        if (this.modPartId === null) return;
        void commitEditsOrReport(d.host(), 'Mod Behaviors', [api.setPartGroup(this.modPartId, nextGroup || null)], d.ctx.status);
      },
    });
    if (!d.ctx.modRegistry) {
      void this.modRegistry.refresh().catch(() => undefined);
    }
    this.work.setAttribute('role', 'status');
    this.cut.title = TEXT.interior.things.cutOut.tip;
    this.makeWin.title = TEXT.interior.windowCard.makeWindowTip;
    this.makeWin.dataset.action = 'makeWindow';
    this.shapeActions.append(this.cut, this.makeWin);

    const w = TEXT.interior.windowCard;
    this.cutHullCheck = new Check(w.cutHull, (cutHull) => {
      this.cutHullCheck.box.blur();
      void this.setWindowCutHull(cutHull);
    }, w.cutHullTip);
    this.cutHullCheck.box.dataset.field = 'windowCutHull';
    this.editShape = button(w.editShape, () => {
      const id = this.d.ctx.selection.ids.length === 1 ? this.d.ctx.selection.ids[0]! : null;
      if (id !== null && drawingFor(this.d.host().companion, id)?.kind === 'form') {
        formTools(this.d.ctx).open();
      } else {
        this.d.ctx.view.edit.toggle();
      }
    });
    this.editShape.title = w.editShapeTip;
    this.editShape.dataset.action = 'editWindowShape';
    this.styleSelect.dataset.field = 'windowStyle';
    this.styleSelect.setAttribute('aria-label', w.style);
    this.styleSelect.append(
      new Option(w.styles.flush, 'flush'),
      new Option(w.styles.canopy, 'canopy'),
    );
    this.styleSelect.addEventListener('change', () => {
      this.styleSelect.blur();
      const val = this.styleSelect.value;
      if (val === 'flush' || val === 'canopy') void this.setWindowStyle(val);
    });
    this.styleRow = field(w.style, this.styleSelect);
    this.opacityInput.type = 'range';
    this.opacityInput.min = '0';
    this.opacityInput.max = '100';
    this.opacityInput.step = '1';
    this.opacityInput.dataset.field = 'windowOpacity';
    this.opacityInput.setAttribute('aria-label', w.opacity);
    this.opacityInput.addEventListener('input', () => {
      const pct = Math.max(0, Math.min(100, Math.round(Number(this.opacityInput.value))));
      if (Number.isFinite(pct)) setText(this.opacityText, `${pct}%`);
    });
    this.opacityInput.addEventListener('change', () => {
      this.opacityInput.blur();
      const pct = Math.max(0, Math.min(100, Math.round(Number(this.opacityInput.value))));
      if (!Number.isFinite(pct)) return;
      void this.setWindowOpacity(pct / 100);
    });
    const opacityControl = el('span', 'range-row');
    opacityControl.append(this.opacityInput, this.opacityText);
    this.roomSelect.dataset.field = 'windowRoom';
    this.roomSelect.setAttribute('aria-label', w.room);
    this.roomSelect.addEventListener('change', () => {
      this.roomSelect.blur();
      void this.setWindowRoom(this.roomSelect.value);
    });
    const head = el('div', 'window-card-head');
    head.append(el('h4', '', w.title), this.windowBadge, this.cutHullCheck.element);
    const actions = el('div', 'buttons');
    actions.append(this.editShape);
    this.windowCard.append(head, actions, this.styleRow, field(w.opacity, opacityControl), field(w.room, this.roomSelect));

    this.typeRow = new TypeRow({
      host: () => d.host(),
      showGameParts: () => d.ctx.gameParts?.shown() ?? false,
      status: d.ctx.status,
    });
    this.stationLinkRow = new StationLinkRow({
      host: () => d.host(),
      status: d.ctx.status,
    });
    this.roomRow = new RoomRow({
      host: () => d.host(),
      rooms: () => d.state.view?.rooms ?? [],
      onAssign: (ids, roomId) => {
        const label = roomId === null ? TEXT.interior.roomPart.removeFromRoom : TEXT.interior.roomPart.moveToRoom(d.state.row(roomId)?.name ?? null);
        void commitEditsOrReport(d.host(), label, [api.setPartRoom(ids, roomId === null ? null : roomRefOf(roomId))], d.ctx.status);
      },
    });
    this.detachBtn = button(TEXT.interior.roomPart.detach, () => {
      const id = d.ctx.selection.ids[0];
      if (id === undefined) return;
      const owner = Object.entries(d.host().companion.rooms?.rooms ?? {}).find(([, r]) => r.parts.some((p) => p.part === id && p.whose !== 'user'));
      if (!owner) return;
      void commitEditsOrReport(d.host(), TEXT.interior.roomPart.detach, [api.detachRoomPart(owner[0], id)], d.ctx.status);
    });
    this.detachBtn.title = TEXT.interior.roomPart.detachTip;
    this.detachBtn.hidden = true;

    this.element.append(this.work, this.walk, this.typeRow.element, this.roomRow.element, this.stationLinkRow.element, this.detachBtn, this.firing.element, this.shapeActions, this.windowCard, this.people.element, this.contents.element, this.modBehaviors.element);
    this.offs = [d.ctx.selection.onChange(() => this.draw()), d.ctx.view.edit.onChange(() => this.draw()), operatorOf(d).onChange(() => this.draw()), d.ctx.jobs.interior.onChange(() => this.draw())];
    this.draw();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    this.people.update(what);
    this.contents.update(what);
    if (what.has('view') || what.has('design') || what.has('rooms')) this.draw();
  }
  dispose(): void {
    for (const off of this.offs) off();
    this.people.dispose();
    this.contents.dispose();
    this.firing.dispose();
    this.modBehaviors.dispose();
    this.typeRow.dispose();
    this.stationLinkRow.dispose();
    this.element.remove();
  }

  private async makeWindowFromSelected(): Promise<void> {
    const { ids } = this.d.ctx.selection;
    if (ids.length !== 1) return;
    const id = ids[0]!;
    const row = rowOf(this.d.host().design, id);
    if (!row || (row.type !== api.PART_TYPES.Hull && row.type !== api.PART_TYPES.Mesh)) return;
    const roomId = roomOfThing(this.d, id)?.id ?? roomToCut(this.d, id);
    const room = roomId !== null && !isFound(roomId) ? roomRefOf(roomId) : undefined;
    await commitEditsOrReport(
      this.d.host(),
      TEXT.interior.links.label.add.canopy,
      () => [api.makeWindowFromPart(id, { cutHull: true, opacity: 0.25, ...(room !== undefined ? { room } : {}) })],
      this.d.ctx.status,
      (ns) => ns.join(' ') || null,
    );
  }

  private async setWindowOpacity(opacity: number): Promise<void> {
    const { ids } = this.d.ctx.selection;
    if (ids.length !== 1) return;
    const id = ids[0]!;
    if (rowOf(this.d.host().design, id)?.type !== api.PART_TYPES.Window) return;
    await commitEditsOrReport(
      this.d.host(),
      TEXT.interior.windowCard.label.opacity,
      () => [api.setCanopyWindow(id, { opacity })],
      this.d.ctx.status,
    );
  }

  private async setWindowStyle(style: api.CanopyStyle): Promise<void> {
    const { ids } = this.d.ctx.selection;
    if (ids.length !== 1) return;
    const id = ids[0]!;
    const host = this.d.host();
    if (rowOf(host.design, id)?.type !== api.PART_TYPES.Window) return;
    const err = await commitEditsOrReport(
      host,
      TEXT.interior.windowCard.label.style,
      () => [api.setCanopyWindow(id, { style })],
      this.d.ctx.status,
      (ns) => ns.join(' ') || null,
    );
    if (err !== null) this.draw();
  }

  private async setWindowCutHull(cutHull: boolean): Promise<void> {
    const { ids } = this.d.ctx.selection;
    if (ids.length !== 1) return;
    const id = ids[0]!;
    const host = this.d.host();
    if (rowOf(host.design, id)?.type !== api.PART_TYPES.Window) return;
    const err = await commitEditsOrReport(
      host,
      TEXT.interior.windowCard.label.cutHull,
      () => [api.setCanopyWindow(id, { cutHull })],
      this.d.ctx.status,
      (ns) => ns.join(' ') || null,
    );
    if (err !== null) this.draw();
  }

  private async setWindowRoom(value: string): Promise<void> {
    const { ids } = this.d.ctx.selection;
    if (ids.length !== 1) return;
    const id = ids[0]!;
    const host = this.d.host();
    const part = api.getPart(host.design, id);
    if (!part || part.type !== api.PART_TYPES.Window) return;
    if (value.startsWith(RAW_GROUP_PREFIX)) return;
    const targetRow = value === '' ? null : (this.d.state.view?.rooms.find((r) => r.id === value) ?? null);
    const nextGroup = targetRow ? roomGroupName(host.design, host.companion, targetRow) : null;
    if ((part.header.group ?? null) === nextGroup) return;
    const nextRoom: api.RoomRef | null = targetRow ? roomRefOf(targetRow.id) : null;
    const err = await commitEditsOrReport(
      host,
      TEXT.interior.windowCard.label.room,
      () => [api.setCanopyWindow(id, { room: nextRoom })],
      this.d.ctx.status,
    );
    if (err !== null) this.draw();
  }

  private drawWindowCard(id: number): void {
    const { design, companion } = this.d.host();
    const kb = TEXT.interior.room.kindBadge;
    const isLoft = drawingFor(companion, id)?.kind === 'form';
    const isByHand = isLoft && api.formState(design, companion, id) === 'byHand';
    setText(this.windowBadge, isByHand ? kb.editedMesh : isLoft ? kb.loftWindow : kb.customMesh);
    this.windowBadge.title = isByHand ? kb.editedFormTip : isLoft ? kb.loftWindowTip : kb.customWindowTip;
    this.windowBadge.classList.toggle('auto', isLoft && !isByHand);
    this.windowBadge.classList.toggle('edited', isByHand);
    const rec = findCanopyRecord(companion, id);
    this.styleRow.hidden = rec === null;
    if (rec !== null) {
      const style: api.CanopyStyle = rec.style === 'canopy' ? 'canopy' : 'flush';
      if (this.styleSelect.value !== style) this.styleSelect.value = style;
    }
    const part = api.getPart(design, id);
    const pct = Math.round(windowOpacityOf(design, id) * 100);
    this.opacityInput.value = String(pct);
    setText(this.opacityText, `${pct}%`);
    const rooms = this.d.state.view?.rooms ?? [];
    const currentGroup = part?.header.group ?? '';
    const options: [string, string][] = [['', TEXT.interior.windowCard.noRoom]];
    let selected = '';
    for (const r of rooms) {
      const g = roomGroupName(design, companion, r);
      const label = r.apart ? `${r.name} (${r.apart})` : r.name;
      options.push([r.id, label]);
      if (!selected && currentGroup !== '' && (g === currentGroup || r.name === currentGroup)) selected = r.id;
    }
    if (currentGroup !== '' && !selected) {
      const raw = `${RAW_GROUP_PREFIX}${currentGroup}`;
      options.push([raw, currentGroup]);
      selected = raw;
    }
    const s = this.roomSelect;
    if (s.options.length !== options.length || options.some(([v, label], i) => s.options[i]!.value !== v || s.options[i]!.textContent !== label)) {
      s.replaceChildren(...options.map(([v, label]) => new Option(label, v)));
    }
    if (s.value !== selected) s.value = selected;
    const editing = this.d.ctx.view.edit.on && this.d.ctx.view.edit.part === id;
    setText(this.editShape, editing ? TEXT.interior.windowCard.doneEditing : TEXT.interior.windowCard.editShape);
    this.editShape.title = editing ? TEXT.interior.windowCard.doneEditingTip : isLoft ? TEXT.interior.windowCard.editLoftTip : TEXT.interior.windowCard.editShapeTip;
    this.editShape.classList.toggle('on', editing);
    this.editShape.setAttribute('aria-pressed', String(editing));
    this.cutHullCheck.show(hasCanopyCut(companion, id));
  }

  private draw(): void {
    const { d } = this;
    // In Crew the column is the crew's.
    this.element.hidden = d.ctx.selection.ids.length === 0 || d.state.view === null || d.ctx.jobs.interior.now === 'crew';
    if (this.element.hidden) {
      this.typeRow.show([]);
      this.stationLinkRow.show([]);
      this.modPartId = null;
      this.modBehaviors.show(null, null);
      return this.firing.show(null);
    }
    this.firing.show(fireControl(d));
    const t = TEXT.interior.things.worker;
    const place = operatorOf(d);
    const wrongs = place.wrongs();
    this.work.hidden = place.now === null;
    this.work.classList.toggle('trouble', wrongs.length > 0);
    // The reasons stand with the operator, further down.
    setText(this.work, wrongs.length ? `${t.cannot}: ${wrongs[0]}` : t.fine);
    const { ids } = d.ctx.selection;
    const editing = d.ctx.view.edit.on;
    this.typeRow.show(editing ? [] : ids);
    this.stationLinkRow.show(editing ? [] : ids);
    const one = ids.length === 1 ? ids[0]! : null;
    const oneRow = one === null ? null : rowOf(d.host().design, one);
    const isShape = oneRow !== null && (oneRow.type === api.PART_TYPES.Hull || oneRow.type === api.PART_TYPES.Mesh);
    const isWindow = oneRow !== null && oneRow.type === api.PART_TYPES.Window;
    this.roomRow.show(isWindow ? [] : ids);
    const managedAuto = one !== null && Object.values(d.host().companion.rooms?.rooms ?? {}).some((r) => r.parts.some((p) => p.part === one && p.whose !== 'user'));
    this.detachBtn.hidden = !managedAuto;
    const room = one === null ? null : roomToCut(d, one);
    this.cut.hidden = room === null;
    setText(this.cut, room === null ? '' : TEXT.interior.things.cutOut.word(d.state.row(room)?.name ?? ''));
    this.makeWin.hidden = !isShape;
    this.shapeActions.hidden = this.cut.hidden && this.makeWin.hidden;
    this.windowCard.hidden = !isWindow;
    if (isWindow && one !== null) this.drawWindowCard(one);
    const how = meets(d, pickedThings(d));
    this.walk.hidden = how === '';
    setText(this.walk, how);
    this.modPartId = oneRow ? oneRow.id : null;
    this.modBehaviors.show(oneRow ? (oneRow.group ?? '') : null, oneRow ? oneRow.id : null);
  }
}
