// SPDX-License-Identifier: MIT
// Bundles the offline Mod Authoring Guide (README.md + docs/*.md) from the sibling drydock-mods repo
// (or DRYDOCK_MODS_REPO) into packages/app/resources/mod-docs/, and mirrors it into dist/about/mod-docs/
// when dist/about/ exists. Gracefully skips with a notice when no source repo is present so standalone CI passes.
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const scriptDir = dirname(fileURLToPath(import.meta.url));
const appDir = resolve(scriptDir, '..');
const repoRoot = resolve(appDir, '..', '..');
const parentDir = resolve(repoRoot, '..');
const targetDir = join(appDir, 'resources', 'mod-docs');
const distAboutDir = join(appDir, 'dist', 'about');

function hasModDocs(dir) {
  if (!dir || !existsSync(dir)) return false;
  if (existsSync(join(dir, 'README.md'))) return true;
  const docsDir = join(dir, 'docs');
  if (!existsSync(docsDir)) return false;
  try {
    return readdirSync(docsDir).some((f) => f.endsWith('.md'));
  } catch {
    return false;
  }
}

function findSourceRepo() {
  const candidates = [
    process.env.DRYDOCK_MODS_REPO ? resolve(process.env.DRYDOCK_MODS_REPO) : null,
    join(parentDir, 'w2-mods-outline'),
    join(parentDir, 'drydock-mods'),
  ].filter(Boolean);
  return candidates.find(hasModDocs) ?? null;
}

function listMarkdownFiles(dir) {
  const out = [];
  if (!existsSync(dir)) return out;
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name);
    if (entry.isDirectory()) out.push(...listMarkdownFiles(full));
    else if (entry.name.endsWith('.md')) out.push(full);
  }
  return out;
}

function rewriteExternalRelativeLinks(docsRoot) {
  const absRoot = resolve(docsRoot);
  const linkRe = /\[([^\]]+)\]\(([^)]+)\)/g;
  let rewritten = 0;

  for (const file of listMarkdownFiles(absRoot)) {
    const original = readFileSync(file, 'utf8');
    const lines = original.split(/\r?\n/);
    let inFence = false;
    let changed = false;

    const updatedLines = lines.map((line) => {
      if (/^\s*(```|~~~)/.test(line)) {
        inFence = !inFence;
        return line;
      }
      if (inFence) return line;
      return line.replace(linkRe, (match, rawText, rawTarget) => {
        const target = rawTarget.trim();
        if (/^(https?:|mailto:|data:|#)/i.test(target)) return match;
        const cleanTarget = target.split('#')[0].split('?')[0];
        if (!cleanTarget) return match;
        const absTarget = resolve(dirname(file), cleanTarget);
        const relToRoot = relative(absRoot, absTarget);
        const insideRoot = relToRoot !== '..' && !relToRoot.startsWith(`..${process.platform === 'win32' ? '\\' : '/'}`) && !relToRoot.startsWith('../');
        if (insideRoot && existsSync(absTarget)) return match;

        const inner = rawText.trim().replace(/^`+|`+$/g, '');
        const label = inner.replace(/^(?:\.\.\/)+/, '') || cleanTarget.replace(/^(?:\.\.\/)+/, '');
        rewritten += 1;
        changed = true;
        return `\`${label}\``;
      });
    });

    if (changed) {
      const eol = original.includes('\r\n') ? '\r\n' : '\n';
      writeFileSync(file, updatedLines.join(eol), 'utf8');
    }
  }

  return rewritten;
}

const sourceRepo = findSourceRepo();
if (sourceRepo) {
  rmSync(targetDir, { recursive: true, force: true });
  mkdirSync(targetDir, { recursive: true });
  let count = 0;

  const readmePath = join(sourceRepo, 'README.md');
  if (existsSync(readmePath)) {
    cpSync(readmePath, join(targetDir, 'README.md'));
    count += 1;
  }

  const srcDocsDir = join(sourceRepo, 'docs');
  if (existsSync(srcDocsDir)) {
    const mdFiles = readdirSync(srcDocsDir).filter((f) => f.endsWith('.md')).sort();
    if (mdFiles.length > 0) {
      const dstDocsDir = join(targetDir, 'docs');
      mkdirSync(dstDocsDir, { recursive: true });
      for (const file of mdFiles) {
        cpSync(join(srcDocsDir, file), join(dstDocsDir, file));
        count += 1;
      }
    }
  }
  console.log(`bundle-mod-docs: copied ${count} markdown file(s) from ${sourceRepo} to ${targetDir}`);
} else {
  console.log('bundle-mod-docs: notice: no drydock-mods repo found (checked DRYDOCK_MODS_REPO, ../w2-mods-outline, ../drydock-mods); skipping source sync.');
}

if (hasModDocs(targetDir)) {
  const rewritten = rewriteExternalRelativeLinks(targetDir);
  if (rewritten > 0) {
    console.log(`bundle-mod-docs: rewrote ${rewritten} out-of-bundle relative link(s) to plain code text in ${targetDir}`);
  }
}

if (existsSync(join(appDir, 'dist')) && hasModDocs(targetDir)) {
  const distTarget = join(distAboutDir, 'mod-docs');
  mkdirSync(distAboutDir, { recursive: true });
  rmSync(distTarget, { recursive: true, force: true });
  cpSync(targetDir, distTarget, { recursive: true });
  console.log(`bundle-mod-docs: synced ${targetDir} to ${distTarget}`);
}
