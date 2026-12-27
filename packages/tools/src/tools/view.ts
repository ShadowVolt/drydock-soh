// SPDX-License-Identifier: MIT
// The tools that read what the user's window shows, for a host with a window (the app): the selection. They only read
// what the user already sees. They are not in `tools`: the standalone server has no window, and the app lists
// tools and viewTools.
import { partTypeName } from '@drydock-soh/core/api';
import { questions } from '../questions';
import { shortName, type Session } from '../session';
import { objectSchema, readInput, ToolRefused, type ToolDef, type ToolResult } from '../tool';
import { thingWords } from './things';

/** At most this many selected parts are named; the rest are counted. */
const MAX_NAMED = 12;

/** "1 (Hull)", "2 (Mesh, group "Fin")", joined "a, b and c". */
function listed(items: readonly string[], more: number): string {
  if (more > 0) return `${items.join(', ')} and ${more} more`;
  return items.length > 1 ? `${items.slice(0, -1).join(', ')} and ${items[items.length - 1]}` : items.join('');
}

/** At most this many of each are given inline; past it, the count and how to get them all. */
const INLINE = { faces: 100, edges: 40, points: 100 } as const;
const SINGULAR = { faces: 'face', edges: 'edge', points: 'point' } as const;

const SELECTION_FIELDS = { full: { type: 'boolean', description: 'true to give the edit-mode selector whole, however long' } } as const;

/** The edit-mode line: the part, how many elements and, when short enough or asked for, the selector as JSON. */
function elementsLine(e: NonNullable<NonNullable<Session['view']>['selection']['elements']>, typeName: string, full: boolean): string {
  const what = e.count === 1 ? `1 ${SINGULAR[e.mode]}` : `${e.count} ${e.mode}`;
  const head = `In edit mode on part ${e.part} (${typeName}): ${what} selected`;
  const sel = e.selector as Record<string, unknown>;
  // The { like, by } form (a Select Similar pick left as it was) is short whatever it picks.
  const listed = 'like' in sel ? 0 : Math.max(...Object.values(sel).map((v) => (Array.isArray(v) ? v.length : 0)), 0);
  if (!full && listed > INLINE[e.mode]) return `${head}. Call get_selection with full: true for the selector.`;
  return `${head}: ${JSON.stringify(e.selector)}`;
}

const getSelection: ToolDef = {
  name: 'get_selection',
  description:
    "The parts the user has selected in the Drydock app's window, each with its type and group and what it is a piece of or comes with, and the one they picked last. " +
    'In edit mode, also the points, edges or faces they picked on one part, as a selector the edit tools take, face numbers as list_faces has them. ' +
    'Use it when the user says "this part", "these" or "these faces". Works only when Claude Code is connected to the app.',
  more: "Past 100 faces, 40 edges or 100 points it gives the count; full: true gives it whole.",
  inputSchema: objectSchema(SELECTION_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const { full } = readInput('get_selection', SELECTION_FIELDS, input);
    const view = s.view;
    if (view === null) throw new ToolRefused('get_selection: there is no window here; it works when Claude Code is connected to the Drydock app.');
    const { design: d, companion } = s.requireDoc('get_selection');
    // Ids no longer in the design are left out.
    const parts = view.selection.parts.map((id) => questions.part(d, id)).filter((p) => p !== null);
    if (!parts.length) return { text: 'Nothing is selected in the window.' };
    const thing = thingWords(d, companion);
    const named = parts.slice(0, MAX_NAMED).map((p) => {
      const of = thing(p.id);
      return `${p.id} (${partTypeName(p.type)}${p.group ? `, group "${shortName(p.group, 40)}"` : ''}${of ? `, ${of}` : ''})`;
    });
    const active = view.selection.active;
    const last = active !== null && parts.some((p) => p.id === active) ? `; the last one picked is ${active}` : '';
    const said = `The user has selected ${parts.length === 1 ? 'part' : 'parts'} ${listed(named, parts.length - named.length)}${last}.`;
    const e = view.selection.elements;
    const on = e ? questions.part(d, e.part) : null;
    return { text: e && on ? `${said}
${elementsLine(e, partTypeName(on.type), full === true)}` : said };
  },
};

/** The tools that read the user's window: get_selection. Not part of `tools`. */
export const viewTools: readonly ToolDef[] = Object.freeze([getSelection]);
