// SPDX-License-Identifier: MIT
// The text of Help › Copy Diagnostics, from what main collected (bug-report.ts). No name goes into it: the settings are
// picked one by one below, the design is numbers, and the faults go through redact.ts.
import type { Settings } from '../shared/ipc';
import type { DesignShape } from '../shared/report';
import { TEXT } from '../shared/text';
import type { Fault } from './error-log';
import { redact, type Person } from './redact';

export interface Collected {
  version: string;
  build: string;
  electron: string;
  chrome: string;
  system: string;
  processor: string;
  memoryGb: number;
  graphics: string[];
  settings: Settings;
  faults: Fault[];
  /** The open design; null with no design open, 'no answer' when its worker didn't say. */
  design: DesignShape | null | 'no answer';
  /** Names to take out of the faults, beside the design's own. */
  names: string[];
  who: Person;
}

/** How many of the log's newest faults go in, and how many lines of each. */
export const FAULTS_SHOWN = 20;
const LINES_SHOWN = 6;

/** The settings that change what Drydock does or draws, each a fixed word or a number: never a path, a file or a name. */
function settingsLines(s: Settings): string[] {
  const on = (v: boolean): string => (v ? 'on' : 'off');
  return [
    `units: ${s.units}`,
    `view: ${s.view.shading}, X-ray ${on(s.view.xray)}, face orientation ${on(s.view.faceOrientation)}`,
    `zoom to mouse: ${on(s.zoomToMouse)}; three-button emulation: ${on(s.emulate3Button)}`,
    `icon parts: ${s.iconParts}; animate effects: ${on(s.effectsPlay)}; game parts: ${on(s.gameParts)}`,
    `Preview keys: ${s.previewKeys}; Preview body: ${s.previewBody}`,
    `keys changed by hand: ${s.keymap.length}`,
    `Claude connection: ${on(s.claudeEndpoint)}; library hook folder: ${s.libraryHookDir === null ? 'not set' : 'set'}`,
  ];
}

const size = (v: readonly number[] | null): string => (v === null ? 'none' : `${v.map((x) => Math.round(x * 10) / 10).join(' x ')} ft`);

function designLines(d: Collected['design']): string[] {
  if (d === null) return ['none open'];
  if (d === 'no answer') return ["the design's worker didn't answer"];
  const types = Object.entries(d.byType).sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
  return [
    `parts: ${d.parts}`,
    ...types.map(([type, n]) => `  ${type}: ${n}`),
    `triangles: ${d.triangles}`,
    `hull size: ${size(d.hullFt)}`,
    `whole model: ${size(d.modelFt)}`,
    `file size: ${d.fileBytes} bytes`,
  ];
}

export function diagnosticsText(c: Collected): string {
  const names = [...c.names, ...(c.design !== null && c.design !== 'no answer' ? c.design.names : [])];
  const faults = c.faults.slice(-FAULTS_SHOWN).map((f) => {
    const lines = redact(f.msg, c.who, names).split('\n').slice(0, LINES_SHOWN);
    return `${f.t} ${f.src}: ${lines.join('\n    ')}`;
  });
  const section = (title: string, lines: readonly string[]): string => `${title}\n${lines.map((l) => `  ${l}`).join('\n')}`;
  return [
    TEXT.report.heading,
    TEXT.report.contains,
    '',
    section('Version', [`Drydock ${c.version} (build ${c.build})`, `Electron ${c.electron}, Chromium ${c.chrome}`]),
    section('System', [c.system, c.processor, `${c.memoryGb} GB of memory`]),
    section('Graphics', c.graphics.length ? c.graphics : ['not reported']),
    section('Settings', settingsLines(c.settings)),
    section('Open design', designLines(c.design)),
    section('Last faults (oldest first)', faults.length ? faults : ['none']),
    '',
  ].join('\n');
}

/** Graphics lines from Electron's app.getGPUInfo, whose shape it doesn't declare: the renderer's name and each card's ids. */
export function graphicsLines(info: unknown): string[] {
  const o = (info ?? {}) as { auxAttributes?: { glRenderer?: unknown }; gpuDevice?: unknown };
  const out: string[] = [];
  const renderer = o.auxAttributes?.glRenderer;
  if (typeof renderer === 'string' && renderer !== '') out.push(renderer);
  for (const d of Array.isArray(o.gpuDevice) ? (o.gpuDevice as Record<string, unknown>[]) : []) {
    const hex = (v: unknown): string => (typeof v === 'number' ? `0x${v.toString(16).padStart(4, '0')}` : '?');
    out.push(`card: vendor ${hex(d.vendorId)}, device ${hex(d.deviceId)}${typeof d.driverVersion === 'string' && d.driverVersion ? `, driver ${d.driverVersion}` : ''}${d.active === true ? ' (in use)' : ''}`);
  }
  return out;
}
