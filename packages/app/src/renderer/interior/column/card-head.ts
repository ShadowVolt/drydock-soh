// SPDX-License-Identifier: MIT
// The head of the card, which is never folded: the name, the size, how large the room is and where its doors lead, its note, and what is done with it as a whole. A room that
// was made outside Drydock has the offer to keep track of it here. With several rooms picked it has their number and what is done with several.
import { hallTools } from '../hall/hall-pane';
import { pickedRun } from '../corridor-tool';
import * as api from '@drydock-soh/core/api';
import type { InteriorAction } from '../../../shared/interior-menu';
import { isFound, roomRefOf, type RoomId, type RoomView } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import type { DocumentHost } from '../../document';
import { areaWords } from '../../surface/use-words';
import { el, setText, syncChildren } from '../../systems/dom';
import { FloatingMenu } from '../../view/floating-menu';
import { commitEditsOrReport, reportRefusal } from '../../workspaces';
import type { InteriorDeps, InteriorPanel } from '../deps';
import { button, field, gray, lengthText, TypedField, typedLength } from '../fields';
import { roomMoreEntries } from '../hands/menu';
import { Joints } from '../joint-record';
import { commitRooms, inTurn, roomsLocked } from '../room-edits';
import { RoomLook } from '../room-look';
import { renameRoom } from '../room-names';
import { standInRoom } from '../stand-in';
import type { InteriorChange } from '../state';
import { keepTrack } from './room-set';
import { sizeEdits, sizeLocks } from './room-size';
import { waysInto } from './ways-into';
import { roomToEdit } from '../hands/edit-room';
import { levelView } from '../look/level-view';

type Axis = 0 | 1 | 2;

export class CardHead implements InteriorPanel {
  readonly element = el('div', 'room-panel');
  private readonly title = el('p', 'what');
  private readonly badgeRow = el('div', 'kind-badge-row');
  private readonly badge = el('span', 'kind-badge');
  private readonly badgeHint = el('span', 'kind-hint');
  private readonly offer = el('div', 'offer');
  private readonly offerText = el('p');
  private readonly splitButton: HTMLButtonElement;
  private readonly name: TypedField<RoomId>;
  private readonly nameRow: HTMLElement;
  private readonly sizes: readonly TypedField<RoomId>[];
  private readonly sizeRow: HTMLElement;
  private readonly facts = el('p', 'note facts');
  private readonly failed = el('p', 'refused');
  private readonly note: TypedField<RoomId>;
  private readonly noteRow: HTMLElement;
  private readonly acts = el('div', 'buttons');
  private readonly stand: HTMLButtonElement;
  private readonly editShape: HTMLButtonElement;
  private readonly wrapHull: HTMLButtonElement;
  private readonly shrinkwrapHull: HTMLButtonElement;
  private readonly more: HTMLButtonElement;
  private readonly moreMenu = new FloatingMenu();
  private readonly letGo: HTMLButtonElement;
  /** Of a hallway: its cross-sections, in the pane beside the view. */
  private readonly sections = button(TEXT.interior.hallShape.open, () => {
    hallTools(this.d.ctx)?.toggle();
    this.draw();
  }, 'sections');
  private readonly level: HTMLButtonElement;
  private readonly actButtons: ReadonlyMap<InteriorAction, HTMLButtonElement>;
  private readonly held: ReturnType<typeof RoomLook.hold>;
  private readonly joints: ReturnType<typeof Joints.hold>;
  private readonly offs: readonly (() => void)[];
  private host: DocumentHost;

  constructor(private readonly d: InteriorDeps) {
    const [t, c] = [TEXT.interior.room, TEXT.interior.card];
    this.host = d.host();
    this.held = RoomLook.hold(d, () => this.draw());
    this.joints = Joints.hold(d, () => this.draw());
    this.splitButton = button('', () => void keepTrack(d, 'split'));
    this.splitButton.title = t.keepApartTip;
    this.offer.append(this.offerText, button(TEXT.interior.found.keep, () => void keepTrack(d)), this.splitButton);
    this.badgeRow.append(this.badge, this.badgeHint);

    this.name = new TypedField<RoomId>({ take: (text, of) => renameRoom(d, of, text, () => this.draw()) });
    this.nameRow = field(c.name, this.name.element);
    const size = (axis: Axis): TypedField<RoomId> => new TypedField<RoomId>({
      take: (text, of) => {
        const ft = typedLength(text, d.ctx.units());
        if (typeof ft === 'string') return ft;
        void inTurn(d, () => this.resize(of, axis, ft)).catch((e: unknown) => reportRefusal(e, d.ctx.status));
        return null;
      },
    });
    this.sizes = [size(0), size(1), size(2)];
    const three = el('div', 'place');
    [t.width, t.length, t.height].forEach((word, i) => {
      const { input, element } = this.sizes[i]!;
      input.setAttribute('aria-label', word);
      (input as HTMLInputElement).placeholder = word;
      element.title = word;
      three.append(element);
    });
    this.sizeRow = field(c.size, three, [t.width, t.length, t.height].join(', '));
    this.note = new TypedField<RoomId>({
      multiline: true,
      placeholder: t.notePlaceholder,
      take: (text, of) => {
        const pictures = d.host().companion.rooms?.rooms[of]?.note?.pictures ?? [];
        const note = text.trim() === '' && pictures.length === 0 ? null : { text: text.trim(), pictures };
        void commitRooms(d, t.label.set(t.setWhat.note), [of], [api.setRoom(roomRefOf(of), { note })]).then(() => this.draw());
        return null;
      },
    });
    this.noteRow = field(c.note, this.note.element, t.noteTip);

    this.stand = button(t.stand, () => {
      const room = this.alone();
      if (room !== null) standInRoom(d, room);
    });
    this.editShape = button(t.editShape, () => void d.ctx.actions.run('mode.toggle', d.ctx.view.mode));
    this.editShape.title = t.editShapeTip;
    this.wrapHull = button(t.wrapHull, () => void this.wrapSelectedRooms('loft'));
    this.wrapHull.title = t.wrapHullTip;
    this.wrapHull.dataset.action = 'wrapHull';
    this.shrinkwrapHull = button(t.shrinkwrapHull, () => void this.wrapSelectedRooms('shrinkwrap'));
    this.shrinkwrapHull.title = t.shrinkwrapHullTip;
    this.shrinkwrapHull.dataset.action = 'shrinkwrapHull';
    this.more = button(t.moreActions, () => this.openMore());
    this.more.title = t.moreActionsTip;
    this.more.dataset.action = 'moreRoomActions';
    this.more.setAttribute('aria-haspopup', 'menu');
    this.level = button(t.level, () => {
      levelView(d)?.toggle();
      this.draw();
    });
    this.level.title = t.levelTip;
    this.sections.title = TEXT.interior.hallShape.openTip;
    this.letGo = button(t.letGo, () => {
      const room = this.alone();
      if (room !== null) void commitRooms(d, t.label.letGo, [room], [api.unpairRooms(roomRefOf(room))]);
    });
    this.letGo.title = t.letGoTip;
    this.actButtons = new Map((['interior.joinRooms', 'interior.mergeRooms', 'interior.deleteRoom'] as const).map((a) => [a, button(TEXT.actions[a], () => void d.ctx.actions.run(a, d.ctx.view.mode))]));
    this.offs = [d.ctx.view.onUnits(() => this.draw()), d.ctx.view.edit.onChange(() => this.draw()), () => this.joints.drop(), () => this.held.drop()];
    this.draw();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (this.d.host() !== this.host) {
      // Another design is open: nothing typed for the one before is entered into it.
      this.host = this.d.host();
      for (const f of this.typed()) f.revert();
    }
    this.held.look.update(what);
    this.joints.joints.update(what);
    if (what.has('rooms') || what.has('view') || what.has('design')) this.draw();
  }
  dispose(): void {
    this.moreMenu.close();
    for (const f of this.typed()) f.enter();
    for (const off of this.offs) off();
    this.element.remove();
  }

  private typed(): readonly TypedField<RoomId>[] {
    return [this.name, ...this.sizes, this.note];
  }
  private alone(): RoomId | null {
    return this.d.state.rooms.length === 1 ? this.d.state.rooms[0]! : null;
  }

  /** A typed size, from the room as the design has it now: the card's own answer may be of the step before. */
  private async resize(of: RoomId, axis: Axis, ft: number): Promise<boolean> {
    const { d } = this;
    const host = d.host();
    const t = TEXT.interior.room;
    let room = this.held.look.fresh;
    if (room?.id !== of) {
      const a = await host.interior<'room'>({ kind: 'room', room: roomRefOf(of) });
      if (!a.ok || d.host() !== host) {
        d.ctx.status(!a.ok && 'refused' in a ? a.refused : t.movedOn, 'warning');
        this.draw();
        return false;
      }
      room = a.found;
    }
    const edits = sizeEdits(room, room.size.map((x, i) => (i === axis ? ft : x)) as unknown as api.Vec3);
    const made = edits.length > 0 && (await commitRooms(d, t.label.resize, [room.id], edits));
    this.draw();
    return made;
  }

  private async wrapSelectedRooms(style: 'loft' | 'shrinkwrap' = 'loft'): Promise<void> {
    const { d } = this;
    const ids = [...d.state.rooms];
    if (!ids.length) return;
    const label = style === 'shrinkwrap' ? TEXT.interior.room.shrinkwrapHull : TEXT.interior.room.wrapHull;
    await commitEditsOrReport(
      d.host(),
      label,
      () => [api.wrapHull(ids.map(roomRefOf), { style })],
      d.ctx.status,
      (notes) => notes.join(' ') || label,
    );
  }

  private openMore(): void {
    const entries = roomMoreEntries(this.d);
    if (!entries.length) return;
    const r = this.more.getBoundingClientRect();
    const parent = document.body;
    const pr = parent.getBoundingClientRect();
    const px: [number, number] = [r.left - pr.left, r.bottom - pr.top + 2];
    const viewEl = this.d.ctx.view.element as HTMLElement | undefined;
    const vr = viewEl?.getBoundingClientRect();
    const viewPx: [number, number] = vr ? [r.left - vr.left, r.bottom - vr.top] : [r.left, r.bottom];
    this.moreMenu.show(parent, px, TEXT.interior.room.moreActions, entries, (c) => c.run(viewPx));
  }

  private draw(): void {
    const { d } = this;
    const { state } = d;
    const t = TEXT.interior.room;
    const ids = state.rooms;
    const one = this.alone();
    if (one === null) for (const f of this.typed()) f.enter(); // what was typed is entered for its room before the fields go
    if (!ids.length) return;
    const row = one === null ? null : state.row(one);
    const { room, why } = this.held.look;
    const view: RoomView | null = one !== null && room?.id === one ? room : null;
    const found = ids.filter(isFound).length;
    setText(this.title, one === null ? t.several(ids.length) : '');
    setText(this.offerText, found ? t.madeElsewhere(found) : '');
    const parts = row && found ? row.parts.length : 1;
    setText(this.splitButton, t.keepApart(parts));
    this.splitButton.hidden = parts < 2 || row?.kind === 'look-only';
    this.offer.hidden = found === 0 || roomsLocked(d.host().companion) !== null;
    setText(this.failed, one === null ? '' : (why ?? ''));
    this.failed.hidden = this.failed.textContent === '';

    if (one !== null) {
      const u = d.ctx.units();
      const rec = d.host().companion.rooms?.rooms[one];
      const kb = t.kindBadge;
      const isCustom = isFound(one) || !rec || rec.seen.kind === 'parts' || rec.seen.kind === 'fit' || rec.seen.kind === 'hull';
      const isEdited = !isCustom && (rec.seen.kind === 'body' || rec.parts.some((p) => p.whose === 'user' || p.surfaces?.some((s) => s.whose === 'user')));
      setText(this.badge, isCustom ? kb.customMesh : isEdited ? kb.editedMesh : kb.parametric);
      const tip = isCustom ? kb.customRoomTip : isEdited ? kb.editedRoomTip : kb.parametricRoomTip;
      this.badge.title = tip;
      this.badge.classList.toggle('auto', !isCustom && !isEdited);
      this.badge.classList.toggle('edited', isEdited);
      setText(this.badgeHint, '');
      this.badgeHint.title = tip;
      this.name.show(row?.name ?? '', one);
      const locks = view ? sizeLocks(view) : ([t.reading, t.reading, t.reading] as const);
      this.sizes.forEach((f, i) => f.show(view ? lengthText(view.size[i as Axis], u) : '', one, locks[i as Axis]));
      this.note.show(d.host().companion.rooms?.rooms[one]?.note?.text ?? '', one);
      const plan = row?.plan ?? null;
      setText(this.facts, [plan ? `${areaWords(plan.areaFt2, u)}.` : row?.kind === 'look-only' ? t.looksOnly : '', waysInto(one, this.joints.joints.all ?? [])].filter(Boolean).join(' '));
      gray(this.stand, plan ? null : row?.kind === 'look-only' ? t.looksOnly : t.reading, t.standTip);
      const editing = d.ctx.view.edit.on;
      const canEdit = d.ctx.actions.available('mode.toggle', d.ctx.view.mode);
      const shape = roomToEdit(d);
      setText(this.editShape, editing ? t.doneEditing : t.editShape);
      this.editShape.classList.toggle('on', editing);
      this.editShape.setAttribute('aria-pressed', String(editing));
      gray(this.editShape, editing ? null : canEdit !== true ? (typeof canEdit === 'string' ? canEdit : '') : shape === null ? t.reading : 'refused' in shape ? shape.refused : null, editing ? t.doneEditingTip : t.editShapeTip);
      this.letGo.hidden = !plan?.twin;
    }
    for (const [a, b] of this.actButtons) {
      const can = d.ctx.actions.available(a, d.ctx.view.mode);
      gray(b, can === true ? null : typeof can === 'string' ? can : '', TEXT.keymap[a].what);
    }
    const act = (a: InteriorAction): HTMLButtonElement => this.actButtons.get(a)!;
    const leveled = levelView(d);
    this.level.classList.toggle('on', leveled?.on ?? false);
    this.level.setAttribute('aria-pressed', String(leveled?.on ?? false));
    this.sections.classList.toggle('on', hallTools(d.ctx)?.shown ?? false);
    syncChildren(this.acts, one !== null
      ? [this.stand, this.editShape, this.wrapHull, this.shrinkwrapHull, ...(leveled?.up ? [this.level] : []), ...(pickedRun(d) ? [this.sections] : []), this.more, act('interior.deleteRoom'), this.letGo]
      : [act('interior.joinRooms'), act('interior.mergeRooms'), this.wrapHull, this.shrinkwrapHull, this.more, act('interior.deleteRoom')]);
    syncChildren(this.element, one !== null ? [this.badgeRow, this.offer, this.failed, this.nameRow, this.sizeRow, this.facts, this.acts, this.noteRow] : [this.title, this.offer, this.acts]);
  }
}
