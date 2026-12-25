// SPDX-License-Identifier: MIT
// Weapons in Systems, with one turret picked: where it can shoot and what of its own ship is in the way. The map is worked
// out in a thread of its own (host.sweep), a coarse one first. Pointing at a cell turns the gun there in the view and
// outlines the part it meets; that shows only, and changes nothing. After an edit the map says it is out of date and
// offers to run again. Every number comes from core (turretInfo, turretPose, the sweep).
import * as api from '@drydock-soh/core/api';
import { questions } from '../../shared/questions';
import type { SweepStateName } from '../../shared/doc-protocol';
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../document';
import type { WorkspaceContext } from '../workspaces';
import { rowLabel } from '../view/picking';
import { rowOf } from '../view/part-rows';
import { placedRuns, type StateDrawing } from '../view/ship-scene';
import { el, setText, syncChildren } from './dom';
import { SweepMap, type Cell } from './sweep-map';

/** The owner of the view's preview of the turned gun (ShipScene.setStatePreview). */
const PREVIEW = 'sweep';

/** The ship's side nearest to a direction. */
export function wayOf([x, y, z]: api.Vec3): api.ShipWay {
  const [ax, ay, az] = [Math.abs(x), Math.abs(y), Math.abs(z)];
  if (ay >= ax && ay >= az) return y >= 0 ? 'forward' : 'aft';
  return ax >= az ? (x >= 0 ? 'starboard' : 'port') : z >= 0 ? 'up' : 'down';
}

type Status = 'idle' | 'running' | 'done' | 'stopped' | 'old' | 'failed';

/** A map is started once a turret has stayed selected this long, ms: each one takes a copy of the whole design to its own thread. */
const SETTLE_MS = 500;

export class TurretView {
  readonly element: HTMLElement;
  private readonly state = el('select', 'sweep-state');
  private readonly stopBtn = el('button', 'sweep-stop', TEXT.turretMap.stop);
  private readonly runBtn = el('button', 'sweep-run', TEXT.turretMap.run);
  private readonly statusLine = el('p', 'sweep-status');
  private readonly map = new SweepMap((c) => this.pointAt(c));
  private readonly cellLine = el('p', 'sweep-cell');
  private readonly player = el('p', 'sweep-player');
  private readonly crew = el('p', 'sweep-crew');
  private readonly blockHead = el('h4', '', TEXT.turretMap.blockersHead);
  private readonly blockList = el('div', 'sweep-blockers');
  private readonly results = el('div', 'sweep-results');

  private id: number | null = null;
  private status: Status = 'idle';
  private why = '';
  private sweep: api.TurretSweep | null = null;
  /** The design the map was asked for: another one puts the map out of date. */
  private asked: api.Design | null = null;
  private run: { stop(): void } | null = null;
  private waiting: ReturnType<typeof setTimeout> | null = null;
  private token = 0;
  private axis: api.Vec3 = [0, 0, 1];
  /** The turret's drawing as stored, made when the gun is first turned. */
  private drawing: StateDrawing | null = null;
  private posed: number | null = null;

  constructor(private readonly ctx: WorkspaceContext) {
    const t = TEXT.turretMap;
    this.element = el('section', 'turret-map');
    this.element.hidden = true;
    for (const name of ['flight', 'landed', 'stored'] as const) {
      const o = el('option', '', t.states[name]);
      o.value = name;
      this.state.append(o);
    }
    this.state.addEventListener('change', () => this.start());
    this.stopBtn.type = this.runBtn.type = 'button';
    this.stopBtn.addEventListener('click', () => this.stop());
    this.runBtn.addEventListener('click', () => this.start());
    const label = el('label', 'sweep-state-row');
    label.title = t.stateTip;
    label.append(el('span', '', t.stateLabel), this.state);
    const controls = el('div', 'sweep-controls');
    controls.append(label, this.stopBtn, this.runBtn);
    this.statusLine.setAttribute('role', 'status');
    this.cellLine.setAttribute('aria-live', 'polite');
    this.results.append(this.map.element, this.cellLine, this.player, this.crew, this.blockHead, this.blockList, el('p', 'detail', t.note));
    this.element.append(el('h3', '', t.head), controls, this.statusLine, this.results);
  }

  private get host(): DocumentHost {
    return this.ctx.session.host;
  }

  /** The selection is `ids`: the map is there while it is one turret. */
  show(ids: readonly number[]): void {
    const id = ids.length === 1 && rowOf(this.host.design, ids[0]!)?.type === api.PART_TYPES.Turret ? ids[0]! : null;
    if (id === this.id) return;
    this.reset();
    if (id === null) return;
    this.id = id;
    this.element.hidden = false;
    this.asked = this.host.design;
    this.status = 'running';
    this.waiting = setTimeout(() => this.start(), SETTLE_MS);
    this.draw();
  }

  /** The design took a step, or another was opened. */
  changed(): void {
    if (this.id === null || this.host.design === this.asked) return;
    if (rowOf(this.host.design, this.id)?.type !== api.PART_TYPES.Turret) return this.reset();
    if (this.status === 'old') return;
    this.halt();
    this.map.release();
    this.unpose();
    this.status = 'old';
    this.draw();
  }

  /** Lets go of the turret: the run ends and the view shows the ship as it is. */
  reset(): void {
    this.halt();
    this.unpose();
    this.map.clear();
    this.id = null;
    this.asked = null;
    this.sweep = null;
    this.status = 'idle';
    this.element.hidden = true;
  }

  dispose(): void {
    this.reset();
  }

  private halt(): void {
    if (this.waiting !== null) clearTimeout(this.waiting);
    this.waiting = null;
    this.token++;
    this.run?.stop();
    this.run = null;
  }

  private stop(): void {
    this.halt();
    this.status = 'stopped';
    this.draw();
  }

  private start(): void {
    const id = this.id;
    if (id === null) return;
    this.halt();
    this.map.clear();
    this.unpose();
    this.sweep = null;
    const host = this.host;
    this.asked = host.design;
    this.status = 'failed';
    try {
      const info = api.turretInfo(host.design, host.companion, id);
      if (info.facts.problem !== null) this.why = info.facts.problem;
      else {
        this.axis = info.points.baseAxis;
        this.status = 'running';
      }
    } catch (e) {
      this.why = e instanceof Error ? e.message : String(e);
    }
    if (this.status !== 'running') return this.draw();
    const token = ++this.token;
    const run = host.sweep(id, this.state.value as SweepStateName, (s) => {
      if (token === this.token) this.take(s);
    });
    this.run = run;
    void run.end.then((a) => {
      if (token !== this.token) return;
      this.run = null;
      if (a.ok) {
        this.status = 'done';
        this.take(a.sweep);
      } else {
        this.status = 'refused' in a ? 'failed' : 'old';
        this.why = 'refused' in a ? a.refused : '';
        this.draw();
      }
    });
    this.draw();
  }

  /** A map came, coarse or fine. */
  private take(s: api.TurretSweep): void {
    this.sweep = s;
    const d = this.host.design;
    const id = this.id!;
    const dirAt = (turn: number, tilt: number): api.Vec3 | null => api.turretPose(d, id, { turn, tilt }).muzzle?.dir ?? null;
    // Turning keeps how far the gun leans to the mount's side, so a row is wholly on one side.
    const crewRows = Array.from({ length: s.tilts }, (_, j) => {
      const dir = dirAt(0, api.sweepPose(s, 0, j).tilt);
      return dir !== null && dir[0] * this.axis[0] + dir[1] * this.axis[1] + dir[2] * this.axis[2] >= -1e-6;
    });
    const t = TEXT.turretMap;
    const turns = [Math.PI, Math.PI / 2, 0, -Math.PI / 2, -Math.PI].map((turn) => {
      const dir = dirAt(turn, 0);
      return dir ? t.ways[wayOf(dir)] : '';
    });
    this.map.ticks(turns, [t.tiltTick(90), t.tiltTick(0), t.tiltTick(-90)]);
    this.map.draw(s, crewRows);
    this.draw();
    this.pointAt(this.map.pointed);
  }

  private nameOf(part: number): string {
    const p = rowOf(this.host.design, part);
    return p ? rowLabel(p, this.host.companion) : TEXT.turretMap.gone;
  }

  private draw(): void {
    const t = TEXT.turretMap;
    const s = this.sweep;
    const status =
      this.status === 'running' ? (s ? t.refining : t.working)
      : this.status === 'stopped' ? (s ? t.stoppedCoarse : t.stopped)
      : this.status === 'old' ? t.old
      : this.status === 'failed' ? this.why
      : '';
    setText(this.statusLine, status);
    this.statusLine.hidden = status === '';
    this.stopBtn.hidden = this.status !== 'running';
    this.runBtn.hidden = this.status === 'running';
    this.results.hidden = s === null;
    this.results.classList.toggle('old', this.status === 'old');
    if (!s) return;
    const percent = (share: number): string => (share > 0 && share < 0.01 ? t.underOne : t.percent(String(Math.round(share * 100))));
    setText(this.player, t.player(percent(s.player.clear), percent(s.player.hits)));
    setText(this.crew, s.crew.clear + s.crew.stopped > 0 ? t.crew(percent(s.crew.clear)) : t.crewNever);
    // A map out of date may name parts that are gone or renumbered: its list stays as it was drawn.
    if (this.status === 'old') return;
    const rows = s.blockers.map((b) => {
      const row = el('button', 'sweep-blocker', t.blocker(this.nameOf(b.part), percent(b.share)));
      row.type = 'button';
      row.title = t.blockerTip;
      const on = (): void => this.outline(b.part);
      const off = (): void => this.outline(null);
      row.addEventListener('pointerenter', on);
      row.addEventListener('focus', on);
      row.addEventListener('pointerleave', off);
      row.addEventListener('blur', off);
      return row;
    });
    this.blockHead.textContent = rows.length ? t.blockersHead : t.blockersNone;
    syncChildren(this.blockList, rows);
  }

  // ------------------------------------------------------------------ the gun in the view

  /** Turns the gun to cell `c` of the map and outlines what it meets there; null puts both back. */
  private pointAt(c: Cell | null): void {
    const s = this.sweep;
    const id = this.id;
    if (!c || !s || id === null || this.status === 'old') {
      this.unpose();
      return;
    }
    const d = this.host.design;
    const at = api.sweepPose(s, c.turn, c.tilt);
    const pose = api.turretPose(d, id, at);
    this.drawing ??= questions.drawPart({ design: d, companion: api.EMPTY_COMPANION }, id);
    if (this.drawing) {
      this.ctx.view.scene.setStatePreview(id, placedRuns(this.drawing, pose.starts, pose.matrices), PREVIEW);
      this.posed = id;
    }
    const i = c.tilt * s.turns + c.turn;
    const part = s.parts[i]!;
    this.outline(part >= 0 ? part : null, false);
    const t = TEXT.turretMap;
    const cell = s.cells[i]!;
    const what = cell === 0 ? t.cellClear : cell === 1 ? t.cellHits(this.nameOf(part), String(Math.round(s.far[i]!))) : t.cellHeld(part >= 0 ? this.nameOf(part) : null);
    const deg = (rad: number): number => Math.round((rad * 180) / Math.PI);
    const way = pose.muzzle ? t.ways[wayOf(pose.muzzle.dir)] : '';
    setText(this.cellLine, t.cell(t.turnWords(deg(at.turn)), t.tiltWords(deg(at.tilt)), way, what));
    this.ctx.view.viewport.invalidate();
  }

  /** Outlines `part` alone; null gives the outline back to the selection, or with `back` false to nothing. */
  private outline(part: number | null, back = true): void {
    const v = this.ctx.view.viewport;
    if (part !== null) v.setHighlight([part], part);
    else if (back) v.setHighlight(this.ctx.selection.whole, this.ctx.selection.active);
    else v.setHighlight([], null);
  }

  private unpose(): void {
    setText(this.cellLine, TEXT.turretMap.cellHint);
    if (this.posed === null) return;
    this.ctx.view.scene.setStatePreview(this.posed, null, PREVIEW);
    this.posed = null;
    this.drawing = null;
    this.outline(null);
    this.ctx.view.viewport.invalidate();
  }
}
