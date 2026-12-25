// SPDX-License-Identifier: MIT
// The view's own pictures: what screens, panels, stations, names, flags, icon parts, light bulbs, the landing system,
// the turret and Sketch parts show on their slot-0 faces in the game's designer. Core makes each in the document worker
// as its 'edit' look samples it (api.ownTextureImage) and sends the pixels, keyed as api.ownPicture keys them; here they
// become DataTextures, asked for once per key. No DOM: it runs in Node for tests.
import * as THREE from 'three';
import type { OwnTextureAnswer, SketchMissReason } from '../../shared/library-texture';
import { alphaKindOf, type AlphaKind } from './ship-scene';

/** Icon parts' pictures: Drydock's own icons or the game designer's (api.ownPicture's iconParts). */
export type IconParts = 'drydock' | 'game';
/** Which of a part's pictures: the designer's with one of its sets of icons, or the one a finished ship shows (keys that begin with `ship:`). */
export type PictureSet = IconParts | 'ship';

/** The plain panel core draws for a picture it can't read (own-textures.ts PANEL), clamped. */
const PANEL: readonly [number, number, number] = [70, 74, 82];

/**
 * The DataTexture an own picture is drawn with: rows top first, so flipY puts the picture's bottom row at v = 0 as the
 * game uploads it; sRGB, unpremultiplied; clamped or repeating as core says, mipmapped when it has mip levels (the
 * designer's pictures load with clampEdges 1 and mip levels: OpenShoresMain@ae5f268 src/lib/graphics/augleffects.cpp:1191-1195;
 * names without). userData.source is { kind: 'own', key }.
 */
export function ownDataTexture(a: Extract<OwnTextureAnswer, { ok: true }>): THREE.DataTexture {
  const t = new THREE.DataTexture(a.px, a.w, a.h, THREE.RGBAFormat, THREE.UnsignedByteType);
  t.flipY = true;
  t.premultiplyAlpha = false;
  t.colorSpace = THREE.SRGBColorSpace;
  t.wrapS = a.wrapU === 'clamp' ? THREE.ClampToEdgeWrapping : THREE.RepeatWrapping;
  t.wrapT = a.wrapV === 'clamp' ? THREE.ClampToEdgeWrapping : THREE.RepeatWrapping;
  t.generateMipmaps = a.mipmaps;
  t.minFilter = a.mipmaps ? THREE.LinearMipmapLinearFilter : THREE.LinearFilter;
  t.magFilter = THREE.LinearFilter;
  t.userData.source = { kind: 'own', key: a.key };
  t.needsUpdate = true;
  return t;
}

function panelTexture(key: string): THREE.DataTexture {
  const t = new THREE.DataTexture(Uint8Array.from([...PANEL, 255]), 1, 1, THREE.RGBAFormat, THREE.UnsignedByteType);
  t.colorSpace = THREE.SRGBColorSpace;
  t.wrapS = t.wrapT = THREE.ClampToEdgeWrapping;
  t.magFilter = t.minFilter = THREE.LinearFilter;
  t.userData.source = { kind: 'own', key };
  t.userData.fallback = true;
  t.needsUpdate = true;
  return t;
}

/** How many stale answers in a row, with no step between them, a key is asked again after. */
const STALE_TRIES = 3;

/** Why a Sketch's picture isn't drawn, and its file as a note may name it. */
export interface SketchMiss {
  readonly key: string;
  readonly file: string;
  readonly reason: SketchMissReason;
}

/**
 * The own pictures the view has asked for, by key (the same key is the same picture, in any design). Each is fetched
 * once, from the part that first asks, and kept while designs keep asking for it: at each design load (startLoad) a key
 * not asked for since the load before is dropped, and Sketch failures are forgotten so their files are read again.
 * `arrived` hears each answer land; a picture that can't be read draws core's plain panel (`missing` hears the first);
 * a Sketch that can't be read draws nothing of its own (`failed` says so) and `sketchMissed` hears it once per load. A
 * stale answer (the design moved on, or the worker was lost) is forgotten, so the next ask fetches it again.
 */
export class OwnTextures {
  private readonly made = new Map<string, THREE.Texture>();
  private readonly kinds = new Map<string, AlphaKind>();
  private readonly misses = new Map<string, SketchMiss>();
  private readonly asked = new Set<string>();
  private readonly used = new Set<string>();
  private readonly told = new Set<string>();
  /**
   * Stale answers in a row per key, since its last real answer, load or step: a host that answers stale at once (gone,
   * or retired) stops being asked after STALE_TRIES; a burst of steps (a Claude batch) starts the count again at each.
   */
  private readonly stales = new Map<string, number>();
  private warned = false;

  constructor(
    private readonly o: {
      fetch(part: number, set: PictureSet): Promise<OwnTextureAnswer>;
      arrived(key: string): void;
      missing?(): void;
      sketchMissed?(m: SketchMiss): void;
    },
  ) {}

  /** The picture of `key` (shown by part `part`, of the pictures `set`) once it has arrived; null meanwhile, and for a Sketch that couldn't be read. */
  texture(key: string, part: number, set: PictureSet): THREE.Texture | null {
    this.used.add(key);
    const t = this.made.get(key);
    if (t) return t;
    if (!this.asked.has(key) && !this.misses.has(key)) this.ask(key, part, set);
    return null;
  }

  /** Whether `key` is a Sketch whose image couldn't be read: its faces show their palette slots. */
  failed(key: string): boolean {
    return this.misses.has(key);
  }

  /** What picture `key`'s alpha asks of the draw (alphaKindOf); null until it has arrived. */
  alpha(key: string): AlphaKind | null {
    return this.kinds.get(key) ?? null;
  }

  /** How many asked-for pictures haven't arrived. */
  pending(): number {
    return this.asked.size;
  }

  /** A design is being drawn afresh: pictures no design asked for since the last load go, and Sketch files are read again. */
  startLoad(): void {
    for (const key of [...this.made.keys()]) {
      if (this.used.has(key)) continue;
      this.made.get(key)!.dispose();
      this.made.delete(key);
      this.kinds.delete(key);
    }
    this.used.clear();
    this.misses.clear();
    this.told.clear();
    this.stales.clear();
  }

  /** Forgets which Sketches couldn't be read, so the next ask reads each file again; `told` stays, so it is noted once. */
  retry(): ReadonlySet<string> {
    const keys = new Set(this.misses.keys());
    this.misses.clear();
    return keys;
  }

  /** A step reached the view: every key's stale count starts again, so a picture answered stale through a burst of steps is still asked for. */
  stepped(): void {
    this.stales.clear();
  }

  private ask(key: string, part: number, set: PictureSet): void {
    this.asked.add(key);
    this.o.fetch(part, set).then(
      (a) => this.answered(key, a),
      (err: unknown) => {
        this.asked.delete(key);
        console.warn(`the picture ${key} couldn't be fetched`, err);
      },
    );
  }

  private answered(key: string, a: OwnTextureAnswer): void {
    this.asked.delete(key);
    // Stale (the design moved on while it was asked, or the worker was lost), or an answer for another picture (the
    // part changed meanwhile): asked again through `arrived`, which has the scene take its textures, a few times at most.
    if ((!a.ok && a.reason === 'stale') || (a.ok && a.key !== key)) {
      const n = (this.stales.get(key) ?? 0) + 1;
      this.stales.set(key, n);
      if (n <= STALE_TRIES) this.o.arrived(key);
      return;
    }
    this.stales.delete(key);
    if (a.ok) {
      this.made.set(key, ownDataTexture(a));
      this.kinds.set(key, alphaKindOf(a.px));
    } else if ('sketch' in a) {
      this.misses.set(key, { key, file: a.file, reason: a.reason });
      if (!this.told.has(key)) {
        this.told.add(key);
        this.o.sketchMissed?.({ key, file: a.file, reason: a.reason });
      }
    } else {
      this.made.set(key, panelTexture(key));
      this.kinds.set(key, 'opaque');
      if (!this.warned) {
        this.warned = true;
        this.o.missing?.();
      }
    }
    this.o.arrived(key);
  }
}
