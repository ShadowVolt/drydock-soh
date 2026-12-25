// SPDX-License-Identifier: MIT
// What is taken out of text before it is written down or shared. The log (error-log.ts) stays on this PC, so only the
// user's folder is taken out of it. The diagnostics are for other people: no path, file name, quoted text or known name
// goes into them. Where a rule can't tell how far a path goes, it takes the rest of the line.

/** Who this PC's user is. */
export interface Person {
  home: string;
  user: string;
}

const escape = (s: string): string => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** The user's folder, in each way it gets written (either slash, doubled in JSON, in a file: address), as ~. */
export function homeAsTilde(text: string, who: Person): string {
  let out = text;
  const parts = who.home.split(/[\\/]+/).filter((p) => p !== '');
  if (parts.length > 1) {
    for (const spelled of [parts, parts.map((p) => encodeURI(p))]) {
      const lead = who.home.startsWith('/') ? '/' : '';
      out = out.replace(new RegExp(`${lead}${spelled.map(escape).join('(?:\\\\{1,2}|/)')}(?![\\p{L}\\p{N}_])`, 'giu'), '~');
    }
  }
  // Any user's folder, this PC's or another's (a path in a file from elsewhere).
  return out.replace(/(?:\b[A-Za-z]:)?(?:\\{1,2}|\/)(?:Users|home)(?:\\{1,2}|\/)[^\\/:"'<>|\r\n)]+/gi, '~');
}

/** Our own code's file types: the last part of such a path says where a fault was, and is nobody's name. */
const CODE = '(?:js|mjs|cjs|ts|wasm|rs)';
/** Where a path starts: a drive, a share, a file or app address, ~, or / before a folder. */
const PATH_START = String.raw`(?:(?:file|app|https?|blob):\/\/|\b[A-Za-z]:[\\/]|\\\\|~[\\/]|(?<![\p{L}\p{N}_.<\/])\/(?=[^\s\/]+\/))`;

const CODE_PATH = new RegExp(String.raw`${PATH_START}[^\n"']*?([\p{L}\p{N}_.-]+\.${CODE})((?::\d+){0,2})(?![\p{L}\p{N}_])`, 'giu');
const ANY_PATH = new RegExp(String.raw`${PATH_START}[^\n]*`, 'gu');
const FILE_NAME = /[^\n"':()<>]*[^\s"':()<>]\.(?:soh|png|jpe?g|webp|bmp|obj|mtl|glb|gltf|stl|ttf|otf|chr|json|txt|ntrd)\b/giu;
const QUOTED = /"[^"\n]*"|“[^”\n]*”|‘[^’\n]*’|`[^`\n]*`|(?<![\p{L}\p{N}])'[^'\n]*'(?![\p{L}\p{N}])/gu;

/** `text` for the diagnostics. `names` are every name Drydock knows of here: designs, rooms, parts, folders, the user. */
export function redact(text: string, who: Person, names: readonly string[]): string {
  let out = homeAsTilde(text, who);
  out = out.replace(CODE_PATH, '$1$2').replace(ANY_PATH, '<path>');
  out = out.replace(FILE_NAME, '<file>').replace(QUOTED, '<text>');
  const known = [...new Set([who.user, who.home.split(/[\\/]+/).filter(Boolean).at(-1) ?? '', ...names].map((n) => n.trim()).filter((n) => n.length >= 2))].sort((a, b) => b.length - a.length);
  for (const n of known) out = out.replace(new RegExp(`(?<![\\p{L}\\p{N}])${escape(n)}(?![\\p{L}\\p{N}])`, 'giu'), '<name>');
  // What is left of a path a rule above cut short.
  return out.replace(/[^\s()]*\\[^\s()]*/g, '<path>');
}
