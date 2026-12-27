// SPDX-License-Identifier: MIT
// The look brief's tokens: index.html's :root holds every chrome
// colour, and theme.ts every colour the renderer code draws with. Nothing else names a colour.
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { VIEW_ALPHA, VIEW_COLOURS } from '../src/renderer/theme';
import { ICONS, LUCIDE_ICONS } from '../src/renderer/icons';
import { APP_BACKGROUND } from '../src/main/window-show';

const appDir = fileURLToPath(new URL('..', import.meta.url));
const html = (): string => readFileSync(join(appDir, 'index.html'), 'utf8');
const prefsHtml = (): string => readFileSync(join(appDir, 'prefs.html'), 'utf8');
const shellHtml = (): string => readFileSync(join(appDir, 'shell.html'), 'utf8');
const ROOT = /:root\s*\{([^}]*)\}/;

/** index.html's :root custom properties (or another page's), by name. */
function rootTokens(page: string = html()): Record<string, string> {
  const body = ROOT.exec(page)?.[1] ?? '';
  const out: Record<string, string> = {};
  for (const m of body.matchAll(/(--[\w-]+)\s*:\s*([^;]+);/g)) out[m[1]!] = m[2]!.trim();
  return out;
}

const CSS_COLOUR = /#[0-9a-fA-F]{3,8}\b|\b(?:rgba?|hsla?)\(|(?<![\w-])(?:white|black)(?![\w-])/g;

/** Colour literals in index.html outside its :root block. */
function coloursOutsideRoot(): string[] {
  return [...html().replace(ROOT, '').matchAll(CSS_COLOUR)].map((m) => m[0]);
}

/** The .ts files under `dir` (from the app's folder) that hold a literal colour: 0xRRGGBB or #rgb / #rrggbb. */
function filesWithHexColours(dir: string): string[] {
  const out: string[] = [];
  const walk = (d: string): void => {
    for (const name of readdirSync(d)) {
      const p = join(d, name);
      if (statSync(p).isDirectory()) walk(p);
      else if (p.endsWith('.ts') && /\b0x[0-9a-fA-F]{6}\b|#[0-9a-fA-F]{3}(?:[0-9a-fA-F]{3})?\b/.test(readFileSync(p, 'utf8'))) out.push(p.replace(/\\/g, '/'));
    }
  };
  walk(join(appDir, dir));
  return out;
}

const hex = (v: string): number => Number.parseInt(v.replace('#', ''), 16);

describe('the theme', () => {
  it("every page the app loads draws its scroll bars dark, in the theme's tokens, never the system's light ones", () => {
    for (const name of ['index.html', 'shell.html', 'prefs.html', 'about.html', 'question.html', 'claude.html']) {
      const page = readFileSync(join(appDir, name), 'utf8');
      const tokens = rootTokens(page);
      // The browser's own controls (scroll bars, form fields) in their dark style.
      expect(ROOT.exec(page)?.[1], name).toMatch(/(?:^|[;\s])color-scheme\s*:\s*dark\s*;/);
      // And drawn in the theme's colors: a thumb and a track, each from a token the page defines.
      for (const part of ['::-webkit-scrollbar-thumb', '::-webkit-scrollbar-track']) {
        const rule = new RegExp(`${part.replace(/[-:]/g, (c) => `\\${c}`)}\\s*\\{([^}]*)\\}`).exec(page)?.[1];
        expect(rule, `${name} ${part}`).toBeDefined();
        const vars = [...rule!.matchAll(/var\((--[\w-]+)\)/g)].map((m) => m[1]!);
        expect(vars.length, `${name} ${part}`).toBeGreaterThan(0);
        for (const v of vars) expect(tokens, `${name} ${part} ${v}`).toHaveProperty(v);
      }
    }
  });

  it("index.html carries the brief's tokens and no colour outside them", () => {
    for (const [k, v] of Object.entries({ '--bg-app': '#222428', '--bg-panel': '#2c2f33', '--accent': '#f0a030', '--problem': '#ff5c5c', '--claude': '#a98bf5' })) expect(rootTokens()[k]).toBe(v);
    expect(coloursOutsideRoot()).toEqual([]);
    // the rest of the brief's §2.1 to §2.3, as written there
    const t = rootTokens();
    expect([t['--bg-header'], t['--bg-field'], t['--bg-hover'], t['--bg-pressed'], t['--line'], t['--line-strong']]).toEqual(['#34373c', '#1d1f22', '#3a3d43', '#45484f', '#41444a', '#575b62']);
    expect([t['--text'], t['--text-dim'], t['--text-faint'], t['--text-strong']]).toEqual(['#dfe2e6', '#9aa0a6', '#6b7077', '#f4f5f7']);
    expect([t['--accent-strong'], t['--on-accent'], t['--warning'], t['--note'], t['--ok']]).toEqual(['#ffd27a', '#1d1f22', '#e8c84a', '#7fa7d6', '#5cc469']);
    // the 1a names are gone, so nothing still reads them
    for (const old of ['--bg', '--panel', '--dim']) expect(t[old]).toBeUndefined();
    const used = [...html().matchAll(/var\((--[\w-]+)/g)].map((m) => m[1]!);
    // Not tokens, and so not in :root: what a rule of the page sets for its own elements (a block's --block, a panel's --gap), and these
    // lengths, which the file named sets as the window is used.
    const fromCode: Record<string, string> = { '--left-now': 'frame/left-column', '--at': 'model/gear-timeline', '--preview-top': 'preview/hud', '--preview-foot': 'preview/hud', '--preview-said': 'preview/hud' };
    for (const [v, file] of Object.entries(fromCode)) expect(readFileSync(join(appDir, `src/renderer/${file}.ts`), 'utf8'), v).toContain(v);
    expect(used.filter((v) => !(v in t) && !(v in fromCode) && !new RegExp(`[{;"\\s]${v}\\s*:`).test(html()))).toEqual([]);
  });

  it("prefs.html carries index.html's tokens unchanged, names no colour outside them, and keeps the spacing scale", () => {
    const page = prefsHtml();
    const mine = rootTokens(page);
    const main = rootTokens();
    for (const k of ['--bg-app', '--bg-panel', '--bg-header', '--bg-field', '--line', '--text', '--text-dim', '--accent', '--problem', '--warning', '--note']) expect(mine[k], k).toBe(main[k]);
    for (const [k, v] of Object.entries(mine)) expect(v, k).toBe(main[k]);
    expect([...page.replace(ROOT, '').matchAll(CSS_COLOUR)].map((m) => m[0])).toEqual([]);
    const used = [...page.matchAll(/var\((--[\w-]+)/g)].map((m) => m[1]!);
    expect(used.filter((v) => !(v in mine) && !page.includes(`${v}: var(--`))).toEqual([]);
    const off: string[] = [];
    for (const m of page.matchAll(/(?<![\w-])(?:padding|margin|gap)(?:-[a-z]+)?\s*:\s*([^;}]+)/g)) {
      for (const px of m[1]!.matchAll(/-?(\d+(?:\.\d+)?)px/g)) if (![0, 2, 4, 8, 12, 16, 24].includes(Number(px[1]))) off.push(m[0].trim());
    }
    expect(off).toEqual([]);
    expect(page).toMatch(/<script type="module" src="\.\/src\/prefs\/prefs\.ts"><\/script>/);
    expect(page).toMatch(/Content-Security-Policy" content="default-src 'self'/);
  });

  it("shell.html carries index.html's tokens it uses with the same values, names no colour outside them, and has its CSP", () => {
    const page = shellHtml();
    const mine = rootTokens(page);
    const main = rootTokens();
    expect(Object.keys(mine).length).toBeGreaterThan(0);
    for (const [k, v] of Object.entries(mine)) expect(v, k).toBe(main[k]);
    expect([...page.replace(ROOT, '').matchAll(CSS_COLOUR)].map((m) => m[0])).toEqual([]);
    const used = [...page.matchAll(/var\((--[\w-]+)/g)].map((m) => m[1]!);
    expect(used).toContain('--bg-panel');
    expect(used.filter((v) => !(v in mine))).toEqual([]);
    const csp = /Content-Security-Policy" content="([^"]+)"/;
    expect(csp.exec(page)?.[1]).toBe(csp.exec(html())?.[1]);
  });

  it("about.html carries index.html's tokens it uses with the same values, names no colour outside them, and keeps the spacing scale", () => {
    const page = readFileSync(join(appDir, 'about.html'), 'utf8');
    const mine = rootTokens(page);
    const main = rootTokens();
    expect(Object.keys(mine).length).toBeGreaterThan(0);
    for (const [k, v] of Object.entries(mine)) expect(v, k).toBe(main[k]);
    expect([...page.replace(ROOT, '').matchAll(CSS_COLOUR)].map((m) => m[0])).toEqual([]);
    const used = [...page.matchAll(/var\((--[\w-]+)/g)].map((m) => m[1]!);
    expect(used.filter((v) => !(v in mine))).toEqual([]);
    const off: string[] = [];
    for (const m of page.matchAll(/(?<![\w-])(?:padding|margin|gap)(?:-[a-z]+)?\s*:\s*([^;}]+)/g)) {
      for (const px of m[1]!.matchAll(/-?(\d+(?:\.\d+)?)px/g)) if (![0, 2, 4, 8, 12, 16, 24].includes(Number(px[1]))) off.push(m[0].trim());
    }
    expect(off).toEqual([]);
    // Its CSP is stricter than the other pages' (test/about-window.test.ts reads it rule by rule).
    expect(page).toMatch(/Content-Security-Policy" content="default-src 'none'/);
    expect(filesWithHexColours('src/about')).toEqual([]);
  });

  it("question.html draws in index.html's tokens, names no colour outside them, keeps the spacing scale and About's strict CSP", () => {
    const page = readFileSync(join(appDir, 'question.html'), 'utf8');
    const mine = rootTokens(page);
    const main = rootTokens();
    for (const k of ['--bg-panel', '--line-strong', '--text', '--text-strong', '--accent', '--on-accent', '--gizmo-disc-on']) expect(mine[k], k).toBe(main[k]);
    for (const [k, v] of Object.entries(mine)) expect(v, k).toBe(main[k]);
    expect([...page.replace(ROOT, '').matchAll(CSS_COLOUR)].map((m) => m[0])).toEqual([]);
    const used = [...page.matchAll(/var\((--[\w-]+)/g)].map((m) => m[1]!);
    expect(used).toEqual(expect.arrayContaining(['--bg-panel', '--gizmo-disc-on', '--accent']));
    expect(used.filter((v) => !(v in mine))).toEqual([]);
    const off: string[] = [];
    for (const m of page.matchAll(/(?<![\w-])(?:padding|margin|gap)(?:-[a-z]+)?\s*:\s*([^;}]+)/g)) {
      for (const px of m[1]!.matchAll(/-?(\d+(?:\.\d+)?)px/g)) if (![0, 2, 4, 8, 12, 16, 24].includes(Number(px[1]))) off.push(m[0].trim());
    }
    expect(off).toEqual([]);
    const csp = /Content-Security-Policy" content="([^"]+)"/;
    expect(csp.exec(page)?.[1]).toBe(csp.exec(readFileSync(join(appDir, 'about.html'), 'utf8'))?.[1]);
    expect(page).toMatch(/<script type="module" src="\.\/src\/question\/question\.ts"><\/script>/);
    expect(filesWithHexColours('src/question')).toEqual([]);
  });

  it("claude.html draws in index.html's tokens, in high contrast in the system's colors, and may load only its own files", () => {
    const page = readFileSync(join(appDir, 'claude.html'), 'utf8');
    const mine = rootTokens(page);
    const main = rootTokens();
    for (const [k, v] of Object.entries(mine)) expect(v, k).toBe(main[k]);
    expect([...page.replace(ROOT, '').matchAll(CSS_COLOUR)].map((m) => m[0])).toEqual([]);
    expect([...page.matchAll(/var\((--[\w-]+)/g)].map((m) => m[1]!).filter((v) => !(v in mine))).toEqual([]);
    expect(page).toContain(`content="default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; base-uri 'none'; form-action 'none'"`);
    expect(filesWithHexColours('src/claude')).toEqual([]);
  });

  it('renderer code has no literal colour but theme.ts', () => {
    expect(filesWithHexColours('src/renderer').filter((f) => !f.endsWith('theme.ts'))).toEqual([]);
    expect(filesWithHexColours('src/prefs')).toEqual([]);
    // The tab strip's page draws with shell.html's tokens only.
    expect(filesWithHexColours('src/shell')).toEqual([]);
  });

  it("a window and its tab views start in index.html's app background, so nothing white shows before a page draws", () => {
    expect(APP_BACKGROUND).toBe(rootTokens()['--bg-app']);
  });

  it('white light and the untinted texture are named in the theme, and the old background is gone', () => {
    expect(VIEW_COLOURS.light).toBe(0xffffff);
    expect(VIEW_COLOURS.textureTint).toBe(0xffffff);
    expect(readFileSync(join(appDir, 'src/renderer/view/viewport.ts'), 'utf8')).not.toMatch(/\bBACKGROUND\b/);
  });

  it("the brief's two literal backgrounds are tokens too, and Claude's mark is violet", () => {
    expect(rootTokens()['--bg-field-edit']).toBe('#151618');
    expect(rootTokens()['--bg-tooltip']).toBe('#17181b');
    expect(VIEW_COLOURS.claude).toBe(0xa98bf5);
  });

  it("the view's colours are the brief's, and match the page's tokens where they share a meaning", () => {
    const t = rootTokens();
    expect(VIEW_COLOURS.backgroundTop).toBe(0x3d4046);
    expect(VIEW_COLOURS.backgroundBottom).toBe(0x2b2d31);
    expect([VIEW_COLOURS.axisX, VIEW_COLOURS.axisY, VIEW_COLOURS.axisZ]).toEqual([0xe8545c, 0x7fbf3f, 0x4f8fe8]);
    expect(VIEW_COLOURS.part).toBe(0x9aa0a6);
    // The gizmo's letters are a lighter tint of their axis color; its center dot is light gray (look A).
    for (const [tint, axis] of [['axisXLight', 'axisX'], ['axisYLight', 'axisY'], ['axisZLight', 'axisZ']] as const) {
      const [a, b] = [VIEW_COLOURS[tint], VIEW_COLOURS[axis]];
      for (const sh of [16, 8, 0]) expect((a >> sh) & 255).toBeGreaterThanOrEqual((b >> sh) & 255);
      expect(a).not.toBe(b);
    }
    // The axis-lock lines are a brighter shade of their axis color than the ground's axis lines.
    for (const [lock, axis] of [['lockX', 'axisX'], ['lockY', 'axisY'], ['lockZ', 'axisZ']] as const) {
      const [a, b] = [VIEW_COLOURS[lock], VIEW_COLOURS[axis]];
      for (const sh of [16, 8, 0]) expect((a >> sh) & 255).toBeGreaterThanOrEqual((b >> sh) & 255);
      expect(a).not.toBe(b);
    }
    expect(VIEW_COLOURS.gizmoDot).toBe(0xc8ccd2);
    expect(VIEW_COLOURS.faceSelectedAlpha).toBe(0.2);
    // Face orientation's back faces in the problem red; X-Ray's faces at 35% (plan E1 Task 12, review m7).
    expect(VIEW_COLOURS.backFace).toBe(hex(t['--problem']!));
    expect(VIEW_COLOURS.backFace).toBe(0xff5c5c);
    expect(VIEW_ALPHA.xray).toBe(0.35);
    // The door marks (door builder plan): the collision box's orange, and the teal of the voids and paths tied to a door.
    expect(VIEW_COLOURS.doorBlock).toBe(0xe8a05c);
    expect(VIEW_COLOURS.doorHelper).toBe(0x6fc3c9);
    for (const [k, v] of [
      ['outline', '--accent'], ['outlineActive', '--accent-strong'], ['claude', '--claude'], ['marker', '--problem'],
      ['point', '--bg-field'], ['pointSelected', '--accent'], ['pointActive', '--accent-strong'],
      ['referenceFrame', '--line-strong'], ['referenceFrameSelected', '--accent'], ['preview', '--accent'], ['measure', '--text-strong'], ['sketch', '--ok'],
      // The 3D cursor: the measure line's white with a dark edge (plan E2 Task 2).
      ['cursor', '--text-strong'], ['cursorEdge', '--bg-field'],
    ] as const) expect(VIEW_COLOURS[k], k).toBe(hex(t[v]!));
  });

  it('the icons are the 36 Lucide ones and our own, each a plain SVG', () => {
    expect([...LUCIDE_ICONS].sort()).toEqual(
      ['arrow-up-from-line', 'box', 'chevron-down', 'chevron-right', 'columns-2', 'copy', 'cylinder', 'eraser', 'eye', 'eye-off', 'folder-open', 'grid-2x2', 'hand', 'image', 'layers', 'lock', 'lock-open', 'pencil', 'pipette', 'plus', 'redo-2', 'ruler', 'save', 'scissors', 'search', 'settings', 'slice', 'spline', 'square-axis-dashed-vertical', 'square-round-corner', 'square-square', 'squircle', 'trash', 'triangle-dashed', 'undo-2', 'x'],
    );
    for (const [name, svg] of Object.entries(ICONS)) {
      expect(svg, name).toMatch(/^<svg [^>]*viewBox="0 0 (16 16|24 24)"/);
      expect(svg, name).toMatch(/stroke="currentColor"/);
      expect(svg, name).not.toMatch(/<script|href|\son[a-z]+=/i);
    }
    // The eyedropper's shelf button draws Lucide's pipette, not a pencil like Annotate's.
    expect(ICONS.pipette).toMatch(/m12 9-8.414 8.414/);
    for (const own of ['point-select', 'edge-select', 'face-select', 'loft', 'symmetry', 'wireframe', 'xray', 'face-orientation']) expect(ICONS[own as keyof typeof ICONS], own).toBeDefined();
  });

  it('the loft icon is three cross-section rings along a level line, small, large and small, joined by a curve top and bottom', () => {
    const svg = ICONS.loft;
    expect(svg).toMatch(/viewBox="0 0 16 16"/);
    const rings = [...svg.matchAll(/<ellipse cx="([\d.]+)" cy="([\d.]+)" rx="([\d.]+)" ry="([\d.]+)"\/>/g)].map((m) => m.slice(1).map(Number));
    expect(rings).toHaveLength(3);
    // along a level line, left to right, all on one centre height
    expect(rings.map((r) => r[0])).toEqual([...rings.map((r) => r[0]!)].sort((a, b) => a - b));
    expect(new Set(rings.map((r) => r[1])).size).toBe(1);
    // seen from the side: each ring taller than wide; small, large, small
    for (const r of rings) expect(r[3]!).toBeGreaterThan(r[2]!);
    expect(rings[1]![3]).toBeGreaterThan(rings[0]![3]!);
    expect(rings[1]![3]).toBeGreaterThan(rings[2]![3]!);
    // inside the 16 px grid with room for the 1.5 px stroke
    for (const r of rings) {
      expect(r[0]! - r[2]!).toBeGreaterThanOrEqual(0.75);
      expect(r[0]! + r[2]!).toBeLessThanOrEqual(15.25);
      expect(r[1]! - r[3]!).toBeGreaterThanOrEqual(0.75);
      expect(r[1]! + r[3]!).toBeLessThanOrEqual(15.25);
    }
    // two curves, one over the top and one under the bottom, from the first ring to the last
    const curves = [...svg.matchAll(/<path d="M([\d.]+) ([\d.]+)[CQ][\d. ]+ ([\d.]+) ([\d.]+)"\/>/g)].map((m) => m.slice(1).map(Number));
    expect(curves).toHaveLength(2);
    for (const c of curves) {
      expect(c[0]).toBe(rings[0]![0]);
      expect(c[2]).toBe(rings[2]![0]);
    }
    expect(curves.map((c) => c[1]! < rings[0]![1]!).sort()).toEqual([false, true]);
  });

  it("padding, margin and gap use the brief's spacing scale (§4): 2, 4, 8, 12, 16 and 24 px", () => {
    const off: string[] = [];
    for (const m of html().matchAll(/(?<![\w-])(?:padding|margin|gap)(?:-[a-z]+)?\s*:\s*([^;}]+)/g)) {
      for (const px of m[1]!.matchAll(/-?(\d+(?:\.\d+)?)px/g)) if (![0, 2, 4, 8, 12, 16, 24].includes(Number(px[1]))) off.push(m[0].trim());
    }
    expect(off).toEqual([]);
  });

  it('the horizon words read against the view at its lightest: 4.5:1 at least for 11 px type (WCAG AA)', () => {
    const lin = (c: number): number => {
      const v = c / 255;
      return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
    };
    const luminance = (rgb: number): number => 0.2126 * lin((rgb >> 16) & 255) + 0.7152 * lin((rgb >> 8) & 255) + 0.0722 * lin(rgb & 255);
    const contrast = (a: number, b: number): number => {
      const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x) as [number, number];
      return (hi + 0.05) / (lo + 0.05);
    };
    const rule = /#view \.horizon-marks span\s*\{([^}]*)\}/.exec(html())?.[1] ?? '';
    const token = /color:\s*var\((--[\w-]+)\)/.exec(rule)?.[1];
    expect(token, 'the horizon words take their colour from a token').toBeDefined();
    const colour = hex(rootTokens()[token!]!);
    // the gradient's top is its lightest point
    expect(luminance(VIEW_COLOURS.backgroundTop)).toBeGreaterThan(luminance(VIEW_COLOURS.backgroundBottom));
    expect(contrast(colour, VIEW_COLOURS.backgroundTop)).toBeGreaterThanOrEqual(4.5);
    // Over a light hull: a dark halo from a token, 4.5:1 against the words
    const shadow = /text-shadow:\s*([^;]+)/.exec(rule)?.[1] ?? '';
    const halo = /var\((--[\w-]+)\)/.exec(shadow)?.[1];
    expect(halo, 'the horizon words have a text shadow in a token colour').toBeDefined();
    expect(contrast(colour, hex(rootTokens()[halo!]!))).toBeGreaterThanOrEqual(4.5);
    expect(shadow.split(',').length, 'a blur all round the letters and a drop below them').toBeGreaterThanOrEqual(2);
  });
});
