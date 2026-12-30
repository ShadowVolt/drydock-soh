// SPDX-License-Identifier: MIT
// Voice Pack Builder: maps all 19 canonical voice.schema.json ship computer events to 1-16
// .wav/.ogg clip variants with drag-and-drop, file picker, Web Audio Play/Stop preview,
// duration readout, and strict 4 MB/clip & 32 MB/pack budget enforcement.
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

export interface VoiceEventDef {
  readonly id: string;
  readonly label: string;
  readonly hint: string;
}

export interface VoiceEventGroup {
  readonly name: string;
  readonly events: readonly VoiceEventDef[];
}

export const MAX_VOICE_CLIP_BYTES = MAX_PACK_AUDIO_CLIP_BYTES;
export const MAX_VOICE_PACK_BYTES = MAX_PACK_AUDIO_TOTAL_BYTES;
export const MAX_VOICE_VARIANTS = MAX_PACK_AUDIO_VARIANTS;

/** All 19 canonical events from `voice.schema.json`, grouped for authoring clarity. */
export const VOICE_EVENT_GROUPS: readonly VoiceEventGroup[] = [
  {
    name: 'Alerts',
    events: [
      { id: 'alert_red', label: 'Red Alert', hint: 'Ship enters red alert.' },
      { id: 'alert_yellow', label: 'Yellow Alert', hint: 'Ship enters yellow alert.' },
      { id: 'alert_green', label: 'All Clear / Green', hint: 'Alert stands down to green.' },
      { id: 'missile_incoming', label: 'Missile Incoming', hint: 'Incoming ordnance warning.' },
    ],
  },
  {
    name: 'Combat & Shields',
    events: [
      { id: 'shields_half', label: 'Shields 50%', hint: 'Shield integrity drops to half.' },
      { id: 'shields_low', label: 'Shields Low', hint: 'Shields critically low.' },
      { id: 'shields_down', label: 'Shields Down', hint: 'Shields collapsed.' },
    ],
  },
  {
    name: 'Hull & Systems',
    events: [
      { id: 'hull_75', label: 'Hull 75%', hint: 'Hull crosses below 75%.' },
      { id: 'hull_50', label: 'Hull 50%', hint: 'Hull crosses below 50%.' },
      { id: 'hull_25', label: 'Hull 25%', hint: 'Hull crosses below 25%.' },
      { id: 'hull_10', label: 'Hull 10%', hint: 'Hull integrity critical.' },
      { id: 'system_damaged', label: 'System Damaged', hint: 'A ship system takes damage.' },
      { id: 'system_lost', label: 'System Lost', hint: 'A ship system goes offline.' },
    ],
  },
  {
    name: 'Resources',
    events: [
      { id: 'power_low', label: 'Power Low', hint: 'Reactor power running low.' },
      { id: 'fuel_low', label: 'Fuel Low', hint: 'Fuel reserves running low.' },
      { id: 'life_support_low', label: 'Life Support Low', hint: 'Atmosphere / life support critical.' },
    ],
  },
  {
    name: 'FTL',
    events: [
      { id: 'ftl_charging', label: 'FTL Charging', hint: 'Jump drive charging up.' },
      { id: 'ftl_ready', label: 'FTL Ready', hint: 'Jump drive charged and ready.' },
      { id: 'ftl_engaged', label: 'FTL Engaged', hint: 'Ship jumps into FTL.' },
    ],
  },
] as const;

export const VOICE_EVENT_IDS: readonly string[] = VOICE_EVENT_GROUPS.flatMap((g) => g.events.map((e) => e.id));
const VOICE_EVENT_SET: ReadonlySet<string> = new Set(VOICE_EVENT_IDS);

export interface VoiceClipEntry {
  readonly fileName: string;
  readonly bytes: Uint8Array;
  durationSec: number | null;
}

export interface VoicePackBuilderHandle {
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

/** Validates voice clips against `voice.schema.json` limits (1–16 variants, 4 MB/clip, 32 MB/pack). */
export function validateVoicePackClips(clipsByEvent: ReadonlyMap<string, readonly VoiceClipEntry[]>): string[] {
  const errors: string[] = [];
  let totalBytes = 0;
  let totalClips = 0;
  const seen = new Set<string>();

  for (const [eventId, clips] of clipsByEvent) {
    if (!VOICE_EVENT_SET.has(eventId)) {
      errors.push(`Unknown voice event "${eventId}".`);
      continue;
    }
    if (clips.length > MAX_VOICE_VARIANTS) {
      errors.push(`Event "${eventId}" exceeds ${MAX_VOICE_VARIANTS} variants (${clips.length}).`);
    }
    for (const clip of clips) {
      totalClips++;
      if (!seen.has(clip.fileName)) {
        seen.add(clip.fileName);
        totalBytes += clip.bytes.byteLength;
      }
      if (clip.bytes.byteLength > MAX_VOICE_CLIP_BYTES) {
        errors.push(`Clip "${clip.fileName}" (${formatPackBytes(clip.bytes.byteLength)}) exceeds ${formatPackBytes(MAX_VOICE_CLIP_BYTES)} limit.`);
      }
    }
  }

  if (totalClips === 0) {
    errors.push('Add at least one .wav or .ogg clip to a voice event.');
  }
  if (totalBytes > MAX_VOICE_PACK_BYTES) {
    errors.push(`Total pack size (${formatPackBytes(totalBytes)}) exceeds ${formatPackBytes(MAX_VOICE_PACK_BYTES)} limit.`);
  }
  return errors;
}

/** Creates the Voice Pack Builder mounted inside the `Create & Dev` tab. */
export function createVoicePackBuilder(opts?: {
  onChanged?: () => void;
  onBundled?: (id: string) => void;
}): VoicePackBuilderHandle {
  const clipsByEvent = new Map<string, VoiceClipEntry[]>();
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

  const buildVoiceJson = (): Record<string, string[]> => {
    const map: Record<string, string[]> = {};
    for (const id of VOICE_EVENT_IDS) {
      const clips = clipsByEvent.get(id);
      if (clips && clips.length > 0) map[id] = clips.map((c) => c.fileName);
    }
    return map;
  };

  const getDraft = (): PackBuilderDraft => {
    const files: PackBuilderFile[] = [{ name: 'voice.json', bytes: encodeJsonBytes(buildVoiceJson()) }];
    const added = new Set<string>(['voice.json']);
    for (const id of VOICE_EVENT_IDS) {
      const clips = clipsByEvent.get(id) ?? [];
      for (const clip of clips) {
        if (!added.has(clip.fileName)) {
          added.add(clip.fileName);
          files.push({ name: clip.fileName, bytes: clip.bytes });
        }
      }
    }
    return { kind: 'voice', meta: frame.getMeta(), files };
  };

  const frame: PackBuilderFrameHandle = createPackBuilderFrame({
    kind: 'voice',
    title: 'Voice Pack Builder',
    getDraft,
    validate: () => validateVoicePackClips(clipsByEvent),
    onLoadDraft: (draft) => {
      player.stop();
      clipsByEvent.clear();
      const fileMap = new Map(draft.files.map((f) => [f.name, f.bytes]));
      const { map, warnings } = parseAudioEventMap(fileMap.get('voice.json'), VOICE_EVENT_SET);
      for (const [eventId, names] of map) {
        const list: VoiceClipEntry[] = [];
        for (const fileName of names) {
          const bytes = fileMap.get(fileName);
          if (!bytes) {
            warnings.push(`Missing audio file "${fileName}" referenced by "${eventId}".`);
            continue;
          }
          const entry: VoiceClipEntry = { fileName, bytes, durationSec: null };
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

  // Summary / progress bar
  const summaryBar = el('div', 'pack-audio-summary');
  const progressText = el('span', 'pack-audio-progress', '0 / 19 events mapped');
  const meterWrap = el('div', 'pack-meter-wrap');
  const meterLabel = el('span', 'pack-meter-label', `0.0 / ${formatPackBytes(MAX_VOICE_PACK_BYTES)}`);
  const meterTrack = el('div', 'pack-meter-track');
  const meterFill = el('div', 'pack-meter-fill');
  meterTrack.append(meterFill);
  meterWrap.append(meterLabel, meterTrack);
  summaryBar.append(progressText, meterWrap);

  const noticeEl = el('p', 'pack-builder-status', '');
  noticeEl.hidden = true;

  const groupsContainer = el('div', 'pack-event-groups');
  content.append(summaryBar, noticeEl, groupsContainer);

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
      if (next.length >= MAX_VOICE_VARIANTS) {
        errors.push(`"${eventId}" already has ${MAX_VOICE_VARIANTS} variants (max).`);
        break;
      }
      const cleanName = sanitizeAudioClipName(file.name, usedNames);
      if (!cleanName) {
        errors.push(`Skipped "${file.name}" (only .wav and .ogg clips are supported).`);
        continue;
      }
      if (file.size > MAX_VOICE_CLIP_BYTES) {
        errors.push(`Rejected "${file.name}" (${formatPackBytes(file.size)} > ${formatPackBytes(MAX_VOICE_CLIP_BYTES)} clip limit).`);
        continue;
      }
      if (runningBytes + file.size > MAX_VOICE_PACK_BYTES) {
        errors.push(`Rejected "${file.name}" (would exceed ${formatPackBytes(MAX_VOICE_PACK_BYTES)} pack limit).`);
        continue;
      }
      const buf = new Uint8Array(await file.arrayBuffer());
      const entry: VoiceClipEntry = { fileName: cleanName, bytes: buf, durationSec: null };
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
    const mapped = VOICE_EVENT_IDS.filter((id) => (clipsByEvent.get(id)?.length ?? 0) > 0).length;
    progressText.textContent = `${mapped} / ${VOICE_EVENT_IDS.length} events mapped`;
    const total = getTotalBytes();
    const maxMb = (MAX_VOICE_PACK_BYTES / (1024 * 1024)).toFixed(1);
    const usedMb = (total / (1024 * 1024)).toFixed(1);
    meterLabel.textContent = `${usedMb} / ${maxMb} MB`;
    const pct = Math.min(100, (total / MAX_VOICE_PACK_BYTES) * 100);
    meterFill.style.width = `${pct.toFixed(1)}%`;
    meterFill.classList.toggle('over', total > MAX_VOICE_PACK_BYTES);
    noticeEl.textContent = notice;
    noticeEl.dataset['tone'] = noticeTone;
    noticeEl.hidden = notice === '';
  };

  const renderEvents = () => {
    if (disposed) return;
    renderSummary();
    groupsContainer.replaceChildren();

    for (const group of VOICE_EVENT_GROUPS) {
      const section = el('section', 'pack-event-group');
      const mappedInGroup = group.events.filter((e) => (clipsByEvent.get(e.id)?.length ?? 0) > 0).length;
      const gHead = el('div', 'pack-event-group-head');
      gHead.append(
        el('strong', '', group.name),
        el('span', 'mods-badge', `${mappedInGroup} / ${group.events.length}`),
      );
      section.append(gHead);

      for (const evt of group.events) {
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
        controls.append(el('span', `mods-badge ${clips.length > 0 ? 'ok' : ''}`, `${clips.length} / ${MAX_VOICE_VARIANTS}`));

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

        // Drag-and-drop target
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
            const playKey = `voice:${evt.id}:${clip.fileName}:${idx}`;
            const playBtn = el('button', 'pack-builder-btn', player.isPlaying(playKey) ? 'Stop' : 'Play');
            playBtn.type = 'button';
            playBtn.addEventListener('click', () => {
              if (player.isPlaying(playKey)) {
                player.stop();
                renderEvents();
                return;
              }
              void player.play(playKey, clip.bytes, {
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

        section.append(card);
      }

      groupsContainer.append(section);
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
