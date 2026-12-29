// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import {
  checkDisplayEligibility,
  formatAnimTag,
  formatDisplayTag,
  formatLightTag,
  formatModelTag,
  parseModEffectTags,
  updateModEffectTag,
} from '../src/renderer/view/mod-effects-panel';

describe('mod-effects-panel tag parsing and non-destructive editing', () => {
  it('parses all four tag families independently', () => {
    const multi = parseModEffectTags('Beacon #osm1-anim-spin-z-s60 #osm1-light-ffaa22-r40-bon');
    expect(multi.display).toBeNull();
    expect(multi.anim).toBe('#osm1-anim-spin-z-s60');
    expect(multi.light).toBe('#osm1-light-ffaa22-r40-bon');
    expect(multi.model).toBeNull();

    const malformed = parseModEffectTags('Console #osm1-anim-bogus #osd1-status');
    expect(malformed.display).toBe('#osd1-status');
    expect(malformed.anim).toBeNull();

    const reserved = parseModEffectTags('#osm1-anim-status');
    expect(reserved.display).toBeNull();
    expect(reserved.anim).toBeNull();

    const model = parseModEffectTags('Core #osm1-model-myrig-core-tftl');
    expect(model.model).toBe('#osm1-model-myrig-core-tftl');
    expect(model.display).toBeNull();
  });

  it('preserves user prefixes and sibling tags when adding, editing, or clearing a family', () => {
    const start = 'Bridge Beacon';
    const withAnim = updateModEffectTag(start, 'anim', formatAnimTag({ motion: 'spin', axis: 'z', speedTenths: 90, trigger: 'ftl' }));
    expect(withAnim).toBe('Bridge Beacon #osm1-anim-spin-z-s90-tftl');

    const withLight = updateModEffectTag(withAnim, 'light', formatLightTag({ hexRgb: '#FFAA22', rangeFt: 40, behavior: 'on' }));
    expect(withLight).toBe('Bridge Beacon #osm1-anim-spin-z-s90-tftl #osm1-light-ffaa22-r40-bon');

    const withDisplay = updateModEffectTag(withLight, 'display', formatDisplayTag({ kind: 'status', look: 2, high: true, scale: 120 }));
    expect(withDisplay).toContain('Bridge Beacon');
    expect(withDisplay).toContain('#osd1-status-2h-z120');

    const withModel = updateModEffectTag(withDisplay, 'model', formatModelTag({ pack: 'myrig', rigId: 'core', trigger: 'ftl' }));
    expect(withModel).toContain('#osm1-model-myrig-core-tftl');

    const withoutAnim = updateModEffectTag(withModel, 'anim', null);
    expect(withoutAnim).not.toContain('#osm1-anim-');
    expect(withoutAnim).toContain('Bridge Beacon');
    expect(withoutAnim).toContain('#osm1-light-ffaa22-r40-bon');
    expect(withoutAnim).toContain('#osd1-status-2h-z120');
    expect(withoutAnim).toContain('#osm1-model-myrig-core-tftl');
  });

  it('checks display eligibility and glow hint', () => {
    const ok = checkDisplayEligibility({ flat: true, rectangular: true, painted: true, glow: false, level: true, hologram: false });
    expect(ok.eligible).toBe(true);
    expect(ok.glowHint).toBe(true);

    const bad = checkDisplayEligibility({ flat: false, rectangular: false, painted: false, glow: true, level: false, hologram: true });
    expect(bad.eligible).toBe(false);
    expect(bad.reasons.length).toBe(3);
    expect(bad.glowHint).toBe(false);
  });
});
