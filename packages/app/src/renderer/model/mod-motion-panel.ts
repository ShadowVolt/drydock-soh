// SPDX-License-Identifier: MIT
// Mod Motion panel in the shared tool slot (matching DoorPanel / GearPanel):
// edits `#osm1-anim-...` behaviors on a single selected Mesh or Hull part with
// human-unit speed (`deg/s` for spin, `Hz` for slide/hinge/bob/pulse) and range
// (`deg` for hinge, `ft` for slide/bob, `%` for pulse; hidden for spin), live
// UTF-8 byte budget feedback (127 bytes), and a Trigger Test Bar driving live
// simulated playback via `ModOverlays.setPlayActive` / `setTriggerState`.
import * as api from '@drydock-soh/core/api';
import type { ModAxisValue, ModMotionKind, ModTriggerValue } from '../../shared/mods/protocol';
import type { ModFeatureRegistry } from '../mods/feature-registry';
import {
  formatAnimTag,
  MAX_MOD_GROUP_BYTES,
  parseGroupTags,
  removeBehaviorTag,
  upsertBehaviorTag,
  utf8ByteLength,
  type ParsedAnimTag,
} from '../mods/tag-codec';
import { commitEditsOrReport, type WorkspaceContext } from '../workspaces';
import { rowOf } from '../view/part-rows';
import { button, el, line, row, segments, select } from './gear-panel';

export type ModMotionType = Exclude<ModMotionKind, 'none'>;
export type ModPivot = 'c' | 'lo' | 'hi';

/** Live simulated trigger flags matching `ModOverlays` (`view/mod-overlays.ts`). */
export interface ModTriggerSimState {
  power: boolean;
  alert: boolean;
  ftl: boolean;
  gear: boolean;
  seat: boolean;
  dmg: boolean;
}

/** Structural playback contract matching `ModOverlays` so the panel works decoupled from viewport init order. */
export interface ModMotionPlayback {
  setPlayActive(active: boolean): void;
  isPlayActive(): boolean;
  setTriggerState(partial: Partial<ModTriggerSimState>): void;
  getTriggerState(): ModTriggerSimState;
}

export interface ModMotionValues {
  readonly motion: ModMotionType;
  readonly axis: ModAxisValue;
  /** Human-unit speed: `deg/s` for spin, `Hz` for slide/hinge/bob/pulse. */
  readonly speed: number;
  /** Human-unit range: `deg` for hinge, `ft` for slide/bob, `%` for pulse (unused for spin). */
  readonly range: number;
  readonly trigger: ModTriggerValue;
  readonly pivot: ModPivot;
}

export interface ModMotionPanelHost {
  readonly ctx: Pick<WorkspaceContext, 'session' | 'status'>;
  readonly partId: number;
  readonly registry?: ModFeatureRegistry;
  readonly playback?: ModMotionPlayback | null;
  close(): void;
}

export const DEFAULT_TRIGGER_SIM_STATE: Readonly<ModTriggerSimState> = Object.freeze({
  power: true,
  alert: false,
  ftl: false,
  gear: false,
  seat: false,
  dmg: false,
});

export const MOD_MOTION_OPTIONS: readonly (readonly [ModMotionType, string])[] = Object.freeze([
  ['spin', 'Spin'],
  ['slide', 'Slide'],
  ['hinge', 'Hinge'],
  ['bob', 'Bob'],
  ['pulse', 'Pulse'],
]);

export const MOD_AXIS_OPTIONS: readonly (readonly [ModAxisValue, string])[] = Object.freeze([
  ['x', 'X'],
  ['y', 'Y'],
  ['z', 'Z'],
]);

export const MOD_TRIGGER_OPTIONS: readonly (readonly [ModTriggerValue, string])[] = Object.freeze([
  ['always', 'Always'],
  ['pwr', 'Power On'],
  ['ftl', 'FTL Active'],
  ['alert', 'Red Alert'],
  ['gear', 'Landing Gear'],
  ['seat', 'Seat Occupied'],
  ['dmg', 'Damaged'],
]);

export const MOD_PIVOT_OPTIONS: readonly (readonly [ModPivot, string])[] = Object.freeze([
  ['c', 'Center'],
  ['lo', 'Low End'],
  ['hi', 'High End'],
]);

export const TRIGGER_PILLS: readonly { readonly key: keyof ModTriggerSimState; readonly label: string }[] = Object.freeze([
  { key: 'power', label: 'Power' },
  { key: 'alert', label: 'Alert' },
  { key: 'ftl', label: 'FTL' },
  { key: 'gear', label: 'Gear' },
  { key: 'seat', label: 'Seat' },
  { key: 'dmg', label: 'Damaged' },
]);

export const DEFAULT_MOD_MOTION_VALUES: Readonly<ModMotionValues> = Object.freeze({
  motion: 'spin',
  axis: 'z',
  speed: 60,
  range: 0,
  trigger: 'always',
  pivot: 'c',
});

const clampTagInt = (v: number): number => {
  if (!Number.isFinite(v)) return 0;
  return Math.max(0, Math.min(9999, Math.round(v)));
};

/**
 * Converts a human-unit speed into the integer token encoded by `#osm1-anim-...-s<N>`:
 * - `spin`: `deg/s` (1:1 with `part_fx.cpp`, e.g. `90 deg/s` -> `s90`)
 * - `slide` / `hinge` / `bob` / `pulse`: `Hz` in tenths (e.g. `1.5 Hz` -> `s15`)
 */
export function humanSpeedToTenths(motion: ModMotionType, humanSpeed: number): number {
  if (!Number.isFinite(humanSpeed)) return 0;
  return motion === 'spin' ? clampTagInt(humanSpeed) : clampTagInt(humanSpeed * 10);
}

/**
 * Converts the integer speed token from `#osm1-anim-...-s<N>` back into human units:
 * - `spin`: `deg/s` (1:1)
 * - `slide` / `hinge` / `bob` / `pulse`: `Hz` (tenths divided by 10)
 */
export function tenthsToHumanSpeed(motion: ModMotionType, tenths: number): number {
  if (!Number.isFinite(tenths)) return 0;
  const clamped = clampTagInt(tenths);
  return motion === 'spin' ? clamped : clamped / 10;
}

/**
 * Converts a human-unit range into the integer token encoded by `#osm1-anim-...-r<N>`:
 * - `spin`: unused (returns `0`)
 * - `hinge` (`deg`), `slide` / `bob` (`ft`), `pulse` (`%`): tenths scale (e.g. `45 deg` -> `r450`, `2.5 ft` -> `r25`, `15%` -> `r150`)
 */
export function humanRangeToTenths(motion: ModMotionType, humanRange: number): number {
  if (motion === 'spin' || !Number.isFinite(humanRange)) return 0;
  return clampTagInt(humanRange * 10);
}

/**
 * Converts the integer range token from `#osm1-anim-...-r<N>` back into human units:
 * - `spin`: unused (returns `0`)
 * - `hinge` (`deg`), `slide` / `bob` (`ft`), `pulse` (`%`): tenths divided by 10
 */
export function tenthsToHumanRange(motion: ModMotionType, tenths: number): number {
  if (motion === 'spin' || !Number.isFinite(tenths)) return 0;
  return clampTagInt(tenths) / 10;
}

/** Human-readable unit label for speed. */
export function speedUnitOf(motion: ModMotionType): 'deg/s' | 'Hz' {
  return motion === 'spin' ? 'deg/s' : 'Hz';
}

/** Human-readable unit label for range, or `null` when hidden (`spin`). */
export function rangeUnitOf(motion: ModMotionType): 'deg' | 'ft' | '%' | null {
  switch (motion) {
    case 'spin':
      return null;
    case 'hinge':
      return 'deg';
    case 'slide':
    case 'bob':
      return 'ft';
    case 'pulse':
      return '%';
  }
}

/** Whether the Range control is visible for the given motion kind (`false` for `spin`). */
export function showsRangeForMotion(motion: ModMotionType): boolean {
  return motion !== 'spin';
}

/** Default human-unit speed and range when switching motion kinds. */
export function defaultValuesForMotion(motion: ModMotionType): Pick<ModMotionValues, 'speed' | 'range'> {
  switch (motion) {
    case 'spin':
      return { speed: 60, range: 0 };
    case 'slide':
      return { speed: 0.5, range: 2.0 };
    case 'hinge':
      return { speed: 0.5, range: 45 };
    case 'bob':
      return { speed: 0.4, range: 1.0 };
    case 'pulse':
      return { speed: 1.0, range: 15 };
  }
}

/** Encodes `ModMotionValues` into a valid `#osm1-anim-...` tag using `formatAnimTag`. */
export function valuesToAnimTag(v: ModMotionValues): string {
  const speedTenths = humanSpeedToTenths(v.motion, v.speed);
  const rangeTenths = showsRangeForMotion(v.motion) ? humanRangeToTenths(v.motion, v.range) : undefined;
  return formatAnimTag({
    motion: v.motion,
    axis: v.axis,
    speedTenths,
    ...(rangeTenths !== undefined ? { rangeTenths } : {}),
    trigger: v.trigger,
    pivot: v.pivot,
  });
}

/** Decodes a parsed `#osm1-anim-...` tag into human-unit `ModMotionValues`. */
export function animTagToValues(parsed: ParsedAnimTag | null): ModMotionValues {
  if (!parsed) return { ...DEFAULT_MOD_MOTION_VALUES };
  return {
    motion: parsed.motion,
    axis: parsed.axis,
    speed: tenthsToHumanSpeed(parsed.motion, parsed.speedTenths),
    range: tenthsToHumanRange(parsed.motion, parsed.rangeTenths),
    trigger: parsed.trigger,
    pivot: parsed.pivot,
  };
}

/** Pure toggle helper for Trigger Test Bar pills. */
export function toggleTriggerPill(
  state: ModTriggerSimState,
  key: keyof ModTriggerSimState,
): ModTriggerSimState {
  return { ...state, [key]: !state[key] };
}

/** Checks whether a trigger condition is active under a simulated trigger state. */
export function isAnimTriggerActive(trigger: ModTriggerValue, sim: ModTriggerSimState): boolean {
  switch (trigger) {
    case 'always':
      return true;
    case 'pwr':
      return sim.power;
    case 'alert':
      return sim.alert;
    case 'ftl':
      return sim.ftl;
    case 'gear':
      return sim.gear;
    case 'seat':
      return sim.seat;
    case 'dmg':
      return sim.dmg;
  }
}

/** Shared-slot panel editing `#osm1-anim-...` motion on a single `Mesh`/`Hull` part. */
export class ModMotionPanel {
  readonly element: HTMLElement;
  private readonly titleEl = el('div', 'tool-title', 'Mod Motion');
  private readonly formBox = el('div', 'gear-section');
  private readonly testBox = el('div', 'gear-section');
  private readonly footerBox = el('div', 'gear-section');
  private readonly statusBox = el('div', 'gear-section');
  private values: ModMotionValues;
  private localPlaying = false;
  private localTriggers: ModTriggerSimState = { ...DEFAULT_TRIGGER_SIM_STATE };
  private errorMsg: string | null = null;
  private offHost: () => void;
  private offSession: () => void;
  private boundHost: WorkspaceContext['session']['host'];
  private gone = false;

  constructor(private readonly host: ModMotionPanelHost) {
    this.element = el('div', 'gear-panel');
    this.element.id = 'tool-panel';
    this.element.dataset.panel = 'mod-motion';
    this.element.append(this.titleEl, this.formBox, this.testBox, this.footerBox, this.statusBox);

    this.boundHost = host.ctx.session.host;
    const current = this.readCurrentGroup();
    const parsed = parseGroupTags(current, host.registry);
    this.values = animTagToValues(parsed.anim);

    if (host.playback) {
      this.localPlaying = host.playback.isPlayActive();
      this.localTriggers = { ...host.playback.getTriggerState() };
    }

    this.offHost = this.boundHost.onChange(() => this.syncFromHost());
    this.offSession = host.ctx.session.onState(() => {
      if (host.ctx.session.host !== this.boundHost) {
        this.offHost();
        this.boundHost = host.ctx.session.host;
        this.offHost = this.boundHost.onChange(() => this.syncFromHost());
        this.syncFromHost();
      }
    });

    this.render();
  }

  get currentValues(): ModMotionValues {
    return this.values;
  }

  get playing(): boolean {
    return this.host.playback ? this.host.playback.isPlayActive() : this.localPlaying;
  }

  get triggerState(): ModTriggerSimState {
    return this.host.playback ? { ...this.host.playback.getTriggerState() } : { ...this.localTriggers };
  }

  dispose(): void {
    if (this.gone) return;
    this.gone = true;
    this.offHost();
    this.offSession();
    this.element.remove();
  }

  private readCurrentGroup(): string {
    return rowOf(this.boundHost.design, this.host.partId)?.group ?? '';
  }

  private syncFromHost(): void {
    if (this.gone) return;
    const r = rowOf(this.boundHost.design, this.host.partId);
    if (!r) {
      this.host.close();
      return;
    }
    const parsed = parseGroupTags(r.group, this.host.registry);
    if (parsed.anim) {
      this.values = animTagToValues(parsed.anim);
    }
    this.renderStatus(r.group);
  }

  private updateValues(next: ModMotionValues, commit = true): void {
    this.values = next;
    this.errorMsg = null;
    if (commit) {
      this.commitTag();
    } else {
      this.render();
    }
  }

  private commitTag(): void {
    const current = this.readCurrentGroup();
    const tag = valuesToAnimTag(this.values);
    const result = upsertBehaviorTag(current, 'anim', tag, this.host.registry);
    if (!result.ok) {
      this.errorMsg = result.error;
      this.render();
      return;
    }
    this.errorMsg = null;
    if (result.group !== current) {
      void commitEditsOrReport(
        this.boundHost,
        'Edit Mod Motion',
        [api.setPartGroup(this.host.partId, result.group || null)],
        this.host.ctx.status,
      );
    }
    this.render();
  }

  private removeMotion(): void {
    const current = this.readCurrentGroup();
    const next = removeBehaviorTag(current, 'anim', this.host.registry);
    this.errorMsg = null;
    if (next !== current) {
      void commitEditsOrReport(
        this.boundHost,
        'Remove Mod Motion',
        [api.setPartGroup(this.host.partId, next || null)],
        this.host.ctx.status,
      );
    }
    this.host.close();
  }

  private togglePlay(): void {
    const next = !this.playing;
    this.localPlaying = next;
    this.host.playback?.setPlayActive(next);
    this.renderTestBar();
  }

  private togglePill(key: keyof ModTriggerSimState): void {
    const next = toggleTriggerPill(this.triggerState, key);
    this.localTriggers = next;
    this.host.playback?.setTriggerState({ [key]: next[key] });
    this.renderTestBar();
  }

  private numberField(
    path: string,
    value: number,
    unit: string,
    step: string,
    min: string,
    max: string,
    onCommit: (num: number) => void,
  ): HTMLElement {
    const wrap = el('div', 'num');
    const input = el('input');
    input.type = 'number';
    input.step = step;
    input.min = min;
    input.max = max;
    input.value = String(value);
    input.dataset.path = path;
    input.addEventListener('change', () => {
      const parsed = Number(input.value);
      if (!Number.isFinite(parsed) || parsed < 0) {
        input.classList.add('bad');
        return;
      }
      input.classList.remove('bad');
      onCommit(parsed);
    });
    const unitEl = el('span', 'unit', unit);
    wrap.append(input, unitEl);
    return wrap;
  }

  private render(): void {
    if (this.gone) return;
    const v = this.values;
    const hasExisting = parseGroupTags(this.readCurrentGroup(), this.host.registry).anim !== null;
    this.titleEl.textContent = hasExisting ? 'Edit Mod Motion' : 'Add Mod Motion';

    const motionRow = row(
      'Motion',
      'Animation kind for this part',
      select('motion', v.motion, MOD_MOTION_OPTIONS, (val) => {
        const nextMotion = val as ModMotionType;
        const defaults = defaultValuesForMotion(nextMotion);
        this.updateValues({ ...v, motion: nextMotion, speed: defaults.speed, range: defaults.range });
      }),
    );

    const axisRow = row(
      'Axis',
      'Local axis of motion',
      segments(v.axis, MOD_AXIS_OPTIONS, (val) => {
        this.updateValues({ ...v, axis: val as ModAxisValue });
      }),
    );

    const speedUnit = speedUnitOf(v.motion);
    const speedStep = v.motion === 'spin' ? '1' : '0.1';
    const speedMax = v.motion === 'spin' ? '9999' : '999.9';
    const speedRow = row(
      'Speed',
      v.motion === 'spin' ? 'Rotation speed in degrees per second' : 'Cycle frequency in Hz',
      this.numberField('speed', v.speed, speedUnit, speedStep, '0', speedMax, (num) => {
        this.updateValues({ ...v, speed: num });
      }),
    );

    const rangeUnit = rangeUnitOf(v.motion);
    const rangeRow = row(
      'Range',
      rangeUnit === 'deg' ? 'Swing amplitude in degrees' : rangeUnit === 'ft' ? 'Travel distance in feet' : 'Scale amplitude in percent',
      this.numberField('range', v.range, rangeUnit ?? '', '0.1', '0', '999.9', (num) => {
        this.updateValues({ ...v, range: num });
      }),
    );
    rangeRow.dataset.role = 'range-row';
    rangeRow.hidden = !showsRangeForMotion(v.motion);

    const triggerRow = row(
      'Trigger',
      'Ship condition that activates this motion',
      select('trigger', v.trigger, MOD_TRIGGER_OPTIONS, (val) => {
        this.updateValues({ ...v, trigger: val as ModTriggerValue });
      }),
    );

    const pivotRow = row(
      'Pivot',
      'Pivot anchor along the motion axis',
      segments(v.pivot, MOD_PIVOT_OPTIONS, (val) => {
        this.updateValues({ ...v, pivot: val as ModPivot });
      }),
    );

    this.formBox.replaceChildren(motionRow, axisRow, speedRow, rangeRow, triggerRow, pivotRow);
    this.renderTestBar();

    const buttons = el('div', 'gear-buttons');
    const applyBtn = button('Apply', 'Write this motion tag to the selected part', () => this.commitTag(), 'primary');
    applyBtn.dataset.modMotion = 'apply';
    const removeBtn = button('Remove Motion', 'Remove the #osm1-anim- tag from this part', () => this.removeMotion());
    removeBtn.dataset.modMotion = 'remove';
    removeBtn.disabled = !hasExisting;
    buttons.append(applyBtn, removeBtn);
    this.footerBox.replaceChildren(buttons);

    this.renderStatus(this.readCurrentGroup());
  }

  private renderTestBar(): void {
    const isPlaying = this.playing;
    const sim = this.triggerState;
    const activeNow = isAnimTriggerActive(this.values.trigger, sim);

    const head = el('h3', '', 'Trigger Test Bar');
    const playRow = el('div', 'gear-buttons');
    const playBtn = button(
      isPlaying ? 'Stop' : 'Play',
      isPlaying ? 'Stop live mod motion playback' : 'Preview mod motion live in the viewport',
      () => this.togglePlay(),
      isPlaying ? 'on' : '',
    );
    playBtn.dataset.modMotion = 'play';
    playBtn.setAttribute('aria-pressed', String(isPlaying));
    playRow.append(playBtn, el('span', 'msg note', activeNow ? 'Trigger active' : 'Trigger idle'));

    const pills = el('div', 'seg');
    pills.dataset.role = 'trigger-pills';
    for (const pill of TRIGGER_PILLS) {
      const pressed = sim[pill.key];
      const b = button(pill.label, `Toggle simulated ${pill.label} state`, () => this.togglePill(pill.key), pressed ? 'on' : '');
      b.dataset.triggerPill = pill.key;
      b.setAttribute('aria-pressed', String(pressed));
      pills.append(b);
    }

    this.testBox.replaceChildren(head, playRow, pills);
  }

  private renderStatus(currentGroup: string): void {
    const out: HTMLElement[] = [];
    const candidateTag = valuesToAnimTag(this.values);
    const preview = upsertBehaviorTag(currentGroup, 'anim', candidateTag, this.host.registry);
    const bytes = preview.ok ? preview.byteLength : utf8ByteLength(currentGroup);
    if (this.errorMsg) {
      out.push(line(this.errorMsg, 'problem', 'error'));
    } else if (!preview.ok) {
      out.push(line(preview.error, 'problem', 'error'));
    }
    out.push(line(`${candidateTag} (${bytes} / ${MAX_MOD_GROUP_BYTES} bytes)`, preview.ok ? 'note' : 'problem', 'tag-preview'));
    this.statusBox.replaceChildren(...out);
  }
}
