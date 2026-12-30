// SPDX-License-Identifier: MIT
// Unit tests for Preview's Web Audio 2D/3D engine (renderer/preview/mod-audio.ts).
import { describe, expect, it } from 'vitest';
import { ModAudio, type ModAudioContextLike } from '../src/renderer/preview/mod-audio';

interface MockSource {
  buffer: AudioBuffer | null;
  loop: boolean;
  playbackRate: { value: number };
  onended: (() => void) | null;
  started: boolean;
  stopped: boolean;
  disconnected: boolean;
  connect(node: unknown): void;
  disconnect(): void;
  start(): void;
  stop(): void;
}

interface MockGain {
  gain: { value: number };
  disconnected: boolean;
  connect(node: unknown): void;
  disconnect(): void;
}

interface MockPanner {
  panningModel: string;
  distanceModel: string;
  refDistance: number;
  maxDistance: number;
  rolloffFactor: number;
  positionX: { value: number };
  positionY: { value: number };
  positionZ: { value: number };
  disconnected: boolean;
  connect(node: unknown): void;
  disconnect(): void;
}

function makeMockAudioContext() {
  const sources: MockSource[] = [];
  const gains: MockGain[] = [];
  const panners: MockPanner[] = [];
  let decodedCount = 0;
  let closed = false;
  const listener = {
    positionX: { value: 0 },
    positionY: { value: 0 },
    positionZ: { value: 0 },
    forwardX: { value: 0 },
    forwardY: { value: 0 },
    forwardZ: { value: -1 },
    upX: { value: 0 },
    upY: { value: 1 },
    upZ: { value: 0 },
  };
  const destination = {} as AudioNode;

  const ctx: ModAudioContextLike = {
    destination,
    listener,
    async decodeAudioData() {
      decodedCount++;
      return { duration: 1 } as AudioBuffer;
    },
    createBufferSource() {
      const src: MockSource = {
        buffer: null,
        loop: false,
        playbackRate: { value: 1 },
        onended: null,
        started: false,
        stopped: false,
        disconnected: false,
        connect: () => undefined,
        disconnect() {
          src.disconnected = true;
        },
        start() {
          src.started = true;
        },
        stop() {
          src.stopped = true;
        },
      };
      sources.push(src);
      return src as unknown as AudioBufferSourceNode;
    },
    createGain() {
      const g: MockGain = {
        gain: { value: 1 },
        disconnected: false,
        connect: () => undefined,
        disconnect() {
          g.disconnected = true;
        },
      };
      gains.push(g);
      return g as unknown as GainNode;
    },
    createPanner() {
      const p: MockPanner = {
        panningModel: 'equalpower',
        distanceModel: 'inverse',
        refDistance: 1,
        maxDistance: 10000,
        rolloffFactor: 1,
        positionX: { value: 0 },
        positionY: { value: 0 },
        positionZ: { value: 0 },
        disconnected: false,
        connect: () => undefined,
        disconnect() {
          p.disconnected = true;
        },
      };
      panners.push(p);
      return p as unknown as PannerNode;
    },
    close() {
      closed = true;
    },
  };

  return { ctx, sources, gains, panners, listener, getDecoded: () => decodedCount, isClosed: () => closed };
}

const flush = () => new Promise<void>((r) => setTimeout(r, 0));

describe('ModAudio', () => {
  it('enforces 4 MiB clip and 32 MiB pack caps', () => {
    const mock = makeMockAudioContext();
    const audio = new ModAudio(() => mock.ctx);

    // Reject clip > 4 MiB.
    audio.apply(
      'fx',
      [{ op: 'load', handle: 1, packId: 'big', file: 'huge.wav', channel: 2, bytes: new Uint8Array(ModAudio.MAX_CLIP_BYTES + 1) }],
      0,
    );
    expect(audio.loadedClipCount('fx')).toBe(0);

    // Load 8 x 4 MiB = 32 MiB ok; 9th clip exceeds 32 MiB pack cap.
    for (let i = 1; i <= 9; i++) {
      audio.apply(
        'fx',
        [{ op: 'load', handle: i, packId: 'pack', file: `c${i}.wav`, channel: 2, bytes: new Uint8Array(ModAudio.MAX_CLIP_BYTES) }],
        0,
      );
    }
    expect(audio.loadedClipCount('fx')).toBe(8);
    audio.dispose();
  });

  it('caps concurrent voices at 8 SFX + 1 voice + 1 klaxon and uses PannerNode for 3D audio', async () => {
    const mock = makeMockAudioContext();
    const audio = new ModAudio(() => mock.ctx);

    audio.apply(
      'announcer',
      [
        { op: 'load', handle: 1, packId: 'p', file: 'voice.wav', channel: 0, bytes: new Uint8Array(16) },
        { op: 'load', handle: 2, packId: 'p', file: 'klaxon.wav', channel: 1, bytes: new Uint8Array(16) },
        { op: 'load', handle: 3, packId: 'p', file: 'sfx.wav', channel: 2, bytes: new Uint8Array(16) },
      ],
      0,
    );
    await flush();

    // 12 SFX requested -> capped at 8 active.
    for (let i = 1; i <= 12; i++) {
      audio.apply('announcer', [{ op: 'play', voice: i, handle: 3, ship: 1, at: [i, 0, 2], gain: 0.8, pitch: 1, loop: false }], 0);
    }
    expect(audio.activeVoiceCount('announcer', 2)).toBe(ModAudio.MAX_SFX_VOICES);
    expect(mock.panners.length).toBe(ModAudio.MAX_SFX_VOICES);

    // 2 voice calls -> newest replaces previous (cap 1, 2D without panner).
    audio.apply('announcer', [{ op: 'play', voice: 100, handle: 1, ship: 1, at: null, gain: 1, pitch: 1, loop: false }], 0);
    audio.apply('announcer', [{ op: 'play', voice: 101, handle: 1, ship: 1, at: null, gain: 1, pitch: 1, loop: false }], 0);
    expect(audio.activeVoiceCount('announcer', 0)).toBe(1);
    expect(mock.panners.length).toBe(ModAudio.MAX_SFX_VOICES);

    // 2 klaxon calls -> cap 1.
    audio.apply('announcer', [{ op: 'play', voice: 200, handle: 2, ship: 1, at: null, gain: 1, pitch: 1, loop: true }], 0);
    audio.apply('announcer', [{ op: 'play', voice: 201, handle: 2, ship: 1, at: null, gain: 1, pitch: 1, loop: true }], 0);
    expect(audio.activeVoiceCount('announcer', 1)).toBe(1);

    audio.dispose();
    expect(mock.isClosed()).toBe(true);
    expect(mock.sources.every((s) => s.stopped && s.disconnected)).toBe(true);
    expect(mock.gains.every((g) => g.disconnected)).toBe(true);
    expect(mock.panners.every((p) => p.disconnected)).toBe(true);
  });

  it('auto-clears stock alert mute after 1 s and clears immediately on stopMod', () => {
    const mock = makeMockAudioContext();
    const audio = new ModAudio(() => mock.ctx);

    audio.apply('announcer', [{ op: 'muteAlert', ship: 1, mask: 1 }], 1000);
    expect(audio.mutedAlertMask(1, 1500)).toBe(1);
    expect(audio.mutedAlertMask(1, 2000)).toBe(0);

    audio.apply('announcer', [{ op: 'muteAlert', ship: 1, mask: 3 }], 3000);
    expect(audio.mutedAlertMask(1, 3100)).toBe(3);
    audio.stopMod('announcer');
    expect(audio.mutedAlertMask(1, 3100)).toBe(0);

    audio.dispose();
  });

  it('resumes a suspended AudioContext on apply and explicit resume()', async () => {
    const mock = makeMockAudioContext();
    let resumeCalls = 0;
    let state: AudioContextState = 'suspended';
    const ctx: ModAudioContextLike = {
      ...mock.ctx,
      get state() {
        return state;
      },
      async resume() {
        resumeCalls++;
        state = 'running';
      },
    };
    const audio = new ModAudio(() => ctx);

    audio.apply('announcer', [{ op: 'load', handle: 1, packId: 'p', file: 'voice.wav', channel: 0, bytes: new Uint8Array(16) }], 0);
    expect(resumeCalls).toBe(1);

    state = 'suspended';
    audio.resume();
    expect(resumeCalls).toBe(2);

    // Already running -> does not call resume again.
    audio.resume();
    expect(resumeCalls).toBe(2);

    audio.dispose();
  });

  it('manages a single global music channel with crossfade, same-track no-restart, ducking, and isSoundPlaying', async () => {
    const mock = makeMockAudioContext();
    const loads: string[] = [];
    const audio = new ModAudio(() => mock.ctx, {
      duckGain: 0.25,
      readStagedMusic: async (modId, optId, relName) => {
        loads.push(`${modId}:${optId}:${relName}`);
        return new Uint8Array([1, 2, 3, 4]);
      },
    });

    // Play track A.
    audio.playMusic('dj:music_dir', 'trackA.ogg', 0.8, 0, true);
    await flush();
    await flush();
    expect(audio.isMusicPlaying()).toBe(true);
    expect(loads).toEqual(['dj:music_dir:trackA.ogg']);
    expect(mock.sources.length).toBe(1);
    const srcA = mock.sources[0]!;
    const gainA = mock.gains[0]!;
    expect(srcA.loop).toBe(true);
    expect(gainA.gain.value).toBeCloseTo(0.8);

    // Same track updates gain/loop in-place without restarting or reloading.
    audio.playMusic('dj:music_dir', 'trackA.ogg', 0.6, 0, false);
    await flush();
    expect(loads.length).toBe(1);
    expect(mock.sources.length).toBe(1);
    expect(srcA.loop).toBe(false);
    expect(srcA.stopped).toBe(false);
    expect(gainA.gain.value).toBeCloseTo(0.6);

    // Voice starts -> ducks music; isSoundPlaying reports active voice ID.
    audio.apply(
      'announcer',
      [
        { op: 'load', handle: 1, packId: 'p', file: 'v.wav', channel: 0, bytes: new Uint8Array(8) },
        { op: 'play', voice: 55, handle: 1, ship: 1, at: null, gain: 1, pitch: 1, loop: false },
      ],
      0,
    );
    await flush();
    expect(audio.isSoundPlaying(55)).toBe(true);
    expect(audio.isSoundPlaying(55, 'announcer')).toBe(true);
    expect(audio.activeVoiceIds('announcer')).toEqual([55]);
    expect(gainA.gain.value).toBeCloseTo(0.6 * 0.25);

    // Voice stops -> unducks music; isSoundPlaying returns false.
    audio.apply('announcer', [{ op: 'stop', voice: 55 }], 10);
    expect(audio.isSoundPlaying(55)).toBe(false);
    expect(audio.activeVoiceIds('announcer')).toEqual([]);
    expect(gainA.gain.value).toBeCloseTo(0.6);

    // Crossfade to track B: fades/stops track A and starts track B.
    audio.playMusic('dj:music_dir', 'trackB.ogg', 0.9, 0, true);
    await flush();
    await flush();
    expect(loads).toEqual(['dj:music_dir:trackA.ogg', 'dj:music_dir:trackB.ogg']);
    expect(srcA.stopped).toBe(true);
    expect(srcA.disconnected).toBe(true);
    expect(audio.currentMusicTrack()?.relName).toBe('trackB.ogg');
    expect(audio.currentMusicTrack()?.effectiveGain).toBeCloseTo(0.9);

    // stopMusic stops current track cleanly.
    audio.stopMusic(0);
    expect(audio.isMusicPlaying()).toBe(false);
    expect(audio.currentMusicTrack()).toBeNull();
    audio.dispose();
  });
});
