// SPDX-License-Identifier: MIT
// Klaxon & SFX Pack Builder: maps all 7 canonical klaxon.schema.json events to 1-16
// .wav/.ogg clip variants with drag-and-drop, file picker, Web Audio Play/Stop preview,
// Loop Test toggle for looping klaxons/crackle, duration readout, and 4 MB/clip & 32 MB/pack limits.
import {
  createPackBuilderFrame,
  encodeJsonBytes,
  formatClipDuration,
  formatPackBytes,
  getPackBuilderContent,
  MAX_PACK_AUDIO_CLIP_BYTES,
  MAX_PACK_AUDIO_TOTAL_BYTES,
  MAX_PACK_AUDIO_VARIANTS,
  PackAudioPreviewPlayer,
  parseAudioEventMap,
  sanitizeAudioClipName,
  type PackBuilderDraft,
  type PackBuilderFile,
  type PackBuilderFrameHandle,
} from './pack-builder-common';

export interface KlaxonEventDef {
  readonly id: string;
  readonly label: string;
  readonly hint: string;
  readonly loopsByDefault: boolean;
}

export const MAX_KLAXON_CLIP_BYTES = MAX_PACK_AUDIO_CLIP_BYTES;
export const MAX_KLAXON_PACK_BYTES = MAX_PACK_AUDIO_TOTAL_BYTES;
export const MAX_KLAXON_VARIANTS = MAX_PACK_AUDIO_VARIANTS;

/** All 7 canonical events from `klaxon.schema.json`. */
export const KLAXON_EVENTS: readonly KlaxonEventDef[] = [
  { id: 'klaxon_red', label: 'Red Alert Klaxon', hint: 'Looping red-alert klaxon horn.', loopsByDefault: true },
  { id: 'klaxon_yellow', label: 'Yellow Alert Klaxon', hint: 'Looping yellow-alert tone.', loopsByDefault: true },
  { id: 'klaxon_chime', label: 'Klaxon Chime', hint: 'Short bridge alert chime.', loopsByDefault: false },
  { id: 'alert_green', label: 'All Clear Tone', hint: 'Stand-down / green alert tone.', loopsByDefault: false },
  { id: 'missile_incoming', label: 'Missile Warning', hint: 'Incoming missile alarm tone.', loopsByDefault: false },
  { id: 'explosion', label: 'Explosion SFX', hint: 'Hull/combat explosion impact.', loopsByDefault: false },
  { id: 'plasma_crackle', label: 'Plasma Crackle', hint: 'Ambient looping electrical damage crackle.', loopsByDefault: true },
] as const;

export const KLAXON_EVENT_IDS: readonly string[] = KLAXON_EVENTS.map((e) => e.id);
export const LOOPABLE_KLAXON_EVENTS: ReadonlySet<string> = new Set(
  KLAXON_EVENTS.filter((e) => e.loopsByDefault).map((e) => e.id),
);
const KLAXON_EVENT_SET: ReadonlySet<string> = new Set(KLAXON_EVENT_IDS);

export interface KlaxonClipEntry {
  readonly fileName: string;
  readonly bytes: Uint8Array;
  durationSec: number | null;
}

export interface KlaxonPackBuilderHandle {
  readonly element: HTMLElement;
  dispose: () => void;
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

/** Validates klaxon clips against `klaxon.schema.json` limits (1–16 variants, 4 MB/clip, 32 MB/pack). */
export function validateKlaxonPackClips(clipsByEvent: ReadonlyMap<string, readonly KlaxonClipEntry[]>): string[] {
  const errors: string[] = [];
  let totalBytes = 0;
  let totalClips = 0;
  const seen = new Set<string>();

  for (const [eventId, clips] of clipsByEvent) {
    if (!KLAXON_EVENT_SET.has(eventId)) {
      errors.push(`Unknown klaxon event "${eventId}".`);
      continue;
    }
    if (clips.length > MAX_KLAXON_VARIANTS) {
      errors.push(`Event "${eventId}" exceeds ${MAX_KLAXON_VARIANTS} variants (${clips.length}).`);
    }
    for (const clip of clips) {
      totalClips++;
      if (!seen.has(clip.fileName)) {
        seen.add(clip.fileName);
        totalBytes += clip.bytes.byteLength;
      }
      if (clip.bytes.byteLength > MAX_KLAXON_CLIP_BYTES) {
        errors.push(`Clip "${clip.fileName}" (${formatPackBytes(clip.bytes.byteLength)}) exceeds ${formatPackBytes(MAX_KLAXON_CLIP_BYTES)} limit.`);
      }
    }
  }

  if (totalClips === 0) {
    errors.push('Add at least one .wav or .ogg clip to a klaxon or SFX event.');
  }
  if (totalBytes > MAX_KLAXON_PACK_BYTES) {
    errors.push(`Total pack size (${formatPackBytes(totalBytes)}) exceeds ${formatPackBytes(MAX_KLAXON_PACK_BYTES)} limit.`);
  }
  return errors;
}

/** Creates the Klaxon & SFX Pack Builder mounted inside the `Create & Dev` tab. */
export function createKlaxonPackBuilder(opts?: {
  onChanged?: () => void;
  onBundled?: (id: string) => void;
}): KlaxonPackBuilderHandle {
  const clipsByEvent = new Map<string, KlaxonClipEntry[]>();
  const loopState = new Map<string, boolean>();
  for (const evt of KLAXON_EVENTS) {
    loopState.set(evt.id, evt.loopsByDefault);
  }
  const player = new PackAudioPreviewPlayer();
  let notice = '';
  let noticeTone: 'ok' | 'warn' | 'bad' = 'ok';
  let disposed = false;

  const getTotalBytes = (): number => {
    const seen = new Set<string>();
    let total = 0;
    for (const clips of clipsByEvent.values()) {
      for (const c of clips) {
        if (!seen.has(c.fileName)) {
          seen.add(c.fileName);
          total += c.bytes.byteLength;
        }
      }
    }
    return total;
  };

  const getAllNames = (): Set<string> => {
    const out = new Set<string>();
    for (const clips of clipsByEvent.values()) {
      for (const c of clips) out.add(c.fileName);
    }
    return out;
  };

  const buildKlaxonJson = (): Record<string, string[]> => {
    const map: Record<string, string[]> = {};
    for (const id of KLAXON_EVENT_IDS) {
      const clips = clipsByEvent.get(id);
      if (clips && clips.length > 0) map[id] = clips.map((c) => c.fileName);
    }
    return map;
  };

  const getDraft = (): PackBuilderDraft => {
    const files: PackBuilderFile[] = [{ name: 'klaxon.json', bytes: encodeJsonBytes(buildKlaxonJson()) }];
    const added = new Set<string>(['klaxon.json']);
    for (const id of KLAXON_EVENT_IDS) {
      const clips = clipsByEvent.get(id) ?? [];
      for (const clip of clips) {
        if (!added.has(clip.fileName)) {
          added.add(clip.fileName);
          files.push({ name: clip.fileName, bytes: clip.bytes });
        }
      }
    }
    return { kind: 'klaxon', meta: frame.getMeta(), files };
  };

  const frame: PackBuilderFrameHandle = createPackBuilderFrame({
    kind: 'klaxon',
    title: 'Klaxon & SFX Pack Builder',
    getDraft,
    validate: () => validateKlaxonPackClips(clipsByEvent),
    onLoadDraft: (draft) => {
      player.stop();
      clipsByEvent.clear();
      const fileMap = new Map(draft.files.map((f) => [f.name, f.bytes]));
      const { map, warnings } = parseAudioEventMap(fileMap.get('klaxon.json'), KLAXON_EVENT_SET);
      for (const [eventId, names] of map) {
        const list: KlaxonClipEntry[] = [];
        for (const fileName of names) {
          const bytes = fileMap.get(fileName);
          if (!bytes) {
            warnings.push(`Missing audio file "${fileName}" referenced by "${eventId}".`);
            continue;
          }
          const entry: KlaxonClipEntry = { fileName, bytes, durationSec: null };
          list.push(entry);
          void player.getDuration(bytes).then((dur) => {
            if (disposed || dur === null) return;
            entry.durationSec = dur;
            renderEvents();
          });
        }
        if (list.length > 0) clipsByEvent.set(eventId, list);
      }
      notice = warnings.length > 0 ? warnings.join(' ') : '';
      noticeTone = warnings.length > 0 ? 'warn' : 'ok';
      renderEvents();
      opts?.onChanged?.();
    },
    onChanged: opts?.onChanged,
    onBundled: opts?.onBundled,
  });

  const content = getPackBuilderContent(frame.element);

  const summaryBar = el('div', 'pack-audio-summary');
  const progressText = el('span', 'pack-audio-progress', '0 / 7 events mapped');
  const meterWrap = el('div', 'pack-meter-wrap');
  const meterLabel = el('span', 'pack-meter-label', `0.0 / ${formatPackBytes(MAX_KLAXON_PACK_BYTES)}`);
  const meterTrack = el('div', 'pack-meter-track');
  const meterFill = el('div', 'pack-meter-fill');
  meterTrack.append(meterFill);
  meterWrap.append(meterLabel, meterTrack);
  summaryBar.append(progressText, meterWrap);

  const noticeEl = el('p', 'pack-builder-status', '');
  noticeEl.hidden = true;

  const eventsContainer = el('div', 'pack-event-groups');
  content.append(summaryBar, noticeEl, eventsContainer);

  const setNotice = (msg: string, tone: 'ok' | 'warn' | 'bad') => {
    notice = msg;
    noticeTone = tone;
    noticeEl.textContent = msg;
    noticeEl.dataset['tone'] = tone;
    noticeEl.hidden = msg === '';
  };

  const addFilesToEvent = async (eventId: string, fileList: readonly File[] | FileList) => {
    const existing = clipsByEvent.get(eventId) ?? [];
    const next = [...existing];
    const usedNames = getAllNames();
    const errors: string[] = [];
    let runningBytes = getTotalBytes();

    for (const file of Array.from(fileList)) {
      if (next.length >= MAX_KLAXON_VARIANTS) {
        errors.push(`"${eventId}" already has ${MAX_KLAXON_VARIANTS} variants (max).`);
        break;
      }
      const cleanName = sanitizeAudioClipName(file.name, usedNames);
      if (!cleanName) {
        errors.push(`Skipped "${file.name}" (only .wav and .ogg clips are supported).`);
        continue;
      }
      if (file.size > MAX_KLAXON_CLIP_BYTES) {
        errors.push(`Rejected "${file.name}" (${formatPackBytes(file.size)} > ${formatPackBytes(MAX_KLAXON_CLIP_BYTES)} clip limit).`);
        continue;
      }
      if (runningBytes + file.size > MAX_KLAXON_PACK_BYTES) {
        errors.push(`Rejected "${file.name}" (would exceed ${formatPackBytes(MAX_KLAXON_PACK_BYTES)} pack limit).`);
        continue;
      }
      const buf = new Uint8Array(await file.arrayBuffer());
      const entry: KlaxonClipEntry = { fileName: cleanName, bytes: buf, durationSec: null };
      next.push(entry);
      usedNames.add(cleanName);
      runningBytes += buf.byteLength;
      void player.getDuration(buf).then((dur) => {
        if (disposed || dur === null) return;
        entry.durationSec = dur;
        renderEvents();
      });
    }

    if (next.length > 0) clipsByEvent.set(eventId, next);
    setNotice(errors.join(' '), errors.length > 0 ? 'bad' : 'ok');
    renderEvents();
    frame.refreshStatus();
    opts?.onChanged?.();
  };

  const renderSummary = () => {
    const mapped = KLAXON_EVENT_IDS.filter((id) => (clipsByEvent.get(id)?.length ?? 0) > 0).length;
    progressText.textContent = `${mapped} / ${KLAXON_EVENT_IDS.length} events mapped`;
    const total = getTotalBytes();
    const maxMb = (MAX_KLAXON_PACK_BYTES / (1024 * 1024)).toFixed(1);
    const usedMb = (total / (1024 * 1024)).toFixed(1);
    meterLabel.textContent = `${usedMb} / ${maxMb} MB`;
    const pct = Math.min(100, (total / MAX_KLAXON_PACK_BYTES) * 100);
    meterFill.style.width = `${pct.toFixed(1)}%`;
    meterFill.classList.toggle('over', total > MAX_KLAXON_PACK_BYTES);
    noticeEl.textContent = notice;
    noticeEl.dataset['tone'] = noticeTone;
    noticeEl.hidden = notice === '';
  };

  const renderEvents = () => {
    if (disposed) return;
    renderSummary();
    eventsContainer.replaceChildren();

    for (const evt of KLAXON_EVENTS) {
      const clips = clipsByEvent.get(evt.id) ?? [];
      const card = el('div', 'pack-event-card');
      card.dataset['eventId'] = evt.id;

      const rowHead = el('div', 'pack-event-row-head');
      const info = el('div', 'pack-event-info');
      info.append(
        el('span', 'pack-event-label', evt.label),
        el('code', 'pack-event-id', evt.id),
        el('span', 'mods-note', evt.hint),
      );

      const controls = el('div', 'pack-event-controls');
      const loopLabel = el('label', 'pack-loop-toggle');
      const loopCheck = el('input');
      loopCheck.type = 'checkbox';
      loopCheck.dataset['loopEvent'] = evt.id;
      loopCheck.checked = loopState.get(evt.id) ?? evt.loopsByDefault;
      loopCheck.addEventListener('change', () => {
        loopState.set(evt.id, loopCheck.checked);
      });
      loopLabel.append(loopCheck, el('span', '', 'Loop Test'));
      controls.append(loopLabel);

      controls.append(el('span', `mods-badge ${clips.length > 0 ? 'ok' : ''}`, `${clips.length} / ${MAX_KLAXON_VARIANTS}`));

      const fileInput = el('input', 'pack-file-input');
      fileInput.type = 'file';
      fileInput.accept = '.wav,.ogg,audio/wav,audio/ogg';
      fileInput.multiple = true;
      fileInput.hidden = true;
      fileInput.addEventListener('change', () => {
        if (fileInput.files && fileInput.files.length > 0) {
          void addFilesToEvent(evt.id, fileInput.files);
        }
        fileInput.value = '';
      });

      const addBtn = el('button', 'pack-builder-btn', 'Add .wav/.ogg…');
      addBtn.type = 'button';
      addBtn.addEventListener('click', () => fileInput.click());
      controls.append(fileInput, addBtn);
      rowHead.append(info, controls);
      card.append(rowHead);

      card.addEventListener('dragover', (e) => {
        e.preventDefault();
        card.classList.add('drag-over');
      });
      card.addEventListener('dragleave', () => {
        card.classList.remove('drag-over');
      });
      card.addEventListener('drop', (e) => {
        e.preventDefault();
        card.classList.remove('drag-over');
        const files = e.dataTransfer?.files;
        if (files && files.length > 0) {
          void addFilesToEvent(evt.id, files);
        }
      });

      if (clips.length > 0) {
        const list = el('div', 'pack-clip-list');
        clips.forEach((clip, idx) => {
          const clipRow = el('div', 'pack-clip-row');
          const playKey = `klaxon:${evt.id}:${clip.fileName}:${idx}`;
          const playBtn = el('button', 'pack-builder-btn', player.isPlaying(playKey) ? 'Stop' : 'Play');
          playBtn.type = 'button';
          playBtn.addEventListener('click', () => {
            if (player.isPlaying(playKey)) {
              player.stop();
              renderEvents();
              return;
            }
            const shouldLoop = loopState.get(evt.id) ?? evt.loopsByDefault;
            void player.play(playKey, clip.bytes, {
              loop: shouldLoop,
              onEnded: () => renderEvents(),
            }).then((ok) => {
              if (!ok) setNotice(`Audio preview unavailable for "${clip.fileName}".`, 'warn');
              renderEvents();
            });
          });

          const metaSpan = el(
            'span',
            'pack-clip-meta',
            `${formatClipDuration(clip.durationSec)} · ${formatPackBytes(clip.bytes.byteLength)}`,
          );
          const removeBtn = el('button', 'pack-builder-btn', 'Remove');
          removeBtn.type = 'button';
          removeBtn.addEventListener('click', () => {
            if (player.isPlaying(playKey)) player.stop();
            const cur = clipsByEvent.get(evt.id) ?? [];
            const next = cur.filter((_, i) => i !== idx);
            if (next.length > 0) clipsByEvent.set(evt.id, next);
            else clipsByEvent.delete(evt.id);
            renderEvents();
            frame.refreshStatus();
            opts?.onChanged?.();
          });

          clipRow.append(el('span', 'pack-clip-name', clip.fileName), metaSpan, playBtn, removeBtn);
          list.append(clipRow);
        });
        card.append(list);
      }

      eventsContainer.append(card);
    }
  };

  renderEvents();
  frame.refreshStatus();

  return {
    element: frame.element,
    dispose: () => {
      disposed = true;
      player.dispose();
      frame.dispose();
    },
  };
}
