// SPDX-License-Identifier: MIT
// The display editor: a layout chosen by its small drawing, a style (LCARS, Plain or one of the design's own), its texts,
// filler numbers and reading distance, the ship's outline for a schematic, and, for a new one, its size and whether it
// goes on the picked faces. Apply makes one step (addScreen, or setLayer on the display). Also the form for an own screen
// style.
//
// Prior art: slide layout pickers, a grid of small drawings with names; and the screen styles the atlas already draws.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import { hexOf } from '../../model/edit-menus';
import { noAnswer } from '../../core-log';
import { rgbOf } from '../paint/colors-panel';
import { button, DraftForm, el, type Change, type SheetsDeps } from './form';
import { fontButton, fontsOf } from './text-editor';

/** Each layout's drawing: boxes as [x, y, width, height] on a 36 by 24 panel. */
const DRAWINGS: Readonly<Record<ScreenLayoutKind, readonly (readonly [number, number, number, number])[]>> = {
  frame: [[0, 0, 36, 4], [0, 0, 6, 24], [0, 20, 36, 4]],
  header: [[0, 0, 36, 6], [2, 10, 32, 2], [2, 15, 32, 2]],
  sidebarMenu: [[0, 0, 10, 5], [0, 6, 10, 5], [0, 12, 10, 5], [0, 18, 10, 5], [14, 2, 20, 20]],
  split: [[0, 0, 17, 24], [19, 0, 17, 24]],
  schematic: [[0, 0, 36, 3], [8, 9, 20, 6], [15, 5, 6, 14]],
  readoutGrid: [[1, 2, 10, 8], [13, 2, 10, 8], [25, 2, 10, 8], [1, 13, 10, 8], [13, 13, 10, 8], [25, 13, 10, 8]],
  keypad: [[8, 1, 6, 5], [15, 1, 6, 5], [22, 1, 6, 5], [8, 8, 6, 5], [15, 8, 6, 5], [22, 8, 6, 5], [8, 15, 6, 5], [15, 15, 6, 5], [22, 15, 6, 5]],
  alert: [[0, 2, 36, 3], [6, 9, 24, 7], [0, 19, 36, 3]],
  doorPanel: [[10, 0, 16, 4], [10, 7, 16, 9], [13, 19, 10, 4]],
  consoleStrip: [[0, 9, 6, 6], [8, 9, 6, 6], [16, 9, 6, 6], [24, 9, 12, 6]],
  wallDisplay: [[0, 0, 36, 4], [1, 7, 22, 16], [26, 7, 9, 4], [26, 13, 9, 4]],
};

function drawing(k: ScreenLayoutKind): SVGElement {
  const ns = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(ns, 'svg');
  svg.setAttribute('viewBox', '0 0 36 24');
  svg.setAttribute('aria-hidden', 'true');
  for (const [x, y, w, h] of DRAWINGS[k]) {
    const r = document.createElementNS(ns, 'rect');
    for (const [a, v] of [['x', x], ['y', y], ['width', w], ['height', h]] as const) r.setAttribute(a, String(v));
    svg.append(r);
  }
  return svg;
}

const PALETTES = { lcars: ['classic', 'blue', 'red'], plain: ['cyan', 'amber', 'mono'] } as const;
const OWN = 'own:';
type ScreenLayoutKind = api.ScreenRecipe['layout'];

/** The display edited: its sheet and layer; with no layer a new one, on that sheet or on a new one (null). */
export interface ScreenAt {
  readonly texture: string | null;
  readonly layer: string | null;
}

interface ScreenDraft {
  layout: ScreenLayoutKind;
  style: api.ScreenRecipe['style'];
  palette: string;
  title: string;
  labels: string;
  values: string;
  seed: number;
  panelFt: number;
  distanceFt: number;
  silhouette?: api.ScreenRecipe['silhouette'];
  rect?: api.ScreenRecipe['rect'];
  /** A new display's size in pixels; null leaves it to Drydock. */
  wide: number | null;
  high: number | null;
  place: boolean;
}

const lines = (s: string): string[] => s.split('\n').map((x) => x.trim()).filter(Boolean);

function draftOf(c: api.Companion, at: ScreenAt, faces: number): ScreenDraft | null {
  const base = { palette: '', title: '', labels: '', values: '', wide: null, high: null, place: faces > 0 };
  if (at.layer === null) return { ...base, layout: 'frame', style: 'lcars', seed: 1, panelFt: 0.75, distanceFt: 3.5 };
  const t = c.surface?.textures.find((x) => x.id === at.texture);
  const r = t && 'stack' in t.source ? c.surface!.stacks?.[t.source.stack]?.layers.find((l) => l.id === at.layer)?.screen : undefined;
  if (!r) return null;
  return {
    ...base,
    layout: r.layout,
    style: r.style,
    palette: r.palette ?? '',
    title: r.title ?? '',
    labels: (r.labels ?? []).join('\n'),
    values: (r.values ?? []).join('\n'),
    seed: r.seed,
    panelFt: r.panelFt,
    distanceFt: r.distanceFt,
    ...(r.silhouette ? { silhouette: r.silhouette } : {}),
    rect: r.rect,
  };
}

/** Whether part `id` is a plate: few faces, and all face one way. */
function isPlate(d: api.Design, id: number): boolean {
  const faces = api.facesOf(d, id);
  const n = faces[0]?.tris[0]?.[0]?.normal;
  return !!n && faces.length <= 64 && faces.every((f) => ((m) => !!m && m[0] * n[0] + m[1] * n[1] + m[2] * n[2] > 0.99)(f.tris[0]?.[0]?.normal));
}
/** The picked faces a display can go on. A whole part that faces every way has no width and height for one, so its faces have to be picked. */
function singly(d: SheetsDeps): api.UvSelection[] {
  const { design } = d.host();
  const faces = d.faces();
  return faces.every((x) => Array.isArray(x.faces) || isPlate(design, x.part)) ? faces : [];
}

export class ScreenEditor extends DraftForm<ScreenDraft> {
  private view: 'top' | 'side' | 'front' = 'top';

  constructor(d: SheetsDeps, done: () => void, private readonly at: ScreenAt) {
    const t = TEXT.surface.sheets.screen;
    super(d, done, at.layer === null ? t.newTitle : t.title, draftOf(d.host().companion, at, singly(d).length)!, at.layer === null ? t.create : TEXT.surface.sheets.apply);
    this.view = this.draft.silhouette?.view ?? 'top';
  }

  protected read(): ScreenDraft | null {
    const c = this.d.host().companion;
    if (this.at.layer !== null) return draftOf(c, this.at, 0);
    if (this.at.texture !== null && !c.surface?.textures.some((x) => x.id === this.at.texture)) return null;
    return this.base;
  }

  protected change(): Change | string {
    const t = TEXT.surface.sheets.screen;
    const v = this.draft;
    const { texture, layer } = this.at;
    const labels = lines(v.labels), values = lines(v.values);
    const common = { layout: v.layout, style: v.style, seed: v.seed, panelFt: v.panelFt, distanceFt: v.distanceFt };
    const optional = {
      palette: v.palette || null,
      title: v.title.trim() || null,
      labels: labels.length ? labels : null,
      values: values.length ? values : null,
      silhouette: v.layout === 'schematic' && v.silhouette ? v.silhouette : null,
    };
    if (layer !== null) {
      // A patch: null takes a field off.
      const screen = { ...common, ...optional, ...(v.rect ? { rect: v.rect } : {}) };
      return { label: t.step, edits: [api.setLayer(texture!, layer, { screen } as unknown as Parameters<typeof api.setLayer>[2])], texture };
    }
    if ((v.wide === null) !== (v.high === null)) return t.bothSizes;
    const given = Object.fromEntries(Object.entries(optional).filter(([, x]) => x !== null));
    const o = { ...common, ...given, ...(v.wide !== null ? { sizePx: [v.wide, v.high!] as const } : {}), ...(v.place && singly(this.d).length ? { on: singly(this.d) } : {}) } as api.NewScreen;
    return { label: t.newStep, edits: [api.addScreen(texture, o)], texture };
  }

  protected fields(): HTMLElement[] {
    const t = TEXT.surface.sheets.screen;
    const v = this.draft;
    const c = this.d.host().companion;
    const patch = (x: Partial<ScreenDraft>): void => {
      Object.assign(this.draft, x);
    };
    const layouts = el('div', 'sh-layouts');
    layouts.setAttribute('role', 'group');
    layouts.setAttribute('aria-label', t.layout);
    for (const k of Object.keys(DRAWINGS) as ScreenLayoutKind[]) {
      const b = button('', t.layouts[k], () => {
        patch({ layout: k });
        this.reshape();
      }, k === v.layout ? 'sh-layout on' : 'sh-layout');
      b.dataset.key = `layout-${k}`;
      b.setAttribute('aria-pressed', String(k === v.layout));
      b.append(drawing(k), el('span', '', t.layouts[k]));
      layouts.append(b);
    }
    const styles = Object.keys(c.surface?.screenStyles ?? {});
    const style = typeof v.style === 'string' ? v.style : OWN + v.style.own;
    const out: HTMLElement[] = [
      layouts,
      this.select(
        'style',
        t.style,
        t.styleTip,
        [['lcars', t.lcars], ['plain', t.plain], ...styles.map((n) => [OWN + n, n] as const)],
        style,
        (x) => patch({ style: x.startsWith(OWN) ? { own: x.slice(OWN.length) } : (x as 'lcars' | 'plain'), palette: '' }),
        true,
      ),
    ];
    if (typeof v.style === 'string') {
      out.push(this.select('palette', t.palette, t.paletteTip, [['', t.defaultPalette], ...PALETTES[v.style].map((p) => [p, t.palettes[p]] as const)], v.palette, (palette) => patch({ palette })));
    }
    out.push(
      this.text('title', t.heading, t.headingTip, () => this.draft.title, (title) => patch({ title })),
      this.text('labels', t.labels, t.labelsTip, () => this.draft.labels, (labels) => patch({ labels }), 3),
      this.text('values', t.values, t.valuesTip, () => this.draft.values, (values) => patch({ values }), 3),
      button(t.shuffle, t.shuffleTip, () => {
        patch({ seed: (this.draft.seed + 1) % 4_294_967_296 });
        this.changed();
      }),
      this.grid(
        this.length('panel', t.panel, t.panelTip, () => this.draft.panelFt, (x) => patch({ panelFt: x! }), 0.05, 100),
        this.length('distance', t.distance, t.distanceTip, () => this.draft.distanceFt, (x) => patch({ distanceFt: x! }), 0.5, 1000),
      ),
    );
    if (v.layout === 'schematic') out.push(...this.outline());
    if (this.at.layer === null) {
      out.push(
        this.grid(
          this.number('wide', t.wide, t.sizeTip, 'px', () => this.draft.wide, (x) => patch({ wide: x === null ? null : Math.round(x) }), 1, 2048, TEXT.surface.sheets.auto),
          this.number('high', t.high, t.sizeTip, 'px', () => this.draft.high, (x) => patch({ high: x === null ? null : Math.round(x) }), 1, 2048, TEXT.surface.sheets.auto),
        ),
        this.check('place', t.place(singly(this.d).length), t.placeTip, v.place && singly(this.d).length > 0, (place) => patch({ place })),
      );
    }
    return out;
  }

  private outline(): HTMLElement[] {
    const t = TEXT.surface.sheets.screen;
    const v = this.draft;
    const take = (): void => {
      try {
        v.silhouette = api.shipOutline(this.d.host().design, this.view);
      } catch (err) {
        noAnswer("the ship's outline", err);
        this.d.status(err instanceof Error ? err.message : String(err), 'problem');
      }
      this.reshape();
    };
    const out: HTMLElement[] = [
      this.select('view', t.view, t.viewTip, [['top', t.views.top], ['side', t.views.side], ['front', t.views.front]], this.view, (x) => (this.view = x as typeof this.view)),
      button(v.silhouette ? t.updateOutline : t.useOutline, t.outlineTip, take),
    ];
    if (v.silhouette) {
      out.push(button(t.dropOutline, t.dropOutlineTip, () => {
        delete v.silhouette;
        this.reshape();
      }));
    }
    return out;
  }
}

// ---------------------------------------------------------------- an own style

const NEW_STYLE: api.OwnScreenStyle = {
  colors: { background: [8, 12, 18], accents: [[240, 160, 48], [96, 190, 220], [200, 200, 210]], text: [235, 235, 240], ink: [10, 10, 12], dim: [110, 118, 130] },
  corners: 'round',
  font: 'sans',
  bar: 1,
};

/** The form for own style `name`; null makes a new one. */
export class StyleEditor extends DraftForm<{ name: string; style: api.OwnScreenStyle }> {
  constructor(d: SheetsDeps, done: () => void, private readonly name: string | null) {
    const t = TEXT.surface.sheets.style;
    const styles = d.host().companion.surface?.screenStyles ?? {};
    let n = 1;
    while (styles[t.name(n)]) n++;
    super(d, done, name === null ? t.newTitle : t.title(name), name === null ? { name: t.name(n), style: NEW_STYLE } : { name, style: styles[name]! });
  }

  protected read(): { name: string; style: api.OwnScreenStyle } | null {
    if (this.name === null) return this.base;
    const s = this.d.host().companion.surface?.screenStyles?.[this.name];
    return s ? { name: this.name, style: s } : null;
  }

  protected change(): Change | string {
    const t = TEXT.surface.sheets.style;
    const { name, style } = this.draft;
    if (!name.trim()) return t.noName;
    if (this.name === null && this.d.host().companion.surface?.screenStyles?.[name.trim()]) return t.taken(name.trim());
    return { label: t.step(name.trim()), edits: [api.setScreenStyle(this.name ?? name.trim(), style)], texture: null, noPicture: true };
  }

  protected fields(): HTMLElement[] {
    const t = TEXT.surface.sheets.style;
    const set = (x: Partial<api.OwnScreenStyle>): void => {
      this.draft = { ...this.draft, style: { ...this.draft.style, ...x } };
    };
    const { style } = this.draft;
    const color = (key: string, label: string, rgb: readonly [number, number, number], put: (v: [number, number, number]) => void): HTMLElement => {
      const i = el('input');
      i.type = 'color';
      i.value = hexOf([...rgb]).toLowerCase();
      i.dataset.key = key;
      i.setAttribute('aria-label', label);
      i.addEventListener('input', () => {
        put(rgbOf(i.value));
        this.changed();
      });
      const row = el('label', 'sh-field');
      row.append(el('span', 'sh-label', label), i);
      return row;
    };
    const colors = (x: Partial<api.OwnScreenStyle['colors']>): void => set({ colors: { ...this.draft.style.colors, ...x } });
    const out: HTMLElement[] = [];
    if (this.name === null) out.push(this.text('name', t.nameLabel, t.nameTip, () => this.draft.name, (name) => (this.draft = { ...this.draft, name })));
    out.push(
      this.grid(
        color('background', t.background, style.colors.background, (v) => colors({ background: v })),
        color('text', t.textColor, style.colors.text, (v) => colors({ text: v })),
        color('ink', t.ink, style.colors.ink, (v) => colors({ ink: v })),
        color('dim', t.dim, style.colors.dim, (v) => colors({ dim: v })),
        ...style.colors.accents.map((a, k) => color(`accent${k}`, t.accent(k + 1), a, (v) => colors({ accents: this.draft.style.colors.accents.map((x, i) => (i === k ? v : x)) }))),
      ),
      this.select('corners', t.corners, t.cornersTip, [['square', t.cornerKinds.square], ['round', t.cornerKinds.round], ['cut', t.cornerKinds.cut]], style.corners, (x) => set({ corners: x as api.OwnScreenStyle['corners'] })),
    );
    const fonts = fontsOf(this.d.host().companion, style.font);
    out.push(
      this.select('font', t.font, t.fontTip, fonts.map(([k, label]) => [k, label] as const), typeof style.font === 'string' ? style.font : style.font.sha256, (k) => set({ font: fonts.find((f) => f[0] === k)![2] })),
      ...fontButton(this.d, (font) => {
        set({ font });
        this.reshape();
      }),
      this.number('bar', t.bar, t.barTip, '×', () => this.draft.style.bar, (v) => set({ bar: v! }), 0.5, 2),
    );
    if (this.name !== null) {
      out.push(button(t.remove, t.removeTip, () => {
        this.close();
        void this.d.commit(t.removeStep(this.name!), [api.setScreenStyle(this.name!, null)], this.d.host());
      }));
    }
    return out;
  }
}
