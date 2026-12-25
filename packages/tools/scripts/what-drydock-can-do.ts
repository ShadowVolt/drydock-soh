// SPDX-License-Identifier: MIT
// Writes docs/what-drydock-can-do.md: every action of the app and every edit and question of the core, one line each, from their own words in the code.
//   npx tsx packages/tools/scripts/what-drydock-can-do.ts          writes the page
//   npx tsx packages/tools/scripts/what-drydock-can-do.ts --check  says whether it is up to date
// The part above the first table is written by hand, in what-drydock-can-do.head.md beside this file.
import { readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = dirname(fileURLToPath(import.meta.url)), ROOT = join(HERE, '../../..'), PAGE = join(ROOT, 'docs/what-drydock-can-do.md');
const read = (p: string): string => readFileSync(join(ROOT, p), 'utf8').replace(/\r/g, '');
const walk = (d: string): string[] => readdirSync(join(ROOT, d)).flatMap((n) => { const p = `${d}/${n}`; return statSync(join(ROOT, p)).isDirectory() ? walk(p) : [p]; });
const sentence = (s: string, most = 230): string => { const t = s.replace(/\s+/g, ' ').trim(), m = /^(.*?[.:!?])(?= [A-Z({`'"0-9]|$)/.exec(t)?.[1] ?? t; return (m.length > most ? m.slice(0, most).replace(/ \S*$/, '') + ' …' : m).replace(/\|/g, '\\|'); };

// ---- the core: an exported function or constant with the words over it
interface Fn { name: string; args: string; edit: boolean; what: string }
function functions(file: string): Fn[] {
  const src = read(file), out: Fn[] = [];
  for (const m of src.matchAll(/\/\*\*((?:(?!\*\/)[\s\S])*)\*\/\n(?:export function (\w+)\(([\s\S]*?)\)(?::[^\n]*)? \{\n([\s\S]*?)\n\}|export const (\w+)(?:: | = )\(([\s\S]*?)\)(?:: \w+)? =>)/g)) {
    const doc = m[1]!.replace(/^\s*\* ?/gm, ' ').replace(/\s+/g, ' ').trim(), name = m[2] ?? m[5]!, edit = /return edit\(/.test(m[4] ?? '') || /^Edit /.test(doc);
    if (out.some((x) => x.name === name)) continue;
    const what = doc.replace(/^Edit /, '').replace(new RegExp(`^${name}\\([^)]*\\)[^:]{0,24}: ?`), '');
    out.push({ name, args: (m[3] ?? m[6] ?? '').replace(/\s+/g, ' ').split(/,(?![^<{([]*[>})\]])/).map((a) => a.trim().split(/[:?=]/)[0]!.trim()).filter((a) => /^\w+$/.test(a)).join(', '), edit, what: sentence(what) });
  }
  return out;
}
/** Every edit there is, by the core's own table. */
const OPS = new Set([...read('packages/core-rs/rust/src/model/op_table.rs').split('#[cfg(test)]')[0]!.matchAll(/^\s+\w+\("(\w+)"/gm)].map((m) => m[1]!));
const API = 'packages/core-rs/src/api', known = new Set<string>();
const files = [...readdirSync(join(ROOT, API)).filter((f) => f.endsWith('.ts')).sort().map((f) => `${API}/${f}`), ...walk('packages/core-rs/src').filter((f) => f.endsWith('.ts') && !f.startsWith(API))];
const all = files.map((f) => [f.startsWith(API) ? f.slice(API.length + 1) : f.slice('packages/core-rs/src/'.length), functions(f).filter((x) => (f.startsWith(API) || OPS.has(x.name)) && !known.has(x.name) && known.add(x.name)).map((x) => ({ ...x, edit: OPS.has(x.name) }))] as const).filter(([, l]) => l.length);
const lost = [...OPS].filter((n) => !known.has(n));
if (lost.length) { console.error(`these edits have no words over their function: ${lost.join(', ')}`); process.exit(1); }
const app = walk('packages/app/src').filter((f) => f.endsWith('.ts') && !f.endsWith('shared/text.ts')).map(read).join('\n'), tools = walk('packages/tools/src').filter((f) => f.endsWith('.ts')).map(read).join('\n');
const used = (src: string, n: string): boolean => new RegExp(`\\b${n}\\b`).test(src);

// ---- the app: each action's own words
const { ACTION_IDS } = await import('../../app/src/shared/keys'), { TEXT } = await import('../../app/src/shared/text');
const keymap = TEXT.keymap as unknown as Record<string, { way?: string; what?: string }>, names = (id: string): string | undefined => { const seen = new Set<unknown>(); const find = (o: unknown): string | undefined => { if (!o || typeof o !== 'object' || seen.has(o)) return; seen.add(o); const v = (o as Record<string, unknown>)[id]; if (typeof v === 'string') return v; for (const x of Object.values(o)) { const y = find(x); if (y) return y; } return; }; return find(TEXT); };
const GROUP: Record<string, string> = { file: 'Files', edit: 'Undo', view: 'The view', nav: 'The view', select: 'Selecting', mode: 'Selecting', mesh: 'Edit mode', object: 'Parts', transform: 'Moving, turning, resizing', tool: 'Tools', measure: 'Tools', add: 'Adding', loft: 'Loft', hull: 'Hull tools', interior: 'Interior', surface: 'Surface', uv: 'UV editor', systems: 'Systems', preview: 'Preview', help: 'Help' };
const groups = new Map<string, string[]>();
for (const id of ACTION_IDS as readonly string[]) { const k = keymap[id], g = GROUP[id.split('.')[0]!] ?? 'Other', what = typeof k?.what === 'string' ? sentence(k.what) : ''; if (!what && !names(id)) continue; (groups.get(g) ?? groups.set(g, []).get(g)!).push(`| ${names(id) ?? id} | ${what} | ${(k?.way ?? '').replace(/\|/g, '\\|')} |`); }

// ---- what modules say of themselves
const heads = ['packages/core-rs/rust/src/interior', 'packages/core-rs/rust/src/build/hull', 'packages/core-rs/rust/src/build/body', 'packages/core-rs/rust/src/build'].map((d) => [d, readdirSync(join(ROOT, d)).filter((f) => f.endsWith('.rs') && f !== 'mod.rs').sort().map((f) => { const h = [...read(`${d}/${f}`).split('\n')].filter((l) => l.startsWith('//!')).map((l) => l.slice(3).trim()); const end = h.indexOf(''); return [f, sentence((end < 0 ? h : h.slice(0, end)).join(' '), 260)] as const; }).filter(([, h]) => h)] as const);

const line = (f: Fn): string => `| \`${f.name}(${f.args})\` | ${f.what} |`, edits = all.map(([f, l]) => [f, l.filter((x) => x.edit)] as const).filter(([, l]) => l.length), asks = all.map(([f, l]) => [f, l.filter((x) => !x.edit)] as const).filter(([, l]) => l.length);
const missing = edits.flatMap(([, l]) => l).filter((f) => !used(app, f.name));
const page = [readFileSync(join(HERE, 'what-drydock-can-do.head.md'), 'utf8').replace(/\r/g, '').trim(), '',
  '## Edits nobody can reach by hand', '', `The core has these ${missing.length} and the app's own code never names them. Those marked with a star Claude's tools use.`, '', '| Edit | What it does |', '|---|---|', ...missing.map((f) => line({ ...f, what: (used(tools, f.name) ? '* ' : '') + f.what })), '',
  '## In the app', '', ...[...groups].flatMap(([g, l]) => [`### ${g}`, '', '| Action | What it does | Where |', '|---|---|---|', ...l, '']),
  '## Edits in the core', '', ...edits.flatMap(([f, l]) => [`### ${f}`, '', '| Edit | What it does |', '|---|---|', ...l.map(line), '']),
  '## Questions the core answers', '', ...asks.flatMap(([f, l]) => [`### ${f}`, '', '| Question | What it answers |', '|---|---|', ...l.map(line), '']),
  "## The core's modules, in their own words", '', ...heads.flatMap(([d, l]) => [`### ${relative('packages/core-rs/rust/src', d).replace(/\\/g, '/')}`, '', '| File | What it is |', '|---|---|', ...l.map(([f, h]) => `| ${f} | ${h} |`), ''])].join('\n').trimEnd() + '\n';
if (process.argv.includes('--check')) { const same = readFileSync(PAGE, 'utf8').replace(/\r/g, '') === page; console.log(same ? 'up to date' : 'out of date: run it without --check'); process.exit(same ? 0 : 1); }
writeFileSync(PAGE, page); console.log(`${edits.reduce((n, [, l]) => n + l.length, 0)} edits, ${missing.length} without hands, ${asks.reduce((n, [, l]) => n + l.length, 0)} questions, ${[...groups.values()].reduce((n, l) => n + l.length, 0)} actions, ${page.split(/\s+/).length} words`);
