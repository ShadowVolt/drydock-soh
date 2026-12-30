// SPDX-License-Identifier: MIT
// Web Audio 2D/3D engine and stock alert mute watchdog for Preview (API 1.1).
// Supports 2D bridge-wide playback and 3D ship-frame positional playback via PannerNode,
// enforces 8 SFX + 1 voice + 1 klaxon concurrent caps per mod, 4 MiB clip / 32 MiB pack caps,
// and auto-clears stock alert mutes after 1 s without refresh or immediately on mod stop.
import {
  MAX_ASSET_FILE_BYTES,
  MAX_ASSET_PACK_BYTES,
  MAX_NPC_AUDIO_VOICES,
} from '../../shared/mods/limits';
import type { ModAudioChannel, ModAudioCmd } from '../../shared/mods/protocol';

const MUTE_AUTO_CLEAR_MS = 1_000;
const ALERT_MASK_BITS = 0x7; // OSM_ALERT_RED (1) | YELLOW (2) | GREEN (4)

export type MusicLoader = (modId: string, optionId: string, relName: string) => Promise<Uint8Array | null>;

export interface ModAudioOptions {
  readonly readStagedMusic?: MusicLoader;
  readonly duckGain?: number;
}

export interface ModAudioContextLike {
  readonly destination: AudioNode;
  readonly state?: AudioContextState;
  readonly currentTime?: number;
  resume?(): Promise<void> | void;
  readonly listener?: {
    positionX?: { value: number };
    positionY?: { value: number };
    positionZ?: { value: number };
    forwardX?: { value: number };
    forwardY?: { value: number };
    forwardZ?: { value: number };
    upX?: { value: number };
    upY?: { value: number };
    upZ?: { value: number };
    setPosition?(x: number, y: number, z: number): void;
    setOrientation?(fx: number, fy: number, fz: number, ux: number, uy: number, uz: number): void;
  };
  decodeAudioData(data: ArrayBuffer): Promise<AudioBuffer>;
  createBufferSource(): AudioBufferSourceNode;
  createGain(): GainNode;
  createPanner(): PannerNode;
  close(): Promise<void> | void;
}

interface LoadedSound {
  readonly handle: number;
  readonly packId: string;
  readonly file: string;
  readonly channel: ModAudioChannel;
  readonly bytes: number;
  buffer: AudioBuffer | null;
  disposed: boolean;
}

interface ActiveVoice {
  readonly voice: number;
  readonly handle: number;
  readonly channel: ModAudioChannel;
  readonly at: readonly [number, number, number] | null;
  gain: number;
  pitch: number;
  readonly loop: boolean;
  source: AudioBufferSourceNode | null;
  gainNode: GainNode | null;
  panner: PannerNode | null;
  stopped: boolean;
}

interface MuteEntry {
  mask: number;
  expiresMs: number;
}

interface MusicTrack {
  readonly trackKey: string;
  readonly folderOptKey: string;
  readonly relName: string;
  gain: number;
  loop: boolean;
  source: AudioBufferSourceNode | null;
  gainNode: GainNode | null;
  fadeTimer: ReturnType<typeof setTimeout> | null;
  stopped: boolean;
}

interface ModAudioState {
  readonly sounds: Map<number, LoadedSound>;
  readonly packBytes: Map<string, number>;
  readonly voices: Map<number, ActiveVoice>;
  readonly mutes: Map<number, MuteEntry>;
}

const finiteOr = (v: number, fallback: number): number => (Number.isFinite(v) ? v : fallback);

function rampGain(node: GainNode | null, target: number, fadeS: number, currentTime?: number): void {
  if (!node) return;
  const param = node.gain as AudioParam & {
    cancelScheduledValues?(t: number): void;
    setValueAtTime?(v: number, t: number): void;
    linearRampToValueAtTime?(v: number, t: number): void;
  };
  if (fadeS > 0 && typeof currentTime === 'number' && param.setValueAtTime && param.linearRampToValueAtTime) {
    param.cancelScheduledValues?.(currentTime);
    param.setValueAtTime(param.value, currentTime);
    param.linearRampToValueAtTime(target, currentTime + fadeS);
  } else {
    param.value = target;
  }
}

function splitFolderOptKey(folderOptKey: string): readonly [modId: string, optionId: string] {
  const idx = folderOptKey.indexOf(':');
  if (idx < 0) return ['', folderOptKey];
  return [folderOptKey.slice(0, idx), folderOptKey.slice(idx + 1)];
}

function safeDisconnect(node: { disconnect(): void } | null): void {
  if (!node) return;
  try {
    node.disconnect();
  } catch {
    // Node may already be disconnected.
  }
}

function defaultContextFactory(): ModAudioContextLike | null {
  const Ctor = (globalThis as { AudioContext?: new () => ModAudioContextLike; webkitAudioContext?: new () => ModAudioContextLike }).AudioContext
    ?? (globalThis as { webkitAudioContext?: new () => ModAudioContextLike }).webkitAudioContext;
  if (typeof Ctor !== 'function') return null;
  try {
    return new Ctor();
  } catch {
    return null;
  }
}

export class ModAudio {
  static readonly MAX_SFX_VOICES = 8;
  static readonly MAX_VOICE_CHANNELS = 1;
  static readonly MAX_KLAXON_CHANNELS = 1;
  static readonly MAX_NPC_AUDIO_VOICES = MAX_NPC_AUDIO_VOICES;
  static readonly MAX_CLIP_BYTES = MAX_ASSET_FILE_BYTES;
  static readonly MAX_PACK_BYTES = MAX_ASSET_PACK_BYTES;
  static readonly MUTE_AUTO_CLEAR_MS = MUTE_AUTO_CLEAR_MS;
  static readonly DEFAULT_DUCK_GAIN = 0.35;

  private readonly mods = new Map<string, ModAudioState>();
  private readonly factory: () => ModAudioContextLike | null;
  private readonly readStagedMusic?: MusicLoader;
  private readonly duckGain: number;
  private ctx: ModAudioContextLike | null = null;
  private musicCurrent: MusicTrack | null = null;
  private readonly musicFading = new Set<MusicTrack>();
  private musicGen = 0;
  private disposed = false;

  constructor(createContext?: () => ModAudioContextLike | null, options?: ModAudioOptions) {
    this.factory = createContext ?? defaultContextFactory;
    this.readStagedMusic = options?.readStagedMusic;
    this.duckGain = Math.max(0, Math.min(1, finiteOr(options?.duckGain ?? ModAudio.DEFAULT_DUCK_GAIN, ModAudio.DEFAULT_DUCK_GAIN)));
  }

  apply(modId: string, cmds: readonly ModAudioCmd[], nowMs: number): void {
    if (this.disposed || cmds.length === 0) return;
    for (const cmd of cmds) {
      switch (cmd.op) {
        case 'load':
          this.load(modId, cmd);
          break;
        case 'play':
          this.play(modId, cmd);
          break;
        case 'stop':
          this.stopVoice(modId, cmd.voice);
          break;
        case 'set':
          this.setVoice(modId, cmd.voice, cmd.gain, cmd.pitch);
          break;
        case 'free':
          this.freeSound(modId, cmd.handle);
          break;
        case 'muteAlert':
          this.muteAlert(modId, cmd.ship, cmd.mask, nowMs);
          break;
      }
    }
  }

  mutedAlertMask(ship: number, nowMs: number): number {
    let combined = 0;
    for (const state of this.mods.values()) {
      const entry = state.mutes.get(ship);
      if (!entry) continue;
      if (nowMs >= entry.expiresMs) {
        state.mutes.delete(ship);
        continue;
      }
      combined |= entry.mask;
    }
    return combined & ALERT_MASK_BITS;
  }

  setListener(pos: readonly [number, number, number], fwd: readonly [number, number, number], up: readonly [number, number, number]): void {
    if (this.disposed || !this.ctx?.listener) return;
    const l = this.ctx.listener;
    if (l.positionX && l.positionY && l.positionZ) {
      l.positionX.value = finiteOr(pos[0], 0);
      l.positionY.value = finiteOr(pos[1], 0);
      l.positionZ.value = finiteOr(pos[2], 0);
    } else {
      l.setPosition?.(finiteOr(pos[0], 0), finiteOr(pos[1], 0), finiteOr(pos[2], 0));
    }
    if (l.forwardX && l.forwardY && l.forwardZ && l.upX && l.upY && l.upZ) {
      l.forwardX.value = finiteOr(fwd[0], 0);
      l.forwardY.value = finiteOr(fwd[1], 1);
      l.forwardZ.value = finiteOr(fwd[2], 0);
      l.upX.value = finiteOr(up[0], 0);
      l.upY.value = finiteOr(up[1], 0);
      l.upZ.value = finiteOr(up[2], 1);
    } else {
      l.setOrientation?.(
        finiteOr(fwd[0], 0),
        finiteOr(fwd[1], 1),
        finiteOr(fwd[2], 0),
        finiteOr(up[0], 0),
        finiteOr(up[1], 0),
        finiteOr(up[2], 1),
      );
    }
  }

  activeVoiceCount(modId: string, channel?: ModAudioChannel): number {
    const state = this.mods.get(modId);
    if (!state) return 0;
    if (channel === undefined) return state.voices.size;
    let count = 0;
    for (const v of state.voices.values()) if (v.channel === channel) count++;
    return count;
  }

  loadedClipCount(modId: string): number {
    return this.mods.get(modId)?.sounds.size ?? 0;
  }

  /** API 1.2: whether the specified voice handle is currently active. */
  isSoundPlaying(voice: number, modId?: string): boolean {
    if (modId !== undefined) return this.mods.get(modId)?.voices.has(voice) ?? false;
    for (const state of this.mods.values()) {
      if (state.voices.has(voice)) return true;
    }
    return false;
  }

  /** API 1.2: snapshot of active voice IDs for syncing back to a mod worker's `osm_sound_playing`. */
  activeVoiceIds(modId: string): number[] {
    const state = this.mods.get(modId);
    if (!state) return [];
    return [...state.voices.keys()];
  }

  /** API 1.2: whether any mod currently has an active voice-channel clip (used to duck music). */
  hasActiveVoice(): boolean {
    for (const state of this.mods.values()) {
      for (const v of state.voices.values()) {
        if (v.channel === 0 && !v.stopped) return true;
      }
    }
    return false;
  }

  isMusicPlaying(): boolean {
    return this.musicCurrent !== null && !this.musicCurrent.stopped;
  }

  currentMusicTrack(): {
    readonly folderOptKey: string;
    readonly relName: string;
    readonly gain: number;
    readonly loop: boolean;
    readonly effectiveGain: number;
  } | null {
    const cur = this.musicCurrent;
    if (!cur || cur.stopped) return null;
    return {
      folderOptKey: cur.folderOptKey,
      relName: cur.relName,
      gain: cur.gain,
      loop: cur.loop,
      effectiveGain: this.effectiveMusicGain(cur.gain),
    };
  }

  /**
   * API 1.2 single global Web Audio music channel.
   * Same track updates gain/loop in-place without restarting; different tracks crossfade cleanly.
   */
  playMusic(folderOptKey: string, relName: string, gain = 1, fadeS = 0, loop = true): void {
    if (this.disposed) return;
    if (!folderOptKey || !relName) return;
    const safeGain = Math.max(0, finiteOr(gain, 1));
    const safeFadeS = Math.max(0, finiteOr(fadeS, 0));
    const trackKey = `${folderOptKey}\0${relName}`;

    // Same track: update gain/loop in-place without restarting.
    if (this.musicCurrent && this.musicCurrent.trackKey === trackKey && !this.musicCurrent.stopped) {
      this.musicCurrent.gain = safeGain;
      this.musicCurrent.loop = loop;
      if (this.musicCurrent.source) this.musicCurrent.source.loop = loop;
      rampGain(this.musicCurrent.gainNode, this.effectiveMusicGain(safeGain), safeFadeS, this.ctx?.currentTime);
      return;
    }

    // Crossfade previous track out.
    if (this.musicCurrent) {
      this.fadeOutMusicTrack(this.musicCurrent, safeFadeS);
      this.musicCurrent = null;
    }

    const loader =
      this.readStagedMusic ??
      (globalThis as { drydockMods?: { readStagedMusic?: MusicLoader } }).drydockMods?.readStagedMusic;
    if (typeof loader !== 'function') return;

    const track: MusicTrack = {
      trackKey,
      folderOptKey,
      relName,
      gain: safeGain,
      loop,
      source: null,
      gainNode: null,
      fadeTimer: null,
      stopped: false,
    };
    this.musicCurrent = track;
    const gen = ++this.musicGen;
    const [modId, optionId] = splitFolderOptKey(folderOptKey);

    Promise.resolve()
      .then(() => loader(modId, optionId, relName))
      .then((bytes) => {
        if (this.disposed || this.musicGen !== gen || track.stopped || !bytes || bytes.byteLength === 0) {
          if (this.musicCurrent === track) this.musicCurrent = null;
          return;
        }
        const ctx = this.ensureContext();
        if (!ctx) {
          if (this.musicCurrent === track) this.musicCurrent = null;
          return;
        }
        const copy =
          bytes.buffer instanceof ArrayBuffer
            ? bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength)
            : new Uint8Array(bytes).buffer;
        return ctx.decodeAudioData(copy).then((decoded) => {
          if (this.disposed || this.musicGen !== gen || track.stopped) return;
          const source = ctx.createBufferSource();
          source.buffer = decoded;
          source.loop = track.loop;
          const gainNode = ctx.createGain();
          const targetGain = this.effectiveMusicGain(track.gain);
          if (safeFadeS > 0) {
            gainNode.gain.value = 0;
            source.connect(gainNode);
            gainNode.connect(ctx.destination);
            rampGain(gainNode, targetGain, safeFadeS, ctx.currentTime);
          } else {
            gainNode.gain.value = targetGain;
            source.connect(gainNode);
            gainNode.connect(ctx.destination);
          }
          track.source = source;
          track.gainNode = gainNode;
          source.onended = () => {
            if (this.musicCurrent === track) this.musicCurrent = null;
            this.releaseMusicTrack(track);
          };
          source.start();
        });
      })
      .catch((err) => {
        if (this.musicCurrent === track) this.musicCurrent = null;
        this.releaseMusicTrack(track);
        console.warn(`[mod-audio] failed to play music ${folderOptKey}/${relName}`, err);
      });
  }

  /** API 1.2: stops the global music channel with an optional fade-out duration in seconds. */
  stopMusic(fadeS = 0): void {
    this.musicGen++;
    if (!this.musicCurrent) return;
    const safeFadeS = Math.max(0, finiteOr(fadeS, 0));
    const cur = this.musicCurrent;
    this.musicCurrent = null;
    this.fadeOutMusicTrack(cur, safeFadeS);
  }

  stopMod(modId: string): void {
    const state = this.mods.get(modId);
    if (!state) return;
    for (const voice of [...state.voices.values()]) {
      this.releaseVoice(voice);
    }
    state.voices.clear();
    for (const sound of state.sounds.values()) {
      sound.disposed = true;
      sound.buffer = null;
    }
    state.sounds.clear();
    state.packBytes.clear();
    state.mutes.clear();
    this.mods.delete(modId);
    this.updateMusicDucking();
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.musicGen++;
    if (this.musicCurrent) {
      this.releaseMusicTrack(this.musicCurrent);
      this.musicCurrent = null;
    }
    for (const track of [...this.musicFading]) {
      this.releaseMusicTrack(track);
    }
    this.musicFading.clear();
    for (const modId of [...this.mods.keys()]) {
      this.stopMod(modId);
    }
    const ctx = this.ctx;
    this.ctx = null;
    if (ctx) {
      try {
        void ctx.close();
      } catch {
        // Ignore close failures during teardown.
      }
    }
  }

  private effectiveMusicGain(requestedGain: number): number {
    return this.hasActiveVoice() ? requestedGain * this.duckGain : requestedGain;
  }

  private updateMusicDucking(): void {
    const cur = this.musicCurrent;
    if (!cur || cur.stopped || !cur.gainNode) return;
    rampGain(cur.gainNode, this.effectiveMusicGain(cur.gain), 0.15, this.ctx?.currentTime);
  }

  private fadeOutMusicTrack(track: MusicTrack, fadeS: number): void {
    if (track.stopped) return;
    if (fadeS <= 0 || !track.gainNode) {
      this.releaseMusicTrack(track);
      return;
    }
    this.musicFading.add(track);
    rampGain(track.gainNode, 0, fadeS, this.ctx?.currentTime);
    if (track.fadeTimer !== null) clearTimeout(track.fadeTimer);
    track.fadeTimer = setTimeout(() => {
      track.fadeTimer = null;
      this.musicFading.delete(track);
      this.releaseMusicTrack(track);
    }, Math.round(fadeS * 1000));
  }

  private releaseMusicTrack(track: MusicTrack): void {
    if (track.stopped) return;
    track.stopped = true;
    if (track.fadeTimer !== null) {
      clearTimeout(track.fadeTimer);
      track.fadeTimer = null;
    }
    this.musicFading.delete(track);
    const src = track.source;
    track.source = null;
    if (src) {
      src.onended = null;
      try {
        src.stop();
      } catch {
        // Source may not have started or may already have ended.
      }
      safeDisconnect(src);
    }
    safeDisconnect(track.gainNode);
    track.gainNode = null;
  }

  private stateOf(modId: string): ModAudioState {
    let s = this.mods.get(modId);
    if (!s) {
      s = { sounds: new Map(), packBytes: new Map(), voices: new Map(), mutes: new Map() };
      this.mods.set(modId, s);
    }
    return s;
  }

  resume(): void {
    if (this.disposed || this.ctx?.state !== 'suspended') return;
    try {
      void this.ctx.resume?.();
    } catch {
      // Ignore resume failures until the next user gesture.
    }
  }

  private ensureContext(): ModAudioContextLike | null {
    if (this.disposed) return null;
    if (!this.ctx) this.ctx = this.factory();
    if (this.ctx?.state === 'suspended') {
      try {
        void this.ctx.resume?.();
      } catch {
        // Ignore resume failures until a user gesture.
      }
    }
    return this.ctx;
  }

  private load(modId: string, cmd: Extract<ModAudioCmd, { op: 'load' }>): void {
    const size = cmd.bytes.byteLength;
    if (size === 0 || size > ModAudio.MAX_CLIP_BYTES) return;
    const state = this.stateOf(modId);
    // Replace existing handle if reused.
    if (state.sounds.has(cmd.handle)) this.freeSound(modId, cmd.handle);
    const used = state.packBytes.get(cmd.packId) ?? 0;
    if (used + size > ModAudio.MAX_PACK_BYTES) return;

    const sound: LoadedSound = {
      handle: cmd.handle,
      packId: cmd.packId,
      file: cmd.file,
      channel: cmd.channel,
      bytes: size,
      buffer: null,
      disposed: false,
    };
    state.sounds.set(cmd.handle, sound);
    state.packBytes.set(cmd.packId, used + size);

    const ctx = this.ensureContext();
    if (!ctx) return;
    const copy = cmd.bytes.buffer instanceof ArrayBuffer
      ? cmd.bytes.buffer.slice(cmd.bytes.byteOffset, cmd.bytes.byteOffset + cmd.bytes.byteLength)
      : new Uint8Array(cmd.bytes).buffer;
    Promise.resolve()
      .then(() => ctx.decodeAudioData(copy))
      .then(
        (decoded) => {
          if (this.disposed || sound.disposed) return;
          sound.buffer = decoded;
          for (const v of state.voices.values()) {
            if (!v.stopped && v.handle === sound.handle && v.source === null) {
              this.startVoiceNode(modId, v, sound.buffer);
            }
          }
        },
        (err) => {
          console.warn(`[mod-audio] failed to decode ${modId}/${cmd.packId}/${cmd.file}`, err);
        },
      );
  }

  private channelCap(channel: ModAudioChannel): number {
    if (channel === 0) return ModAudio.MAX_VOICE_CHANNELS;
    if (channel === 1) return ModAudio.MAX_KLAXON_CHANNELS;
    if (channel === 3 || channel === 4) return ModAudio.MAX_NPC_AUDIO_VOICES;
    return ModAudio.MAX_SFX_VOICES;
  }

  private npcAudioVoiceCount(modId: string): number {
    return this.activeVoiceCount(modId, 3) + this.activeVoiceCount(modId, 4);
  }

  private play(modId: string, cmd: Extract<ModAudioCmd, { op: 'play' }>): void {
    const state = this.mods.get(modId);
    if (!state) return;
    const sound = state.sounds.get(cmd.handle);
    if (!sound || sound.disposed) return;

    // Enforce per-mod concurrent voice caps.
    const existingOnVoice = state.voices.get(cmd.voice);
    if (existingOnVoice) {
      this.releaseVoice(existingOnVoice);
      state.voices.delete(cmd.voice);
    }
    const isNpcAudio = sound.channel === 3 || sound.channel === 4;
    const cap = this.channelCap(sound.channel);
    const activeCount = isNpcAudio ? this.npcAudioVoiceCount(modId) : this.activeVoiceCount(modId, sound.channel);
    if (activeCount >= cap) {
      if (sound.channel === 2 || isNpcAudio) {
        // Drop excess SFX or pooled AMBIENT+CHATTER cleanly without ducking music.
        return;
      }
      // For single voice/klaxon channels, stop the previous voice on that channel.
      for (const [vid, active] of state.voices) {
        if (active.channel === sound.channel) {
          this.releaseVoice(active);
          state.voices.delete(vid);
          break;
        }
      }
    }

    const voice: ActiveVoice = {
      voice: cmd.voice,
      handle: cmd.handle,
      channel: sound.channel,
      at: cmd.at ? [cmd.at[0], cmd.at[1], cmd.at[2]] : null,
      gain: Math.max(0, finiteOr(cmd.gain, 1)),
      pitch: Math.max(0.1, Math.min(4, finiteOr(cmd.pitch, 1))),
      loop: cmd.loop,
      source: null,
      gainNode: null,
      panner: null,
      stopped: false,
    };
    state.voices.set(cmd.voice, voice);
    if (sound.channel === 0) this.updateMusicDucking();

    if (sound.buffer) {
      this.startVoiceNode(modId, voice, sound.buffer);
    }
  }

  private startVoiceNode(modId: string, voice: ActiveVoice, buffer: AudioBuffer): void {
    const ctx = this.ensureContext();
    if (!ctx || voice.stopped) return;
    if (ctx.state === 'suspended') {
      try {
        void ctx.resume?.();
      } catch {
        // Ignore resume failures until a user gesture.
      }
    }
    const source = ctx.createBufferSource();
    source.buffer = buffer;
    source.loop = voice.loop;
    source.playbackRate.value = voice.pitch;

    const gainNode = ctx.createGain();
    gainNode.gain.value = voice.gain;
    source.connect(gainNode);

    if (voice.at !== null) {
      const panner = ctx.createPanner();
      panner.panningModel = 'HRTF';
      panner.distanceModel = 'inverse';
      panner.refDistance = 10;
      panner.maxDistance = 500;
      panner.rolloffFactor = 1;
      if (panner.positionX && panner.positionY && panner.positionZ) {
        panner.positionX.value = finiteOr(voice.at[0], 0);
        panner.positionY.value = finiteOr(voice.at[1], 0);
        panner.positionZ.value = finiteOr(voice.at[2], 0);
      } else {
        (panner as { setPosition?: (x: number, y: number, z: number) => void }).setPosition?.(
          finiteOr(voice.at[0], 0),
          finiteOr(voice.at[1], 0),
          finiteOr(voice.at[2], 0),
        );
      }
      gainNode.connect(panner);
      panner.connect(ctx.destination);
      voice.panner = panner;
    } else {
      gainNode.connect(ctx.destination);
    }

    voice.source = source;
    voice.gainNode = gainNode;
    source.onended = () => {
      const st = this.mods.get(modId);
      if (st?.voices.get(voice.voice) === voice) {
        st.voices.delete(voice.voice);
      }
      this.releaseVoice(voice);
      if (voice.channel === 0) this.updateMusicDucking();
    };
    source.start();
  }

  private stopVoice(modId: string, voiceId: number): void {
    const state = this.mods.get(modId);
    const voice = state?.voices.get(voiceId);
    if (!state || !voice) return;
    state.voices.delete(voiceId);
    this.releaseVoice(voice);
    if (voice.channel === 0) this.updateMusicDucking();
  }

  private releaseVoice(voice: ActiveVoice): void {
    if (voice.stopped) return;
    voice.stopped = true;
    const src = voice.source;
    voice.source = null;
    if (src) {
      src.onended = null;
      try {
        src.stop();
      } catch {
        // Source may not have started or may already have ended.
      }
      safeDisconnect(src);
    }
    safeDisconnect(voice.gainNode);
    safeDisconnect(voice.panner);
    voice.gainNode = null;
    voice.panner = null;
  }

  private setVoice(modId: string, voiceId: number, gain: number, pitch: number): void {
    const voice = this.mods.get(modId)?.voices.get(voiceId);
    if (!voice || voice.stopped) return;
    voice.gain = Math.max(0, finiteOr(gain, voice.gain));
    voice.pitch = Math.max(0.1, Math.min(4, finiteOr(pitch, voice.pitch)));
    if (voice.gainNode) voice.gainNode.gain.value = voice.gain;
    if (voice.source) voice.source.playbackRate.value = voice.pitch;
  }

  private freeSound(modId: string, handle: number): void {
    const state = this.mods.get(modId);
    const sound = state?.sounds.get(handle);
    if (!state || !sound) return;
    for (const [vid, voice] of [...state.voices]) {
      if (voice.handle === handle) {
        state.voices.delete(vid);
        this.releaseVoice(voice);
      }
    }
    if (sound.channel === 0) this.updateMusicDucking();
    sound.disposed = true;
    sound.buffer = null;
    state.sounds.delete(handle);
    const used = (state.packBytes.get(sound.packId) ?? 0) - sound.bytes;
    if (used > 0) state.packBytes.set(sound.packId, used);
    else state.packBytes.delete(sound.packId);
  }

  private muteAlert(modId: string, ship: number, mask: number, nowMs: number): void {
    const bits = mask & ALERT_MASK_BITS;
    const state = this.stateOf(modId);
    if (bits === 0) {
      state.mutes.delete(ship);
      return;
    }
    state.mutes.set(ship, { mask: bits, expiresMs: nowMs + MUTE_AUTO_CLEAR_MS });
  }
}
