// SPDX-License-Identifier: MIT
// The pictures of the design's textures as the page can show them in a style or an <img>: a URL each, made once a picture
// and let go when the texture shows another. The one a slot holds is there at once; the game's own and a file of the
// textures folder are read first, and `arrived` says when one came.
import * as api from '@drydock-soh/core/api';
import type { DocumentHost } from '../document';
import { noAnswer } from '../core-log';
import { textureImage } from './image-source';
import { rgbaUrl } from './library-picker';
import { paletteRow } from './palette-pictures';
import type { PictureOf } from './sheets/strips';

/** The largest side a picture of the game's is asked for at. */
const GAME_PX = 2048;

interface Kept {
  readonly host: DocumentHost;
  /** What it was made from: the slot's PNG, or what names the picture. */
  readonly of: unknown;
  readonly rect: string;
  picture: PictureOf | null;
}

export class TexturePictures {
  private readonly kept = new Map<string, Kept>();

  constructor(private readonly read: (files: string[]) => Promise<Record<string, Uint8Array>>, private readonly arrived: () => void) {}

  /** Texture `id`'s picture; null when it has none or while it is read. */
  of(h: DocumentHost, id: string): PictureOf | null {
    let t: api.SurfaceTexture | undefined;
    try {
      t = api.surfaceOf(h.design, h.companion).textures.find((x) => x.id === id);
    } catch (err) {
      noAnswer('the texture list', err);
    }
    if (!t) return null;
    const slot = t.place?.slot ?? null, rect = t.place?.rect ?? null;
    const src = textureImage(h.design, h.companion, { id, slot, rect, kind: slot === 1 && !h.design.palette[1]?.image ? 'material' : 'image' }, Array.from({ length: 15 }, (_, n) => ({ depth: paletteRow(h.design, n)?.depth ?? null })) as never);
    if (src.kind === 'none') return null;
    const of = src.kind === 'slot' ? src.png : src.kind === 'file' ? src.file : src.id;
    const at = JSON.stringify(src.kind === 'slot' ? src.rect : null);
    const had = this.kept.get(id);
    if (had && had.host === h && had.of === of && had.rect === at) return had.picture;
    if (had?.picture?.url.startsWith('blob:')) URL.revokeObjectURL(had.picture.url);
    const mine: Kept = { host: h, of, rect: at, picture: null };
    this.kept.set(id, mine);
    if (src.kind === 'slot') return (mine.picture = { url: blobUrl(src.png), size: src.size, rect: src.rect });
    void (src.kind === 'library' ? this.game(h, src.id) : this.file(src.file)).then(
      (p) => {
        if (this.kept.get(id) !== mine || !p) return;
        mine.picture = p;
        this.arrived();
      },
      (err: unknown) => noAnswer("a texture's picture", err),
    );
    return null;
  }

  private async game(h: DocumentHost, id: number): Promise<PictureOf | null> {
    const a = await h.libraryTexture(id, GAME_PX);
    const url = a.ok ? rgbaUrl(a.w, a.h, a.px) : null;
    return a.ok && url ? { url, size: [a.w, a.h], rect: null } : null;
  }

  private async file(file: string): Promise<PictureOf | null> {
    const png = (await this.read([file]))[file];
    if (!png) return null;
    const [w, h] = api.pngSize(png);
    return { url: blobUrl(png), size: [w, h], rect: null };
  }
}

const blobUrl = (png: Uint8Array): string => URL.createObjectURL(new Blob([png as Uint8Array<ArrayBuffer>], { type: 'image/png' }));
