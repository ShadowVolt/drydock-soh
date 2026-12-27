// SPDX-License-Identifier: MIT
// get_guide, and the link between the guide and the registry: every tool a step names exists. None of the cases
// added with the texturing pages (2026-12-22) has run yet.
import { describe, expect, it } from 'vitest';
import { GUIDE_STEPS, pixelsPng, pngSize, previewImage } from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { inlineRefs, tools } from '../src/index';
import type { JsonSchema } from '../src/tool';

const guide = tools.find((t) => t.name === 'get_guide')!;
const session = () => new Session(rootedFiles('.'));

type S = JsonSchema & { anyOf?: S[]; oneOf?: S[]; const?: unknown; minItems?: number; maxItems?: number; minimum?: number; maximum?: number };
/** Why `s` doesn't take `v`, down to the leaves, or null. */
function wrong(s: S, v: unknown, at: string): string | null {
  const choices = s.anyOf ?? s.oneOf;
  if (choices) {
    const said = choices.map((c) => wrong(c, v, at));
    return said.includes(null) ? null : said.join(' | ');
  }
  if (s.const !== undefined) return v === s.const ? null : `${at} is not ${String(s.const)}`;
  if (s.enum) return s.enum.includes(v) ? null : `${at}: ${JSON.stringify(v)} is not a choice`;
  const kind = v === null ? 'null' : Array.isArray(v) ? 'array' : typeof v;
  if (s.type && s.type !== kind && !(s.type === 'integer' && Number.isInteger(v))) return `${at}: ${kind} is not ${s.type}`;
  if (typeof v === 'number' && (v < (s.minimum ?? -Infinity) || v > (s.maximum ?? Infinity))) return `${at}: ${v} is out of range`;
  if (Array.isArray(v)) {
    if (v.length < (s.minItems ?? 0) || v.length > (s.maxItems ?? Infinity)) return `${at} has ${v.length} items`;
    return s.items ? (v.map((x, i) => wrong(s.items as S, x, `${at}[${i}]`)).find((x) => x !== null) ?? null) : null;
  }
  if (kind !== 'object' || !s.properties) return null;
  const missing = (s.required ?? []).find((k) => !Object.hasOwn(v as object, k));
  if (missing) return `${at} has no ${missing}`;
  for (const [k, x] of Object.entries(v as object)) {
    const said = Object.hasOwn(s.properties, k) ? wrong(s.properties[k] as S, x, `${at}.${k}`) : `${at} takes no ${k}`;
    if (said) return said;
  }
  return null;
}

describe('get_guide', () => {
  it('is in the registry', () => {
    expect(guide).toBeDefined();
  });

  it('the hull-form page names add_loft_by_corners', async () => {
    expect((await guide.handler(session(), { id: 'hull-form' })).text).toContain('add_loft_by_corners');
  });

  it('every tool a step names is in the registry', () => {
    const names = new Set(tools.map((t) => t.name));
    for (const s of GUIDE_STEPS) for (const t of s.tools) expect(names.has(t), `${s.id}: ${t}`).toBe(true);
  });

  it('gives the index when no id is given, needing no open design: every step in order with its line or two, and no step whole', async () => {
    const { text } = await guide.handler(session(), {});
    let last = -1;
    for (const s of GUIDE_STEPS) {
      const at = text.indexOf(`[${s.id}]`);
      expect(at, s.id).toBeGreaterThan(last);
      last = at;
      expect(text, s.id).toContain(s.summary);
      expect(s.summary.length, s.id).toBeGreaterThan(0);
      expect(s.summary.length, s.id).toBeLessThanOrEqual(240);
    }
    expect(text).toContain('get_guide { "id"');
    expect(text).not.toContain('Route: ');
    expect(text).not.toContain('Checks:');
  });

  it('shape-freeze ends on the ship\'s own file, so that no later save writes over the frozen shape', () => {
    const page = GUIDE_STEPS.find((s) => s.id === 'shape-freeze')!.page;
    expect([...page.matchAll(/^ {4}save_design \{ "path": "(.*)" \}$/gm)].map((m) => m[1])).toEqual(['Ship shape.SoH', 'Ship.SoH']);
  });

  it('returns one step by id, with its checks and what to show', async () => {
    const { text } = await guide.handler(session(), { id: 'volume' });
    const s = GUIDE_STEPS.find((x) => x.id === 'volume')!;
    expect(text).toContain('Hull volume [volume]');
    for (const c of s.checks) expect(text).toContain(c);
    for (const c of s.show) expect(text).toContain(c);
    expect(text).not.toContain('[memory]');
  });

  // A page is read by a Claude that has Drydock's tools and this guide, and nothing else.
  const pages = GUIDE_STEPS;
  /** What a reader of the page gets: a word is anything with a letter or a digit in it. */
  const words = (s: (typeof GUIDE_STEPS)[number]): number => [s.does, s.page, ...s.checks, ...s.show].join(' ').split(/\s+/).filter((w) => /[A-Za-z0-9]/.test(w)).length;

  it('is pages, each shown whole by its id: the page, what it is done by, and no list of tools', async () => {
    expect(pages.length).toBeGreaterThan(0);
    for (const s of pages) {
      const { text } = await guide.handler(session(), { id: s.id });
      expect(text, s.id).toContain(`${s.title} [${s.id}]`);
      expect(text, s.id).toContain(s.page.trim());
      for (const c of [...s.checks, ...s.show]) expect(text, s.id).toContain(c);
      expect(text, s.id).not.toContain('Tools: ');
      expect(text, s.id).not.toContain('Source: ');
    }
  });

  it('keeps a page to 900 words, calls included', () => {
    for (const s of pages) expect(words(s), s.id).toBeLessThanOrEqual(900);
  });

  it('names in a page every tool the page lists, and no tool that is not in the registry', () => {
    const names = tools.map((t) => t.name);
    for (const s of pages) {
      for (const t of s.tools) expect(s.page, `${s.id}: ${t}`).toMatch(new RegExp(`\\b${t}\\b`));
      // A call written out on a line of its own starts with the tool's name.
      for (const m of s.page.matchAll(/^ {4}([a-z][a-z_]+) \{/gm)) expect(names, `${s.id}: ${m[1]}`).toContain(m[1]);
    }
  });

  it('writes every call of a page as JSON its tool takes, down to the leaves', () => {
    const byName = new Map(tools.map((t) => [t.name, t]));
    for (const s of pages) {
      for (const m of s.page.matchAll(/^ {2,4}([a-z][a-z_]+) (\{.*\})$/gm)) expect(wrong(inlineRefs(byName.get(m[1]!)!.inputSchema) as S, JSON.parse(m[2]!), m[1]!), s.id).toBeNull();
    }
  });

  it('sends a page\'s reader nowhere but to another step: no file, no folder of the repository', () => {
    const ids = new Set(GUIDE_STEPS.map((s) => s.id));
    for (const s of pages) {
      const all = [s.does, s.page, ...s.checks, ...s.show].join('\n');
      expect(all, s.id).not.toMatch(/docs\/|\.md\b|packages\//);
      // Every word that looks like a texturing step's id is one.
      for (const m of all.matchAll(/\b(?:texture-[a-z]+|face-colour|shape-freeze)\b/g)) expect(ids.has(m[0]), `${s.id}: ${m[0]}`).toBe(true);
    }
  });

  it('refuses an unknown id, naming the steps', async () => {
    await expect(guide.handler(session(), { id: 'paint' })).rejects.toThrow(/no step "paint".*references-and-scale/);
  });

  it('refuses a field it does not have', async () => {
    await expect(guide.handler(session(), { step: 'volume' })).rejects.toThrow(/no field "step"/);
  });
});

// What the page on drawing in a script stands on. Never run yet.
describe('pixelsPng', () => {
  it('makes a PNG of gray, RGB, RGBA and palette pixels, at the size given', () => {
    const gray = pixelsPng(3, 2, Uint8Array.of(0, 128, 255, 10, 20, 30));
    expect(pngSize(gray)).toEqual([3, 2]);
    expect(previewImage(gray, { depth: 32 }).colours.before).toBe(6);
    expect(pngSize(pixelsPng(1, 2, Uint8Array.of(1, 2, 3, 4, 5, 6)))).toEqual([1, 2]);
    expect(pngSize(pixelsPng(2, 1, Uint8Array.of(1, 2, 3, 255, 4, 5, 6, 0)))).toEqual([2, 1]);
    const two = pixelsPng(2, 2, Uint8Array.of(0, 1, 1, 0), Uint8Array.of(0, 0, 0, 255, 255, 255, 255, 255));
    expect(pngSize(two)).toEqual([2, 2]);
    expect(previewImage(two, { depth: 32 }).colours.before).toBe(2);
  });

  it('refuses a size out of range, bytes that are not that many pixels, and a color the palette lacks', () => {
    expect(() => pixelsPng(0, 2, new Uint8Array(0))).toThrow(/from 1 to 2048/);
    expect(() => pixelsPng(2049, 1, new Uint8Array(2049))).toThrow(/from 1 to 2048/);
    expect(() => pixelsPng(2, 2, new Uint8Array(5))).toThrow(/5 bytes is not a 2 x 2 picture/);
    expect(() => pixelsPng(2, 2, new Uint8Array(16), Uint8Array.of(0, 0, 0, 255))).toThrow(/one byte/);
    expect(() => pixelsPng(1, 1, Uint8Array.of(1), Uint8Array.of(0, 0, 0, 255))).toThrow(/color 1, and the palette has 1/);
  });
});

describe('get_guide beside the panel', () => {
  it("names the step the window's panel has open and marks the ticked ones, and says nothing of them without a window", async () => {
    const s = session();
    s.doc = { companion: { guide: { 'hull-form': { done: true } } } } as never;
    expect((await guide.handler(s, {})).text).not.toContain('[done]');
    s.view = { guideStep: 'volume' } as never;
    const text = (await guide.handler(s, {})).text;
    expect(text).toContain('[volume].');
    expect(text).toMatch(/\[hull-form\] \[done\]/);
  });
});
