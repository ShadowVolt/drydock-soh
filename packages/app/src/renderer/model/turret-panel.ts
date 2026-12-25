// SPDX-License-Identifier: MIT
// Turret › Make Turret's and Turret › Edit Turret's panel in the tool slot. Making: it says which part is the base and
// which the gun, what Drydock proposes for where they turn and fire (all of it drawn and dragged in the view) and what
// changes for the ship; Make Turret is one undo step through api.makeTurret, and every change of the parts or points
// after it makes that step again, as the gear panel does. Once made, or opened on a turret: the points, which way the
// gun points once somebody sits down, the gunner, the pieces in and out, and the frames the game never shows, each
// change one step. Turning the gun in the view changes nothing.
//
// Prior art: Blender's Adjust Last Operation panel; an Unreal turret plugin's yaw pivot, pitch pivot and muzzle, marked
// on the model.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { Units } from '../../shared/ipc';
import { parseLength } from '../units';
import { commitEditsOrReport, reportRefusal, type WorkspaceContext } from '../workspaces';
import { partsInWords } from '../view/part-names';
import { rowLabel } from '../view/picking';
import { partRows, rowOf } from '../view/part-rows';
import type { TurretTaken, TurretView } from '../view/turret-drag';
import { AddRun, type RunHost } from './add-panel';
import { panelLength } from './add-shapes';
import { button, el, line, row, segments, select } from './gear-panel';
import { isTurretLeaf } from './turret-selection';

// ------------------------------------------------------------------ the values

/** The make's values: the parts, which of them are the gun, and the points once the user changed any. */
export type TurretValues = {
  readonly ids: readonly number[];
  readonly gun: readonly number[];
  readonly points: api.TurretPointsChange | null;
};

export const baseOf = (v: Pick<TurretValues, 'ids' | 'gun'>): number[] => v.ids.filter((id) => !v.gun.includes(id));

/** makeTurret's options for `v`: the points are left to core until the user changed one. */
export const makeOptions = (v: TurretValues): api.MakeTurretOptions => ({ gun: v.gun, ...(v.points ? { points: v.points } : {}) });

/** All of `points` as a change; a gun axis that couldn't be worked out is left for core to say. */
export function wholeChange(points: api.TurretPoints): api.TurretPointsChange {
  const { gunAxis, ...rest } = points;
  return gunAxis === null ? rest : { ...rest, gunAxis };
}

/** Directions this near each other (cosine) are the same one. */
const SAME_WAY = 0.999;

/**
 * Where the gun turns when somebody takes the gunner's place, in words; '' while its shots can't be worked out. The ways
 * are core's own, so a turret hung below, one drawn aft and a mirrored one read as they are drawn.
 */
export function turnWords(info: Pick<api.TurretInfo, 'drawn' | 'manned'>, seated: boolean): string {
  const t = TEXT.turret;
  const { drawn, manned } = info;
  if (!drawn) return '';
  if (!manned) return t.nobody;
  const near = drawn.dir[0] * manned.dir[0] + drawn.dir[1] * manned.dir[1] + drawn.dir[2] * manned.dir[2];
  if (near > SAME_WAY) return t.turnsStay(t.ways.at[manned.way], seated);
  return drawn.way === manned.way ? t.turnsLittle(t.ways.at[manned.way], seated) : t.turnsTo(t.ways.to[manned.way], seated);
}

// ------------------------------------------------------------------ the panel

export type TurretTarget =
  | { readonly kind: 'make'; readonly ids: readonly number[]; readonly defaults: api.TurretDefaults }
  | { readonly kind: 'edit'; readonly id: number };

export interface TurretPanelHost {
  readonly ctx: Pick<WorkspaceContext, 'session' | 'selection' | 'units' | 'status' | 'view'>;
  readonly view: TurretView | null;
  /** Closes the panel. */
  close(): void;
}

const POSTURES: readonly api.TurretPosture[] = ['Sit', 'Sit Stationary', 'Stand', 'Stand Stationary'];

/** What the checks say of turret `id`, each once, with the turret called as the parts list calls it. */
export function turretProblems(d: api.Design, c: api.Companion, id: number, problems: readonly api.Problem[]): string[] {
  const own = problems.filter((p) => p.id.startsWith('turret-') && p.parts.includes(id))
    // The panel says these already, in core's own words.
    .filter((p) => p.id !== 'turret-unused-frames' && p.id !== 'turret-shots-unknown');
  return [...new Set(own.map((p) => partsInWords(d, c, p.title)))];
}

export class TurretPanel {
  readonly element: HTMLElement;
  private readonly title = el('div', 'tool-title');
  private readonly body = el('div', 'gear-section');
  private turret: number | null = null;
  private run: AddRun<TurretValues> | null = null;
  private draft: TurretValues;
  /** Before the turret is made: its points as shown. */
  private points: api.TurretPoints | null = null;
  private defaults: api.TurretDefaults | null = null;
  /** The turn and tilt shown, radians; `following`: the Manned choice, which stays through steps. */
  private turn = 0;
  private tilt = 0;
  private following = false;
  private stopPick: (() => void) | null = null;
  private readonly offs: (() => void)[] = [];
  private gone = false;

  private readonly taken: TurretTaken = {
    changed: (change) => this.changePoints(change),
    posed: (turn, tilt) => {
      this.turn = turn;
      this.tilt = tilt;
      this.following = false;
      this.render();
    },
  };

  constructor(private readonly h: TurretPanelHost, target: TurretTarget) {
    this.element = el('div', 'gear-panel turret-panel');
    this.element.id = 'tool-panel';
    this.element.dataset.panel = 'turret';
    this.element.append(this.title, this.body);
    if (target.kind === 'make') {
      this.defaults = target.defaults;
      this.points = target.defaults.points;
      this.draft = { ids: target.ids, gun: target.defaults.gun, points: null };
    } else {
      this.turret = target.id;
      this.draft = { ids: [], gun: [], points: null };
    }
    const { ctx } = h;
    const host = ctx.session.host;
    this.offs.push(
      host.onChange(() => queueMicrotask(() => this.stepped())),
      host.onChecks(() => this.render()),
      ctx.selection.onChange(() => this.render()),
      ctx.view.onUnits(() => this.render()),
      ctx.view.steps.onCaughtUp(() => this.render()),
    );
    this.render();
  }

  dispose(): void {
    if (this.gone) return;
    this.gone = true;
    for (const off of this.offs) off();
    this.stopPick?.();
    this.h.view?.clear();
    this.run?.close();
    this.element.remove();
  }

  // -------------------------------------------------------------- steps

  private async make(): Promise<void> {
    const host = this.h.ctx.session.host as unknown as RunHost;
    const run: AddRun<TurretValues> = new AddRun<TurretValues>(
      host,
      {
        label: () => TEXT.turret.makeStep,
        edits: (v) => api.handEdits([api.makeTurret(baseOf(v), makeOptions(v))], host.companion),
        adjust: (_was, _key, value) => value as TurretValues,
      },
      this.draft,
      {
        closed: () => {
          if (this.run !== run) return;
          this.draft = run.values;
          this.run = null;
          this.render();
        },
        took: (change) => this.took(change),
      },
    );
    this.run = run;
    try {
      if (!(await run.start())) return this.h.close();
    } catch (err) {
      this.run = null;
      reportRefusal(err, this.h.ctx.status);
    }
    this.render();
  }

  private took(change: api.ChangeEvent): void {
    if (change.kind === 'companion') return;
    const d = this.h.ctx.session.host.design;
    // An amend may give the turret another id.
    const made = [...(change.added ?? []), ...(change.changed ?? [])].find((id) => rowOf(d, id)?.type === api.PART_TYPES.Turret);
    if (made !== undefined) {
      this.turret = made;
      this.h.ctx.selection.set([made]);
    }
    const notes = change.notes ?? [];
    if (notes.length) this.h.ctx.status(notes.join(' '), 'note');
    this.render();
  }

  /** After any step: a turret that is gone closes the panel, and the gun is drawn as the new design has it. */
  private stepped(): void {
    if (this.gone) return;
    if (this.turret !== null && rowOf(this.h.ctx.session.host.design, this.turret)?.type !== api.PART_TYPES.Turret) return this.h.close();
    if (!this.following) this.turn = this.tilt = 0;
    if (this.turret === null && !this.run) return this.repropose();
    this.render();
  }

  /** Before Make, the points follow the picked parts. Those the user changed were set against the parts as they were. */
  private repropose(): void {
    const { design, companion } = this.h.ctx.session.host;
    if (this.draft.ids.some((id) => !rowOf(design, id))) return this.h.close();
    try {
      const next = api.turretDefaults(design, companion, this.draft.ids, this.draft.gun);
      const moved = JSON.stringify(next.points) !== JSON.stringify(this.defaults?.points);
      this.defaults = next;
      if (moved) {
        if (this.draft.points) this.h.ctx.status(TEXT.turret.reproposed, 'note');
        this.points = next.points;
        this.draft = { ...this.draft, points: null };
      }
    } catch (err) {
      reportRefusal(err, this.h.ctx.status);
    }
    this.render();
  }

  private async step(label: string, edit: () => api.Edit, after?: (added: readonly number[]) => void): Promise<void> {
    const host = this.h.ctx.session.host;
    const before = new Set(partRows(host.design).map((p) => p.id));
    if (await commitEditsOrReport(host, label, () => api.handEdits([edit()], host.companion), this.h.ctx.status)) return;
    if (this.gone || this.h.ctx.session.host !== host) return;
    after?.(partRows(host.design).map((p) => p.id).filter((id) => !before.has(id)));
  }

  private changePoints(change: api.TurretPointsChange): void {
    if (this.gone) return;
    const now = this.current();
    if (!now) return;
    const id = this.turret;
    if (id !== null && !this.run?.open) return void this.step(TEXT.turret.editStep, () => api.setTurretPoints(id, change));
    let next: api.TurretPoints;
    try {
      next = api.changedTurretPoints(now, change);
    } catch (err) {
      return reportRefusal(err, this.h.ctx.status);
    }
    this.points = next;
    this.changeValues({ points: wholeChange(next) });
  }

  private changeValues(patch: Partial<TurretValues>): void {
    const run = this.run;
    const next = { ...(run?.values ?? this.draft), ...patch };
    if (run?.open) void run.set('all', next).then(() => this.render());
    else this.draft = next;
    this.render();
  }

  private setGun(gun: readonly number[]): void {
    const { design, companion } = this.h.ctx.session.host;
    // Before the step, the points are proposed again for these parts; a made turret is amended, and core proposes them.
    if (this.turret === null) {
      try {
        this.defaults = api.turretDefaults(design, companion, this.draft.ids, gun);
        this.points = this.defaults.points;
      } catch (err) {
        return reportRefusal(err, this.h.ctx.status);
      }
    }
    this.changeValues({ gun, points: null });
  }

  // -------------------------------------------------------------- what is shown

  /** turretInfo as last asked: a drag of the ring draws the panel again at every move, on the same design. */
  private asked: { design: api.Design; companion: api.Companion; id: number; info: api.TurretInfo } | null = null;

  private info(): api.TurretInfo | null {
    const { design, companion } = this.h.ctx.session.host;
    const id = this.turret;
    if (id === null || rowOf(design, id)?.type !== api.PART_TYPES.Turret) return null;
    const was = this.asked;
    if (was && was.design === design && was.companion === companion && was.id === id) return was.info;
    try {
      const info = api.turretInfo(design, companion, id);
      this.asked = { design, companion, id, info };
      return info;
    } catch (err) {
      reportRefusal(err, this.h.ctx.status);
      return null;
    }
  }

  private current(info: api.TurretInfo | null = this.info()): api.TurretPoints | null {
    return this.turret === null ? this.points : (info?.points ?? null);
  }

  private pose(turn: number, tilt: number, following = false): void {
    this.turn = turn;
    this.tilt = tilt;
    this.following = following;
    this.render();
  }

  /** A pick or a placing works on the turret as drawn. */
  private startPick(start: () => () => void): void {
    this.stopPick?.();
    this.pose(0, 0);
    this.stopPick = start();
  }

  private render(): void {
    if (this.gone) return;
    const f = document.activeElement;
    const keep = f instanceof HTMLInputElement && this.element.contains(f) && f.type === 'text' ? { path: f.dataset.path, value: f.value, start: f.selectionStart, end: f.selectionEnd } : null;
    const t = TEXT.turret;
    const info = this.info();
    if (this.following) this.turn = info?.manned?.turn ?? 0;
    this.title.textContent = this.defaults ? t.makeTitle : t.editTitle;
    const points = this.current(info);
    const out: HTMLElement[] = [];
    if (this.run?.refusal) out.push(line(this.run.refusal.say(this.h.ctx.units()), 'problem', 'refusal'));
    if (this.turret === null || this.run?.open) out.push(...this.parts());
    if (this.turret === null) out.push(...this.changes());
    if (info) out.push(...this.ways(info));
    if (info) out.push(...this.gunner(info));
    if (points) out.push(...this.pointRows(points));
    if (info) out.push(...this.pieces(info), ...this.extras(info));
    this.body.replaceChildren(...out);
    if (keep?.path !== undefined) {
      const again = this.element.querySelector<HTMLInputElement>(`input[data-path="${CSS.escape(keep.path)}"]`);
      if (again) {
        again.focus();
        again.value = keep.value;
        again.setSelectionRange(keep.start, keep.end);
      }
    }
    if (!points) return this.h.view?.clear();
    const values = this.run?.values ?? this.draft;
    this.h.view?.show(
      {
        id: this.turret,
        parts: { base: baseOf(values), gun: values.gun },
        points,
        gunner: info?.screen ? info.gunner.at : null,
        screen: info?.screen ?? null,
        turn: this.turn,
        tilt: this.tilt,
      },
      this.taken,
    );
  }

  private names(ids: readonly number[]): string {
    const { design, companion } = this.h.ctx.session.host;
    return ids.map((id) => (rowOf(design, id) ? rowLabel(rowOf(design, id)!, companion) : String(id))).join('; ');
  }

  /** The names of the picked parts, read while they were there. */
  private readonly partNames = new Map<number, string>();

  private parts(): HTMLElement[] {
    const t = TEXT.turret;
    const v = this.run?.values ?? this.draft;
    const out: HTMLElement[] = [el('h3', '', t.partsTitle), line(t.partsLine)];
    for (const id of v.ids) {
      if (rowOf(this.h.ctx.session.host.design, id) && this.turret === null) this.partNames.set(id, this.names([id]));
      const seg = segments(v.gun.includes(id) ? 'gun' : 'base', [['base', t.baseWord], ['gun', t.gunWord]], (to) =>
        this.setGun(to === 'gun' ? [...v.gun, id] : v.gun.filter((x) => x !== id)),
      );
      out.push(row(this.partNames.get(id) ?? String(id), t.partsLine, seg));
    }
    if (v.ids.length > 1) {
      const swap = button(t.swap, t.swapTip, () => this.setGun(baseOf(v)));
      swap.dataset.turret = 'swap';
      swap.disabled = v.gun.length === 0;
      out.push(swap);
    }
    if (v.gun.length === 0) out.push(line(t.noGun));
    if (baseOf(v).length === 0) out.push(line(t.needsBase, 'problem', 'base'));
    return out;
  }

  private changes(): HTMLElement[] {
    const t = TEXT.turret;
    const d = this.defaults;
    if (!d) return [];
    const out: HTMLElement[] = [el('h3', '', t.changesTitle)];
    const { volumeBefore: before, volumeAfter: after } = d;
    const n = (v: number): string => Math.round(v).toLocaleString('en-US');
    if (before !== null && after !== null && after < before) out.push(line(t.volume(n(before), n(after)), 'note', 'volume'));
    if (d.unlinked.length) out.push(line(t.unlinked(this.names(d.unlinked))));
    const go = button(t.makeButton, t.makeTip, () => void this.make(), 'primary');
    go.dataset.turret = 'make';
    go.disabled = this.run !== null || baseOf(this.draft).length === 0 || this.points?.gunAxis === null;
    out.push(go);
    return out;
  }

  private ways(info: api.TurretInfo): HTMLElement[] {
    const t = TEXT.turret;
    const out: HTMLElement[] = [el('h3', '', t.turnsTitle)];
    if (info.facts.problem) out.push(line(info.facts.problem, 'problem', 'facts'));
    const words = turnWords(info, /^Sit/.test(info.gunner.posture ?? 'Sit'));
    if (words) out.push(line(words, 'note', 'turns'));
    if (info.facts.viewUpsideDown) out.push(line(t.viewUpsideDown));
    const manned = info.manned;
    if (manned) {
      const now = this.tilt !== 0 ? '' : this.following ? 'manned' : this.turn === 0 ? 'unmanned' : '';
      out.push(segments(now, [['unmanned', t.unmanned], ['manned', t.manned]], (v) => this.pose(v === 'manned' ? manned.turn : 0, 0, v === 'manned')));
    }
    out.push(line(t.ringLine));
    const deg = (rad: number): string => String(Math.round((rad * 180) / Math.PI));
    if (this.turn !== 0 || this.tilt !== 0) out.push(line(t.pose(deg(this.turn), deg(this.tilt)), 'note', 'pose'));
    return out;
  }

  private gunner(info: api.TurretInfo): HTMLElement[] {
    const t = TEXT.turret;
    const id = this.turret!;
    const out: HTMLElement[] = [el('h3', '', t.gunnerTitle)];
    const place = button(t.placeGunner, t.placeGunnerTip, () => {
      const view = this.h.view!;
      this.startPick(() =>
        view.place((at) => {
          this.stopPick = null;
          if (at && !this.gone) void this.step(t.gunnerStep, () => api.setTurretGunner(id, { on: at }));
        }),
      );
    });
    place.dataset.turret = 'place';
    place.disabled = !this.h.view;
    out.push(place);
    const posture = info.gunner.posture ?? 'Sit';
    const choices = POSTURES.includes(posture) ? POSTURES : [...POSTURES, posture];
    out.push(row(t.posture, t.postureTip, select('posture', posture, choices.map((p) => [p, t.postures[p]] as const), (v) => void this.step(t.editStep, () => api.setTurretGunner(id, { posture: v as api.TurretPosture })))));
    if (info.screen && !info.gunner.facesScreen) out.push(button(t.faceScreen, t.faceScreen, () => void this.step(t.editStep, () => api.setTurretGunner(id, { facing: 'screen' }))));
    if (info.screen) out.push(line(t.gunnerLine));
    return out;
  }

  private pointRows(p: api.TurretPoints): HTMLElement[] {
    const t = TEXT.turret;
    const view = this.h.view;
    const pick = (word: string, tip: string, what: 'base' | 'gun' | 'muzzle'): HTMLElement => {
      const b = button(word, tip, () =>
        this.startPick(() =>
          view!.pick(what, () => {
            this.stopPick = null;
          }),
        ),
      );
      b.dataset.turret = `pick-${what}`;
      b.disabled = !view;
      return b;
    };
    const out: HTMLElement[] = [el('h3', '', t.pointsTitle), line(t.pointsLine)];
    out.push(row(t.basePivot, t.basePivotTip, this.vector('basePivot', p.basePivot, true, (basePivot) => this.changePoints({ basePivot }))));
    out.push(row(t.baseAxis, t.baseAxisTip, this.vector('baseAxis', p.baseAxis, false, (baseAxis) => this.changePoints({ baseAxis }))));
    out.push(pick(t.pickBase, t.pickBaseTip, 'base'));
    out.push(row(t.gunPivot, t.gunPivotTip, this.vector('gunPivot', p.gunPivot, true, (gunPivot) => this.changePoints({ gunPivot }))));
    out.push(row(t.gunAxis, t.gunAxisTip, this.vector('gunAxis', p.gunAxis ?? [0, 0, 0], false, (gunAxis) => this.changePoints({ gunAxis }))));
    if (p.gunAxis === null) out.push(line(t.noGunAxis, 'problem', 'gun-axis'));
    const buttons = el('div', 'gear-buttons');
    buttons.append(pick(t.pickGun, t.pickGunTip, 'gun'), button(t.autoAxis, t.autoAxisTip, () => this.changePoints({ gunAxis: null })));
    out.push(buttons);
    out.push(row(t.muzzle, t.muzzleTip, this.vector('muzzle', p.barrel.muzzle, true, (muzzle) => this.changePoints({ barrel: { muzzle } }))));
    out.push(row(t.barrel, t.barrelTip, this.vector('barrel', p.barrel.dir, false, (dir) => this.changePoints({ barrel: { dir } }))));
    out.push(pick(t.pickMuzzle, t.pickMuzzleTip, 'muzzle'));
    if (p.sight) {
      out.push(row(t.sight, t.sightTip, this.vector('sight', p.sight, true, (sight) => this.changePoints({ sight }))));
      out.push(button(t.sightReset, t.sightTip, () => this.changePoints({ sight: null })));
    } else {
      // A stored place starts at the muzzle and then stays where it is.
      out.push(row(t.sight, t.sightTip, el('span', '', t.sightMuzzle)));
      out.push(button(t.sightOwn, t.sightTip, () => this.changePoints({ sight: p.barrel.muzzle })));
    }
    return out;
  }

  private pieces(info: api.TurretInfo): HTMLElement[] {
    const t = TEXT.turret;
    const id = this.turret!;
    const { design } = this.h.ctx.session.host;
    const add = this.h.ctx.selection.ids.filter((x) => x !== id && isTurretLeaf(design, x));
    const out: HTMLElement[] = [el('h3', '', t.piecesTitle)];
    for (const piece of ['base', 'gun'] as const) {
      const word = piece === 'base' ? t.baseWord : t.gunWord;
      const faces = info.pieces[piece];
      out.push(line(faces === null ? t.pieceNone(word) : faces === 0 ? t.pieceOut(word) : t.faces(word, faces)));
      const buttons = el('div', 'gear-buttons');
      const takeOut = button(piece === 'base' ? t.takeOutBase : t.takeOutGun, TEXT.keymap[piece === 'base' ? 'turret.takeOutBase' : 'turret.takeOutGun'].what, () =>
        void this.step(t.takeOutStep[piece], () => api.takeOutTurretPiece(id, piece), (added) => {
          if (added.length) this.h.ctx.selection.set([...added]);
          this.h.ctx.status(t.outStatus, 'note');
        }),
      );
      takeOut.disabled = !faces;
      buttons.append(takeOut);
      if (add.length) buttons.append(button(t.useSelected(word), TEXT.keymap[piece === 'base' ? 'turret.useAsBase' : 'turret.useAsGun'].what, () => void this.step(t.useAsStep[piece], () => api.useAsTurretPiece(id, piece, add), () => this.h.ctx.selection.set([id]))));
      out.push(buttons);
    }
    if (!add.length) out.push(line(t.addHint));
    return out;
  }

  /** The module, the frames the game never shows, and the checks' lines. */
  private extras(info: api.TurretInfo): HTMLElement[] {
    const t = TEXT.turret;
    const id = this.turret!;
    const module = info.facts.module === null ? null : api.moduleInfo(info.facts.module);
    const out: HTMLElement[] = [line(module ? t.module(module.name) : t.noModule, 'note', 'module')];
    if (info.frames.count > 0) {
      const size = `${(info.frames.bytes / 1024 ** 2).toFixed(2)} MB`;
      out.push(line(t.frames(info.frames.count, size), 'note', 'frames'), line(t.framesKept));
      out.push(button(t.dropFrames, t.dropFramesTip, () => void this.step(t.framesStep, () => api.clearTurretFrames(id))));
    }
    const { host } = this.h.ctx.session;
    out.push(...turretProblems(host.design, host.companion, id, host.checks.result?.problems ?? []).map((title) => line(title, 'problem', 'turret-problem')));
    return out;
  }

  // -------------------------------------------------------------- fields

  /** Three fields, x y z: lengths in the window's unit (`length`), else plain numbers. Enter or leaving one commits it. */
  private vector(path: string, v: api.Vec3, length: boolean, set: (v: api.Vec3) => void): HTMLElement {
    const u: Units = this.h.ctx.units();
    const wrap = el('div', 'vec');
    (['x', 'y', 'z'] as const).forEach((axis, i) => {
      const shown = length ? panelLength(v[i]!, u).replace(/\s*[a-z]+$/i, '') : String(Math.round(v[i]! * 1000) / 1000);
      const field = el('label', 'num');
      const input = el('input');
      input.type = 'text';
      input.spellcheck = false;
      input.dataset.path = `${path}.${axis}`;
      input.value = shown;
      input.addEventListener('keydown', (e) => {
        if (e.key !== 'Enter' && e.key !== 'Escape') return;
        e.preventDefault();
        if (e.key === 'Escape') input.value = shown;
        input.blur();
      });
      input.addEventListener('change', () => {
        const typed = input.value.trim();
        if (typed === shown) return;
        const read = length ? parseLength(typed, u) : Number(typed);
        if (read === null || typed === '' || !Number.isFinite(read)) {
          input.value = shown;
          return this.h.ctx.status(length ? TEXT.units.notALength(typed) : TEXT.toolPanel.notANumber(typed), 'problem');
        }
        const next: [number, number, number] = [v[0], v[1], v[2]];
        next[i] = read;
        // Drawn once the focus has moved on, so that the next field keeps it.
        setTimeout(() => set(next), 0);
      });
      field.append(el('span', `ax ax-${axis}`, TEXT.add.axes[axis]), input);
      if (length) field.append(el('span', 'unit', u));
      wrap.append(field);
    });
    return wrap;
  }
}
