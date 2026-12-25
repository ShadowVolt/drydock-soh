// SPDX-License-Identifier: MIT
// How the user has the editor set up: the left column, the tool shelf's width, and which set of tools each split tab shows. One setting for the app
// (Settings.layout): a new design tab starts with it, and one that is open keeps its own until it is changed there.

/** The tabs that show one set of their tools at a time, with the sets in the order of the switch. */
export const JOBS = Object.freeze({
  surface: Object.freeze(['materials', 'detailing'] as const),
  interior: Object.freeze(['layout', 'furnish', 'crew'] as const),
  systems: Object.freeze(['volumes', 'ship'] as const),
});
export type JobTab = keyof typeof JOBS;
export type JobOf<T extends JobTab> = (typeof JOBS)[T][number];

export interface EditorLayout {
  /** The left column's width in px, one for all tabs. */
  readonly leftWidth: number;
  readonly leftFolded: boolean;
  /** The tool shelf's width in px: SHELF_ICONS, or SHELF_WIDTHS with names. The second is for the tabs that start with names. */
  readonly shelfWidth: number;
  readonly namedShelfWidth: number;
  /** The width of Systems' full report in px; the view's own width bounds it on the page. */
  readonly reportWidth: number;
  /** The set each split tab was left on. */
  readonly jobs: { readonly [T in JobTab]: JobOf<T> };
}

/** The left column's width in px: narrowest, widest. */
export const LEFT_WIDTHS = Object.freeze([160, 480] as const);

/** The full report's width in px: narrowest, widest, and at first, where the longest line the game prints of most ships stands on one line. */
export const REPORT_WIDTHS = Object.freeze([420, 2400] as const);
const REPORT_WIDTH = 720;

/** The tool shelf with icons alone, with names when first opened, and with names at its narrowest and widest, in px. */
export const SHELF_ICONS = 36;
export const SHELF_NAMED = 168;
export const SHELF_WIDTHS = Object.freeze([108, 240] as const);

/** `px` as a width the shelf can have: icons alone below the narrowest names by more than a little, else within the names' limits. */
export function shelfWidthOf(px: number): number {
  return px < SHELF_WIDTHS[0] - 12 ? SHELF_ICONS : Math.round(Math.min(SHELF_WIDTHS[1], Math.max(SHELF_WIDTHS[0], px)));
}

export const DEFAULT_LAYOUT: EditorLayout = Object.freeze({ leftWidth: 220, leftFolded: false, shelfWidth: SHELF_ICONS, namedShelfWidth: SHELF_NAMED, reportWidth: REPORT_WIDTH, jobs: Object.freeze({ surface: 'materials', interior: 'layout', systems: 'volumes' } as const) });

const jobIn = <T extends JobTab>(tab: T, v: unknown): JobOf<T> | null => (JOBS[tab] as readonly unknown[]).includes(v) ? (v as JobOf<T>) : null;

/** `raw` as a layout; whatever isn't one in it is the default's. */
export function layoutOf(raw: unknown): EditorLayout {
  const o = (typeof raw === 'object' && raw !== null ? raw : {}) as Record<string, unknown>;
  const j = (typeof o.jobs === 'object' && o.jobs !== null ? o.jobs : {}) as Record<string, unknown>;
  const w = o.leftWidth;
  return {
    leftWidth: typeof w === 'number' && w >= LEFT_WIDTHS[0] && w <= LEFT_WIDTHS[1] ? Math.round(w) : DEFAULT_LAYOUT.leftWidth,
    leftFolded: o.leftFolded === true,
    shelfWidth: typeof o.shelfWidth === 'number' ? shelfWidthOf(o.shelfWidth) : DEFAULT_LAYOUT.shelfWidth,
    namedShelfWidth: typeof o.namedShelfWidth === 'number' ? shelfWidthOf(o.namedShelfWidth) : DEFAULT_LAYOUT.namedShelfWidth,
    reportWidth: typeof o.reportWidth === 'number' && o.reportWidth >= REPORT_WIDTHS[0] && o.reportWidth <= REPORT_WIDTHS[1] ? Math.round(o.reportWidth) : DEFAULT_LAYOUT.reportWidth,
    jobs: {
      surface: jobIn('surface', j.surface) ?? DEFAULT_LAYOUT.jobs.surface,
      interior: jobIn('interior', j.interior) ?? DEFAULT_LAYOUT.jobs.interior,
      systems: jobIn('systems', j.systems) ?? DEFAULT_LAYOUT.jobs.systems,
    },
  };
}
