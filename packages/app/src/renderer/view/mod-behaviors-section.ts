// SPDX-License-Identifier: MIT
// Shared inspector "Mod Behaviors" section replacing the raw 4-textbox ModEffectsPanel
// in both item-panel.ts and thing-card.ts. Renders structured cards for:
// - Display (code mods + displays.json packs, look 0..99, high contrast, scale %, -up, live eligibility + fix)
// - Motion (spin/slide/hinge/bob/pulse, axis, human-unit deg/s or Hz, range deg/ft/%, trigger, pivot, Play, Open Motion Editor…)
// - Mod Light (color picker + hex readout, range 1–500 ft, Point/Spot + cone 1–89°, behavior)
// - Custom Model Rig (pack/rig dropdowns from models packs, trigger, Show Fallback Mesh toggle)
// - Generic Manifest Behavior (auto-rendered from params[] for all 9 param types incl. text & pack-ref)
// - Missing Mod / Unrecognized Tag read-only card (never silently drops tags; Mod Manager link + Remove Tag)
// - "+ Add Mod Behavior…" searchable menu of attachable behaviors from ModFeatureRegistry
// - Collapsed "Advanced: Raw Group Tag" <details> with live UTF-8 X / 127 bytes counter, Copy, and >127-byte refusal.
import {
  MOD_AXIS_VALUES,
  MOD_LIGHT_BEHAVIORS,
  MOD_TRIGGER_VALUES,
  type ModAxisValue,
  type ModFeatureCatalog,
  type ModLightBehavior,
  type ModMotionKind,
  type ModPackType,
  type ModParamDef,
  type ModTriggerValue,
} from '../../shared/mods/protocol';
import { matchCustomModId, ModFeatureRegistry, type RegisteredDisplayKind, type RegisteredModBehavior } from '../mods/feature-registry';
import {
  MAX_MOD_GROUP_BYTES,
  formatAnimTag,
  formatCustomTag,
  formatDisplayTag,
  formatLightTag,
  formatModelTag,
  parseGroupTags,
  removeBehaviorTag,
  upsertBehaviorTag,
  utf8ByteLength,
  type ModParamValue,
  type ParsedAnimTag,
  type ParsedCustomTag,
  type ParsedDisplayTag,
  type ParsedLightTag,
  type ParsedModelTag,
} from '../mods/tag-codec';
import { VIEW_COLOURS, css } from '../theme';

const DEFAULT_LIGHT_HEX = css(VIEW_COLOURS.outline).slice(1);
const MOTION_CHOICES: readonly Exclude<ModMotionKind, 'none'>[] = ['spin', 'slide', 'hinge', 'bob', 'pulse'];
const PIVOT_CHOICES: readonly ('c' | 'lo' | 'hi')[] = ['c', 'lo', 'hi'];

const TRIGGER_LABELS: Readonly<Record<ModTriggerValue, string>> = {
  always: 'Always',
  pwr: 'Power On',
  ftl: 'FTL Active',
  alert: 'Alert',
  gear: 'Landing Gear',
  seat: 'Seat Occupied',
  dmg: 'Damaged',
};

const LIGHT_BEHAVIOR_LABELS: Readonly<Record<ModLightBehavior, string>> = {
  on: 'Steady On',
  pulse: 'Pulse',
  flicker: 'Flicker',
  alert: 'Alert',
  pwr: 'Power On',
  ftl: 'FTL Active',
  dmg: 'Damaged',
};

const PIVOT_LABELS: Readonly<Record<'c' | 'lo' | 'hi', string>> = {
  c: 'Center',
  lo: 'Low Edge',
  hi: 'High Edge',
};

const MOTION_LABELS: Readonly<Record<Exclude<ModMotionKind, 'none'>, string>> = {
  spin: 'Spin',
  slide: 'Slide',
  hinge: 'Hinge',
  bob: 'Bob',
  pulse: 'Pulse',
};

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

export interface ModBehaviorsSectionOptions {
  /** Shared live registry. Defaults to an empty registry refreshed on demand. */
  readonly registry?: ModFeatureRegistry;
  /** Commits a new group string as one undo step (via `api.setPartGroup(partId, nextGroup || null)`). */
  readonly onApplyGroup?: (nextGroup: string) => void;
  /** Optional status bar reporter. */
  readonly status?: (text: string) => void;
  /** Optional eligibility probe for the currently selected part's display face. */
  readonly checkEligibility?: (partId: number, display: ParsedDisplayTag, hologram: boolean) => DisplayEligibilityInput | null;
  /** Optional one-click fix callback when a display face is ineligible or lacks glow. */
  readonly onFixEligibility?: (partId: number, display: ParsedDisplayTag, hologram: boolean) => void;
  /** Optional toggle for live motion playback in ModOverlays. */
  readonly isPlaying?: () => boolean;
  readonly onTogglePlay?: () => void;
  /** Optional shortcut to open the Model workspace Motion Editor panel. */
  readonly onOpenMotionEditor?: () => void;
  /** Optional per-part fallback mesh preview toggle for Custom Model Rigs. */
  readonly isShowingFallback?: (partId: number) => boolean;
  readonly onToggleFallback?: (partId: number, show: boolean) => void;
  /** Optional callback to open Mod Manager (defaults to `globalThis.drydockMods.open()`). */
  readonly onOpenModManager?: () => void;
}

export interface PackRefChoice {
  readonly id: string;
  readonly name: string;
  readonly signed: boolean;
}

interface AddMenuItem {
  readonly id: string;
  readonly label: string;
  readonly subtitle: string;
  readonly searchText: string;
  readonly apply: (group: string) => { readonly ok: true; readonly group: string } | { readonly ok: false; readonly error: string };
}

/* ---- Pure helpers (exported for unit tests and reuse) ---- */

/** Converts tag `speedTenths` to human units: deg/s for `spin`, Hz for cycle motions. */
export function animSpeedToHuman(motion: Exclude<ModMotionKind, 'none'>, speedTenths: number): number {
  void motion;
  return Math.round(speedTenths) / 10;
}

/** Unit label for a motion's speed control. */
export function animSpeedUnit(motion: Exclude<ModMotionKind, 'none'>): string {
  return motion === 'spin' ? 'deg/s' : 'Hz';
}

/** Converts human-unit speed (`deg/s` or `Hz`) back to clamped integer tenths (`0..9999`). */
export function humanSpeedToAnimTenths(motion: Exclude<ModMotionKind, 'none'>, value: number): number {
  void motion;
  if (!Number.isFinite(value)) return 0;
  return Math.max(0, Math.min(9999, Math.round(value * 10)));
}

/** Converts tag `rangeTenths` to human units (`deg` for hinge, `ft` for slide/bob, `%` for pulse). */
export function animRangeToHuman(motion: Exclude<ModMotionKind, 'none'>, rangeTenths: number): number {
  void motion;
  return Math.round(rangeTenths) / 10;
}

/** Unit label for a motion's range control (`''` when range is hidden, i.e., `spin`). */
export function animRangeUnit(motion: Exclude<ModMotionKind, 'none'>): string {
  if (motion === 'spin') return '';
  if (motion === 'hinge') return 'deg';
  if (motion === 'pulse') return '%';
  return 'ft';
}

/** Converts human-unit range back to clamped integer tenths (`0..9999`). */
export function humanRangeToAnimTenths(motion: Exclude<ModMotionKind, 'none'>, value: number): number {
  void motion;
  if (!Number.isFinite(value)) return 0;
  return Math.max(0, Math.min(9999, Math.round(value * 10)));
}

/** Validates a manifest `text` parameter (no whitespace, max length <= 32). */
export function validateTextParam(value: string, maxLength = 32): string | null {
  const cap = Math.min(Math.max(1, Math.floor(maxLength)), 32);
  if (/\s/.test(value)) return 'Spaces and whitespace are not allowed in tag text.';
  if (value.length > cap) return `Text must be at most ${cap} characters (${value.length} / ${cap}).`;
  return null;
}

/** Lists enabled packs matching a `pack-ref` parameter's `pack_type`. */
export function packRefChoicesForType(catalog: ModFeatureCatalog, packType: ModPackType): readonly PackRefChoice[] {
  const list =
    packType === 'voice'
      ? catalog.voicePacks
      : packType === 'klaxon'
        ? catalog.klaxonPacks
        : packType === 'models'
          ? catalog.modelPacks
          : packType === 'npc'
            ? (catalog.npcPacks ?? [])
            : catalog.displayPacks;
  return list.map((p) => ({ id: p.id, name: p.name, signed: p.signed }));
}

/** Extracts a mod or pack ID from an unrecognized `#osm1-x-<id>-...` / `#osm1-<pack>-...` tag for plain-English messaging. */
export function extractMissingModId(tag: string, knownModIds: Iterable<string> = []): string | null {
  if (tag.startsWith('#osm1-x-')) {
    return matchCustomModId(tag, knownModIds);
  }
  if (tag.startsWith('#osm1-model-')) {
    const rest = tag.slice('#osm1-model-'.length);
    const pack = rest.split('-')[0] ?? '';
    return pack.length > 0 ? pack : null;
  }
  if (tag.startsWith('#osm1-')) {
    const rest = tag.slice('#osm1-'.length);
    const pack = rest.split('-')[0] ?? '';
    if (pack.length > 0 && pack !== 'anim' && pack !== 'light' && pack !== 'model' && pack !== 'x') {
      return pack;
    }
  }
  return null;
}

/** Evaluates display face eligibility and glow hint. */
export function checkDisplayEligibility(input: DisplayEligibilityInput): DisplayEligibilityResult {
  const reasons: string[] = [];
  if (!input.flat || !input.rectangular) reasons.push('Pick a flat, rectangular face for a mod display.');
  if (!input.painted) reasons.push('Give this face a flat painted color or material before tagging it as a display.');
  if (input.hologram && !input.level) reasons.push('Hologram displays need a level face (top pointing up).');
  return {
    eligible: reasons.length === 0,
    reasons,
    glowHint: !input.glow,
  };
}

/** Formats the live UTF-8 byte counter text for `group`. */
export function formatByteCounter(group: string): { readonly bytes: number; readonly text: string; readonly overLimit: boolean } {
  const bytes = utf8ByteLength(group);
  return {
    bytes,
    text: `${bytes} / ${MAX_MOD_GROUP_BYTES} bytes`,
    overLimit: bytes > MAX_MOD_GROUP_BYTES,
  };
}

function defaultOpenModManager(): void {
  const win = globalThis as unknown as { drydockMods?: { open?: () => void } };
  win.drydockMods?.open?.();
}

function mk<K extends keyof HTMLElementTagNameMap>(tag: K, className = '', text?: string): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function mkBtn(label: string, onClick: () => void, className = '', dataAction?: string): HTMLButtonElement {
  const b = mk('button', className, label);
  b.type = 'button';
  if (dataAction) b.dataset.action = dataAction;
  b.addEventListener('click', onClick);
  return b;
}

function mkCard(cardKind: string, titleText: string, onRemove?: () => void): { card: HTMLElement; body: HTMLElement; head: HTMLElement } {
  const card = mk('section', 'mod-behavior-card');
  card.dataset.card = cardKind;
  card.style.border = '1px solid var(--line)';
  card.style.borderRadius = '4px';
  card.style.padding = '8px';
  card.style.marginTop = '8px';
  card.style.background = 'var(--bg-field)';

  const head = mk('div', 'mod-behavior-head');
  head.style.display = 'flex';
  head.style.alignItems = 'center';
  head.style.justifyContent = 'space-between';
  head.style.gap = '4px';
  head.style.marginBottom = '4px';
  head.append(mk('strong', 'mod-behavior-title', titleText));
  if (onRemove) {
    const rm = mkBtn('Remove', onRemove, 'mod-behavior-remove', 'remove-behavior');
    head.append(rm);
  }
  const body = mk('div', 'mod-behavior-body');
  body.style.display = 'flex';
  body.style.flexDirection = 'column';
  body.style.gap = '4px';
  card.append(head, body);
  return { card, body, head };
}

function mkRow(labelText: string, control: HTMLElement): HTMLElement {
  const row = mk('label', 'prop mod-behavior-row');
  row.style.display = 'flex';
  row.style.alignItems = 'center';
  row.style.justifyContent = 'space-between';
  row.style.gap = '8px';
  const lbl = mk('span', 'name', labelText);
  lbl.style.color = 'var(--text-dim)';
  row.append(lbl, control);
  return row;
}

function mkErrorLine(text = ''): HTMLElement {
  const err = mk('p', 'mod-behavior-error', text);
  err.style.margin = '2px 0 0';
  err.style.fontSize = '11px';
  err.style.color = 'var(--problem)';
  err.hidden = text.length === 0;
  return err;
}

function displayOptionKey(pack: string | null, kind: string): string {
  return pack ? `${pack}:${kind}` : kind;
}

function findRegisteredDisplay(registry: ModFeatureRegistry, tag: ParsedDisplayTag): RegisteredDisplayKind | undefined {
  return registry.resolveDisplayByTag(tag.pack, tag.kind);
}

function findBehaviorForCustom(registry: ModFeatureRegistry, custom: ParsedCustomTag): RegisteredModBehavior | undefined {
  const entry = registry.getById(custom.key);
  if (entry && 'params' in entry && 'tag' in entry) return entry as RegisteredModBehavior;
  return registry.getBehaviors().find((b) => b.tag.prefix === custom.prefix);
}

export class ModBehaviorsSection {
  readonly element: HTMLElement;
  private readonly registry: ModFeatureRegistry;
  private readonly headerRow: HTMLElement;
  private readonly addBtn: HTMLButtonElement;
  private readonly addMenu: HTMLElement;
  private readonly addSearch: HTMLInputElement;
  private readonly addList: HTMLElement;
  private readonly cardsEl: HTMLElement;
  private readonly inlineError: HTMLElement;
  private readonly rawDetails: HTMLDetailsElement;
  private readonly rawInput: HTMLInputElement;
  private readonly rawCount: HTMLElement;
  private readonly rawError: HTMLElement;
  private readonly unsubRegistry: () => void;

  private currentGroup = '';
  private currentPartId: number | null = null;
  private menuOpen = false;

  constructor(private readonly opts: ModBehaviorsSectionOptions = {}) {
    this.registry = opts.registry ?? new ModFeatureRegistry();

    this.element = mk('div', 'mod-behaviors-section');
    this.element.hidden = true;
    this.element.style.marginTop = '12px';
    this.element.style.paddingTop = '8px';
    this.element.style.borderTop = '1px solid var(--line)';

    this.headerRow = mk('div', 'mod-behaviors-head');
    this.headerRow.style.display = 'flex';
    this.headerRow.style.alignItems = 'center';
    this.headerRow.style.justifyContent = 'space-between';
    this.headerRow.style.gap = '4px';
    this.headerRow.append(mk('h3', '', 'Mod Behaviors'));

    this.addBtn = mkBtn('+ Add Mod Behavior…', () => this.toggleAddMenu(), 'mod-behaviors-add', 'add-mod-behavior');
    this.headerRow.append(this.addBtn);

    this.addMenu = mk('div', 'mod-behaviors-menu');
    this.addMenu.hidden = true;
    this.addMenu.dataset.panel = 'add-behavior-menu';
    this.addMenu.style.border = '1px solid var(--line-strong)';
    this.addMenu.style.borderRadius = '4px';
    this.addMenu.style.padding = '8px';
    this.addMenu.style.marginTop = '4px';
    this.addMenu.style.background = 'var(--bg-panel)';

    this.addSearch = mk('input', 'mod-behaviors-search');
    this.addSearch.type = 'search';
    this.addSearch.placeholder = 'Search mod behaviors…';
    this.addSearch.dataset.field = 'add-behavior-search';
    this.addSearch.setAttribute('aria-label', 'Search mod behaviors');
    this.addSearch.style.width = '100%';
    this.addSearch.addEventListener('input', () => this.renderAddMenuItems());
    this.addSearch.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        this.closeAddMenu();
      }
    });

    this.addList = mk('div', 'mod-behaviors-menu-list');
    this.addList.style.display = 'flex';
    this.addList.style.flexDirection = 'column';
    this.addList.style.gap = '2px';
    this.addList.style.marginTop = '4px';
    this.addMenu.append(this.addSearch, this.addList);

    this.inlineError = mkErrorLine();
    this.cardsEl = mk('div', 'mod-behaviors-cards');

    // Collapsed Advanced: Raw Group Tag editor.
    this.rawDetails = mk('details', 'mod-raw-group');
    this.rawDetails.open = false;
    this.rawDetails.dataset.section = 'raw-group';
    this.rawDetails.style.marginTop = '8px';
    const rawSummary = mk('summary', '', 'Advanced: Raw Group Tag');
    rawSummary.style.cursor = 'pointer';
    rawSummary.style.color = 'var(--text-dim)';
    rawSummary.style.fontSize = '11px';

    const rawBody = mk('div', 'mod-raw-group-body');
    rawBody.style.display = 'flex';
    rawBody.style.flexDirection = 'column';
    rawBody.style.gap = '4px';
    rawBody.style.marginTop = '4px';

    this.rawInput = mk('input', 'mod-raw-group-input');
    this.rawInput.type = 'text';
    this.rawInput.autocomplete = 'off';
    this.rawInput.spellcheck = false;
    this.rawInput.dataset.field = 'raw-group';
    this.rawInput.setAttribute('aria-label', 'Raw group tag');
    this.rawInput.addEventListener('input', () => this.syncRawCounter());
    this.rawInput.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') {
        e.preventDefault();
        this.commitRawGroup();
      }
    });

    this.rawCount = mk('span', 'mod-raw-group-count');
    this.rawCount.dataset.readout = 'raw-group-bytes';
    this.rawCount.style.fontSize = '11px';

    this.rawError = mkErrorLine();
    this.rawError.dataset.error = 'raw-group-error';

    const rawActions = mk('div', 'buttons');
    rawActions.style.display = 'flex';
    rawActions.style.alignItems = 'center';
    rawActions.style.justifyContent = 'space-between';
    rawActions.style.gap = '4px';

    const rawButtons = mk('div', '');
    rawButtons.style.display = 'flex';
    rawButtons.style.gap = '4px';

    const copyBtn = mkBtn(
      'Copy',
      () => {
        void navigator.clipboard?.writeText(this.rawInput.value).catch(() => undefined);
        this.opts.status?.('Group tag copied.');
      },
      '',
      'copy-raw-group',
    );
    const applyBtn = mkBtn('Apply', () => this.commitRawGroup(), 'primary', 'apply-raw-group');
    rawButtons.append(copyBtn, applyBtn);
    rawActions.append(this.rawCount, rawButtons);
    rawBody.append(this.rawInput, this.rawError, rawActions);
    this.rawDetails.append(rawSummary, rawBody);

    this.element.append(this.headerRow, this.addMenu, this.inlineError, this.cardsEl, this.rawDetails);
    this.unsubRegistry = this.registry.onChange(() => {
      if (!this.element.hidden) this.render();
    });
  }

  /** Shows the section for a selected part's group string (or hides when `groupName === null`). */
  show(groupName: string | null, partId: number | null = null): void {
    if (groupName === null) {
      this.element.hidden = true;
      this.currentPartId = null;
      this.closeAddMenu();
      return;
    }
    this.element.hidden = false;
    this.currentGroup = groupName;
    this.currentPartId = partId;
    this.inlineError.textContent = '';
    this.inlineError.hidden = true;
    this.rawInput.value = groupName;
    this.syncRawCounter();
    this.render();
  }

  dispose(): void {
    this.unsubRegistry();
    this.element.remove();
  }

  private openModManager(): void {
    if (this.opts.onOpenModManager) this.opts.onOpenModManager();
    else defaultOpenModManager();
  }

  private applyGroup(nextGroup: string): boolean {
    const bytes = utf8ByteLength(nextGroup);
    if (bytes > MAX_MOD_GROUP_BYTES) {
      const msg = `Cannot save tag: group string is ${bytes} UTF-8 bytes, over the ${MAX_MOD_GROUP_BYTES}-byte limit.`;
      this.inlineError.textContent = msg;
      this.inlineError.hidden = false;
      this.opts.status?.(msg);
      return false;
    }
    this.inlineError.textContent = '';
    this.inlineError.hidden = true;
    this.currentGroup = nextGroup;
    this.rawInput.value = nextGroup;
    this.syncRawCounter();
    this.render();
    this.opts.onApplyGroup?.(nextGroup);
    return true;
  }

  private removeKey(key: string): void {
    const next = removeBehaviorTag(this.currentGroup, key, this.registry);
    this.applyGroup(next);
  }

  private upsert(behavior: string | RegisteredModBehavior, value: Parameters<typeof upsertBehaviorTag>[2]): boolean {
    const res = upsertBehaviorTag(this.currentGroup, behavior, value, this.registry);
    if (!res.ok) {
      this.inlineError.textContent = res.error;
      this.inlineError.hidden = false;
      this.opts.status?.(res.error);
      return false;
    }
    return this.applyGroup(res.group);
  }

  private syncRawCounter(): void {
    const info = formatByteCounter(this.rawInput.value);
    this.rawCount.textContent = info.text;
    this.rawCount.style.color = info.overLimit ? 'var(--problem)' : 'var(--text-dim)';
    if (info.overLimit) {
      this.rawError.textContent = `Group tag is ${info.bytes} UTF-8 bytes, which exceeds the ${MAX_MOD_GROUP_BYTES}-byte limit. Shorten the room name or remove a tag before applying.`;
      this.rawError.hidden = false;
    } else {
      this.rawError.textContent = '';
      this.rawError.hidden = true;
    }
  }

  private commitRawGroup(): boolean {
    const next = this.rawInput.value;
    const info = formatByteCounter(next);
    if (info.overLimit) {
      this.rawError.textContent = `Cannot apply: ${info.bytes} UTF-8 bytes exceeds the ${MAX_MOD_GROUP_BYTES}-byte limit.`;
      this.rawError.hidden = false;
      this.opts.status?.(this.rawError.textContent);
      return false;
    }
    this.rawError.textContent = '';
    this.rawError.hidden = true;
    return this.applyGroup(next);
  }

  private toggleAddMenu(): void {
    this.menuOpen = !this.menuOpen;
    this.addMenu.hidden = !this.menuOpen;
    if (this.menuOpen) {
      this.addSearch.value = '';
      this.renderAddMenuItems();
      this.addSearch.focus?.();
    }
  }

  private closeAddMenu(): void {
    this.menuOpen = false;
    this.addMenu.hidden = true;
  }

  private buildAddMenuItems(): AddMenuItem[] {
    const items: AddMenuItem[] = [];
    let hasAnim = false;
    let hasLight = false;

    for (const beh of this.registry.getBehaviors()) {
      if (beh.tag.family === 'anim') hasAnim = true;
      if (beh.tag.family === 'light') hasLight = true;
      items.push({
        id: beh.qualifiedId,
        label: beh.name,
        subtitle: `${beh.modName} · ${beh.category}`,
        searchText: `${beh.name} ${beh.description} ${beh.modName} ${beh.category} ${beh.tag.family} ${beh.tag.prefix}`.toLowerCase(),
        apply: (group) => {
          if (beh.tag.family === 'display') {
            const prefix = beh.tag.prefix;
            const kindMatch = prefix.startsWith('#osd1-') || prefix.startsWith('#osd2-')
              ? { pack: null, kind: prefix.slice(6) }
              : prefix.startsWith('#osm1-')
                ? (() => {
                    const rest = prefix.slice(6);
                    const dash = rest.indexOf('-');
                    return dash > 0 ? { pack: rest.slice(0, dash), kind: rest.slice(dash + 1) } : { pack: null, kind: rest };
                  })()
                : { pack: null, kind: 'status' };
            return upsertBehaviorTag(group, 'display', { kind: kindMatch.kind, pack: kindMatch.pack }, this.registry);
          }
          if (beh.tag.family === 'anim') {
            return upsertBehaviorTag(group, 'anim', { motion: 'spin', axis: 'z', speedTenths: 300, rangeTenths: 0, trigger: 'always', pivot: 'c' }, this.registry);
          }
          if (beh.tag.family === 'light') {
            return upsertBehaviorTag(group, 'light', { hexRgb: DEFAULT_LIGHT_HEX, rangeFt: 24, behavior: 'on', coneDeg: null }, this.registry);
          }
          if (beh.tag.family === 'model') {
            const rest = beh.tag.prefix.startsWith('#osm1-model-') ? beh.tag.prefix.slice(12) : '';
            const dash = rest.indexOf('-');
            const pack = dash > 0 ? rest.slice(0, dash) : '';
            const rigId = dash > 0 ? rest.slice(dash + 1) : '';
            return upsertBehaviorTag(group, 'model', { pack, rigId, trigger: 'always' }, this.registry);
          }
          const defaults: Record<string, ModParamValue> = {};
          for (const p of beh.params) {
            if (p.type === 'pack-ref') {
              defaults[p.id] = p.default ?? packRefChoicesForType(this.registry.getCatalog(), p.pack_type)[0]?.id ?? '';
            } else {
              defaults[p.id] = p.default;
            }
          }
          return upsertBehaviorTag(group, beh, defaults, this.registry);
        },
      });
    }

    if (!hasAnim) {
      items.unshift({
        id: 'builtin:anim',
        label: 'Animated Motion',
        subtitle: 'Built-in · motion',
        searchText: 'animated motion spin slide hinge bob pulse anim',
        apply: (group) =>
          upsertBehaviorTag(group, 'anim', { motion: 'spin', axis: 'z', speedTenths: 300, rangeTenths: 0, trigger: 'always', pivot: 'c' }, this.registry),
      });
    }
    if (!hasLight) {
      items.unshift({
        id: 'builtin:light',
        label: 'Mod Light',
        subtitle: 'Built-in · lights',
        searchText: 'mod light dynamic point spot glow lamp',
        apply: (group) =>
          upsertBehaviorTag(group, 'light', { hexRgb: DEFAULT_LIGHT_HEX, rangeFt: 24, behavior: 'on', coneDeg: null }, this.registry),
      });
    }
    return items;
  }

  private renderAddMenuItems(): void {
    const q = this.addSearch.value.trim().toLowerCase();
    const matches = this.buildAddMenuItems().filter((item) => q.length === 0 || item.searchText.includes(q));
    this.addList.replaceChildren();
    if (matches.length === 0) {
      const empty = mk('p', 'note', 'No matching mod behaviors enabled.');
      empty.style.margin = '4px 0';
      this.addList.append(empty);
      return;
    }
    for (const item of matches) {
      const btn = mkBtn(
        '',
        () => {
          const res = item.apply(this.currentGroup);
          if (!res.ok) {
            this.inlineError.textContent = res.error;
            this.inlineError.hidden = false;
            this.opts.status?.(res.error);
            return;
          }
          this.closeAddMenu();
          this.applyGroup(res.group);
        },
        'mod-behaviors-menu-item',
      );
      btn.dataset.behaviorId = item.id;
      btn.style.display = 'flex';
      btn.style.justifyContent = 'space-between';
      btn.style.alignItems = 'center';
      btn.style.gap = '8px';
      btn.style.textAlign = 'left';
      const title = mk('span', '', item.label);
      const sub = mk('span', '', item.subtitle);
      sub.style.color = 'var(--text-dim)';
      sub.style.fontSize = '11px';
      btn.append(title, sub);
      this.addList.append(btn);
    }
  }

  private render(): void {
    const parsed = parseGroupTags(this.currentGroup, this.registry);
    const cards: HTMLElement[] = [];

    // 1. Display card or Missing Mod card if display pack/kind is not enabled.
    if (parsed.display) {
      const reg = findRegisteredDisplay(this.registry, parsed.display);
      if (reg) {
        cards.push(this.buildDisplayCard(parsed.display, reg));
      } else {
        cards.push(this.buildMissingCard(parsed.display.raw, parsed.display.pack ?? 'display mod'));
      }
    }

    // 2. Motion card.
    if (parsed.anim) {
      cards.push(this.buildMotionCard(parsed.anim));
    }

    // 3. Mod Light card.
    if (parsed.light) {
      cards.push(this.buildLightCard(parsed.light));
    }

    // 4. Custom Model Rig card or Missing Mod card if pack/rig is not enabled.
    if (parsed.model) {
      const rig = this.registry.getModelRigs().find((r) => r.packId === parsed.model!.pack && r.rigId === parsed.model!.rigId);
      if (rig) {
        cards.push(this.buildModelCard(parsed.model));
      } else {
        cards.push(this.buildMissingCard(parsed.model.raw, parsed.model.pack));
      }
    }

    // 5. Generic Manifest Behavior cards (auto-rendered from params[]).
    for (const custom of parsed.custom) {
      const beh = findBehaviorForCustom(this.registry, custom);
      if (beh) {
        cards.push(this.buildGenericBehaviorCard(custom, beh));
      } else {
        cards.push(this.buildMissingCard(custom.raw, custom.modId));
      }
    }

    // 6. Missing Mod / Unrecognized Tag read-only cards (never silently dropped!).
    const knownModIds = this.registry.getKnownModIds();
    for (const raw of parsed.unknownTags) {
      cards.push(this.buildMissingCard(raw, extractMissingModId(raw, knownModIds)));
    }

    if (cards.length === 0) {
      const empty = mk('p', 'note', 'No mod behaviors attached. Use "+ Add Mod Behavior…" to add one.');
      empty.dataset.empty = 'true';
      empty.style.margin = '4px 0';
      this.cardsEl.replaceChildren(empty);
    } else {
      this.cardsEl.replaceChildren(...cards);
    }
  }

  private buildDisplayCard(tag: ParsedDisplayTag, reg: RegisteredDisplayKind): HTMLElement {
    const { card, body } = mkCard('display', reg.hologram ? 'Hologram Display' : 'Display', () => this.removeKey('display'));

    // Kind dropdown combining code mods + displays.json packs.
    const kindSelect = mk('select');
    kindSelect.dataset.field = 'display-kind';
    kindSelect.setAttribute('aria-label', 'Display kind');
    const allDisplays = this.registry.getDisplayKinds();
    for (const d of allDisplays) {
      const val = displayOptionKey(d.packId, d.kind);
      const label = d.packId ? `${d.name} (${d.modName})` : `${d.name} (mod)`;
      kindSelect.append(new Option(label, val));
    }
    const curVal = displayOptionKey(tag.pack, tag.kind);
    kindSelect.value = curVal;

    const commitDisplay = (patch: Partial<{ pack: string | null; kind: string; look: number; high: boolean; scale100: number; raise10: number; holo: boolean; up: boolean }>): void => {
      const nextPack = patch.pack !== undefined ? patch.pack : tag.pack;
      const next = formatDisplayTag({
        ...(nextPack === null && tag.version ? { version: tag.version } : {}),
        pack: nextPack,
        kind: patch.kind ?? tag.kind,
        look: patch.look ?? tag.look,
        high: patch.high ?? tag.high,
        scale100: patch.scale100 ?? tag.scale100,
        raise10: patch.raise10 ?? tag.raise10,
        holo: patch.holo ?? tag.holo,
        up: patch.up ?? tag.up,
      });
      this.upsert('display', next);
    };

    kindSelect.addEventListener('change', () => {
      const chosen = allDisplays.find((d) => displayOptionKey(d.packId, d.kind) === kindSelect.value);
      if (!chosen) return;
      commitDisplay({ pack: chosen.packId, kind: chosen.kind });
    });
    body.append(mkRow('Kind', kindSelect));

    // Look 0..99 (or dropdown when pack defines named looks).
    if (reg.looks && reg.looks.length > 0) {
      const lookSelect = mk('select');
      lookSelect.dataset.field = 'display-look';
      lookSelect.setAttribute('aria-label', 'Display look');
      reg.looks.forEach((l, i) => lookSelect.append(new Option(l.name ?? `Look ${i}`, String(i))));
      lookSelect.value = String(Math.min(tag.look, reg.looks.length - 1));
      lookSelect.addEventListener('change', () => commitDisplay({ look: Number(lookSelect.value) || 0 }));
      body.append(mkRow('Look', lookSelect));
    } else {
      const lookInput = mk('input');
      lookInput.type = 'number';
      lookInput.min = '0';
      lookInput.max = '99';
      lookInput.step = '1';
      lookInput.dataset.field = 'display-look';
      lookInput.setAttribute('aria-label', 'Display look');
      lookInput.value = String(tag.look);
      lookInput.addEventListener('change', () => commitDisplay({ look: Math.max(0, Math.min(99, Math.round(Number(lookInput.value) || 0))) }));
      body.append(mkRow('Look (0–99)', lookInput));
    }

    // High contrast toggle.
    const highInput = mk('input');
    highInput.type = 'checkbox';
    highInput.dataset.field = 'display-high';
    highInput.checked = tag.high;
    highInput.addEventListener('change', () => commitDisplay({ high: highInput.checked }));
    body.append(mkRow('High contrast', highInput));

    // Scale %.
    const scaleWrap = mk('span', 'range-row');
    scaleWrap.style.display = 'flex';
    scaleWrap.style.alignItems = 'center';
    scaleWrap.style.gap = '4px';
    const scaleInput = mk('input');
    scaleInput.type = 'number';
    scaleInput.min = '10';
    scaleInput.max = '999';
    scaleInput.step = '5';
    scaleInput.dataset.field = 'display-scale';
    scaleInput.setAttribute('aria-label', 'Display scale percent');
    scaleInput.value = String(tag.scale100);
    scaleInput.addEventListener('change', () => commitDisplay({ scale100: Math.max(10, Math.min(999, Math.round(Number(scaleInput.value) || 100))) }));
    scaleWrap.append(scaleInput, mk('span', 'unit', '%'));
    body.append(mkRow('Scale', scaleWrap));

    // Raise height (-f<2-3 digits>, tenths of a foot).
    const raiseWrap = mk('span', 'range-row');
    raiseWrap.style.display = 'flex';
    raiseWrap.style.alignItems = 'center';
    raiseWrap.style.gap = '4px';
    const raiseInput = mk('input');
    raiseInput.type = 'number';
    raiseInput.min = '0';
    raiseInput.max = '99.9';
    raiseInput.step = '0.5';
    raiseInput.dataset.field = 'display-raise';
    raiseInput.setAttribute('aria-label', 'Display raise height (feet)');
    raiseInput.value = String((tag.raise10 ?? 0) / 10);
    raiseInput.addEventListener('change', () => {
      const ft = Number(raiseInput.value);
      const raise10 = Number.isFinite(ft) ? Math.max(0, Math.min(999, Math.round(ft * 10))) : 0;
      commitDisplay({ raise10 });
    });
    raiseWrap.append(raiseInput, mk('span', 'unit', 'ft'));
    body.append(mkRow('Height (-f)', raiseWrap));

    // Hologram override (-holo).
    const holoInput = mk('input');
    holoInput.type = 'checkbox';
    holoInput.dataset.field = 'display-holo';
    holoInput.setAttribute('aria-label', 'Hologram mode (-holo)');
    holoInput.checked = Boolean(tag.holo);
    holoInput.addEventListener('change', () => commitDisplay({ holo: holoInput.checked }));
    body.append(mkRow('Hologram (-holo)', holoInput));

    // -up toggle.
    const upInput = mk('input');
    upInput.type = 'checkbox';
    upInput.dataset.field = 'display-up';
    upInput.checked = tag.up;
    upInput.addEventListener('change', () => commitDisplay({ up: upInput.checked }));
    body.append(mkRow('Rise up (-up)', upInput));

    // Live eligibility badge + one-click fix callback.
    if (this.opts.checkEligibility && this.currentPartId !== null) {
      const isHolo = reg.hologram || Boolean(tag.holo);
      const probe = this.opts.checkEligibility(this.currentPartId, tag, isHolo);
      if (probe) {
        const res = checkDisplayEligibility(probe);
        const badgeRow = mk('div', 'mod-eligibility');
        badgeRow.dataset.status = res.eligible ? (res.glowHint ? 'hint' : 'ok') : 'invalid';
        badgeRow.style.display = 'flex';
        badgeRow.style.flexDirection = 'column';
        badgeRow.style.gap = '4px';
        badgeRow.style.padding = '4px';
        badgeRow.style.borderRadius = '3px';
        badgeRow.style.fontSize = '11px';

        const badge = mk('span', 'mod-eligibility-badge');
        badge.style.color = res.eligible ? (res.glowHint ? 'var(--warning)' : 'var(--ok)') : 'var(--problem)';
        badge.textContent = res.eligible
          ? res.glowHint
            ? 'Eligible — tip: enable face glow so this display stays bright.'
            : 'Face eligible for display'
          : res.reasons[0] ?? 'Face is not eligible for a display.';
        badgeRow.append(badge);

        if ((!res.eligible || res.glowHint) && this.opts.onFixEligibility) {
          const fixLabel = res.eligible ? 'Enable Face Glow' : 'Fix Display Face';
          const fixBtn = mkBtn(
            fixLabel,
            () => {
              if (this.currentPartId !== null) this.opts.onFixEligibility?.(this.currentPartId, tag, isHolo);
            },
            '',
            'fix-eligibility',
          );
          badgeRow.append(fixBtn);
        }
        body.append(badgeRow);
      }
    }

    return card;
  }

  private buildMotionCard(tag: ParsedAnimTag): HTMLElement {
    const { card, body } = mkCard('motion', 'Motion', () => this.removeKey('anim'));

    const commitAnim = (patch: Partial<{ motion: Exclude<ModMotionKind, 'none'>; axis: ModAxisValue; speedTenths: number; rangeTenths: number; trigger: ModTriggerValue; pivot: 'c' | 'lo' | 'hi' }>): void => {
      const next = formatAnimTag({
        motion: patch.motion ?? tag.motion,
        axis: patch.axis ?? tag.axis,
        speedTenths: patch.speedTenths ?? tag.speedTenths,
        rangeTenths: patch.rangeTenths ?? tag.rangeTenths,
        trigger: patch.trigger ?? tag.trigger,
        pivot: patch.pivot ?? tag.pivot,
      });
      this.upsert('anim', next);
    };

    const motionSel = mk('select');
    motionSel.dataset.field = 'motion-kind';
    motionSel.setAttribute('aria-label', 'Motion kind');
    for (const m of MOTION_CHOICES) motionSel.append(new Option(MOTION_LABELS[m], m));
    motionSel.value = tag.motion;
    motionSel.addEventListener('change', () => commitAnim({ motion: motionSel.value as Exclude<ModMotionKind, 'none'> }));
    body.append(mkRow('Motion', motionSel));

    const axisSel = mk('select');
    axisSel.dataset.field = 'motion-axis';
    axisSel.setAttribute('aria-label', 'Motion axis');
    for (const a of MOD_AXIS_VALUES) axisSel.append(new Option(a.toUpperCase(), a));
    axisSel.value = tag.axis;
    axisSel.addEventListener('change', () => commitAnim({ axis: axisSel.value as ModAxisValue }));
    body.append(mkRow('Axis', axisSel));

    const speedWrap = mk('span', 'range-row');
    speedWrap.style.display = 'flex';
    speedWrap.style.alignItems = 'center';
    speedWrap.style.gap = '4px';
    const speedInput = mk('input');
    speedInput.type = 'number';
    speedInput.min = '0';
    speedInput.max = '999.9';
    speedInput.step = '0.5';
    speedInput.dataset.field = 'motion-speed';
    speedInput.setAttribute('aria-label', `Motion speed (${animSpeedUnit(tag.motion)})`);
    speedInput.value = String(animSpeedToHuman(tag.motion, tag.speedTenths));
    speedInput.addEventListener('change', () => commitAnim({ speedTenths: humanSpeedToAnimTenths(tag.motion, Number(speedInput.value)) }));
    speedWrap.append(speedInput, mk('span', 'unit', animSpeedUnit(tag.motion)));
    body.append(mkRow('Speed', speedWrap));

    const rangeUnit = animRangeUnit(tag.motion);
    if (rangeUnit) {
      const rangeWrap = mk('span', 'range-row');
      rangeWrap.style.display = 'flex';
      rangeWrap.style.alignItems = 'center';
      rangeWrap.style.gap = '4px';
      const rangeInput = mk('input');
      rangeInput.type = 'number';
      rangeInput.min = '0';
      rangeInput.max = '999.9';
      rangeInput.step = '0.5';
      rangeInput.dataset.field = 'motion-range';
      rangeInput.setAttribute('aria-label', `Motion range (${rangeUnit})`);
      rangeInput.value = String(animRangeToHuman(tag.motion, tag.rangeTenths));
      rangeInput.addEventListener('change', () => commitAnim({ rangeTenths: humanRangeToAnimTenths(tag.motion, Number(rangeInput.value)) }));
      rangeWrap.append(rangeInput, mk('span', 'unit', rangeUnit));
      body.append(mkRow('Range', rangeWrap));
    }

    const trigSel = mk('select');
    trigSel.dataset.field = 'motion-trigger';
    trigSel.setAttribute('aria-label', 'Motion trigger');
    for (const tr of MOD_TRIGGER_VALUES) trigSel.append(new Option(TRIGGER_LABELS[tr], tr));
    trigSel.value = tag.trigger;
    trigSel.addEventListener('change', () => commitAnim({ trigger: trigSel.value as ModTriggerValue }));
    body.append(mkRow('Trigger', trigSel));

    const pivotSel = mk('select');
    pivotSel.dataset.field = 'motion-pivot';
    pivotSel.setAttribute('aria-label', 'Motion pivot');
    for (const pv of PIVOT_CHOICES) pivotSel.append(new Option(PIVOT_LABELS[pv], pv));
    pivotSel.value = tag.pivot;
    pivotSel.addEventListener('change', () => commitAnim({ pivot: pivotSel.value as 'c' | 'lo' | 'hi' }));
    body.append(mkRow('Pivot', pivotSel));

    const actions = mk('div', 'buttons');
    actions.style.display = 'flex';
    actions.style.gap = '4px';
    actions.style.marginTop = '4px';
    const playing = this.opts.isPlaying?.() ?? false;
    const playBtn = mkBtn(playing ? 'Stop' : 'Play', () => this.opts.onTogglePlay?.(), playing ? 'on' : '', 'motion-play');
    playBtn.setAttribute('aria-pressed', String(playing));
    actions.append(playBtn);
    if (this.opts.onOpenMotionEditor) {
      actions.append(mkBtn('Open Motion Editor…', () => this.opts.onOpenMotionEditor?.(), '', 'open-motion-editor'));
    }
    body.append(actions);

    return card;
  }

  private buildLightCard(tag: ParsedLightTag): HTMLElement {
    const { card, body } = mkCard('light', 'Mod Light', () => this.removeKey('light'));

    const commitLight = (patch: Partial<{ hexRgb: string; rangeFt: number; behavior: ModLightBehavior; coneDeg: number | null }>): void => {
      const next = formatLightTag({
        hexRgb: patch.hexRgb ?? tag.hexRgb,
        rangeFt: patch.rangeFt ?? tag.rangeFt,
        behavior: patch.behavior ?? tag.behavior,
        coneDeg: patch.coneDeg !== undefined ? patch.coneDeg : tag.coneDeg,
      });
      this.upsert('light', next);
    };

    // Color picker + hex readout.
    const colorWrap = mk('span', 'range-row');
    colorWrap.style.display = 'flex';
    colorWrap.style.alignItems = 'center';
    colorWrap.style.gap = '4px';
    const colorInput = mk('input');
    colorInput.type = 'color';
    colorInput.dataset.field = 'light-color';
    colorInput.setAttribute('aria-label', 'Light color');
    colorInput.value = `#${tag.hexRgb}`;
    const hexReadout = mk('span', 'unit', `#${tag.hexRgb.toUpperCase()}`);
    hexReadout.dataset.readout = 'light-hex';
    colorInput.addEventListener('change', () => {
      const hex = colorInput.value.replace(/^#/, '').toLowerCase();
      hexReadout.textContent = `#${hex.toUpperCase()}`;
      commitLight({ hexRgb: hex });
    });
    colorWrap.append(colorInput, hexReadout);
    body.append(mkRow('Color', colorWrap));

    // Range slider 1–500 ft.
    const rangeWrap = mk('span', 'range-row');
    rangeWrap.style.display = 'flex';
    rangeWrap.style.alignItems = 'center';
    rangeWrap.style.gap = '4px';
    const rangeInput = mk('input');
    rangeInput.type = 'range';
    rangeInput.min = '1';
    rangeInput.max = '500';
    rangeInput.step = '1';
    rangeInput.dataset.field = 'light-range';
    rangeInput.setAttribute('aria-label', 'Light range (ft)');
    rangeInput.value = String(tag.rangeFt);
    const rangeText = mk('span', 'unit', `${tag.rangeFt} ft`);
    rangeText.dataset.readout = 'light-range';
    rangeInput.addEventListener('input', () => {
      rangeText.textContent = `${rangeInput.value} ft`;
    });
    rangeInput.addEventListener('change', () => commitLight({ rangeFt: Math.max(1, Math.min(500, Math.round(Number(rangeInput.value) || 20))) }));
    rangeWrap.append(rangeInput, rangeText);
    body.append(mkRow('Range', rangeWrap));

    // Point / Spot mode + cone angle 1–89°.
    const modeSel = mk('select');
    modeSel.dataset.field = 'light-mode';
    modeSel.setAttribute('aria-label', 'Light mode');
    modeSel.append(new Option('Point', 'point'), new Option('Spot', 'spot'));
    modeSel.value = tag.coneDeg !== null ? 'spot' : 'point';
    modeSel.addEventListener('change', () => {
      if (modeSel.value === 'spot') commitLight({ coneDeg: tag.coneDeg ?? 35 });
      else commitLight({ coneDeg: null });
    });
    body.append(mkRow('Type', modeSel));

    if (tag.coneDeg !== null) {
      const coneWrap = mk('span', 'range-row');
      coneWrap.style.display = 'flex';
      coneWrap.style.alignItems = 'center';
      coneWrap.style.gap = '4px';
      const coneInput = mk('input');
      coneInput.type = 'number';
      coneInput.min = '1';
      coneInput.max = '89';
      coneInput.step = '1';
      coneInput.dataset.field = 'light-cone';
      coneInput.setAttribute('aria-label', 'Spotlight cone angle (degrees)');
      coneInput.value = String(tag.coneDeg);
      coneInput.addEventListener('change', () => commitLight({ coneDeg: Math.max(1, Math.min(89, Math.round(Number(coneInput.value) || 35))) }));
      coneWrap.append(coneInput, mk('span', 'unit', '°'));
      body.append(mkRow('Cone angle', coneWrap));
    }

    // Behavior dropdown.
    const behSel = mk('select');
    behSel.dataset.field = 'light-behavior';
    behSel.setAttribute('aria-label', 'Light behavior');
    for (const b of MOD_LIGHT_BEHAVIORS) behSel.append(new Option(LIGHT_BEHAVIOR_LABELS[b], b));
    behSel.value = tag.behavior;
    behSel.addEventListener('change', () => commitLight({ behavior: behSel.value as ModLightBehavior }));
    body.append(mkRow('Behavior', behSel));

    return card;
  }

  private buildModelCard(tag: ParsedModelTag): HTMLElement {
    const { card, body } = mkCard('model', 'Custom Model Rig', () => this.removeKey('model'));

    const allRigs = this.registry.getModelRigs();
    const packs = new Map<string, string>();
    for (const r of allRigs) {
      if (!packs.has(r.packId)) packs.set(r.packId, r.modName);
    }

    const packSel = mk('select');
    packSel.dataset.field = 'model-pack';
    packSel.setAttribute('aria-label', 'Model pack');
    for (const [id, name] of packs) packSel.append(new Option(`${name} (${id})`, id));
    packSel.value = tag.pack;

    const rigSel = mk('select');
    rigSel.dataset.field = 'model-rig';
    rigSel.setAttribute('aria-label', 'Model rig');
    for (const r of allRigs.filter((x) => x.packId === tag.pack)) {
      rigSel.append(new Option(r.name, r.rigId));
    }
    rigSel.value = tag.rigId;

    packSel.addEventListener('change', () => {
      const firstRig = allRigs.find((r) => r.packId === packSel.value);
      if (!firstRig) return;
      this.upsert('model', formatModelTag({ pack: firstRig.packId, rigId: firstRig.rigId, trigger: tag.trigger }));
    });
    rigSel.addEventListener('change', () => {
      this.upsert('model', formatModelTag({ pack: tag.pack, rigId: rigSel.value, trigger: tag.trigger }));
    });

    const trigSel = mk('select');
    trigSel.dataset.field = 'model-trigger';
    trigSel.setAttribute('aria-label', 'Model trigger');
    for (const tr of MOD_TRIGGER_VALUES) trigSel.append(new Option(TRIGGER_LABELS[tr], tr));
    trigSel.value = tag.trigger;
    trigSel.addEventListener('change', () => {
      this.upsert('model', formatModelTag({ pack: tag.pack, rigId: tag.rigId, trigger: trigSel.value as ModTriggerValue }));
    });

    body.append(mkRow('Pack', packSel), mkRow('Rig', rigSel), mkRow('Trigger', trigSel));

    if (this.opts.onToggleFallback && this.currentPartId !== null) {
      const fallbackCheck = mk('input');
      fallbackCheck.type = 'checkbox';
      fallbackCheck.dataset.field = 'model-fallback';
      fallbackCheck.checked = this.opts.isShowingFallback?.(this.currentPartId) ?? false;
      fallbackCheck.addEventListener('change', () => {
        if (this.currentPartId !== null) this.opts.onToggleFallback?.(this.currentPartId, fallbackCheck.checked);
      });
      body.append(mkRow('Show Fallback Mesh', fallbackCheck));
    }

    return card;
  }

  private buildGenericBehaviorCard(custom: ParsedCustomTag, beh: RegisteredModBehavior): HTMLElement {
    const { card, body } = mkCard('custom', `${beh.name}`, () => this.removeKey(beh.tag.prefix));
    card.dataset.behaviorId = beh.qualifiedId;
    card.dataset.prefix = beh.tag.prefix;

    const values: Record<string, ModParamValue> = { ...custom.values };
    const cardError = mkErrorLine();

    const commitValues = (): boolean => {
      const formatted = formatCustomTag(beh, values);
      if (!formatted.ok) {
        cardError.textContent = formatted.error;
        cardError.hidden = false;
        this.opts.status?.(formatted.error);
        return false;
      }
      cardError.textContent = '';
      cardError.hidden = true;
      return this.upsert(beh, values);
    };

    for (const param of beh.params) {
      body.append(this.buildParamRow(param, values, cardError, commitValues));
    }

    body.append(cardError);
    return card;
  }

  private buildParamRow(
    param: ModParamDef,
    values: Record<string, ModParamValue>,
    cardError: HTMLElement,
    commitValues: () => boolean,
  ): HTMLElement {
    const fieldAttr = `param-${param.id}`;

    switch (param.type) {
      case 'choice': {
        const sel = mk('select');
        sel.dataset.field = fieldAttr;
        sel.setAttribute('aria-label', param.name);
        for (const c of param.choices) sel.append(new Option(c.name, c.value));
        sel.value = String(values[param.id] ?? param.default);
        sel.addEventListener('change', () => {
          values[param.id] = sel.value;
          commitValues();
        });
        return mkRow(param.name, sel);
      }
      case 'number': {
        const input = mk('input');
        input.type = 'number';
        input.min = String(param.min);
        input.max = String(param.max);
        input.step = String(param.step);
        input.dataset.field = fieldAttr;
        input.setAttribute('aria-label', param.name);
        input.value = String(values[param.id] ?? param.default);
        input.addEventListener('change', () => {
          const n = Number(input.value);
          values[param.id] = Math.max(param.min, Math.min(param.max, Number.isFinite(n) ? n : param.default));
          commitValues();
        });
        if (param.unit) {
          const wrap = mk('span', 'range-row');
          wrap.style.display = 'flex';
          wrap.style.alignItems = 'center';
          wrap.style.gap = '4px';
          wrap.append(input, mk('span', 'unit', param.unit));
          return mkRow(param.name, wrap);
        }
        return mkRow(param.name, input);
      }
      case 'range': {
        const wrap = mk('span', 'range-row');
        wrap.style.display = 'flex';
        wrap.style.alignItems = 'center';
        wrap.style.gap = '4px';
        const input = mk('input');
        input.type = 'range';
        input.min = String(param.min);
        input.max = String(param.max);
        input.step = String(param.step);
        input.dataset.field = fieldAttr;
        input.setAttribute('aria-label', param.name);
        const cur = Number(values[param.id] ?? param.default);
        input.value = String(cur);
        const readout = mk('span', 'unit', `${cur}${param.unit ? ` ${param.unit}` : ''}`);
        input.addEventListener('input', () => {
          readout.textContent = `${input.value}${param.unit ? ` ${param.unit}` : ''}`;
        });
        input.addEventListener('change', () => {
          const n = Number(input.value);
          values[param.id] = Math.max(param.min, Math.min(param.max, Number.isFinite(n) ? n : param.default));
          commitValues();
        });
        wrap.append(input, readout);
        return mkRow(param.name, wrap);
      }
      case 'color': {
        const wrap = mk('span', 'range-row');
        wrap.style.display = 'flex';
        wrap.style.alignItems = 'center';
        wrap.style.gap = '4px';
        const rawHex = String(values[param.id] ?? param.default).replace(/^#/, '').toLowerCase();
        const input = mk('input');
        input.type = 'color';
        input.dataset.field = fieldAttr;
        input.setAttribute('aria-label', param.name);
        input.value = `#${rawHex}`;
        const readout = mk('span', 'unit', `#${rawHex.toUpperCase()}`);
        input.addEventListener('change', () => {
          const hex = input.value.replace(/^#/, '').toLowerCase();
          readout.textContent = `#${hex.toUpperCase()}`;
          values[param.id] = hex;
          commitValues();
        });
        wrap.append(input, readout);
        return mkRow(param.name, wrap);
      }
      case 'toggle': {
        const input = mk('input');
        input.type = 'checkbox';
        input.dataset.field = fieldAttr;
        input.setAttribute('aria-label', param.name);
        input.checked = Boolean(values[param.id] ?? param.default);
        input.addEventListener('change', () => {
          values[param.id] = input.checked;
          commitValues();
        });
        return mkRow(param.name, input);
      }
      case 'axis': {
        const sel = mk('select');
        sel.dataset.field = fieldAttr;
        sel.setAttribute('aria-label', param.name);
        for (const a of MOD_AXIS_VALUES) sel.append(new Option(a.toUpperCase(), a));
        sel.value = String(values[param.id] ?? param.default);
        sel.addEventListener('change', () => {
          values[param.id] = sel.value;
          commitValues();
        });
        return mkRow(param.name, sel);
      }
      case 'trigger': {
        const sel = mk('select');
        sel.dataset.field = fieldAttr;
        sel.setAttribute('aria-label', param.name);
        for (const tr of MOD_TRIGGER_VALUES) sel.append(new Option(TRIGGER_LABELS[tr], tr));
        sel.value = String(values[param.id] ?? param.default);
        sel.addEventListener('change', () => {
          values[param.id] = sel.value;
          commitValues();
        });
        return mkRow(param.name, sel);
      }
      case 'text': {
        const cap = Math.min(param.max_length ?? 32, 32);
        const input = mk('input');
        input.type = 'text';
        input.dataset.field = fieldAttr;
        input.setAttribute('aria-label', param.name);
        input.value = String(values[param.id] ?? param.default);
        const check = (): string | null => validateTextParam(input.value, cap);
        input.addEventListener('input', () => {
          const err = check();
          if (err) {
            input.classList.add('bad');
            input.setAttribute('aria-invalid', 'true');
            cardError.textContent = err;
            cardError.hidden = false;
          } else {
            input.classList.remove('bad');
            input.removeAttribute('aria-invalid');
            cardError.textContent = '';
            cardError.hidden = true;
          }
        });
        input.addEventListener('change', () => {
          const err = check();
          if (err) {
            input.classList.add('bad');
            input.setAttribute('aria-invalid', 'true');
            cardError.textContent = err;
            cardError.hidden = false;
            this.opts.status?.(err);
            return;
          }
          values[param.id] = input.value;
          commitValues();
        });
        return mkRow(`${param.name} (max ${cap})`, input);
      }
      case 'pack-ref': {
        const sel = mk('select');
        sel.dataset.field = fieldAttr;
        sel.setAttribute('aria-label', param.name);
        const choices = packRefChoicesForType(this.registry.getCatalog(), param.pack_type);
        const cur = String(values[param.id] ?? param.default ?? '');
        sel.append(new Option('— None —', ''));
        for (const ch of choices) {
          sel.append(new Option(ch.signed ? ch.name : `${ch.name} (unsigned)`, ch.id));
        }
        if (cur && !choices.some((ch) => ch.id === cur)) {
          sel.append(new Option(`${cur} (missing)`, cur));
        }
        sel.value = cur;
        sel.addEventListener('change', () => {
          values[param.id] = sel.value;
          commitValues();
        });
        return mkRow(param.name, sel);
      }
    }
  }

  private buildMissingCard(rawTag: string, modId: string | null): HTMLElement {
    const title = modId ? `Requires mod ${modId} — not enabled` : 'Unrecognized mod tag';
    const { card, body } = mkCard('missing', title, () => this.removeKey(rawTag));
    card.dataset.rawTag = rawTag;
    if (modId) card.dataset.missingMod = modId;
    card.style.borderColor = 'var(--warning)';

    const code = mk('code', 'mod-missing-tag', rawTag);
    code.style.fontSize = '11px';
    code.style.color = 'var(--text-dim)';
    code.style.wordBreak = 'break-all';

    const note = mk(
      'p',
      'note',
      modId
        ? `Requires mod "${modId}" — not enabled. This tag is preserved safely when you save.`
        : 'This mod tag is not recognized by any enabled mod. It is preserved safely when you save.',
    );
    note.style.margin = '2px 0';

    const actions = mk('div', 'buttons');
    actions.style.display = 'flex';
    actions.style.gap = '4px';
    const openBtn = mkBtn('Open Mod Manager…', () => this.openModManager(), '', 'open-mod-manager');
    const rmBtn = mkBtn('Remove Tag', () => this.removeKey(rawTag), '', 'remove-missing-tag');
    actions.append(openBtn, rmBtn);

    body.append(code, note, actions);
    return card;
  }
}
