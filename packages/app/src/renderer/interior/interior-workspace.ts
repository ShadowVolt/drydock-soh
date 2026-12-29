// SPDX-License-Identifier: MIT
// The Interior workspace: the shared view with its narrow shelf, the problem strip under it, and one column at the right: the running
// tool's options, the list of rooms (in Crew, of the crew), and the card of what is picked. The switch over the view turns between Layout, Furnish and
// Crew: jobs.ts says what stands in each. The working half is session.ts; this file puts the panels beside it and gives each the
// state's changes; what they do is in their own files.
import * as api from '@drydock-soh/core/api';
import { ADD_ENTRIES } from '../../shared/add-menu';
import { TEXT } from '../../shared/text';
import { BodyCard } from '../model/body/body-card';
import { FormCard } from '../model/form/form-card';
import { formTools } from '../model/form/form-pane';
import { hallTools } from './hall/hall-pane';
import { frameStrips, group, registerAddMenu, showShapeShelf, splitter, viewFrame } from '../model/model-workspace';
import { ADD_WORKSPACE, addsIn, asMeshNow } from '../model/new-part-choice';
import { snapsToo } from '../model/transform-header';
import { RENAME_KEY } from '../../shared/keys';
import { takeKeys } from '../frame/page-parts';
import { onRightClick } from '../frame/right-click';
import { inField } from '../typing';
import { button } from './fields';
import { el } from '../systems/dom';
import { FloatingMenu } from '../view/floating-menu';
import { commitEditsOrReport, type Workspace, type WorkspaceContext } from '../workspaces';
import { interiorAdds, interiorChoices, setInteriorHere } from './actions';
import { roomsOfParts } from './aim';
import { pickedThings } from './contents';
import { FinishRows } from './contents-panel';
import type { InteriorDeps, InteriorPanel, Px } from './deps';
import { BakedLight } from './column/baked-light';
import { Card } from './column/card';
import { JointCard } from './column/card-joined';
import { nameInView } from './column/name-in-view';
import { PlayerSizePanel } from './column/player-size';
import { SceneOutliner } from '../outliner/scene-outliner';
import { requestRoomOwned, scenePartsOf } from '../outliner/scene-parts';
import { Follower } from './follow';
import { Joints } from './joint-record';
import { roomsLocked } from './room-edits';
import { renameRoom } from './room-names';
import { standInRoom } from './stand-in';
import { roomRefOf } from '../../shared/interior-protocol';
import { labelOf } from '../view/picking';
import { CrewList } from './crew/crew-list';
import { panelIn, PANELS, type PanelId } from './jobs';
import { frameWorked, operatorOf } from './operator-place';
import { ProblemStrip } from './problem-strip';
import { RoutePanel } from './route-panel';
import { beginSession, type InteriorSession } from './session';
import { StandIn } from './stand-in';
import { deleteParts } from '../view/context-menu';
import type { InteriorJob } from '../../shared/interior-menu';
import type { RoomsView } from '../../shared/interior-protocol';
import type { InteriorChange, InteriorState } from './state';
import { Shelf } from './shelf';
import { getFurnishModRegistry } from './shelf-furnish';
import { ThingCard } from './things/thing-card';
import { deleteHeld } from './hands/delete-held';
import { handEntries } from './hands/menu';
import { extent, outlineOf, unbarred } from './hands/rooms-place';
import './interior.css';

/** Which groups of the columns are closed, kept while the window is open. */
const shut = new Set<string>(PANELS.filter((p) => p.shut).map((p) => `interior-${p.id}`));
const menu = new FloatingMenu();

/** What the interior has, in figures; what it has none of is left out, but for rooms. */
export function interiorFigures(v: RoomsView): readonly (readonly ['rooms' | 'corridors' | 'platforms' | 'problems', number])[] {
  const platforms = v.rooms.filter((r) => r.platform).length;
  const corridors = v.rooms.filter((r) => r.kind === 'corridor' && !r.platform).length;
  const more = [['corridors', corridors], ['platforms', platforms], ['problems', v.rooms.filter((r) => r.worst !== null).length]] as const;
  return [['rooms', v.rooms.length - corridors - platforms], ...more.filter(([, n]) => n > 0)];
}

/** The tab as it is while it shows. */
class InteriorTab {
  readonly element = el('div');
  readonly work: InteriorSession;
  private readonly d: InteriorDeps;
  private readonly state: InteriorState;
  private readonly panels: InteriorPanel[] = [];
  /** The groups under the card, each shown while its panel has something and its job is on. */
  private readonly groups = new Map<PanelId, { readonly el: HTMLElement; readonly panel: InteriorPanel }>();
  private readonly elsewhere = el('div', 'interior-elsewhere');
  private readonly figures = el('div', 'interior-figures');
  private readonly players: PlayerSizePanel;
  private readonly offs: (() => void)[] = [];
  private readonly stand: StandIn;
  private readonly rooms: InteriorPanel;
  private readonly syncFloors: () => void;
  private readonly crewList: CrewList;
  private readonly card: Card;
  /** A joint alone, where it is picked and no room it is of. */
  private readonly joint: JointCard;
  private readonly thing: ThingCard;
  /** In the middle of the view while the ship has no room. */
  private readonly empty = el('p', 'interior-empty', TEXT.interior.empty);
  /** The rooms' part in Snap over the view. */
  private readonly snap: ReturnType<typeof snapsToo>;

  constructor(private readonly ctx: WorkspaceContext) {
    const work = (this.work = beginSession(ctx));
    work.enter();
    const d = (this.d = work.d);
    const state = (this.state = d.state);
    this.element.id = 'interiorspace';

    // The column's two places, under the options of an open tool, which stand first of all.
    const list = el('div', 'interior-list');
    const card = el('div', 'interior-card');
    const right = el('aside');
    right.id = 'interior-right';
    const strip = el('div', 'interior-strip');
    const add = <P extends InteriorPanel>(p: P): P => {
      this.panels.push(p);
      return p;
    };
    this.stand = new StandIn(d);
    this.crewList = add(new CrewList(d, work.crew));
    let sortByCost = false;
    let costBytes: ReadonlyMap<string, number> = new Map();
    let liftsList: readonly api.LiftDependents[] = [];
    const jointsHold = Joints.hold(d, () => sol.update());
    const costs = new Follower<'roomCosts'>({
      host: () => d.host(),
      ask: () => (sortByCost ? { kind: 'roomCosts' } : null),
      got: (found) => {
        costBytes = new Map(found.flatMap((c) => (c.room === null ? [] : [[c.room, c.bytes] as const])));
        sol.update();
      },
    });
    const liftsOf = new Follower<'lifts'>({
      host: () => d.host(),
      ask: () => ({ kind: 'lifts' }),
      got: (found) => {
        liftsList = found;
        sol.update();
      },
    });
    this.offs.push(() => jointsHold.drop(), () => costs.stop(), () => liftsOf.stop());
    const sol = new SceneOutliner({
      mode: 'interior',
      host: () => d.host(),
      rooms: () => d.state.view?.rooms ?? [],
      parts: () => scenePartsOf(d.host()),
      selectedParts: () => d.ctx.selection.ids,
      selectedRooms: () => d.state.rooms,
      activePart: () => d.ctx.selection.active,
      activeRoom: () => d.state.activeRoom,
      units: () => d.ctx.units(),
      floors: () => ({ floors: d.state.floors, floor: d.state.floor, hasFloors: d.state.hasFloors }),
      onStepFloor: (by) => void d.ctx.actions.run(by > 0 ? 'floor.up' : 'floor.down', d.ctx.view.mode),
      onShowWholeShip: () => d.state.showFloor(null),
      keyTip: d.ctx.keyTip,
      keymap: d.ctx.keymap,
      lockedMessage: () => roomsLocked(d.host().companion),
      canUseKeys: () => !d.ctx.view.busy() && !d.held.holding && d.state.tool === null,
      showGameParts: () => d.ctx.gameParts?.shown() ?? false,
      onToggleGameParts: () => d.ctx.gameParts?.set(!(d.ctx.gameParts?.shown() ?? false)),
      onPickPart: (id, mods) => {
        const partsNow = scenePartsOf(d.host());
        const byId = new Map(partsNow.map((p) => [p.id, p]));
        const info = byId.get(id);
        if (info?.hidden) {
          d.ctx.status(TEXT.outliner.cantSelectHidden, 'warning');
          return;
        }
        if (info?.locked) {
          d.ctx.status(TEXT.outliner.cantSelectLocked, 'warning');
          return;
        }
        const isDeselect = mods.ctrl && !mods.shift && d.ctx.selection.ids.includes(id);
        if (d.state.rooms.length) d.state.pickRooms([]);
        const owner = d.state.view?.rooms.find((r) => r.own.includes(id) || r.contents.includes(id));
        if (owner && !isDeselect) {
          d.state.enterRoom(owner.id);
          d.ctx.status(TEXT.outliner.insideStatus(owner.name, labelOf(d.host(), id) ?? `#${id}`));
        }
        if (mods.shift) {
          const ids = sol.visiblePartIds();
          const to = ids.indexOf(id);
          const from = d.ctx.selection.active === null ? -1 : ids.indexOf(d.ctx.selection.active);
          if (to !== -1 && from !== -1) {
            const [lo, hi] = from <= to ? [from, to] : [to, from];
            const range = ids.slice(lo, hi + 1).filter((pid) => {
              const p = byId.get(pid);
              return p !== undefined && !p.hidden && !p.locked;
            });
            if (range.length === 0) return;
            const next = mods.ctrl ? [...new Set([...d.ctx.selection.ids, ...range])] : range;
            d.ctx.selection.set(next, true);
            return;
          }
        }
        if (mods.ctrl) {
          const cur = new Set(d.ctx.selection.ids);
          if (cur.has(id)) cur.delete(id);
          else cur.add(id);
          d.ctx.selection.set([...cur], true);
        } else {
          d.ctx.selection.set([id], true);
        }
      },
      onPickGroup: (_groupKey, memberIds, mods) => {
        const byId = new Map(scenePartsOf(d.host()).map((p) => [p.id, p]));
        const selectable = memberIds.filter((id) => {
          const p = byId.get(id);
          return p !== undefined && !p.hidden && !p.locked;
        });
        if (!selectable.length) {
          const existing = memberIds.map((id) => byId.get(id)).filter((p): p is NonNullable<typeof p> => p !== undefined);
          if (existing.some((p) => p.hidden)) d.ctx.status(TEXT.outliner.cantSelectHidden, 'warning');
          else if (existing.some((p) => p.locked)) d.ctx.status(TEXT.outliner.cantSelectLocked, 'warning');
          return;
        }
        if (d.ctx.view.edit.on) d.ctx.view.edit.toggle();
        if (d.state.rooms.length) d.state.pickRooms([]);
        if (mods.ctrl) {
          const cur = new Set(d.ctx.selection.ids);
          const allSelected = selectable.every((id) => cur.has(id));
          if (allSelected) {
            for (const id of selectable) cur.delete(id);
          } else {
            for (const id of selectable) cur.add(id);
          }
          d.ctx.selection.set([...cur], true);
        } else {
          d.ctx.selection.set(selectable, true);
        }
      },
      onPickRoom: (roomId, mods) => {
        if (mods.ctrl || mods.shift) {
          const cur = new Set(d.state.rooms);
          if (cur.has(roomId)) cur.delete(roomId);
          else cur.add(roomId);
          d.state.pickRooms([...cur]);
        } else {
          d.state.pickRooms([roomId]);
        }
      },
      onPickRoomGroup: (_groupKey, roomIds, mods) => {
        if (!roomIds.length) return;
        const add = mods.ctrl || mods.shift;
        d.state.pickRooms(roomIds, !add ? 'only' : roomIds.every((id) => d.state.rooms.includes(id)) ? 'toggle' : 'add');
      },
      onDeleteRoom: (roomIds) => {
        d.state.pickRooms(roomIds);
        void d.ctx.actions.run('interior.deleteRoom', d.ctx.view.mode);
      },
      onDropPartToRoom: (partIds, roomId) => {
        const label = roomId === null ? TEXT.interior.roomPart.removeFromRoom : TEXT.interior.roomPart.moveToRoom(d.state.row(roomId)?.name ?? null);
        void commitEditsOrReport(d.host(), label, [api.setPartRoom(partIds, roomId === null ? null : roomRefOf(roomId))], d.ctx.status);
      },
      onDropPartToGroup: (partIds, groupKey) => {
        if (!partIds.length) return;
        const host = d.host();
        if (groupKey !== null) {
          void commitEditsOrReport(host, TEXT.things.groupStep, [api.setGroup(groupKey, { add: partIds })], d.ctx.status);
          return;
        }
        const idSet = new Set(partIds);
        const edits: api.Edit[] = [];
        for (const [k, g] of Object.entries(host.companion.groups ?? {})) {
          const remove = g.parts.filter((id) => idSet.has(id));
          if (remove.length > 0) edits.push(api.setGroup(k, { remove }));
        }
        if (edits.length > 0) {
          void commitEditsOrReport(host, TEXT.things.ungroupStep, edits, d.ctx.status);
        }
      },
      onSyncRoomGroups: (roomId) => {
        const label = TEXT.interior.roomPart.syncGroups(d.state.row(roomId)?.name ?? null);
        void commitEditsOrReport(d.host(), label, [api.syncRoomGroups(roomRefOf(roomId))], d.ctx.status);
      },
      onToggleFlag: (ids, flag, on) => {
        if (ids.length > 0) d.ctx.view.shown.flagAll(ids, flag, on);
      },
      onHoverRoom: (roomId) => d.held.pointRoom(roomId),
      onRenameRoom: (roomId, name) => {
        const why = renameRoom(d, roomId, name, () => sol.update());
        if (why) d.ctx.status(why, 'warning');
      },
      onRenameGroup: (groupKey, name) => {
        const trimmed = name.trim();
        if (!trimmed) return;
        void commitEditsOrReport(d.host(), TEXT.things.renameStep, [api.setGroup(groupKey, { name: trimmed })], d.ctx.status);
      },
      onGroup: () => {
        if (!d.ctx.selection.ids.length) {
          d.ctx.status(TEXT.menu.needsParts, 'warning');
          return;
        }
        if (d.state.rooms.length) d.state.pickRooms([]);
        void d.ctx.actions.run('object.group', d.ctx.view.mode);
      },
      onUngroup: () => {
        if (!d.ctx.selection.ids.length) {
          d.ctx.status(TEXT.menu.needsParts, 'warning');
          return;
        }
        if (d.state.rooms.length) d.state.pickRooms([]);
        void d.ctx.actions.run('object.ungroup', d.ctx.view.mode);
      },
      canGroup: () => (d.ctx.view.edit.on ? TEXT.outliner.groupDisabledEdit : !d.ctx.selection.ids.length ? TEXT.menu.needsParts : (d.ctx.actions.available('object.group', d.ctx.view.mode) ?? TEXT.outliner.groupDisabledEdit)),
      canUngroup: () => (d.ctx.view.edit.on ? TEXT.outliner.groupDisabledEdit : !d.ctx.selection.ids.length ? TEXT.menu.needsParts : (d.ctx.actions.available('object.ungroup', d.ctx.view.mode) ?? TEXT.outliner.groupDisabledEdit)),
      onStatus: (msg) => d.ctx.status(msg, 'warning'),
      onStandInRoom: (roomId) => void standInRoom(d, roomId),
      onSelectLink: (link) => {
        const room = link.rooms.find((r) => r !== null);
        if (room) d.state.pickRooms([room]);
        d.state.pickLink(link.key);
      },
      onSelectLift: (lift) => {
        const link = Object.entries(d.host().companion.rooms?.links ?? {}).find(([, x]) => x.part === lift.lift)?.[0];
        if (link !== undefined) d.state.pickLink(link);
        else d.ctx.selection.set([lift.lift], true);
      },
      entrances: () => jointsHold.joints.all?.filter((l) => l.kind === 'entrance') ?? [],
      lifts: () => liftsList,
      costBytes: () => (sortByCost ? costBytes : undefined),
      onToggleCost: (on) => {
        sortByCost = on;
        if (on) costs.changed();
        sol.update();
      },
      registry: () => ctx.modRegistry ?? getFurnishModRegistry(),
      requestOwned: (roomId) => requestRoomOwned(d.host(), roomId),
    });
    this.syncFloors = () => sol.syncFloors();
    this.rooms = add({
      element: sol.element,
      update: (what) => {
        jointsHold.joints.update(what);
        if (what.has('design')) {
          liftsOf.changed();
          if (sortByCost) costs.changed();
        }
        sol.update();
      },
      dispose: () => sol.dispose(),
    });
    liftsOf.changed();
    list.append(this.crewList.element, this.rooms.element);
    this.card = add(new Card(d));
    this.joint = add(new JointCard(d));
    this.thing = add(new ThingCard(d));
    card.append(this.card.element, this.joint.element, this.thing.element);

    const light = new BakedLight(d, 'objects');
    const bodyGroup = group('interior-body', TEXT.model.body.card.title, new Set());
    const bodyCard = new BodyCard(ctx, (on) => void (bodyGroup.el.hidden = !on));
    bodyGroup.body.append(bodyCard.element);
    this.offs.push(() => bodyCard.dispose());
    const panels: Readonly<Record<PanelId, InteriorPanel>> = { form: new FormCard(ctx), light, finish: new FinishRows(d), crew: new RoutePanel(d) };
    const seen = new MutationObserver(() => this.showGroups());
    const watch = (e: HTMLElement): void => seen.observe(e, { attributes: true, attributeFilter: ['hidden'] });
    for (const e of [this.crewList.element, this.card.element, this.joint.element, this.thing.element]) watch(e);
    this.players = new PlayerSizePanel(this.d);
    right.append(list, card, bodyGroup.el, this.elsewhere, this.figures, this.players.element);
    for (const p of PANELS) {
      const panel = add(panels[p.id]);
      watch(panel.element);
      const g = group(`interior-${p.id}`, TEXT.interior.groups[p.id], shut);
      g.body.append(panel.element);
      this.groups.set(p.id, { el: g.el, panel });
      right.append(g.el);
    }
    this.offs.push(() => seen.disconnect(), ctx.view.edit.onChange(() => this.thingsChanged()), ctx.jobs.interior.onChange(() => {
      this.showGroups();
      this.thingsChanged();
    }));
    this.showGroups();
    strip.append(add(new ProblemStrip(d)).element);

    const center = el('div', 'interior-center');
    const frame = viewFrame(ctx, 'interior', right);
    center.append(frame, strip);
    // The one Snap over the view says it for the rooms too, and its menu turns it on and off.
    this.snap = snapsToo({ action: 'interior.snap', word: TEXT.interior.shelf.snap, tip: TEXT.keymap['interior.snap'].what, on: () => state.snap });
    this.offs.push(() => this.snap.off());
    const end = el('div', 'interior-row-end');
    end.append(work.glass.element);
    this.offs.push(ctx.row.put({ start: ctx.jobs.interior.element, end }));
    this.empty.hidden = true;
    ctx.view.element.append(this.empty);
    const strips = frameStrips();
    if (strips) add(new Shelf(d, strips.shelf));
    if (!ctx.modRegistry) {
      void getFurnishModRegistry().refresh().catch(() => undefined);
    }
    this.element.append(center, right, splitter(this.element));

    // A shape added here starts as a Mesh: it stands in a room.
    addsIn('interior');
    this.offs.push(() => addsIn(ADD_WORKSPACE), () => showShapeShelf(false));
    this.offs.push(
      state.onChange((what) => this.changed(what)),
      ctx.view.onUnits(() => sol.update()),
      ctx.view.edit.onChange(() => sol.syncActions()),
      ctx.actions.onChange(() => sol.syncActions()),
      ctx.selection.onChange(() => {
        sol.refreshSelection();
        this.thingsChanged();
        // What was just added, or picked in a list, may stand over the cut.
        if (ctx.selection.ids.length && work.cut.hides(ctx.selection.ids)) ctx.status(TEXT.interior.aboveCut, 'warning');
      }),
    );

    // F2 with a room picked names it where it stands. The list has its own.
    this.offs.push(takeKeys({
      key: (e) => {
        if (e.key !== RENAME_KEY || e.ctrlKey || e.altKey || e.metaKey || e.shiftKey || inField(e) || ctx.view.edit.on || state.activeRoom === null) return false;
        e.preventDefault();
        nameInView(d, state.activeRoom);
        return true;
      },
    }));

    // What the window's own actions do here, over what they do elsewhere.
    const { actions, view } = ctx;
    this.offs.push(
      registerAddMenu(actions, () => this.openMenu(view.pointer ?? [view.viewport.cssSize[0] / 2, view.viewport.cssSize[1] / 2], ['shape', 'joint'], true)),
      onRightClick({ own: (px) => this.ownMenu(px), adds: () => this.adds() }),
      actions.register('object.delete', {
        available: () => (state.rooms.length || ctx.selection.ids.length ? true : TEXT.interior.needs.toDelete),
        run: () => {
          if (state.rooms.length && deleteHeld(d)) return;
          if (state.rooms.length) void actions.run('interior.deleteRoom', view.mode);
          else deleteParts(ctx.session.host, ctx.selection, ctx.status, view.shown.watchLeft(ctx.selection.whole));
        },
      }, 'object'),
      actions.register('view.frameSelected', { run: () => this.frame() }),
      actions.register('view.floorView', { run: () => (state.floor === null ? this.step(1) : state.showFloor(null)) }),
      actions.register('floor.up', { run: () => this.step(1) }),
      actions.register('floor.down', { run: () => this.step(-1) }),
    );
    setInteriorHere({ deps: d, light: () => this.card.baked ?? (light.element.hidden || !panelIn('light', ctx.jobs.interior.now) ? null : light) });
    const hall = hallTools(ctx);
    hall?.here(d, () => this.card.update(new Set<InteriorChange>(['rooms'])));
    this.offs.push(() => hall?.here(null), state.onChange((what) => what.has('rooms') && hall?.state.look()));
    this.changed(new Set<InteriorChange>(['rooms', 'link', 'floor', 'view', 'tool', 'snap', 'space', 'game', 'design']));
  }

  dispose(): void {
    setInteriorHere(null);
    menu.close();
    this.stand.dispose();
    for (const off of this.offs.splice(0)) off();
    for (const p of this.panels.splice(0).reverse()) p.dispose();
    this.work.leave();
    this.empty.remove();
    this.element.remove();
  }

  private changed(what: ReadonlySet<InteriorChange>): void {
    for (const p of this.panels) p.update(what);
    this.stand.update(what);
    if (what.has('view') || what.has('floor')) this.syncFloors();
    if (what.has('view') || what.has('design')) this.showFigures();
    if (what.has('snap')) this.snap.changed();
    // An open tool says itself what it waits for.
    if (what.has('view') || what.has('tool')) this.empty.hidden = this.state.view?.rooms.length !== 0 || this.state.tool !== null;
    this.thingsChanged();
  }

  /** Shows what the job has of the pick. When that is nothing and another job has something, buttons lead there. */
  private showGroups(): void {
    const job = this.ctx.jobs.interior.now;
    // In Crew the column has the crew in place of the rooms.
    this.rooms.element.hidden = job === 'crew' && !this.crewList.element.hidden;
    /** The groups with something in them. */
    const shown = (j: InteriorJob): PanelId[] => PANELS.flatMap((p) => (panelIn(p.id, j) && !this.groups.get(p.id)!.panel.element.hidden ? [p.id] : []));
    const now = shown(job);
    for (const [id, g] of this.groups) {
      g.el.hidden = !now.includes(id);
      if (panelIn(id, job)) delete g.el.dataset.away;
      else g.el.dataset.away = '';
    }
    const picked = !this.card.element.hidden || !this.joint.element.hidden;
    const others = now.length || picked ? [] : this.ctx.jobs.interior.all.filter((j) => j !== job && j !== 'crew' && shown(j).length);
    this.elsewhere.hidden = others.length === 0;
    this.figures.hidden = now.length > 0 || picked || !this.thing.element.hidden || others.length > 0;
    this.players.element.hidden = this.figures.hidden || job !== 'layout';
    this.elsewhere.replaceChildren(...others.map((j) => {
      const word = TEXT.frame.job[j];
      const b = button(TEXT.interior.shownIn(word, shown(j).map((id) => TEXT.interior.groups[id]).join(', ')), () => this.ctx.jobs.interior.set(j));
      b.title = TEXT.interior.shownInTip(word);
      return b;
    }));
  }

  /** The interior in figures, for the column while there is nothing of a pick in it. */
  private showFigures(): void {
    const t = TEXT.interior.ship;
    const { view } = this.state;
    const rows = view ? interiorFigures(view) : [];
    const hasHull = this.ctx.session.host.design.parts.some((p) => api.partTypeName(p.type) === 'Hull');
    const next: HTMLElement[] = [];
    if (rows.length && !hasHull) {
      next.push(el('p', 'tool-note', t.noHull));
      const actions = el('div', 'form-buttons');
      const wrap = button(t.wrapHull, () => void this.wrapHull('loft'), 'primary');
      wrap.title = t.wrapHullTip;
      wrap.dataset.action = 'wrapHull';
      wrap.disabled = !view?.rooms.length;
      const shrink = button(t.shrinkwrapHull, () => void this.wrapHull('shrinkwrap'));
      shrink.title = t.shrinkwrapHullTip;
      shrink.dataset.action = 'shrinkwrapHull';
      shrink.disabled = !view?.rooms.length;
      const toModel = button(t.toModel, () => this.ctx.goTo('model'));
      toModel.title = t.toModelTip;
      actions.append(wrap, shrink, toModel);
      if (this.ctx.jobs.interior.now === 'layout') {
        const toFurnish = button(t.toFurnish, () => this.ctx.jobs.interior.set('furnish'));
        toFurnish.title = t.toFurnishTip;
        actions.append(toFurnish);
      }
      next.push(actions);
    }
    this.players.show();
    this.figures.replaceChildren(...(rows.length ? [el('div', 'tool-title', t.title)] : []), ...rows.map(([what, n]) => {
      const row = el('div', 'figure');
      row.append(el('span', 'name', t[what]), el('span', 'value', String(n)));
      return row;
    }), ...next);
  }

  private async wrapHull(style: 'loft' | 'shrinkwrap' = 'loft'): Promise<void> {
    const label = style === 'shrinkwrap' ? TEXT.interior.ship.shrinkwrapHull : TEXT.interior.ship.wrapHull;
    await commitEditsOrReport(
      this.ctx.session.host,
      label,
      () => [api.wrapHull(undefined, { style })],
      this.ctx.status,
      (notes) => notes.join(' ') || label,
    );
  }

  /** The shape tools on the shelf: while editing a shape, or whenever a part (Window, Hull, Mesh, etc.) is picked in Layout or Furnish. */
  private thingsChanged(): void {
    showShapeShelf(this.ctx.view.edit.on || pickedThings(this.d).length > 0);
  }

  private step(by: 1 | -1): void {
    if (!this.state.stepFloor(by)) this.ctx.status(this.state.floors.length ? (by > 0 ? TEXT.cut.top : TEXT.cut.bottom) : TEXT.cut.noFloors);
  }

  /** Frames the picked rooms with what is in them, or the picked parts. */
  private frame(): void {
    const { view, selection } = this.ctx;
    const { rooms } = this.state;
    if (rooms.length) {
      // A room that nothing is drawn of is where people can be in it.
      const within = view.scene.boxOf(unbarred(this.d.host().design, rooms.flatMap((r) => this.state.row(r)?.contents ?? [])));
      const places = [...rooms.flatMap((r) => outlineOf(this.d, r).flat()), ...(within ? [within.min, within.max] : [])];
      return places.length ? view.frameOn(extent(places)) : undefined;
    }
    const { ids } = selection;
    if (!ids.length) return;
    const box = operatorOf(this.d).part === ids[0] ? view.scene.boxOf(ids) : null;
    if (box) return void frameWorked(this.d, ids[0]!, box);
    view.viewport.frameSelected(ids);
    view.cameraMoved();
  }

  /** The right click with no part picked: the room's under it, which it picks, or that of the rooms picked; elsewhere what can be made here. */
  private ownMenu(px: Px): ReturnType<NonNullable<Parameters<typeof onRightClick>[0]['own']>> {
    const { ctx, work } = this;
    if (ctx.view.edit.on || ctx.selection.ids.length) return null;
    const ours = handEntries(this.d, px, { tool: () => work.tools.current }, (at) => work.hands.there(at));
    return { title: TEXT.menu.interior, entries: ours ? [...ours, ...interiorAdds(ctx, ['room', 'light', 'crew']).map((e, i) => (i === 0 ? { ...e, separator: true } : e))] : interiorAdds(ctx, ['shape', 'joint']) };
  }
  /** At the end of the Object menu, for the picked parts: the room's actions for its own walls and floor, else the placing of things. */
  private adds(): ReturnType<typeof interiorAdds> {
    const { ctx } = this;
    if (ctx.view.edit.on || !ctx.selection.ids.length) return [];
    if (pickedThings(this.d).length) return interiorAdds(ctx, ['contents']);
    const { design, companion } = ctx.session.host;
    return roomsOfParts(design, companion.rooms, ctx.selection.ids).length ? interiorAdds(ctx, ['room', 'light']) : [];
  }

  /** Shift+A. */
  private openMenu(px: Px, places: Parameters<typeof interiorChoices>[0], adds = false): void {
    const { actions, view } = this.ctx;
    // With what can stand in a room: first in Furnish, and in the other jobs after what makes rooms.
    const furnish = this.ctx.jobs.interior.now === 'furnish';
    const parts = !adds ? [] : ADD_ENTRIES.map((e, i) => {
      const can = actions.available(e.action, view.mode);
      return { id: e.action, label: TEXT.actions[e.action], enabled: can === true, ...(typeof can === 'string' ? { why: can } : {}), separator: (i === 0 && !furnish) || e.action === 'tool.loft' || e.action === 'add.asMesh', ...(e.action === 'add.asMesh' && asMeshNow(this.ctx.session.host) ? { current: true } : {}) };
    });
    const rooms = interiorChoices(places).map((c, i) => (i === 0 && furnish && parts.length ? { ...c, separator: true } : c));
    menu.show(view.element, px, TEXT.menu.interior, furnish ? [...parts, ...rooms] : [...rooms, ...parts], (c) => void actions.run(c.id, view.mode, px));
  }
}

let tab: InteriorTab | null = null;

export const interiorWorkspace: Workspace = {
  id: 'interior',
  title: TEXT.interior.tab,
  mount(parent, ctx) {
    interiorWorkspace.unmount();
    tab = new InteriorTab(ctx);
    parent.append(tab.element);
  },
  unmount() {
    tab?.dispose();
    tab = null;
  },
};
