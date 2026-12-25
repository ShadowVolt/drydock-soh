// SPDX-License-Identifier: MIT
// Where the picture and the rows of its strips stand in the pane: the picture at the left, at one place and size whether one
// looks or edits, and beside it a row a strip, in the order of the picture and as near to the strips as they can be without
// overlapping. Pure numbers, tested without a page.

export interface StripLayout {
  /** Left, top, width, height of the picture in the pane, in CSS px. */
  readonly picture: readonly [number, number, number, number];
  /** Where the picture's part of the pane ends and the shapes to the rows begin: its own right side, or while faces are laid, how far it repeats. */
  readonly right: number;
  readonly listX: number;
  readonly listW: number;
  readonly rowH: number;
  /** Each row's top, before scrolling. */
  readonly tops: readonly number[];
  /** What stays free under the rows. */
  readonly foot: number;
  /** How far the rows scroll; 0 when all are in sight. */
  readonly scrollMost: number;
  /** The pane is over 800 px wide: the bars show. */
  readonly wide: boolean;
  /** The sheet is more than half as wide as high: its rows are short, so that the picture stays large. */
  readonly slim: boolean;
}

type Rect = readonly [number, number, number, number];

/** What a row of the list stands for: one strip, or all the pieces of the sheet. */
export interface PaneRow {
  /** The strip's id, or PIECES. */
  readonly id: string;
  /** The strip's number, from 1 in the order of the picture; null for the pieces. */
  readonly no: number | null;
  /** The first px row it takes on the picture and the one after its last; the pieces' from the first to the last of them. */
  readonly span: readonly [number, number];
  /** The strips or pieces it stands for: id and x, y, width, height in px of the picture. */
  readonly places: readonly { readonly id: string; readonly rect: Rect }[];
}

/** The id of the row that all pieces share. */
export const PIECES = 'pieces';

/** The picture's place: how far it stands from the left, under the top and over the bottom of the pane. */
export const PAD_PX = 14;
export const TOP_PX = 32;
/** A pane wider than this has room for the bars. */
export const WIDE_PX = 800;
/** Under the rows while one looks, and while faces are laid (one line of buttons). */
export const FOOT_PX = { looking: 6, editing: 36 } as const;
/** While faces are laid the picture repeats up to this near the rows. */
const NEAR_PX = 26;
/** However little room there is, the picture of a slim sheet stays this wide. */
const LEAST_PX = 40;

const clamp = (v: number, lo: number, hi: number): number => Math.max(lo, Math.min(v, hi));

/**
 * Places `gap` apart or more, in order, each as near as can be to where it would be, all of them from `lo` to `hi`. Those that would
 * overlap move together, about their middle; where all of them don't fit, they run on past `hi`.
 */
export function spread(want: readonly number[], gap: number, lo: number, hi: number): number[] {
  // Runs that touch, each by the mean of where its places would have it begin.
  const runs: { n: number; sum: number }[] = [];
  want.forEach((c, i) => {
    runs.push({ n: 1, sum: c - i * gap });
    for (let b = runs.at(-1)!, a = runs.at(-2); a && a.sum / a.n > b.sum / b.n; b = a, a = runs.at(-2)) {
      runs.pop();
      a.sum += b.sum;
      a.n += b.n;
    }
  });
  const last = Math.max(lo, hi - (want.length - 1) * gap);
  const out: number[] = [];
  for (const r of runs) {
    const from = clamp(r.sum / r.n, lo, last);
    for (let k = 0; k < r.n; k++) out.push(from + out.length * gap);
  }
  return out;
}

/** The rows for `places`: a strip each, from the top of the picture down, and one for all pieces, among them by the middle of the rows they take. */
export function paneRows(places: readonly { readonly id: string; readonly kind: 'strip' | 'piece' | 'pictures'; readonly rect: Rect }[]): PaneRow[] {
  const at = (p: { readonly id: string; readonly rect: Rect }) => ({ id: p.id, rect: p.rect });
  const rows: PaneRow[] = places
    .filter((p) => p.kind !== 'piece')
    .sort((a, b) => a.rect[1] - b.rect[1])
    .map((p, i) => ({ id: p.id, no: i + 1, span: [p.rect[1], p.rect[1] + p.rect[3]], places: [at(p)] }));
  const pieces = places.filter((p) => p.kind === 'piece');
  if (!pieces.length) return rows;
  const span = [Math.min(...pieces.map((p) => p.rect[1])), Math.max(...pieces.map((p) => p.rect[1] + p.rect[3]))] as const;
  const under = rows.findIndex((r) => r.span[0] + r.span[1] > span[0] + span[1]);
  rows.splice(under < 0 ? rows.length : under, 0, { id: PIECES, no: null, span, places: pieces.map(at) });
  return rows;
}

/**
 * The layout in a pane of `w` by `h` CSS px for a picture of `size` px. `rows`: the top and bottom px of what each row stands
 * for, in their order; the row of pieces is one of them. `foot`: what stays free under the rows, when it is another than FOOT_PX has.
 */
export function stripLayout(o: { w: number; h: number; size: readonly [number, number]; rows: readonly (readonly [top: number, bottom: number])[]; editing: boolean; foot?: number }): StripLayout {
  const { w, h, size: [tw, th], rows, editing } = o;
  const wide = w > WIDE_PX;
  const slim = tw / th > 0.5;
  const fan = wide ? 72 : 40;
  const least = wide ? 290 : slim ? 268 : 230;
  const room = Math.max(LEAST_PX, h - TOP_PX - PAD_PX);
  const high = slim ? Math.min(room, (Math.max(LEAST_PX, w - PAD_PX - fan - least) * th) / tw) : room;
  const picture = [PAD_PX, TOP_PX, (high * tw) / th, high] as const;
  const beside = Math.round(PAD_PX + picture[2]);
  // Looking, the rows begin right by the picture and take what is left; else they stand at the pane's right side.
  const listX = Math.max(beside + fan, editing || slim ? w - least : 0);
  const foot = o.foot ?? (editing ? FOOT_PX.editing : FOOT_PX.looking);
  const free = h - TOP_PX - foot;
  const rowH = rows.length ? clamp(Math.floor(free / rows.length), 22, editing ? 34 : 50) : 22;
  const scrollMost = Math.max(0, rows.length * rowH - Math.max(rowH, free));
  const middle = rows.map(([a, b]) => TOP_PX + ((a + b) / 2) * (high / th));
  return {
    picture,
    right: editing ? Math.max(beside, listX - NEAR_PX) : beside,
    listX,
    listW: Math.max(0, w - listX),
    rowH,
    tops: spread(middle, rowH, TOP_PX + rowH / 2, h - foot - rowH / 2).map((y) => y - rowH / 2),
    foot,
    scrollMost,
    wide,
    slim,
  };
}

/** What a row has room for while one looks: how wide its picture, its number, the area and how it is laid are, in CSS px; 0 for a column that is left out. */
export interface RowRoom {
  readonly pic: number;
  readonly no: number;
  readonly area: number;
  readonly laid: number;
  /** The areas have bars. */
  readonly bars: boolean;
}

/** Between two columns of a row, and right of the last. */
const GAP_PX = 8;
const LAID_PX = 92;
/** A bar at its longest with the gap after it, before the figure. */
export const BAR_PX = 104;

/**
 * The room in rows of layout `l`. `need`: how wide the longest use and the longest figure are. What a strip is on comes first: where it
 * would be cut the bars go, then how it is laid, then most of the picture.
 */
export function rowRoom(l: Pick<StripLayout, 'listW' | 'wide' | 'slim'>, need: { readonly what: number; readonly area: number }): RowRoom {
  if (l.slim) return { pic: l.wide ? 54 : 36, no: 16, area: Math.max(52, need.area), laid: 0, bars: false };
  const pic = l.wide ? 92 : 54;
  const plain = { pic, no: 20, area: need.area, laid: LAID_PX, bars: false };
  const ways: RowRoom[] = [...(l.wide ? [{ ...plain, area: Math.max(176, BAR_PX + GAP_PX + need.area), laid: 96, bars: true }] : []), plain, { ...plain, laid: 0 }, { ...plain, laid: 0, pic: 36 }];
  const left = (x: RowRoom): number => l.listW - GAP_PX - x.pic - x.no - x.area - x.laid - GAP_PX * (x.laid ? 4 : 3);
  return ways.find((x) => left(x) >= need.what) ?? ways.at(-1)!;
}
