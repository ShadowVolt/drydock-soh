// SPDX-License-Identifier: MIT
// Unit tests for Display Pack Builder pure helpers, schema validation, PNG assets,
// all 7 widget types, looks[] + high-contrast h, hologram projection, and round-trip parsing.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import {
  DISPLAY_TELEMETRY_PLACEHOLDERS,
  DISPLAY_WIDGET_TYPES,
  type DisplayWidgetType,
} from '../src/shared/mods/protocol';
import { renderDisplayPackToCanvas } from '../src/renderer/preview/display-pack-renderer';
import {
  buildDisplaysJson,
  buildSampleTelemetry,
  createDefaultDisplayDef,
  createDefaultDisplayPackDraft,
  createDefaultHighContrastPalette,
  createDefaultLook,
  createDefaultWidget,
  DEFAULT_DISPLAY_TELEMETRY,
  inspectPngHeader,
  parseDisplayPackDraft,
  toDisplayDef,
  validateDisplayPackDraft,
  type DisplayPackDraft,
} from '../src/renderer/mods/display-pack-builder';
import type { PackBuilderDraft } from '../src/renderer/mods/pack-builder-common';

function makeMinimalPng(width: number, height: number): Uint8Array {
  const buf = new Uint8Array(33);
  const view = new DataView(buf.buffer);
  // PNG signature
  buf.set([137, 80, 78, 71, 13, 10, 26, 10], 0);
  // IHDR chunk length = 13
  view.setUint32(8, 13, false);
  // "IHDR"
  buf.set([73, 72, 68, 82], 12);
  view.setUint32(16, width, false);
  view.setUint32(20, height, false);
  buf[24] = 8; // bit depth
  buf[25] = 6; // RGBA
  return buf;
}

function makeMockCtx(): { ctx: CanvasRenderingContext2D; texts: string[]; filledColors: string[]; drawnImages: unknown[] } {
  const texts: string[] = [];
  const filledColors: string[] = [];
  const drawnImages: unknown[] = [];
  const state = {
    fillStyle: '',
    strokeStyle: '',
    lineWidth: 1,
    lineCap: 'butt',
    font: '',
    textAlign: 'left',
    textBaseline: 'alphabetic',
    globalAlpha: 1,
  };
  const stack: (typeof state)[] = [];
  const ctx = {
    get fillStyle() { return state.fillStyle; },
    set fillStyle(v: string) { state.fillStyle = v; },
    get strokeStyle() { return state.strokeStyle; },
    set strokeStyle(v: string) { state.strokeStyle = v; },
    get lineWidth() { return state.lineWidth; },
    set lineWidth(v: number) { state.lineWidth = v; },
    get lineCap() { return state.lineCap; },
    set lineCap(v: string) { state.lineCap = v; },
    get font() { return state.font; },
    set font(v: string) { state.font = v; },
    get textAlign() { return state.textAlign; },
    set textAlign(v: string) { state.textAlign = v; },
    get textBaseline() { return state.textBaseline; },
    set textBaseline(v: string) { state.textBaseline = v; },
    get globalAlpha() { return state.globalAlpha; },
    set globalAlpha(v: number) { state.globalAlpha = v; },
    save: () => stack.push({ ...state }),
    restore: () => {
      const prev = stack.pop();
      if (prev) Object.assign(state, prev);
    },
    clearRect: () => undefined,
    fillRect: () => { filledColors.push(state.fillStyle); },
    strokeRect: () => undefined,
    fillText: (text: string) => { texts.push(text); },
    beginPath: () => undefined,
    closePath: () => undefined,
    rect: () => undefined,
    moveTo: () => undefined,
    lineTo: () => undefined,
    quadraticCurveTo: () => undefined,
    arc: () => undefined,
    fill: () => { filledColors.push(state.fillStyle); },
    stroke: () => undefined,
    clip: () => undefined,
    drawImage: (img: unknown) => { drawnImages.push(img); },
  };
  return { ctx: ctx as unknown as CanvasRenderingContext2D, texts, filledColors, drawnImages };
}

describe('display-pack-builder', () => {
  it('creates valid defaults for all 7 widget types and renders them through renderDisplayPackToCanvas', () => {
    const draft = createDefaultDisplayPackDraft();
    const display = draft.displays[0]!;
    display.widgets = DISPLAY_WIDGET_TYPES.map((t: DisplayWidgetType) => createDefaultWidget(t));
    draft.assets.set('badge.png', makeMinimalPng(32, 32));

    expect(display.widgets.map((w) => w.type)).toEqual([...DISPLAY_WIDGET_TYPES]);
    expect(validateDisplayPackDraft(draft)).toEqual([]);

    const labelWidget = display.widgets.find((w) => w.type === 'label');
    expect(labelWidget?.type).toBe('label');
    if (labelWidget?.type === 'label') {
      labelWidget.text = DISPLAY_TELEMETRY_PLACEHOLDERS.join(' ');
    }

    const { ctx, texts, drawnImages } = makeMockCtx();
    const fakeImg = { width: 32, height: 32 } as unknown as CanvasImageSource;
    const def = toDisplayDef(display);
    renderDisplayPackToCanvas(
      def,
      0,
      false,
      buildSampleTelemetry({ ...DEFAULT_DISPLAY_TELEMETRY, alert: 2, hullPct: 77, shieldPct: 54, ftlState: 1 }),
      ctx,
      512,
      288,
      new Map([['badge.png', fakeImg]]),
    );

    expect(texts.some((t) => t.includes('77%') && t.includes('RED') && t.includes('CHARGING'))).toBe(true);
    expect(texts.some((t) => t === 'RED ALERT')).toBe(true);
    expect(drawnImages).toEqual([fakeImg]);
  });

  it('rejects hyphenated, uppercase, numeric-leading, and duplicate display kinds (Review Focus #5)', () => {
    const badKinds = ['ops-status', 'bad-kind-name', 'OpsStatus', '1panel', 'has space', ''];
    for (const kind of badKinds) {
      const draft = createDefaultDisplayPackDraft();
      draft.displays[0]!.kind = kind;
      const errors = validateDisplayPackDraft(draft);
      expect(errors.some((e) => e.includes('.kind')), `kind "${kind}"`).toBe(true);
      if (kind.includes('-')) {
        expect(errors.some((e) => e.toLowerCase().includes('hyphen')), `hyphen hint for "${kind}"`).toBe(true);
      }
    }

    const dup = createDefaultDisplayPackDraft();
    dup.displays.push(createDefaultDisplayDef('status_panel', 'Duplicate'));
    expect(validateDisplayPackDraft(dup).some((e) => e.includes('duplicated'))).toBe(true);

    const empty: DisplayPackDraft = { displays: [], assets: new Map() };
    expect(validateDisplayPackDraft(empty).some((e) => e.includes('1..32'))).toBe(true);
  });

  it('validates looks[] and optional high-contrast h palette variants', () => {
    const draft = createDefaultDisplayPackDraft();
    const d = draft.displays[0]!;
    const look2 = createDefaultLook(1, 'Tactical');
    look2.h = createDefaultHighContrastPalette();
    d.looks.push(look2);
    expect(validateDisplayPackDraft(draft)).toEqual([]);

    // Duplicate look ID
    d.looks[1]!.id = 0;
    expect(validateDisplayPackDraft(draft).some((e) => e.includes('id 0 is duplicated'))).toBe(true);

    // Invalid hex6 in high-contrast variant h
    d.looks[1]!.id = 1;
    d.looks[1]!.h!.primary = 'zzzzzz';
    expect(validateDisplayPackDraft(draft).some((e) => e.includes('.h.primary'))).toBe(true);

    // Verify high-contrast rendering uses h.bg
    d.looks[1]!.h = createDefaultHighContrastPalette();
    const { ctx, filledColors } = makeMockCtx();
    renderDisplayPackToCanvas(toDisplayDef(d), 1, true, buildSampleTelemetry(DEFAULT_DISPLAY_TELEMETRY), ctx, 256, 144);
    expect(filledColors[0]).toBe(`${String.fromCharCode(35)}${d.looks[1]!.h!.bg}`);
  });

  it('validates hologram projection parameters and omits projection when hologram is false', () => {
    const draft = createDefaultDisplayPackDraft();
    const d = draft.displays[0]!;
    d.hologram = false;
    d.projection = { height_ft: 999, spin_dps: 999, opacity: 2, tilt_deg: 120 };
    expect(validateDisplayPackDraft(draft)).toEqual([]);
    const nonHoloJson = JSON.parse(buildDisplaysJson(draft)) as { displays: Array<{ projection?: unknown }> };
    expect(nonHoloJson.displays[0]!.projection).toBeUndefined();

    d.hologram = true;
    const errs = validateDisplayPackDraft(draft);
    expect(errs.some((e) => e.includes('projection.height_ft'))).toBe(true);
    expect(errs.some((e) => e.includes('projection.spin_dps'))).toBe(true);
    expect(errs.some((e) => e.includes('projection.opacity'))).toBe(true);
    expect(errs.some((e) => e.includes('projection.tilt_deg'))).toBe(true);

    d.projection = { height_ft: 4.5, spin_dps: -45, opacity: 0.7, tilt_deg: 15 };
    expect(validateDisplayPackDraft(draft)).toEqual([]);
    const holoJson = JSON.parse(buildDisplaysJson(draft)) as {
      displays: Array<{ projection: { height_ft: number; spin_dps: number; opacity: number; tilt_deg: number } }>;
    };
    expect(holoJson.displays[0]!.projection).toEqual({
      height_ft: 4.5,
      spin_dps: -45,
      opacity: 0.7,
      tilt_deg: 15,
    });
  });

  it('validates .png image assets, header caps, and missing references', () => {
    expect(inspectPngHeader(makeMinimalPng(64, 64))).toEqual({ width: 64, height: 64 });
    expect(inspectPngHeader(makeMinimalPng(2048, 2048))).toEqual({ width: 2048, height: 2048 });
    expect(inspectPngHeader(makeMinimalPng(2049, 16))).toBeNull();
    expect(inspectPngHeader(new Uint8Array([1, 2, 3, 4]))).toBeNull();

    const draft = createDefaultDisplayPackDraft();
    draft.displays[0]!.widgets.push(createDefaultWidget('image'));

    // Missing badge.png
    expect(validateDisplayPackDraft(draft).some((e) => e.includes('missing from pack assets'))).toBe(true);

    // Oversized PNG rejected
    draft.assets.set('badge.png', makeMinimalPng(2049, 2049));
    expect(validateDisplayPackDraft(draft).some((e) => e.includes('not a valid PNG'))).toBe(true);

    // Unsafe filename rejected
    draft.assets.delete('badge.png');
    draft.assets.set('../evil.png', makeMinimalPng(16, 16));
    expect(validateDisplayPackDraft(draft).some((e) => e.includes('not a valid .png filename'))).toBe(true);

    // Valid PNG passes
    draft.assets.clear();
    draft.assets.set('badge.png', makeMinimalPng(16, 16));
    expect(validateDisplayPackDraft(draft)).toEqual([]);
  });

  it('round-trips displays.json and .png assets via parseDisplayPackDraft', () => {
    const original = createDefaultDisplayPackDraft();
    const d = original.displays[0]!;
    d.kind = 'bridge_ops';
    d.name = 'Bridge Ops';
    d.hologram = true;
    d.projection = { height_ft: 3.2, spin_dps: 20, opacity: 0.8, tilt_deg: -10 };
    d.widgets = DISPLAY_WIDGET_TYPES.map((t) => createDefaultWidget(t));
    d.looks.push({
      ...createDefaultLook(2, 'Amber'),
      h: createDefaultHighContrastPalette(),
    });
    const pngBytes = makeMinimalPng(48, 24);
    original.assets.set('badge.png', pngBytes);

    const json = buildDisplaysJson(original);
    const packDraft: PackBuilderDraft = {
      kind: 'displays',
      meta: { id: 'bridgepack', name: 'Bridge Pack', version: '1.0.0', description: 'Round-trip test' },
      files: [
        { name: 'displays.json', bytes: new TextEncoder().encode(json) },
        { name: 'badge.png', bytes: pngBytes },
      ],
    };

    const parsed = parseDisplayPackDraft(packDraft);
    expect(parsed.errors).toEqual([]);
    expect(buildDisplaysJson(parsed.draft)).toBe(json);
    expect(parsed.draft.assets.has('badge.png')).toBe(true);
    expect(Array.from(parsed.draft.assets.get('badge.png')!)).toEqual(Array.from(pngBytes));
  });

  it('parses canonical displays.schema.json fields and rejects legacy unknown fields', () => {
    const schemaJson = JSON.stringify({
      displays: [
        {
          kind: 'schema_strict',
          name: 'Strict Display',
          hologram: true,
          background: '112233',
          projection: { height_ft: 2.0, spin_dps: 15, opacity: 0.6, tilt_deg: 5 },
          looks: [
            {
              id: 0,
              name: 'Default',
              bg: '112233',
              primary: '44aaee',
              accent: '22ddaa',
              warn: 'eeaa22',
              crit: 'ee3344',
              text: 'ffffff',
            },
          ],
          widgets: [
            { type: 'rect', x: 0, y: 0, w: 1, h: 1, border: 'accent' },
            { type: 'label', x: 0.1, y: 0.1, w: 0.8, h: 0.1, text: 'OK', size: 0.09 },
            { type: 'image', x: 0.2, y: 0.3, w: 0.2, h: 0.2, file: 'icon.png', opacity: 0.5, fit: 'stretch' },
          ],
        },
      ],
    });
    const parsed = parseDisplayPackDraft({
      kind: 'displays',
      meta: { id: 'strictpack', name: 'Strict', version: '1.0.0', description: '' },
      files: [
        { name: 'displays.json', bytes: new TextEncoder().encode(schemaJson) },
        { name: 'icon.png', bytes: makeMinimalPng(8, 8) },
      ],
    });
    expect(parsed.errors).toEqual([]);
    const d = parsed.draft.displays[0]!;
    expect(d.projection.spin_dps).toBe(15);
    expect(d.widgets[0]?.type === 'rect' ? d.widgets[0].border : null).toBe('accent');
    expect(d.widgets[1]?.type === 'label' ? d.widgets[1].size : null).toBe(0.09);
    expect(d.widgets[2]?.type === 'image' ? d.widgets[2].fit : null).toBe('stretch');

    // Legacy unknown fields rejected strictly
    const legacyJson = JSON.stringify({
      displays: [
        {
          kind: 'legacy_bad',
          name: 'Legacy',
          hologram: true,
          background: '112233',
          projection: { height_ft: 2.0, spin_deg_s: 15, tint: '44aaee' },
          looks: [
            {
              id: 0,
              name: 'Default',
              bg: '112233',
              primary: '44aaee',
              accent: '22ddaa',
              warn: 'eeaa22',
              crit: 'ee3344',
              text: 'ffffff',
            },
          ],
          widgets: [
            { type: 'rect', x: 0, y: 0, w: 1, h: 1, stroke: 'accent' },
            { type: 'label', x: 0.1, y: 0.1, w: 0.8, h: 0.1, text: 'OK', font_size: 0.09 },
            { type: 'image', x: 0.2, y: 0.3, w: 0.2, h: 0.2, file: 'icon.png', fit: 'fill' },
          ],
        },
      ],
    });
    const legacyParsed = parseDisplayPackDraft({
      kind: 'displays',
      meta: { id: 'legacypack', name: 'Legacy', version: '1.0.0', description: '' },
      files: [
        { name: 'displays.json', bytes: new TextEncoder().encode(legacyJson) },
        { name: 'icon.png', bytes: makeMinimalPng(8, 8) },
      ],
    });
    expect(legacyParsed.errors.length).toBeGreaterThanOrEqual(4);
  });

  it('contains zero literal hex colors in display-pack-builder.ts (theme invariant)', () => {
    const appDir = fileURLToPath(new URL('..', import.meta.url));
    const src = readFileSync(join(appDir, 'src/renderer/mods/display-pack-builder.ts'), 'utf8');
    expect(/\b0x[0-9a-fA-F]{6}\b|#[0-9a-fA-F]{3}(?:[0-9a-fA-F]{3})?\b/.test(src)).toBe(false);
  });
});
