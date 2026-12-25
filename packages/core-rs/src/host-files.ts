// SPDX-License-Identifier: MIT
// The files the core draws with, read from disk when it first asks for one: the library textures, the game's pictures,
// Drydock's icons, the game's models and bodies and the two fonts (packages/core-rs/assets), and the texts of a tree of the game's source where there is one,
// which give the single-user empire's name and colors. In Node, its workers and Electron's; a page has no files, so a host
// there gives them itself (`files.*`). The app's build points the six paths at its own copies.

interface Fs {
  existsSync(p: string): boolean;
  readFileSync(p: string): Uint8Array;
}
interface Path {
  join(...p: string[]): string;
  resolve(...p: string[]): string;
  dirname(p: string): string;
}
interface NodeHere {
  readonly fs: Fs;
  readonly path: Path;
  readonly fileURLToPath: (u: URL) => string;
  readonly env: Readonly<Record<string, string | undefined>>;
  readonly cwd: () => string;
}
function nodeHere(): NodeHere | null {
  const proc = (globalThis as { process?: { getBuiltinModule?: (m: string) => unknown; env?: Record<string, string | undefined>; cwd?: () => string } }).process;
  if (!proc?.getBuiltinModule || !proc.cwd) return null;
  try {
    const { fileURLToPath } = proc.getBuiltinModule('node:url') as { fileURLToPath: (u: URL) => string };
    return { fs: proc.getBuiltinModule('node:fs') as Fs, path: proc.getBuiltinModule('node:path') as Path, fileURLToPath, env: proc.env ?? {}, cwd: () => proc.cwd!() };
  } catch {
    return null;
  }
}

/** The folders by the number the module asks with (rust/src/render/library.rs and texture/font.rs). */
const BUNDLED: Readonly<Record<number, (file: string) => URL>> = {
  0: (f) => new URL(`../assets/textures/${f}`, import.meta.url),
  1: (f) => new URL(`../assets/pictures/${f}`, import.meta.url),
  2: (f) => new URL(`../assets/icons/${f}`, import.meta.url),
  4: (f) => new URL(`../assets/fonts/${f}`, import.meta.url),
  5: (f) => new URL(`../assets/models/${f}`, import.meta.url),
  6: (f) => new URL(`../assets/bodies/${f}`, import.meta.url),
};
const SOURCE_FOLDER = 3;
/** What is read of the source tree. */
const SOURCES = new Set(['audata/dgempire.cpp', 'auutil/austylesheet.h', 'auclient/auapp.cpp']);

const SOURCE = 'Shores-of-Hazeron-v.7b2';
/**
 * The game source tree, or null when there is none: SOH_FIXTURES (the tree itself, or a folder inside it such as its
 * Blueprints), then resources/Shores-of-Hazeron-v.7b2 from the working folder or any folder above it.
 */
function sourceTree({ fs, path, env, cwd }: NodeHere): string | null {
  const tries: string[] = [];
  if (env.SOH_FIXTURES) {
    let d = path.resolve(env.SOH_FIXTURES);
    for (let i = 0; i < 4; i++, d = path.dirname(d)) tries.push(d, path.join(d, SOURCE), path.join(d, 'resources', SOURCE));
  }
  let d = path.resolve(cwd());
  for (let i = 0; i < 6; i++, d = path.dirname(d)) tries.push(path.join(d, 'resources', SOURCE));
  for (const t of tries) {
    if (fs.existsSync(path.join(t, 'augl', 'augleffects.cpp')) && fs.existsSync(path.join(t, 'augl', 'autexturelib.h'))) return t;
  }
  return null;
}
let tree: string | null | undefined;

/** The bytes of file `name` in the module's folder `folder`, or null when it can't be read here. Only a plain file name is, but for the source tree's three. */
export function hostFile(folder: number, name: string): Uint8Array | null {
  const n = nodeHere();
  if (!n) return null;
  try {
    if (folder === SOURCE_FOLDER) {
      if (!SOURCES.has(name)) return null;
      tree ??= sourceTree(n);
      return tree === null ? null : n.fs.readFileSync(n.path.join(tree, name));
    }
    const at = BUNDLED[folder];
    return at && !/[\\/:%?#]/.test(name) ? n.fs.readFileSync(n.fileURLToPath(at(name))) : null;
  } catch {
    return null;
  }
}

/** A file of Drydock's furniture set (assets/furniture), the prop library that ships with Drydock. Found as the files above are. */
export const furnitureUrl = (file: string): URL => new URL(`../assets/furniture/${file}`, import.meta.url);
