// SPDX-License-Identifier: MIT
// Shared shell, metadata validation, byte formatting, and Web Audio clip helpers
// for the in-Drydock no-code asset pack builders (Voice, Klaxon, 3D Model Rig, Display).
import type { ModManifest } from '../../shared/mods/protocol';
import {
  MAX_ASSET_FILE_BYTES,
  MAX_ASSET_PACK_BYTES,
  MAX_PACK_FILES,
} from '../../shared/mods/limits';
import type { ModsBridge, PackBuilderOpenResult } from '../../preload/mods-bridge';
import { RESERVED_DISPLAY_PACK_IDS } from './tag-codec';

export type PackBuilderKind = 'voice' | 'klaxon' | 'models' | 'displays';

export interface PackBuilderFile {
  readonly name: string;
  readonly bytes: Uint8Array;
}

export interface PackBuilderMeta {
  id: string;
  name: string;
  version: string;
  description: string;
}

export interface PackBuilderDraft {
  readonly kind: PackBuilderKind;
  readonly meta: PackBuilderMeta;
  readonly files: readonly PackBuilderFile[];
}

export const PACK_ID_RE = /^[a-z][a-z0-9-]{1,39}$/;
export const NO_HYPHEN_PACK_ID_RE = /^[a-z][a-z0-9]{1,39}$/;
export const PACK_VERSION_RE = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/;
export const PACK_FILE_RE = /^[A-Za-z0-9_][A-Za-z0-9_.-]{0,99}$/;
export const AUDIO_CLIP_FILE_RE = /^[A-Za-z0-9_][A-Za-z0-9_.-]{0,99}\.(wav|ogg)$/;
export const MAX_PACK_AUDIO_CLIP_BYTES = MAX_ASSET_FILE_BYTES;
export const MAX_PACK_AUDIO_TOTAL_BYTES = MAX_ASSET_PACK_BYTES;
export const MAX_PACK_AUDIO_VARIANTS = 16;
export { MAX_PACK_FILES };

const PACK_KINDS: ReadonlySet<string> = new Set<PackBuilderKind>(['voice', 'klaxon', 'models', 'displays']);

interface ModsWindow {
  drydockMods?: ModsBridge;
}

function getModsBridge(): ModsBridge | null {
  return (globalThis as unknown as ModsWindow).drydockMods ?? null;
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className = '',
  text?: string,
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

/** Validates pack metadata against the canonical manifest & tag-safety rules. */
export function validatePackMeta(meta: PackBuilderMeta, kind: PackBuilderKind): string[] {
  const errors: string[] = [];
  const id = meta.id.trim();
  const name = meta.name.trim();
  const version = meta.version.trim();
  const description = meta.description.trim();

  if (!id) {
    errors.push('Pack ID is required.');
  } else if (kind === 'models' || kind === 'displays') {
    if (!NO_HYPHEN_PACK_ID_RE.test(id)) {
      errors.push(
        `Pack ID "${id}" must match ^[a-z][a-z0-9]{1,39}$ (no hyphens or underscores allowed for ${kind} packs).`,
      );
    } else if (kind === 'displays' && RESERVED_DISPLAY_PACK_IDS.has(id)) {
      errors.push(`Pack ID "${id}" is reserved for built-in tags (${[...RESERVED_DISPLAY_PACK_IDS].join(', ')}).`);
    }
  } else if (!PACK_ID_RE.test(id)) {
    errors.push(`Pack ID "${id}" must match ^[a-z][a-z0-9-]{1,39}$ (lowercase letters, digits, hyphens).`);
  }

  if (!name) {
    errors.push('Pack name is required.');
  } else if (name.length > 80) {
    errors.push('Pack name must be 80 characters or fewer.');
  }

  if (!PACK_VERSION_RE.test(version)) {
    errors.push(`Version "${version}" must be semantic version X.Y.Z (for example 1.0.0).`);
  }

  if (!description) {
    errors.push('Pack description is required.');
  } else if (description.length > 300) {
    errors.push('Pack description must be 300 characters or fewer.');
  }

  return errors;
}

/** Formats a byte count using compact binary units (B, KB, MB). */
export function formatPackBytes(bytes: number): string {
  const safe = Number.isFinite(bytes) && bytes > 0 ? bytes : 0;
  if (safe >= 1024 * 1024) return `${(safe / (1024 * 1024)).toFixed(1)} MB`;
  if (safe >= 1024) return `${(safe / 1024).toFixed(1)} KB`;
  return `${Math.round(safe)} B`;
}

/** Builds a valid API 1.2 `assets` manifest object (compatible with API 1.3) for a pack-builder draft. */
export function buildPackManifest(draft: PackBuilderDraft): ModManifest {
  return {
    id: draft.meta.id.trim(),
    name: draft.meta.name.trim(),
    description: draft.meta.description.trim(),
    version: draft.meta.version.trim(),
    api: [1, 2],
    kind: 'assets',
    pack_type: draft.kind,
    displays: [],
    uses: [],
    native: null,
    native_linux: null,
    preview: null,
    options: [],
    mixins: [],
    files: {},
  };
}

/** Converts a draft's file list into a filename-to-bytes record for IPC calls. */
export function draftFilesRecord(files: readonly PackBuilderFile[]): Record<string, Uint8Array> {
  const out: Record<string, Uint8Array> = {};
  for (const f of files) out[f.name] = f.bytes;
  return out;
}

/** Sanitizes an arbitrary dropped/picked filename to match `voice.schema.json` / `klaxon.schema.json`. */
export function sanitizeAudioClipName(rawName: string, existingNames: ReadonlySet<string>): string | null {
  const base = rawName.split(/[/\\]/).pop() ?? rawName;
  const dot = base.lastIndexOf('.');
  if (dot <= 0) return null;
  const ext = base.slice(dot + 1).toLowerCase();
  if (ext !== 'wav' && ext !== 'ogg') return null;
  let stem = base
    .slice(0, dot)
    .toLowerCase()
    .replace(/[^a-z0-9_.-]+/g, '_')
    .replace(/^[._-]+/, '');
  if (!stem) stem = 'clip';
  stem = stem.slice(0, 88);
  let candidate = `${stem}.${ext}`;
  let idx = 2;
  while (existingNames.has(candidate) || !AUDIO_CLIP_FILE_RE.test(candidate)) {
    const suffix = `_${idx}`;
    candidate = `${stem.slice(0, 96 - ext.length - 1 - suffix.length)}${suffix}.${ext}`;
    idx++;
    if (idx > 999) return null;
  }
  return candidate;
}

/** Formats clip duration in seconds (for example `1.4s` or `0:12`). */
export function formatClipDuration(seconds: number | null): string {
  if (seconds === null || !Number.isFinite(seconds) || seconds < 0) return '—';
  if (seconds < 60) return `${seconds.toFixed(1)}s`;
  const mins = Math.floor(seconds / 60);
  const secs = Math.floor(seconds % 60);
  return `${mins}:${String(secs).padStart(2, '0')}`;
}

/** Encodes a UTF-8 JSON object cleanly into bytes. */
export function encodeJsonBytes(value: unknown): Uint8Array {
  return new TextEncoder().encode(`${JSON.stringify(value, null, 2)}\n`);
}

/** Decodes UTF-8 JSON bytes into a plain object, returning null on invalid JSON. */
export function decodeJsonObject(bytes: Uint8Array | undefined): Record<string, unknown> | null {
  if (!bytes) return null;
  try {
    const parsed = JSON.parse(new TextDecoder().decode(bytes)) as unknown;
    return parsed && typeof parsed === 'object' && !Array.isArray(parsed)
      ? (parsed as Record<string, unknown>)
      : null;
  } catch {
    return null;
  }
}

/** Parses an audio event map (`voice.json` / `klaxon.json`) against an allowed event ID set. */
export function parseAudioEventMap(
  bytes: Uint8Array | undefined,
  allowedEvents: ReadonlySet<string>,
): { map: Map<string, string[]>; warnings: string[] } {
  const map = new Map<string, string[]>();
  const warnings: string[] = [];
  const obj = decodeJsonObject(bytes);
  if (!obj) return { map, warnings };
  for (const [key, val] of Object.entries(obj)) {
    if (!allowedEvents.has(key)) {
      warnings.push(`Ignored unknown event "${key}".`);
      continue;
    }
    if (!Array.isArray(val)) {
      warnings.push(`Event "${key}" must be an array of clip filenames.`);
      continue;
    }
    const clips: string[] = [];
    for (const item of val) {
      if (typeof item === 'string' && AUDIO_CLIP_FILE_RE.test(item)) {
        clips.push(item);
      } else {
        warnings.push(`Ignored invalid clip entry in "${key}".`);
      }
    }
    if (clips.length > MAX_PACK_AUDIO_VARIANTS) {
      warnings.push(`Event "${key}" had more than ${MAX_PACK_AUDIO_VARIANTS} variants; truncated.`);
      clips.length = MAX_PACK_AUDIO_VARIANTS;
    }
    if (clips.length > 0) map.set(key, clips);
  }
  return { map, warnings };
}

/** Lightweight shared Web Audio clip preview player with graceful no-AudioContext fallback. */
export class PackAudioPreviewPlayer {
  private ctx: AudioContext | null = null;
  private source: AudioBufferSourceNode | null = null;
  private activeKey: string | null = null;
  private readonly bufferCache = new WeakMap<Uint8Array, Promise<AudioBuffer | null>>();

  private getContext(): AudioContext | null {
    if (this.ctx) return this.ctx;
    const g = globalThis as unknown as {
      AudioContext?: new () => AudioContext;
      webkitAudioContext?: new () => AudioContext;
    };
    const Ctor = g.AudioContext ?? g.webkitAudioContext;
    if (!Ctor) return null;
    try {
      this.ctx = new Ctor();
      return this.ctx;
    } catch {
      return null;
    }
  }

  private async decode(bytes: Uint8Array): Promise<AudioBuffer | null> {
    const existing = this.bufferCache.get(bytes);
    if (existing) return existing;
    const ctx = this.getContext();
    if (!ctx) return null;
    const copy = bytes.slice();
    const promise = ctx
      .decodeAudioData(copy.buffer)
      .catch(() => null);
    this.bufferCache.set(bytes, promise);
    return promise;
  }

  async getDuration(bytes: Uint8Array): Promise<number | null> {
    const buf = await this.decode(bytes);
    return buf ? buf.duration : null;
  }

  isPlaying(key: string): boolean {
    return this.activeKey === key;
  }

  stop(): void {
    if (this.source) {
      try {
        this.source.stop();
      } catch {
        // Already stopped.
      }
      try {
        this.source.disconnect();
      } catch {
        // Ignore disconnect errors.
      }
      this.source = null;
    }
    this.activeKey = null;
  }

  async play(
    key: string,
    bytes: Uint8Array,
    opts?: { loop?: boolean; onEnded?: () => void },
  ): Promise<boolean> {
    this.stop();
    const ctx = this.getContext();
    if (!ctx) return false;
    if (ctx.state === 'suspended') {
      try {
        await ctx.resume();
      } catch {
        // Continue best-effort.
      }
    }
    const buf = await this.decode(bytes);
    if (!buf) return false;
    const src = ctx.createBufferSource();
    src.buffer = buf;
    src.loop = Boolean(opts?.loop);
    src.connect(ctx.destination);
    this.source = src;
    this.activeKey = key;
    src.onended = () => {
      if (this.source === src) {
        this.source = null;
        this.activeKey = null;
        opts?.onEnded?.();
      }
    };
    src.start(0);
    return true;
  }

  dispose(): void {
    this.stop();
    if (this.ctx) {
      const ctx = this.ctx;
      this.ctx = null;
      void ctx.close().catch(() => undefined);
    }
  }
}

export interface PackBuilderFrameOptions {
  kind: PackBuilderKind;
  title: string;
  getDraft: () => PackBuilderDraft;
  validate: () => string[];
  onLoadDraft: (draft: PackBuilderDraft) => void;
  onChanged?: () => void;
  onBundled?: (id: string) => void;
}

export interface PackBuilderFrameHandle {
  element: HTMLElement;
  setMeta: (m: PackBuilderMeta) => void;
  getMeta: () => PackBuilderMeta;
  refreshStatus: () => void;
  dispose: () => void;
}

function defaultMetaForKind(kind: PackBuilderKind): PackBuilderMeta {
  switch (kind) {
    case 'voice':
      return { id: 'my-voice-pack', name: 'My Voice Pack', version: '1.0.0', description: 'Custom ship computer voice alerts.' };
    case 'klaxon':
      return { id: 'my-klaxon-pack', name: 'My Klaxon Pack', version: '1.0.0', description: 'Custom alert klaxons and bridge SFX.' };
    case 'models':
      return { id: 'mymodelpack', name: 'My Model Pack', version: '1.0.0', description: 'Custom 3D model rigs.' };
    case 'displays':
      return { id: 'mydisplaypack', name: 'My Display Pack', version: '1.0.0', description: 'Custom declarative displays and holograms.' };
  }
}

function parseOpenResult(res: PackBuilderOpenResult, fallbackKind: PackBuilderKind): PackBuilderDraft {
  const rawFiles = res.files ?? {};
  const manifestObj = res.manifest ?? decodeJsonObject(rawFiles['mod.json']);
  const kindRaw = typeof manifestObj?.['pack_type'] === 'string' ? manifestObj['pack_type'] : fallbackKind;
  const kind: PackBuilderKind = PACK_KINDS.has(kindRaw) ? (kindRaw as PackBuilderKind) : fallbackKind;
  const meta: PackBuilderMeta = {
    id: typeof manifestObj?.['id'] === 'string' ? manifestObj['id'] : '',
    name: typeof manifestObj?.['name'] === 'string' ? manifestObj['name'] : '',
    version: typeof manifestObj?.['version'] === 'string' ? manifestObj['version'] : '1.0.0',
    description: typeof manifestObj?.['description'] === 'string' ? manifestObj['description'] : '',
  };
  const files: PackBuilderFile[] = [];
  for (const [name, bytes] of Object.entries(rawFiles)) {
    if (name === 'mod.json' || name === 'mod.sig') continue;
    if (bytes instanceof Uint8Array) {
      files.push({ name, bytes });
    }
  }
  return { kind, meta, files };
}

/**
 * Shared chrome around every in-Drydock pack builder: metadata header, live validation list,
 * total byte readout, and Open / Save Folder / Export .zip / Install Locally / Bundle actions.
 */
export function createPackBuilderFrame(opts: PackBuilderFrameOptions): PackBuilderFrameHandle {
  let meta: PackBuilderMeta = defaultMetaForKind(opts.kind);
  let signed = false;
  let disposed = false;
  let statusText = '';
  let statusTone: 'neutral' | 'ok' | 'warn' | 'bad' = 'neutral';

  const root = el('div', 'pack-builder');
  root.dataset['packKind'] = opts.kind;

  // Header
  const head = el('div', 'pack-builder-head');
  const headLeft = el('div', 'pack-builder-head-left');
  headLeft.append(el('h3', 'pack-builder-title', opts.title));
  const signBadge = el('span', 'mods-badge warn', 'Unsigned');
  headLeft.append(signBadge);

  const headRight = el('div', 'pack-builder-head-right');
  const sizeBadge = el('span', 'mods-badge', '0 B');
  const validBadge = el('span', 'mods-badge ok', 'Ready');
  headRight.append(sizeBadge, validBadge);
  head.append(headLeft, headRight);

  // Metadata fields
  const metaGrid = el('div', 'pack-builder-meta');
  const makeField = (labelText: string, fieldKey: keyof PackBuilderMeta, placeholder: string) => {
    const wrap = el('label', 'pack-builder-field');
    wrap.append(el('span', 'pack-builder-label', labelText));
    const input = el('input', 'pack-builder-input');
    input.type = 'text';
    input.placeholder = placeholder;
    input.value = meta[fieldKey];
    input.dataset['metaField'] = fieldKey;
    input.addEventListener('input', () => {
      meta = { ...meta, [fieldKey]: input.value };
      signed = false;
      opts.onChanged?.();
      refreshStatus();
    });
    wrap.append(input);
    return { wrap, input };
  };

  const idPlaceholder = opts.kind === 'models' || opts.kind === 'displays' ? 'mycustompack' : 'my-custom-pack';
  const idField = makeField('Pack ID', 'id', idPlaceholder);
  const nameField = makeField('Name', 'name', 'Display name');
  const verField = makeField('Version', 'version', '1.0.0');
  const descField = makeField('Description', 'description', 'Short description of this pack');
  descField.wrap.classList.add('pack-builder-field-wide');
  metaGrid.append(idField.wrap, nameField.wrap, verField.wrap, descField.wrap);

  // Validation error list
  const errorBox = el('ul', 'pack-builder-errors');
  errorBox.hidden = true;

  // Builder-specific content slot (inserted directly before actions)
  const contentSlot = el('div', 'pack-builder-content');

  // Action bar
  const actions = el('div', 'pack-builder-actions');
  const openBtn = el('button', 'pack-builder-btn', 'Open Existing Pack…');
  openBtn.type = 'button';
  openBtn.dataset['action'] = 'open';

  const saveBtn = el('button', 'pack-builder-btn', 'Save Pack Folder…');
  saveBtn.type = 'button';
  saveBtn.dataset['action'] = 'save-folder';

  const exportBtn = el('button', 'pack-builder-btn', 'Export .zip…');
  exportBtn.type = 'button';
  exportBtn.dataset['action'] = 'export-zip';

  const installBtn = el('button', 'pack-builder-btn primary', 'Install Locally (Test Now)');
  installBtn.type = 'button';
  installBtn.dataset['action'] = 'install-local';

  const bundleBtn = el('button', 'pack-builder-btn', 'Bundle in Open Ship');
  bundleBtn.type = 'button';
  bundleBtn.dataset['action'] = 'bundle';
  bundleBtn.disabled = true;

  actions.append(openBtn, saveBtn, exportBtn, installBtn, bundleBtn);

  const statusLine = el('p', 'pack-builder-status', '');
  statusLine.hidden = true;

  root.append(head, metaGrid, errorBox, contentSlot, actions, statusLine);

  const setStatus = (msg: string, tone: 'neutral' | 'ok' | 'warn' | 'bad' = 'neutral') => {
    statusText = msg;
    statusTone = tone;
    statusLine.textContent = msg;
    statusLine.hidden = msg === '';
    statusLine.dataset['tone'] = tone;
  };

  const syncMetaInputs = () => {
    idField.input.value = meta.id;
    nameField.input.value = meta.name;
    verField.input.value = meta.version;
    descField.input.value = meta.description;
  };

  let readyForCallbacks = false;
  const refreshStatus = (allowCallbacks = true) => {
    if (disposed) return;
    if (allowCallbacks) readyForCallbacks = true;
    const draft = readyForCallbacks ? opts.getDraft() : null;
    let totalBytes = 0;
    if (draft) {
      for (const f of draft.files) totalBytes += f.bytes.byteLength;
    }
    sizeBadge.textContent = formatPackBytes(totalBytes);

    signBadge.className = `mods-badge ${signed ? 'ok' : 'warn'}`;
    signBadge.textContent = signed ? 'Signed' : 'Unsigned';
    bundleBtn.disabled = !signed;
    bundleBtn.title = signed
      ? 'Bundle this signed asset pack into the open .SoH ship.'
      : 'Only signed packs can be bundled into a .SoH ship.';

    const extraErrors = readyForCallbacks ? opts.validate() : [];
    const allErrors = [...validatePackMeta(meta, opts.kind), ...extraErrors];
    errorBox.replaceChildren();
    if (allErrors.length > 0) {
      errorBox.hidden = false;
      validBadge.className = 'mods-badge bad';
      validBadge.textContent = allErrors.length === 1 ? '1 issue' : `${allErrors.length} issues`;
      for (const err of allErrors) {
        errorBox.append(el('li', '', err));
      }
    } else {
      errorBox.hidden = true;
      validBadge.className = 'mods-badge ok';
      validBadge.textContent = 'Ready';
    }

    const fileCount = draft ? draft.files.length : 0;
    if (fileCount > MAX_PACK_FILES) {
      errorBox.hidden = false;
      errorBox.append(el('li', '', `Pack exceeds ${MAX_PACK_FILES} files (${fileCount}).`));
      validBadge.className = 'mods-badge bad';
    }

    const blocked = !readyForCallbacks || allErrors.length > 0 || fileCount > MAX_PACK_FILES;
    saveBtn.disabled = blocked;
    exportBtn.disabled = blocked;
    installBtn.disabled = blocked;
    if (statusText) {
      statusLine.textContent = statusText;
      statusLine.dataset['tone'] = statusTone;
      statusLine.hidden = false;
    }
  };

  const setMeta = (next: PackBuilderMeta) => {
    meta = {
      id: next.id,
      name: next.name,
      version: next.version,
      description: next.description,
    };
    syncMetaInputs();
    refreshStatus();
  };

  const getMeta = (): PackBuilderMeta => ({ ...meta });

  const requireBridge = () => {
    const b = getModsBridge();
    if (!b) setStatus('Mod bridge is unavailable in this window.', 'bad');
    return b;
  };

  const buildWritePayload = () => {
    const draft = opts.getDraft();
    return {
      files: draftFilesRecord(draft.files),
      manifest: buildPackManifest({ ...draft, meta }),
      updateHashes: true,
    };
  };

  openBtn.addEventListener('click', () => {
    const bridge = requireBridge();
    if (!bridge?.packBuilderOpen) {
      setStatus('Open Existing Pack is not available.', 'warn');
      return;
    }
    void bridge.packBuilderOpen().then((res) => {
      if (disposed) return;
      if (res.cancelled) return;
      if (!res.ok) {
        setStatus(res.reason ?? 'Could not open pack.', 'bad');
        return;
      }
      const draft = parseOpenResult(res, opts.kind);
      signed = Boolean(res.signed);
      setMeta(draft.meta);
      opts.onLoadDraft(draft);
      refreshStatus();
      const extra = res.errors && res.errors.length > 0 ? ` (${res.errors.join(' ')})` : '';
      setStatus(
        `Loaded ${res.source ?? draft.meta.id}${signed ? ' [signed]' : ' [unsigned]'}${extra}`,
        res.errors && res.errors.length > 0 ? 'warn' : 'ok',
      );
    }).catch((err: unknown) => {
      setStatus(err instanceof Error ? err.message : String(err), 'bad');
    });
  });

  saveBtn.addEventListener('click', () => {
    const bridge = requireBridge();
    if (!bridge?.packBuilderSaveFolder) {
      setStatus('Save Pack Folder is not available.', 'warn');
      return;
    }
    refreshStatus();
    if (saveBtn.disabled) {
      setStatus('Fix validation issues before saving.', 'bad');
      return;
    }
    void bridge.packBuilderSaveFolder(buildWritePayload()).then((res) => {
      if (disposed || res.cancelled) return;
      if (!res.ok) {
        setStatus(res.reason ?? 'Failed to save pack folder.', 'bad');
        return;
      }
      setStatus(`Saved pack folder: ${res.folder ?? meta.id}`, 'ok');
    }).catch((err: unknown) => {
      setStatus(err instanceof Error ? err.message : String(err), 'bad');
    });
  });

  exportBtn.addEventListener('click', () => {
    const bridge = requireBridge();
    if (!bridge?.packBuilderExportZip) {
      setStatus('Export .zip is not available.', 'warn');
      return;
    }
    refreshStatus();
    if (exportBtn.disabled) {
      setStatus('Fix validation issues before exporting.', 'bad');
      return;
    }
    void bridge.packBuilderExportZip(buildWritePayload()).then((res) => {
      if (disposed || res.cancelled) return;
      if (!res.ok) {
        setStatus(res.reason ?? 'Failed to export zip archive.', 'bad');
        return;
      }
      if (!res.path) {
        setStatus('Export failed: archive was not written to disk.', 'bad');
        return;
      }
      setStatus(`Exported ${res.path} (${res.sha256 ? res.sha256.slice(0, 12) : 'ready'})`, 'ok');
    }).catch((err: unknown) => {
      setStatus(err instanceof Error ? err.message : String(err), 'bad');
    });
  });

  installBtn.addEventListener('click', () => {
    const bridge = requireBridge();
    if (!bridge?.packBuilderInstallLocal) {
      setStatus('Install Locally is not available.', 'warn');
      return;
    }
    refreshStatus();
    if (installBtn.disabled) {
      setStatus('Fix validation issues before installing.', 'bad');
      return;
    }
    void bridge.packBuilderInstallLocal(buildWritePayload()).then((res) => {
      if (disposed) return;
      if (!res.ok) {
        setStatus(res.reason ?? 'Failed to install pack locally.', 'bad');
        return;
      }
      setStatus(`Installed "${res.id ?? meta.id}" locally for testing.`, 'ok');
    }).catch((err: unknown) => {
      setStatus(err instanceof Error ? err.message : String(err), 'bad');
    });
  });

  bundleBtn.addEventListener('click', () => {
    if (!signed) {
      setStatus('Only signed packs can be bundled in a .SoH ship.', 'warn');
      return;
    }
    const bridge = requireBridge();
    if (!bridge?.bundledPacksList || !bridge.bundledPacksSet) {
      setStatus('Ship bundling is unavailable without an open ship.', 'warn');
      return;
    }
    const id = meta.id.trim();
    if (!id) return;
    void bridge.bundledPacksList().then((listed) => {
      if (disposed) return;
      if (!listed.ok) {
        setStatus('Open a ship before bundling packs.', 'warn');
        return;
      }
      const ids = listed.packs.map((p) => p.id);
      if (!ids.includes(id)) ids.push(id);
      return bridge.bundledPacksSet!(ids).then((res) => {
        if (disposed) return;
        if (!res.ok) {
          setStatus(res.reason ?? 'Could not bundle pack into open ship.', 'bad');
          return;
        }
        setStatus(`Bundled "${id}" into open ship.`, 'ok');
        opts.onBundled?.(id);
      });
    }).catch((err: unknown) => {
      setStatus(err instanceof Error ? err.message : String(err), 'bad');
    });
  });

  // Expose helper mark-dirty behavior: when callers invoke onChanged via frame we can clear signed safely.
  // Wrap contentSlot as the element callers append into? No, contract returns { element } as the frame root.
  // Keep contentSlot discoverable via `.pack-builder-content`.
  refreshStatus(false);
  queueMicrotask(() => {
    if (!disposed && !readyForCallbacks) refreshStatus(true);
  });

  return {
    element: root,
    setMeta,
    getMeta,
    refreshStatus: () => refreshStatus(true),
    dispose: () => {
      disposed = true;
      root.remove();
    },
  };
}

/** Finds the body slot inside an element returned by `createPackBuilderFrame`. */
export function getPackBuilderContent(frameElement: HTMLElement): HTMLElement {
  return frameElement.querySelector<HTMLElement>('.pack-builder-content') ?? frameElement;
}
