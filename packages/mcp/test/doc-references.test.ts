// SPDX-License-Identifier: MIT
// The active docs (README.md, docs/, and each package's README) against the repo: every file
// path they name exists, every tool name they use is one the MCP server serves, and a name written in backticks
// beside a path in backticks (`name` (`path`)) appears in that file. A snake_case name in backticks that the Rust core
// defines is a Rust name, not a tool (but in docs/claude-tools.md, which is about the tools). Finished plans are
// history and aren't checked. What can't be checked from a checkout is in ALLOW, each with its reason; an entry that
// stops being needed fails the test too, so the list only shrinks. Links between the docs land on headings that exist,
// and the front page of docs/guide lists every page: the app's reader makes its list of pages from it.
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { dirname, join, posix } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { tools, viewTools } from '@drydock-soh/tools';
import { REQUEST_FILE_TOOL } from '../src/file-request';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..', '..');

/** Folders that are never repo files: dependencies, build output, local game sources and local notes. */
const NOT_REPO = new Set(['node_modules', 'dist', 'out', 'resources', 'release']);

/** Repo-relative paths (forward slashes) of every file under the root, and every folder that holds one. */
function repoFiles(): { files: Set<string>; dirs: Set<string> } {
  const files = new Set<string>(), dirs = new Set<string>();
  const walk = (rel: string): void => {
    for (const name of readdirSync(join(ROOT, rel))) {
      if ((name.startsWith('.') && name !== '.cargo') || NOT_REPO.has(name)) continue;
      const r = rel ? `${rel}/${name}` : name;
      if (statSync(join(ROOT, r)).isDirectory()) { dirs.add(r); walk(r); } else files.add(r);
    }
  };
  walk('');
  return { files, dirs };
}

/** The docs that describe the code as it is now. */
function activeDocs(files: Set<string>): string[] {
  const docs = [...files].filter((f) => f.endsWith('.md') && (f === 'README.md'
    || (f.startsWith('docs/'))
    || /^packages\/[^/]+\/README[^/]*$/.test(f)));
  return docs.sort();
}

/**
 * References an active doc may make that a checkout can't confirm. `doc` limits an entry to one file; `ref` is the
 * reference as the checker reports it (a path, `tool:name` or `name@path`), or a prefix ending in '/'.
 */
const ALLOW: readonly { doc?: string; ref: string; why: string }[] = [
  { ref: 'packages/tools/out/', why: 'generated output (gitignored): where the soh CLI examples write their files' },
  { ref: 'packages/app/release/', why: 'the desktop app\'s local packaged builds (gitignored)' },
  { ref: 'packages/app/dist/', why: 'the desktop app\'s build output (gitignored), where the extension file is written' },
  { doc: 'docs/claude-tools.md', ref: 'dist/main/main.js', why: 'the app\'s built main bundle in a checkout (build output, gitignored)' },
  { ref: 'resources/', why: 'the local game sources and community designs (gitignored, third-party)' },
  { ref: 'limits.md', why: 'written by `soh gate --max` into the folder it is given' },
  { doc: 'docs/claude-tools.md', ref: 'tool:start_drydock', why: 'the launcher\'s own tool, which it answers itself, so the server doesn\'t list it' },
  { doc: 'docs/claude-tools.md', ref: 'tool:save_to_library', why: 'one of the app\'s own library tools, answered by the app and not listed by the shared tool set' },
  { doc: 'docs/claude-tools.md', ref: 'tool:list_library', why: 'one of the app\'s own library tools, answered by the app and not listed by the shared tool set' },
  { doc: 'docs/claude-tools.md', ref: 'tool:open_from_library', why: 'one of the app\'s own library tools, answered by the app and not listed by the shared tool set' },
  { doc: 'docs/claude-tools.md', ref: 'tool:list_mod_features', why: 'one of the app\'s own mod authoring tools, answered by the app and not listed by the shared tool set' },
  { doc: 'docs/claude-tools.md', ref: 'tool:place_mod_object', why: 'one of the app\'s own mod authoring tools, answered by the app and not listed by the shared tool set' },
  { doc: 'docs/claude-tools.md', ref: 'tool:set_mod_tags', why: 'one of the app\'s own mod authoring tools, answered by the app and not listed by the shared tool set' },
  { doc: 'docs/claude-tools.md', ref: 'tool:list_mod_tags', why: 'one of the app\'s own mod authoring tools, answered by the app and not listed by the shared tool set' },
  { doc: 'docs/claude-tools.md', ref: 'tool:room_group', why: 'a field of place_prop, not a tool' },
  { doc: 'docs/claude-tools.md', ref: 'tool:put_notes_back', why: 'a field of open_design, not a tool' },
  { doc: 'docs/claude-tools.md', ref: 'tool:make_room', why: 'a field of the tools that bring textures, not a tool' },
  { doc: 'docs/claude-tools.md', ref: 'tool:replace_changed', why: 'a field of save_design, not a tool' },
  { doc: 'docs/claude-tools.md', ref: 'tool:save_png', why: 'a field of render_u_v, not a tool' },
  { doc: 'docs/claude-tools.md', ref: 'tool:replace_walked', why: 'a field of resize_room, set_room_shape and add_corridor, not a tool' },
  { doc: 'docs/what-drydock-can-do.md', ref: 'tool:fillet_trim', why: 'a module of the Rust core, in the words of its own files' },
  { doc: 'docs/what-drydock-can-do.md', ref: 'tool:check_design', why: 'a function of the Rust core, in the words of its own files' },
  { doc: 'docs/what-drydock-can-do.md', ref: 'tool:fit_to_hull', why: 'a function of the Rust core, in the words of its own files' },
  { ref: 'core-failure.json', why: 'written by the app into its settings folder when the core fails' },
  { doc: 'docs/claude-tools.md', ref: 'claude_desktop_config.json', why: 'Claude Desktop\'s own config file' },
];

const PATH_EXT = /\.(ts|tsx|mts|mjs|cjs|js|json|md|sh|ps1|yml|yaml|html|css|rs|toml|wasm)$/;
/** The page about the tools, where a snake_case name is a tool's, whatever the Rust core has by that name. */
const TOOLS_DOC = 'docs/claude-tools.md';
/** Top folders a path without an extension may start with to count as a folder of the repo. */
const TOP = /^(packages|docs|tools|out|resources|src|test|bin)\//;

interface Ref { doc: string; line: number; ref: string; kind: 'path' | 'tool' | 'name'; problem: string }

/** Inline code spans and prose of a doc, line by line, with fenced blocks left out. */
function lines(text: string): { n: number; spans: string[]; prose: string; links: string[] }[] {
  const out: { n: number; spans: string[]; prose: string; links: string[] }[] = [];
  let fenced = false;
  text.replaceAll('\r\n', '\n').split('\n').forEach((l, i) => {
    if (/^\s*(```|~~~)/.test(l)) { fenced = !fenced; return; }
    if (fenced) return;
    const spans = [...l.matchAll(/`([^`]+)`/g)].map((m) => m[1]!);
    const links = [...l.matchAll(/\]\(([^)\s]+)\)/g)].map((m) => m[1]!);
    out.push({ n: i + 1, spans, prose: l.replace(/`[^`]+`/g, ' '), links });
  });
  return out;
}

/** The path a word names, without its line numbers or anchor, or null when the word isn't a repo path. */
function pathOf(word: string): string | null {
  const w = word.replace(/^[('"[]+|[)'",.;\]]+$/g, '').replace(/#.*$/, '').replace(/:[\d,\- ]*$/, '').replace(/^\.\//, '');
  // A bare extension (`.ts`, `.drydock.json`) names a kind of file, not a file.
  if (!w || /[@*<>{}$=|\\]|^[a-z]+:/i.test(w) || /^\.[^/]*$/.test(w)) return null;
  if (/\.[A-Za-z0-9]+$/.test(w)) return PATH_EXT.test(w) && /^[\w./-]+$/.test(w) ? w : null;
  return TOP.test(w) && /^[\w./-]+$/.test(w) ? w.replace(/\/$/, '') + '/' : null;
}

describe('active docs name only what exists', () => {
  const { files, dirs } = repoFiles();
  const docs = activeDocs(files);
  const toolNames = new Set([...tools, ...viewTools].map((t) => t.name).concat(REQUEST_FILE_TOOL));
  // Known limits: a snake_case word counts as a tool name only when its first word is the first word of a real tool, so
  // a made-up tool with an unfamiliar verb isn't caught; a name followed by `(` is skipped; a tool that is gone passes in
  // backticks while the Rust core still has something by that name; and a path passes if it is the end of any repo path,
  // so a wrong folder prefix in front of a real file name isn't caught.
  const verbs = new Set([...toolNames].map((n) => n.split('_')[0]!));
  const rustNames = new Set([...files].filter((f) => f.startsWith('packages/core-rs/rust/src/') && f.endsWith('.rs')).flatMap(
    (f) => [...readFileSync(join(ROOT, f), 'utf8').matchAll(/\b(?:fn|mod|static)\s+([a-z]\w*)/g)].map((m) => m[1]!)));
  const fileList = [...files];
  const dirList = [...dirs];

  /** The repo file or folder `p` resolves to from `doc`: from the root, the doc's folder, or as the end of a path. */
  const resolve = (p: string, doc: string): string | null => {
    const dir = p.endsWith('/');
    const bare = dir ? p.slice(0, -1) : p;
    const set = dir ? dirs : files;
    const fromDoc = posix.normalize(posix.join(posix.dirname(doc), bare));
    if (set.has(bare)) return bare;
    if (set.has(fromDoc)) return fromDoc;
    const tail = '/' + bare.replace(/^(\.\.\/)+/, '');
    return (dir ? dirList : fileList).find((f) => `/${f}`.endsWith(tail)) ?? null;
  };

  const found: Ref[] = [];
  const used = new Set<number>();
  const allowed = (doc: string, ref: string): boolean => {
    const i = ALLOW.findIndex((a) => (!a.doc || a.doc === doc) && (a.ref === ref || (a.ref.endsWith('/') && ref.startsWith(a.ref))));
    if (i >= 0) used.add(i);
    return i >= 0;
  };
  const report = (r: Ref): void => { if (!allowed(r.doc, r.ref)) found.push(r); };

  for (const doc of docs) {
    for (const { n, spans, prose, links } of lines(readFileSync(join(ROOT, doc), 'utf8'))) {
      // File paths: each word of an inline code span (a citation of the game's source is the cite checker's), and links.
      const words = spans.filter((s) => !s.includes('OpenShoresMain')).flatMap((s) => s.split(/\s+/));
      for (const w of [...words, ...links.filter((l) => !/^(https?:|mailto:|#)/.test(l))]) {
        const p = pathOf(w);
        if (p && !resolve(p, doc)) report({ doc, line: n, ref: p, kind: 'path', problem: 'no such file or folder' });
      }
      // Tool names: snake_case words, in code or prose, that start like a tool's name does.
      for (const text of [...spans, prose]) {
        for (const m of text.matchAll(/(?<![\w./-])([a-z][a-z0-9]*(?:_[a-z0-9]+)+)(?![\w(=/-]|\.\w)/g)) {
          const name = m[1]!;
          if (verbs.has(name.split('_')[0]!) && !toolNames.has(name) && !(text !== prose && doc !== TOOLS_DOC && rustNames.has(name))) {
            report({ doc, line: n, ref: `tool:${name}`, kind: 'tool', problem: 'no tool by that name' });
          }
        }
      }
    }
    // A name in backticks followed by its file in backticks: `name` (`path`), the name must be in that file.
    const text = readFileSync(join(ROOT, doc), 'utf8');
    for (const m of text.matchAll(/`([A-Za-z_][\w.:]*)(?:\([^`]*\))?` \(`([^`@ ]+)`/g)) {
      const p = pathOf(m[2]!);
      const at = p && !p.endsWith('/') ? resolve(p, doc) : null;
      if (!at) continue; // a missing path is reported above
      const src = readFileSync(join(ROOT, at), 'utf8');
      const line = text.slice(0, m.index).split('\n').length;
      for (const part of m[1]!.split(/[.:]+/).filter(Boolean)) {
        if (!new RegExp(`\\b${part}\\b`).test(src)) report({ doc, line, ref: `${part}@${at}`, kind: 'name', problem: `not in ${at}` });
      }
    }
  }

  it('finds the docs it checks', () => {
    expect(docs).toContain('README.md');
    expect(docs).toContain('docs/blender-workflow.md');
  });

  it('every path, tool name and named function in an active doc exists', () => {
    expect(found.map((r) => `${r.doc}:${r.line}: ${r.ref} (${r.problem})`)).toEqual([]);
  });

  it('every allow-list entry is still needed', () => {
    expect(ALLOW.filter((_, i) => !used.has(i)).map((a) => a.ref)).toEqual([]);
  });

  it('the checker catches a missing path, an unknown tool and a name not in its file', () => {
    expect(pathOf('`packages/core-rs/src/api/index.ts:23`'.slice(1, -1))).toBe('packages/core-rs/src/api/index.ts');
    expect(resolve('packages/core-rs/src/api/no-such-file.ts', 'README.md')).toBeNull();
    expect(resolve('render/sampler.rs', 'docs/texturing.md')).toBe('packages/core-rs/rust/src/render/sampler.rs');
    expect(resolve('packages/app/', 'README.md')).toBe('packages/app');
    expect(pathOf('OpenShoresMain@5972fc2')).toBeNull();
    expect(pathOf('example.cpp')).toBeNull();
    expect(pathOf('.drydock.json')).toBeNull();
    expect(resolve('packages/core-rs/rust/src/no-such-file.rs', 'README.md')).toBeNull();
    expect(resolve('../../tools/vitest-low.mjs', 'docs/testing.md')).toBe('tools/vitest-low.mjs');
    expect(rustNames.has('check_design') && !toolNames.has('check_design') && !rustNames.has('auto_uv')).toBe(true);
    expect(toolNames.has('auto_u_v') && !toolNames.has('auto_uv') && verbs.has('auto')).toBe(true);
  });
});

/** A heading's name in a link, as GitHub makes it; the app's reader follows the same rule (packages/app/src/reader/markdown.ts). */
const slug = (words: string): string => words.replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1').replace(/[*`]/g, '').toLowerCase().replace(/[^\p{L}\p{N} _-]/gu, '').replace(/ /g, '-');

/** A doc without its comments and fenced blocks, where a `#` is no heading and a link is no link. */
const shown = (doc: string): string => readFileSync(join(ROOT, doc), 'utf8').replaceAll('\r\n', '\n').replace(/<!--[\s\S]*?-->/g, '').replace(/^\s*```[\s\S]*?^\s*```/gm, '');

/** The names of a doc's headings; a second one of the same words gets -1, as on GitHub. */
function headings(doc: string): Set<string> {
  const names = new Set<string>(), seen = new Map<string, number>();
  for (const m of shown(doc).matchAll(/^#{1,6} +(.+?) *$/gm)) {
    const name = slug(m[1]!), n = seen.get(name) ?? 0;
    seen.set(name, n + 1);
    names.add(n ? `${name}-${n}` : name);
  }
  return names;
}

describe('links between the docs', () => {
  const { files } = repoFiles();
  const links = (doc: string): string[] => [...shown(doc).replace(/`[^`\n]*`/g, '').matchAll(/\]\(([^)\s]+)\)/g)].map((m) => m[1]!).filter((l) => !/^[a-z]+:/.test(l));

  it('each lands on a page and a heading that exist', () => {
    const lost = activeDocs(files).flatMap((doc) => links(doc).filter((l) => {
      const [path, heading] = l.split('#') as [string, string?];
      const to = path ? posix.normalize(posix.join(posix.dirname(doc), path)) : doc;
      return to.endsWith('.md') && (!files.has(to) || (heading !== undefined && !headings(to).has(heading)));
    }).map((l) => `${doc}: ${l}`));
    expect(lost).toEqual([]);
  });

  it("the guide's front page lists each of its pages once", () => {
    const listed = [...shown('docs/guide/README.md').matchAll(/^- \[[^\]]+\]\(([\w-]+\.md)\)/gm)].map((m) => `docs/guide/${m[1]!}`);
    expect(listed.sort()).toEqual([...files].filter((f) => /^docs\/guide\/(?!README\.md)[^/]+\.md$/.test(f)).sort());
  });
});
