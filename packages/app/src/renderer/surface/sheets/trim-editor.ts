// SPDX-License-Identifier: MIT
// The trim sheet editor: a list of strips, top to bottom, the picked one opened for its color, lines, highlight lines,
// repeating pattern and picture; then the sheet's density and width. Apply makes one setTrimSheet step, a new sheet or
// the one there is; faces stay on their strips by the strips' ids. How faces are put on them is strips.ts's.
//
// Prior art: trim sheet editors in Zen UV and DreamUV (the user names the strip), and layer lists that reorder by drag.
import * as api from '@drydock-soh/core/api';
import type { Units } from '../../../shared/ipc';
import { TEXT } from '../../../shared/text';
import { noAnswer } from '../../core-log';
import { formatLength } from '../../units';
import { icon } from '../../icons';
import { colorChoice, hexOfColor } from '../paint/colors-panel';
import { listOf } from '../paint/layer-rules';
import { hasPicture } from '../palette-pictures';
import { button, DraftForm, el, sizeOf, type Change, type SheetsDeps } from './form';

// ---------------------------------------------------------------- what is there

/** The strips of texture `id`'s sheet, or null when it isn't a trim sheet. */
export function trimOf(c: api.Companion, id: string | null): { readonly texture: api.SurfaceTexture; readonly strips: readonly api.TrimStrip[]; readonly recipe: NonNullable<api.PaintLayer['strips']> } | null {
  const t = c.surface?.textures.find((x) => x.id === id);
  if (!t || !('stack' in t.source)) return null;
  const recipe = c.surface!.stacks?.[t.source.stack]?.layers.find((l) => l.kind === 'strips')?.strips;
  return recipe ? { texture: t, strips: recipe.strips, recipe } : null;
}

export const trimSheets = (c: api.Companion): readonly NonNullable<ReturnType<typeof trimOf>>[] => (c.surface?.textures ?? []).flatMap((t) => trimOf(c, t.id) ?? []);

/**
 * What Map says of its notes. Core's line about faces of another height than the strip is long and in Claude's words, so
 * it is said short, in the strip's name, with the way out; the rest is said as it is.
 */
export function mapNotes(notes: readonly string[], units: Units): string {
  const odd = /^(\d+) faces? (?:has|have) another height than the strip: ([\d.,]+) ft against ([\d.,]+) ft, ([\d.,]+) times\. /;
  const at = notes.findIndex((n) => odd.test(n));
  const name = notes.flatMap((n) => /laid along (.+) of /.exec(n)?.[1] ?? [])[0];
  const s = TEXT.surface.sheets.strips;
  const short = (n: string): string => {
    const cut = /^cut (\d+) faces? of .+ into (\d+)$/.exec(n);
    if (cut) return s.wereCut(Number(cut[1]), Number(cut[2]));
    const laid = /^(\d+) faces? laid along (.+) of /.exec(n);
    // What a script would call to fit them again is a button on the picture.
    return laid ? s.laidOn(Number(laid[1]), laid[2]!) : n.replace(/ refitStrip lays .*$/, '');
  };
  if (at < 0 || name === undefined) return notes.map(short).join(' ');
  const [, count, face, strip, times] = odd.exec(notes[at]!)!;
  const length = (ft: string): string => formatLength(Number(ft.replace(/,/g, '')), units);
  const t = TEXT.surface.sheets.trim;
  const say = notes[at]!.includes('larger or smaller') ? t.madeLarger : t.stretched;
  // Said alone, so it fits the status line: the other notes stay behind it, with the rest of the detail.
  return say(name, length(strip!), length(face!), Number(count), times!);
}

/** Rows of pixels a strip takes on a sheet laid at `pxPerFt`, and the sheet's rows of edge above and below it (SHEETS.md). */
const rowsOf = (heightFt: number, pxPerFt: number): number => Math.max(8, Math.ceil(Math.round(heightFt * pxPerFt) / 8) * 8);
const EDGE = 8;

/** Where each strip lies down a sheet of these strips, as [top, height] in pixels. */
export function stripRows(strips: readonly { readonly heightFt: number }[], pxPerFt: number): (readonly [number, number])[] {
  let y = 0;
  return strips.map((s) => {
    const h = rowsOf(s.heightFt, pxPerFt);
    const at = [y + EDGE, h] as const;
    y += h + 2 * EDGE;
    return at;
  });
}

// ---------------------------------------------------------------- the draft

interface StripDraft {
  id: string;
  name: string;
  kind: 'band' | 'pictures';
  heightFt: number;
  color: api.TrimStrip['color'];
  /**
   * `from`: 'keep' for the picture the strip has, else a texture's id. `aspect`: the picture's width over its height, once
   * known, which the width follows the strip's height by. `own`: the user typed the width, and it stays.
   */
  picture?: { from: string; widthFt: number; aspect?: number; own?: true };
  lines: api.TrimLine[];
  pattern?: api.TrimPattern;
}

interface TrimDraft {
  name: string;
  strips: StripDraft[];
  density: 'auto' | number;
  widthFt: 'auto' | number;
  /** For a strip taken out: the strip its faces go to. */
  into: Record<string, string>;
}

const NEW = 'new-';
const WHITE = { rgba: [200, 200, 200, 255] as const };

function draftOf(d: SheetsDeps, texture: string | null): TrimDraft | null {
  if (texture === null) {
    return { name: TEXT.surface.sheets.trim.newName, strips: [newStrip(1, 1)], density: 'auto', widthFt: 'auto', into: {} };
  }
  const t = trimOf(d.host().companion, texture);
  if (!t) return null;
  const strips = t.strips.map((s): StripDraft => ({
    id: s.id,
    name: s.name,
    kind: s.kind,
    heightFt: s.heightFt,
    color: s.color,
    ...(s.picture ? { picture: { from: 'keep', widthFt: s.picture.widthFt } } : {}),
    lines: s.lines.map((l) => ({ ...l })),
    ...(s.pattern ? { pattern: { ...s.pattern } } : {}),
  }));
  return { name: t.texture.name, strips, density: t.recipe.density, widthFt: t.recipe.widthFt, into: {} };
}

let made = 0;
function newStrip(heightFt: number, n: number): StripDraft {
  return { id: `${NEW}${++made}`, name: TEXT.surface.sheets.trim.stripName(n), kind: 'band', heightFt, color: WHITE, lines: [] };
}

export class TrimEditor extends DraftForm<TrimDraft> {
  private open: string;
  private dragged: string | null = null;

  constructor(d: SheetsDeps, done: () => void, private readonly texture: string | null) {
    const t = TEXT.surface.sheets.trim;
    const first = draftOf(d, texture)!;
    super(d, done, texture === null ? t.newTitle : t.title(first.name), first, texture === null ? t.create : TEXT.surface.sheets.apply);
    this.open = first.strips[0]?.id ?? '';
  }

  protected read(): TrimDraft | null {
    // A sheet being made has nothing in the design to follow.
    return this.texture === null ? this.base : draftOf(this.d, this.texture);
  }

  protected change(): Change | string {
    const t = TEXT.surface.sheets.trim;
    const v = this.draft;
    if (!v.strips.length) return t.noStrips;
    if (v.strips.some((s) => !s.name.trim())) return t.noName;
    const kept = new Set(v.strips.map((s) => s.id));
    const into = Object.fromEntries(Object.entries(v.into).filter(([from, to]) => !kept.has(from) && kept.has(to) && !to.startsWith(NEW)));
    const strips = v.strips.map((s): api.StripInput => ({
      ...(s.id.startsWith(NEW) ? {} : { id: s.id }),
      name: s.name.trim(),
      kind: s.kind,
      heightFt: s.heightFt,
      color: s.color,
      ...(s.picture ? { picture: s.picture.from === 'keep' ? { keep: true as const, widthFt: s.picture.widthFt } : { texture: s.picture.from, widthFt: s.picture.widthFt } } : {}),
      lines: s.lines,
      ...(s.pattern ? { pattern: s.pattern } : {}),
    }));
    const input: api.TrimSheetInput = { name: v.name.trim() || t.newName, strips, density: v.density, widthFt: v.widthFt, ...(Object.keys(into).length ? { into } : {}) };
    return { label: this.texture === null ? t.newStep : t.step, edits: [api.setTrimSheet(this.texture, input)], texture: this.texture };
  }

  /** The strips' pictures from the ship's textures go along in their full colors. The game's own the document worker puts in. */
  protected override async prepare(c: Change): Promise<{ readonly change: Change; readonly unseen?: string }> {
    const named = new Set(this.draft.strips.flatMap((s) => (s.picture && s.picture.from !== 'keep' ? [s.picture.from] : [])));
    if (!named.size) return { change: c };
    const h = this.d.host();
    const game = (listOf(h)?.textures ?? []).some((x) => named.has(x.id) && ('library' in x.source || ('slot' in x.source && !hasPicture(h.design, x.place?.slot ?? x.source.slot))));
    const all = (await this.d.sources()) as Readonly<Record<string, Uint8Array>>;
    const sources = Object.fromEntries([...named].flatMap((id) => (all[id] ? [[id, all[id]] as const] : [])));
    const [texture, input] = c.edits[0]!.args as [string | null, api.TrimSheetInput];
    const change = Object.keys(sources).length ? { ...c, edits: [api.setTrimSheet(texture, { ...input, sources })] } : c;
    return game ? { change, unseen: TEXT.surface.sheets.trim.gamePicture } : { change };
  }

  protected override marks(after: api.Companion, texture: string): HTMLElement[] {
    const recipe = trimOf(after, texture)?.recipe;
    const size = sizeOf(after, texture);
    const at = this.draft.strips.findIndex((s) => s.id === this.open);
    if (!recipe || !size || at < 0) return [];
    const row = stripRows(recipe.strips, recipe.pxPerFt)[at];
    if (!row) return [];
    const mark = el('span', 'sh-mark');
    mark.style.top = `${(100 * row[0]) / size[1]}%`;
    mark.style.height = `${(100 * row[1]) / size[1]}%`;
    return [mark];
  }

  protected fields(): HTMLElement[] {
    const t = TEXT.surface.sheets.trim;
    const v = this.draft;
    const list = el('div', 'sh-strips');
    v.strips.forEach((s, i) => list.append(this.stripRow(s, i)));
    const add = button(t.add, t.addTip, () => {
      const s = newStrip(v.strips[v.strips.length - 1]?.heightFt ?? 1, v.strips.length + 1);
      v.strips.push(s);
      this.open = s.id;
      this.reshape();
    });
    const gone = this.gone();
    return [
      this.text('name', t.name, t.nameTip, () => v.name, (x) => (v.name = x)),
      list,
      add,
      ...gone,
      this.grid(
        this.number('density', t.density, t.densityTip, t.pxFt, () => (v.density === 'auto' ? null : v.density), (x) => (v.density = x ?? 'auto'), 1, 1024, TEXT.surface.sheets.auto),
        this.length('width', t.width, t.widthTip, () => (v.widthFt === 'auto' ? null : v.widthFt), (x) => (v.widthFt = x ?? 'auto'), 0.01, 1000, TEXT.surface.sheets.auto),
      ),
    ];
  }

  /** For each strip taken out of a sheet: where its faces go. */
  private gone(): HTMLElement[] {
    if (this.texture === null) return [];
    const v = this.draft;
    const stay = v.strips.filter((s) => !s.id.startsWith(NEW));
    const lost = (trimOf(this.d.host().companion, this.texture)?.strips ?? []).filter((s) => !v.strips.some((x) => x.id === s.id));
    return lost.map((s) => {
      if (stay.length && !stay.some((x) => x.id === v.into[s.id])) v.into[s.id] = stay[0]!.id;
      const t = TEXT.surface.sheets.trim;
      return this.select(`into-${s.id}`, t.into(s.name), t.intoTip, stay.map((x) => [x.id, x.name] as const), v.into[s.id] ?? '', (to) => (v.into[s.id] = to));
    });
  }

  /** Texture `from`, just added to the list, is strip `id`'s picture. */
  private take(id: string, from: string): void {
    const s = this.draft.strips.find((x) => x.id === id);
    if (!s) return;
    const own = s.picture?.own;
    s.picture = { from, widthFt: s.picture?.widthFt ?? 2, ...(own ? { own } : {}) };
    this.reshape();
    if (!own) void this.shapeFrom(id, from);
  }

  /** Strip `id` starts its picture at the strip's height times the picture's proportions, so it isn't squashed. */
  private async shapeFrom(id: string, from: string): Promise<void> {
    let aspect: number | null = null;
    try {
      aspect = await this.aspectOf(from);
    } catch (err) {
      noAnswer("a picture's size", err);
    }
    const s = this.draft.strips.find((x) => x.id === id);
    if (aspect === null || s?.picture?.from !== from || s.picture.own) return;
    s.picture = { from, widthFt: s.heightFt * aspect, aspect };
    this.reshape();
  }

  /** The width over the height of what texture `id` shows; null when it can't be told. */
  private async aspectOf(id: string): Promise<number | null> {
    const h = this.d.host();
    const t = listOf(h)?.textures.find((x) => x.id === id);
    if (!t) return null;
    const ratio = (size: readonly number[] | null | undefined): number | null => (size && size[1]! > 0 ? size[0]! / size[1]! : null);
    if (t.place?.rect) return ratio(t.place.rect.slice(2));
    if ('stack' in t.source) return ratio(sizeOf(h.companion, id));
    if (t.place) return ratio(api.imageSizeOf(h.design, t.place.slot));
    if ('library' in t.source) return ratio(api.TEXTURE_LIBRARY[t.source.library]?.size);
    if ('slot' in t.source) return ratio(api.imageSizeOf(h.design, t.source.slot));
    const png = ((await this.d.sources()) as Readonly<Record<string, Uint8Array>>)[id];
    return png ? ratio(api.pngSize(png)) : null;
  }

  private move(from: number, to: number): void {
    const s = this.draft.strips;
    if (to < 0 || to >= s.length || from === to) return;
    s.splice(to, 0, ...s.splice(from, 1));
    this.reshape();
  }

  private stripRow(s: StripDraft, i: number): HTMLElement {
    const t = TEXT.surface.sheets.trim;
    const v = this.draft;
    const open = s.id === this.open;
    const box = el('div', open ? 'sh-strip on' : 'sh-strip');
    const head = el('div', 'sh-strip-head');
    const swatch = el('button', 'sh-swatch');
    swatch.type = 'button';
    swatch.style.background = hexOfColor(this.d.host().companion, s.color);
    swatch.title = open ? t.closeTip : t.openTip;
    swatch.setAttribute('aria-label', t.openStrip(s.name));
    swatch.setAttribute('aria-expanded', String(open));
    swatch.addEventListener('click', () => {
      this.open = open ? '' : s.id;
      this.reshape();
    });
    const name = el('input');
    name.type = 'text';
    name.value = s.name;
    name.dataset.key = `name-${s.id}`;
    name.setAttribute('aria-label', t.stripNameLabel);
    name.addEventListener('input', () => {
      s.name = name.value;
      this.changed();
    });
    const tool = (glyph: 'chevron-down' | 'trash', label: string, off: boolean, run: () => void, up = false): HTMLButtonElement => {
      const b = button('', label, run, up ? 'sh-tool up' : 'sh-tool');
      b.append(icon(glyph));
      b.setAttribute('aria-label', label);
      b.disabled = off;
      return b;
    };
    head.append(
      swatch,
      name,
      tool('chevron-down', t.up, i === 0, () => this.move(i, i - 1), true),
      tool('chevron-down', t.down, i === v.strips.length - 1, () => this.move(i, i + 1)),
      tool('trash', t.remove, v.strips.length === 1, () => {
        v.strips.splice(i, 1);
        this.reshape();
      }),
    );
    // Dragged by its row to a new place.
    head.draggable = true;
    // A press on a control is that control's (selecting in the name), not the start of a drag.
    head.addEventListener('pointerdown', (e) => void (head.draggable = !(e.target as HTMLElement | null)?.closest?.('input, button')), true);
    head.addEventListener('dragstart', (e) => {
      this.dragged = s.id;
      e.dataTransfer?.setData('application/x-drydock-strip', s.id);
    });
    head.addEventListener('dragover', (e) => {
      if (this.dragged !== null) e.preventDefault();
    });
    head.addEventListener('drop', (e) => {
      if (this.dragged === null) return;
      e.preventDefault();
      e.stopPropagation();
      const from = v.strips.findIndex((x) => x.id === this.dragged);
      this.dragged = null;
      if (from >= 0) this.move(from, i);
    });
    box.append(head, this.grid(this.length(`h-${s.id}`, t.height, t.heightTip, () => s.heightFt, (x) => {
      s.heightFt = x!;
      if (s.picture?.aspect === undefined || s.picture.own) return;
      s.picture.widthFt = x! * s.picture.aspect;
      this.redraw();
    }, 0.01, 100)));
    if (open) box.append(...this.detail(s));
    return box;
  }

  private detail(s: StripDraft): HTMLElement[] {
    const t = TEXT.surface.sheets.trim;
    const c = this.d.host().companion;
    const out: HTMLElement[] = [
      colorChoice(c, `color-${s.id}`, t.color, s.color, (x) => {
        s.color = x;
        this.changed();
      }),
      this.select(`kind-${s.id}`, t.kind, t.kindTip, [['band', t.kinds.band], ['pictures', t.kinds.pictures]], s.kind, (x) => (s.kind = x as StripDraft['kind'])),
    ];
    s.lines.forEach((l, k) => {
      const set = (patch: Partial<api.TrimLine>): void => {
        s.lines[k] = { ...s.lines[k]!, ...patch };
      };
      const head = el('div', 'sh-sub');
      head.append(el('span', '', l.kind === 'line' ? t.line : t.highlight), button(t.removeItem, t.removeItem, () => {
        s.lines.splice(k, 1);
        this.reshape();
      }, 'sh-mini'));
      const key = `${s.id}-${k}`;
      out.push(
        head,
        this.grid(
          this.number(`at-${key}`, t.at, t.atTip, '%', () => s.lines[k]!.at * 100, (x) => set({ at: x! / 100 }), 0, 100),
          this.length(`w-${key}`, t.lineWidth, t.lineWidthTip, () => s.lines[k]!.widthFt, (x) => set({ widthFt: x! }), 0.001, 10),
          this.number(`tone-${key}`, t.tone, t.toneTip, '%', () => s.lines[k]!.tone * 100, (x) => set({ tone: x! / 100 }), -100, 100),
        ),
      );
    });
    const adds = el('div', 'sh-row');
    const line = (kind: api.TrimLine['kind'], tone: number): void => {
      s.lines.push({ at: kind === 'line' ? 0.5 : 0.9, widthFt: 0.03, kind, tone });
      this.reshape();
    };
    adds.append(button(t.addLine, t.addLineTip, () => line('line', -0.35)), button(t.addHighlight, t.addHighlightTip, () => line('highlight', 0.25)));
    out.push(adds);
    const p = s.pattern;
    out.push(
      this.select(`pat-${s.id}`, t.pattern, t.patternTip, [['', t.patterns.none], ['holes', t.patterns.holes], ['ribs', t.patterns.ribs], ['rivets', t.patterns.rivets]], p?.kind ?? '', (x) => {
        if (!x) delete s.pattern;
        else s.pattern = { spacingFt: 0.3, sizeFt: 0.1, at: 0.5, tone: -0.35, ...s.pattern, kind: x as api.TrimPattern['kind'] };
      }, true),
    );
    if (p) {
      const set = (patch: Partial<api.TrimPattern>): void => {
        s.pattern = { ...s.pattern!, ...patch };
      };
      out.push(
        this.grid(
          this.length(`ps-${s.id}`, t.spacing, t.spacingTip, () => s.pattern!.spacingFt, (x) => set({ spacingFt: x! }), 0.01, 100),
          this.length(`pz-${s.id}`, t.size, t.sizeTip, () => s.pattern!.sizeFt, (x) => set({ sizeFt: x! }), 0.001, 100),
          this.number(`pa-${s.id}`, t.at, t.atTip, '%', () => s.pattern!.at * 100, (x) => set({ at: x! / 100 }), 0, 100),
          this.number(`pt-${s.id}`, t.tone, t.toneTip, '%', () => s.pattern!.tone * 100, (x) => set({ tone: x! / 100 }), -100, 100),
        ),
      );
    }
    // The list as it shows: a ship that was never edited in Drydock has none in its notes.
    const pictures = (listOf(this.d.host())?.textures ?? []).filter((x) => x.id !== this.texture);
    out.push(
      this.select(
        `pic-${s.id}`,
        t.picture,
        t.pictureTip,
        [['', t.noPicture], ...(s.picture?.from === 'keep' ? [['keep', t.keepPicture] as const] : []), ...pictures.map((x) => [x.id, x.name] as const)],
        s.picture?.from ?? '',
        (x) => {
          const own = s.picture?.own;
          if (!x) delete s.picture;
          else s.picture = { from: x, widthFt: s.picture?.widthFt ?? 2, ...(own ? { own } : {}) };
          if (x && x !== 'keep' && !own) void this.shapeFrom(s.id, x);
        },
        true,
      ),
    );
    const more = this.d.addPicture?.();
    if (more) {
      const from = el('div', 'sh-row');
      for (const k of ['library', 'file'] as const) from.append(button(t.pictureFrom[k], t.pictureFromTip, () => void more(k).then((id) => id !== null && this.take(s.id, id)), 'sh-mini'));
      out.push(from);
    }
    if (s.picture) {
      const typed = (x: number | null): void => {
        s.picture = { ...s.picture!, widthFt: x!, own: true };
      };
      out.push(this.grid(this.length(`pw-${s.id}`, t.pictureWidth, t.pictureWidthTip, () => s.picture!.widthFt, typed, 0.01, 1000)));
    }
    return out;
  }
}
