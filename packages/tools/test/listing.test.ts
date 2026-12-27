// SPDX-License-Identifier: MIT
// The short form a host lists tools in (listing.ts) and tool_help, which tells what it leaves out.
import { describe, expect, it } from 'vitest';
import { EDIT_OPS } from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { inlineRefs, listedTool, shortSchema, tools, viewTools } from '../src/index';
import type { JsonSchema } from '../src/tool';
import { scriptName } from '../src/names';

const all = [...tools, ...viewTools];
const help = async (name: string): Promise<string> => (await tools.find((t) => t.name === 'tool_help')!.handler(new Session(rootedFiles('.')), { name })).text;

type S = JsonSchema & { anyOf?: S[]; oneOf?: S[]; const?: unknown; minItems?: number; minimum?: number; maximum?: number };
const kindOf = (v: unknown): string => (v === null ? 'null' : Array.isArray(v) ? 'array' : typeof v);

/** Values a schema takes: each choice once, objects with every field and with only the needed ones. */
function samples(s: S): unknown[] {
  const choices = s.anyOf ?? s.oneOf;
  if (choices) return choices.flatMap(samples);
  if (s.const !== undefined) return [s.const];
  if (s.enum) return [...s.enum];
  if (s.type === 'array') {
    const items = s.items ? samples(s.items as S) : [1];
    return [items.length < (s.minItems ?? 1) ? Array.from({ length: s.minItems! }, () => items[0]) : items];
  }
  if (s.type === 'object' || s.properties) {
    const fields = Object.entries(s.properties ?? {}).map(([k, p]) => [k, samples(p as S)] as const);
    const most = Math.max(1, ...fields.map(([, v]) => v.length));
    const whole = Array.from({ length: most }, (_, i) => Object.fromEntries(fields.map(([k, v]) => [k, v[i % v.length]])));
    return [...whole, Object.fromEntries(fields.filter(([k]) => s.required?.includes(k)).map(([k, v]) => [k, v[0]]))];
  }
  if (s.type === 'integer' || s.type === 'number') return [s.minimum ?? s.maximum ?? 1];
  return [s.type === 'boolean' ? true : s.type === 'string' ? 'x' : s.type === 'null' ? null : {}];
}

/** Why `s` (the short form's plain subset) doesn't take `v`, or null. */
function refused(s: S, v: unknown, at = ''): string | null {
  if (s.anyOf) return s.anyOf.some((a) => refused(a, v) === null) ? null : `${at}: no choice takes ${JSON.stringify(v)}`;
  if (s.type && !(s.type === kindOf(v) || (s.type === 'integer' && Number.isInteger(v)))) return `${at}: ${kindOf(v)} is not ${s.type}`;
  if (s.enum && !s.enum.includes(v)) return `${at}: ${String(v)} is not a choice`;
  if (typeof v === 'number' && (v < (s.minimum ?? -Infinity) || v > (s.maximum ?? Infinity))) return `${at}: ${v} is out of range`;
  if (Array.isArray(v) && s.items) for (const x of v) { const r = refused(s.items as S, x, `${at}[]`); if (r) return r; }
  if (kindOf(v) === 'object') {
    for (const k of s.required ?? []) if (!Object.hasOwn(v as object, k)) return `${at}: ${k} is missing`;
    for (const [k, p] of Object.entries(s.properties ?? {})) if (Object.hasOwn(v as object, k)) { const r = refused(p as S, (v as Record<string, unknown>)[k], `${at}.${k}`); if (r) return r; }
  }
  return null;
}

describe('the short form', () => {
  it('takes every value the whole schema takes, for every tool', () => {
    const wrong = all.flatMap((t) => samples(inlineRefs(t.inputSchema) as S).map((v) => refused(shortSchema(t.inputSchema) as S, v, t.name)).filter((r) => r !== null));
    expect(wrong).toEqual([]);
  });

  it('names every field a caller can fill', () => {
    const missing: string[] = [];
    const texture = (s: S): boolean => ((s.anyOf ?? s.oneOf)?.length ?? 0) > 5 && (s.anyOf ?? s.oneOf)!.every((a) => a.properties?.kind !== undefined);
    const walk = (s: S, text: string, at: string): void => {
      if (texture(s)) return;
      for (const a of s.anyOf ?? s.oneOf ?? []) if (!/JSON can't carry/.test(JSON.stringify(a))) walk(a, text, at);
      if (s.items) walk(s.items as S, text, at);
      for (const [k, p] of Object.entries(s.properties ?? {})) {
        if (/^the same as|the host fills these|JSON can't carry/.test(JSON.stringify(p).includes("JSON can't carry") ? "JSON can't carry" : (p.description ?? ''))) continue;
        if (!new RegExp(`\\b${k}\\b`).test(text)) missing.push(`${at}.${k}`);
        walk(p as S, text, `${at}.${k}`);
      }
    };
    for (const t of all) walk(inlineRefs(t.inputSchema) as S, JSON.stringify(shortSchema(t.inputSchema)), t.name);
    expect(missing).toEqual([]);
  });

  it('writes a shape used twice once, and fields that objects share once', () => {
    const edge = { type: 'object', properties: { a: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'one end [x, y, z], on a corner of the part' }, b: { type: 'number', description: 'how far along it, as a share' } }, required: ['a'] } as const;
    const short = shortSchema({ type: 'object', properties: { from: { ...edge, description: 'from: the first' }, to: { ...edge, description: 'the second' } }, required: ['from'] });
    expect(short).toEqual({
      type: 'object',
      properties: {
        from: { type: 'object', description: 'the first: From. From = { a: [x, y, z] (one end, on a corner of the part), b?: number (how far along it, as a share) }' },
        to: { type: 'object', description: 'the second: From' },
      },
      required: ['from'],
    });
  });

  it('keeps the whole list under 220,000 characters: it is sent with every request where the client holds no tools back', () => {
    const listed = all.map((t) => listedTool(t));
    expect(listed.reduce((n, t) => n + t.name.length + t.description.length + JSON.stringify(t.inputSchema).length, 0)).toBeLessThan(220_000);
    // Claude Code cuts the description of a tool that loads upfront at 4,096 characters.
    expect(listed.filter((t) => t.description.length > 4096).map((t) => t.name)).toEqual([]);
  });
});

describe('tool_help', () => {
  it('gives the whole words of a field the list says in fewer (briefs.ts)', async () => {
    const field = 'the ball that rolls along the join. Refused with a radius that builds';
    const listed = JSON.stringify(shortSchema(tools.find((t) => t.name === 'fillet_parts')!.inputSchema));
    expect(listed).toContain('radius: number (feet, of a ball');
    expect(listed).not.toContain(field);
    expect(await help('fillet_parts')).toContain(field);
  });

  it('tells a tool whole, with the limits the list leaves out', async () => {
    const text = await help('bevel_edges');
    expect(text).toContain('api.bevelEdges(id, edges, opts)');
    expect(text).toMatch(/width: number > 0/);
    expect(await help('run_script')).toContain('The api functions: ');
  });

  it('tells of every edit, those with no tool too, and of the textures', async () => {
    for (const op of EDIT_OPS) expect(await help(op), op).toContain(`${scriptName(op)}(`);
    expect(await help('windowStrip')).toMatch(/^windowFt\?: /m);
    expect(await help('textures')).toContain('hullPlating');
    expect((await help('apply_texture')).length).toBeLessThan(6000);
  });

  it('refuses a name it does not know, with those near it', async () => {
    await expect(help('bevel')).rejects.toThrow(/near it: bevel_edges/);
  });
});
