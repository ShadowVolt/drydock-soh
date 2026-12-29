// SPDX-License-Identifier: MIT
// Collapsible Editor "Mod Effects" inspector section: non-destructively parses and edits
// #osd1- / #osm1- tokens across independent tag families (display, anim, light, model),
// preserving user group prefixes and sibling tags.
import { TEXT } from '../../shared/text';

export interface ModEffectsTagState {
  readonly display: string | null;
  readonly anim: string | null;
  readonly light: string | null;
  readonly model: string | null;
}

export interface DisplayEligibilityInput {
  readonly flat: boolean;
  readonly rectangular: boolean;
  readonly painted: boolean;
  readonly glow: boolean;
  readonly level: boolean;
  readonly hologram: boolean;
}

export interface DisplayEligibilityResult {
  readonly eligible: boolean;
  readonly reasons: readonly string[];
  readonly glowHint: boolean;
}

const RESERVED_DISPLAY_PACK_IDS = new Set(['anim', 'light', 'model']);
const DISPLAY_OSD_RE = /^#osd1-([a-z]{1,31})(?:-([0-9]{1,2})(h?))?(?:-z([0-9]{2,3}))?(-up)?$/;
const DISPLAY_OSM_RE = /^#osm1-([a-z][a-z0-9-]{1,39})-([a-z]{1,31})(?:-([0-9]{1,2})(h?))?(?:-z([0-9]{2,3}))?(-up)?$/;
const ANIM_RE = /^#osm1-anim-(spin|slide|hinge|bob|pulse)(?:-(x|y|z))?(?:-s([0-9]{1,4}))?(?:-r([0-9]{1,4}))?(?:-t(always|pwr|ftl|alert|gear|seat|dmg))?(?:-p(c|lo|hi))?$/;
const LIGHT_RE = /^#osm1-light-([0-9a-fA-F]{6})(?:-r([0-9]{1,3}))?(?:-b(on|pulse|flicker|alert|pwr|ftl|dmg))?(?:-c([0-9]{1,2}))?$/;
const MODEL_RE = /^#osm1-model-([a-z][a-z0-9]{1,39})-([a-z][a-z0-9_-]{0,31})(?:-t(always|pwr|ftl|alert|gear|seat|dmg))?$/;

/** Trims trailing punctuation (`,`, `;`, `)`) before tag matching, matching api/manifest.md. */
function trimToken(raw: string): string {
  return raw.replace(/[,;)]+$/, '');
}

function classifyFamily(token: string): keyof ModEffectsTagState | null {
  if (token.startsWith('#osd')) return 'display';
  if (token.startsWith('#osm1-anim-') || token === '#osm1-anim') return 'anim';
  if (token.startsWith('#osm1-light-') || token === '#osm1-light') return 'light';
  if (token.startsWith('#osm1-model-') || token === '#osm1-model') return 'model';
  if (token.startsWith('#osm')) return 'display';
  return null;
}

function isValidDisplayToken(token: string): boolean {
  const osd = DISPLAY_OSD_RE.exec(token);
  if (osd) {
    const size = osd[4] ? Number(osd[4]) : 100;
    return size >= 10;
  }
  const osm = DISPLAY_OSM_RE.exec(token);
  if (osm) {
    const pack = osm[1]!;
    if (RESERVED_DISPLAY_PACK_IDS.has(pack)) return false;
    const size = osm[5] ? Number(osm[5]) : 100;
    return size >= 10;
  }
  return false;
}

function isValidLightToken(token: string): boolean {
  const m = LIGHT_RE.exec(token);
  if (!m) return false;
  if (m[2] !== undefined) {
    const range = Number(m[2]);
    if (range < 1 || range > 500) return false;
  }
  if (m[4] !== undefined) {
    const cone = Number(m[4]);
    if (cone < 1 || cone > 89) return false;
  }
  return true;
}

/**
 * Parses all four independent mod-effect tag families from a part's game group name.
 * A malformed token in one family never blocks valid tokens in other families.
 * Within `display`, the first display token wins (matching API 1.0).
 */
export function parseModEffectTags(groupName: string): ModEffectsTagState {
  let display: string | null = null;
  let displayLocked = false;
  let anim: string | null = null;
  let light: string | null = null;
  let model: string | null = null;

  for (const raw of groupName.split(/\s+/)) {
    if (!raw) continue;
    const tok = trimToken(raw);
    const fam = classifyFamily(tok);
    if (fam === null) continue;

    if (fam === 'display') {
      if (displayLocked) continue;
      displayLocked = true;
      if (isValidDisplayToken(tok)) display = tok;
    } else if (fam === 'anim' && anim === null) {
      if (ANIM_RE.test(tok)) anim = tok;
    } else if (fam === 'light' && light === null) {
      if (isValidLightToken(tok)) light = tok;
    } else if (fam === 'model' && model === null) {
      if (MODEL_RE.test(tok)) model = tok;
    }
  }

  return { display, anim, light, model };
}

/**
 * Non-destructively updates, adds, or removes the tag token for a single family in `groupName`.
 * Preserves user group prefixes and all sibling `#osd1-` / `#osm1-` tokens in their existing order.
 */
export function updateModEffectTag(
  groupName: string,
  family: keyof ModEffectsTagState,
  token: string | null,
): string {
  const parts = groupName.trim().split(/\s+/).filter((p) => p !== '');
  const nextToken = token !== null && token.trim() !== '' ? token.trim() : null;
  const out: string[] = [];
  let replaced = false;

  for (const raw of parts) {
    const clean = trimToken(raw);
    if (classifyFamily(clean) === family) {
      if (nextToken !== null && !replaced) {
        const trailing = raw.slice(clean.length);
        out.push(nextToken + trailing);
        replaced = true;
      }
      // Drop any duplicate/old token of the same family.
      continue;
    }
    out.push(raw);
  }

  if (nextToken !== null && !replaced) {
    out.push(nextToken);
  }

  return out.join(' ');
}

/** Builds a valid `#osd1-` or `#osm1-` display tag. */
export function formatDisplayTag(opts: {
  readonly kind: string;
  readonly pack?: string;
  readonly look?: number;
  readonly high?: boolean;
  readonly scale?: number;
  readonly up?: boolean;
}): string {
  const kind = opts.kind.trim().toLowerCase();
  const pack = opts.pack?.trim().toLowerCase() ?? '';
  let tag = pack ? `#osm1-${pack}-${kind}` : `#osd1-${kind}`;
  if ((opts.look !== undefined && opts.look > 0) || opts.high) {
    tag += `-${opts.look ?? 0}${opts.high ? 'h' : ''}`;
  }
  if (opts.scale !== undefined && opts.scale !== 100) {
    tag += `-z${Math.max(10, Math.min(999, Math.round(opts.scale)))}`;
  }
  if (opts.up) tag += '-up';
  return tag;
}

/** Builds a valid `#osm1-anim-...` tag using api/manifest.md integer-tenths units. */
export function formatAnimTag(opts: {
  readonly motion: 'spin' | 'slide' | 'hinge' | 'bob' | 'pulse';
  readonly axis?: 'x' | 'y' | 'z';
  readonly speedTenths?: number;
  readonly rangeTenths?: number;
  readonly trigger?: 'always' | 'pwr' | 'ftl' | 'alert' | 'gear' | 'seat' | 'dmg';
  readonly pivot?: 'c' | 'lo' | 'hi';
}): string {
  let tag = `#osm1-anim-${opts.motion}`;
  if (opts.axis) tag += `-${opts.axis}`;
  if (opts.speedTenths !== undefined) tag += `-s${Math.max(0, Math.min(9999, Math.round(opts.speedTenths)))}`;
  if (opts.rangeTenths !== undefined) tag += `-r${Math.max(0, Math.min(9999, Math.round(opts.rangeTenths)))}`;
  if (opts.trigger) tag += `-t${opts.trigger}`;
  if (opts.pivot) tag += `-p${opts.pivot}`;
  return tag;
}

/** Builds a valid `#osm1-light-...` tag. */
export function formatLightTag(opts: {
  readonly hexRgb: string;
  readonly rangeFt?: number;
  readonly behavior?: 'on' | 'pulse' | 'flicker' | 'alert' | 'pwr' | 'ftl' | 'dmg';
  readonly coneDeg?: number | null;
}): string {
  const hex = opts.hexRgb.replace(/^#/, '').toLowerCase();
  let tag = `#osm1-light-${hex}`;
  if (opts.rangeFt !== undefined) tag += `-r${Math.max(1, Math.min(500, Math.round(opts.rangeFt)))}`;
  if (opts.behavior) tag += `-b${opts.behavior}`;
  if (opts.coneDeg !== undefined && opts.coneDeg !== null) {
    tag += `-c${Math.max(1, Math.min(89, Math.round(opts.coneDeg)))}`;
  }
  return tag;
}

/** Builds a valid `#osm1-model-...` tag. */
export function formatModelTag(opts: {
  readonly pack: string;
  readonly rigId: string;
  readonly trigger?: 'always' | 'pwr' | 'ftl' | 'alert' | 'gear' | 'seat' | 'dmg';
}): string {
  let tag = `#osm1-model-${opts.pack.trim().toLowerCase()}-${opts.rigId.trim().toLowerCase()}`;
  if (opts.trigger) tag += `-t${opts.trigger}`;
  return tag;
}

/** Checks display face eligibility and glow hint using plain-English messages from TEXT.modEffects. */
export function checkDisplayEligibility(input: DisplayEligibilityInput): DisplayEligibilityResult {
  const t = TEXT.modEffects.eligibility;
  const reasons: string[] = [];
  if (!input.flat || !input.rectangular) reasons.push(t.notFlat);
  if (!input.painted) reasons.push(t.notPainted);
  if (input.hologram && !input.level) reasons.push(t.notLevel);
  return {
    eligible: reasons.length === 0,
    reasons,
    glowHint: !input.glow,
  };
}

function el<K extends keyof HTMLElementTagNameMap>(tag: K, className = '', text?: string): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

export interface ModEffectsPanelOptions {
  /** Optional callback to commit a new game group name once direct group editing is wired. */
  readonly onApplyGroup?: (nextGroupName: string) => void;
  /** Optional status bar reporter. */
  readonly status?: (text: string) => void;
}

/** Collapsible inspector section for editing `#osd1-` / `#osm1-` mod effect tags in `item-panel.ts` and `thing-card.ts`. */
export class ModEffectsPanel {
  readonly element: HTMLDetailsElement;
  private readonly previewEl: HTMLElement;
  private readonly noteEl: HTMLElement;
  private readonly familyInputs = new Map<keyof ModEffectsTagState, HTMLInputElement>();
  private currentGroup = '';

  constructor(private readonly opts: ModEffectsPanelOptions = {}) {
    const t = TEXT.modEffects;
    this.element = el('details', 'mod-effects-panel');
    this.element.hidden = true;
    const summary = el('summary', '', t.title);
    const body = el('div', 'mod-effects-body');
    this.noteEl = el('p', 'note', t.previewNote);
    this.previewEl = el('div', 'mod-effects-preview');

    for (const family of ['display', 'anim', 'light', 'model'] as const) {
      const sec = el('div', 'mod-effects-section');
      const head = el('div', 'mod-effects-row');
      head.append(el('strong', '', t.sections[family]));
      const clearBtn = el('button', '', t.clear);
      clearBtn.type = 'button';
      clearBtn.addEventListener('click', () => this.updateFamily(family, null));
      head.append(clearBtn);

      const input = el('input');
      input.type = 'text';
      input.placeholder = family === 'display' ? '#osd1-status' : family === 'anim' ? '#osm1-anim-spin-z-s60' : family === 'light' ? '#osm1-light-ffaa22-r40-bon' : '#osm1-model-myrig-core-tftl';
      input.addEventListener('change', () => this.updateFamily(family, input.value.trim() || null));
      this.familyInputs.set(family, input);

      sec.append(head, input);
      body.append(sec);
    }

    const actions = el('div', 'mod-effects-row');
    const copyBtn = el('button', '', t.copyTag);
    copyBtn.type = 'button';
    copyBtn.addEventListener('click', () => {
      void navigator.clipboard?.writeText(this.currentGroup).catch(() => undefined);
      this.opts.status?.(t.copied);
    });
    actions.append(copyBtn);

    if (this.opts.onApplyGroup) {
      const applyBtn = el('button', 'primary', t.apply);
      applyBtn.type = 'button';
      applyBtn.addEventListener('click', () => this.opts.onApplyGroup?.(this.currentGroup));
      actions.append(applyBtn);
    }

    body.append(el('span', 'note', t.currentGroup), this.previewEl, this.noteEl, actions);
    if (!this.opts.onApplyGroup) {
      body.append(el('p', 'note', t.noGroupEditHint));
    }
    this.element.append(summary, body);
  }

  show(groupName: string | null): void {
    if (groupName === null) {
      this.element.hidden = true;
      return;
    }
    this.element.hidden = false;
    this.currentGroup = groupName;
    this.syncFields();
  }

  dispose(): void {
    this.element.remove();
  }

  private updateFamily(family: keyof ModEffectsTagState, token: string | null): void {
    this.currentGroup = updateModEffectTag(this.currentGroup, family, token);
    this.syncFields();
    this.opts.onApplyGroup?.(this.currentGroup);
  }

  private syncFields(): void {
    const parsed = parseModEffectTags(this.currentGroup);
    for (const family of ['display', 'anim', 'light', 'model'] as const) {
      const input = this.familyInputs.get(family);
      if (input) input.value = parsed[family] ?? '';
    }
    this.previewEl.textContent = this.currentGroup || '(empty)';
  }
}
