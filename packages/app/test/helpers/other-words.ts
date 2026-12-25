// SPDX-License-Identifier: MIT
// The app's texts as a language far from English would have them: every word of shared/text.ts's TEXT is two Han characters, always the same two for the same word, with no spaces between
// and no capitals. Keys in braces, tags, links and whatever a text is given stay. With DRYDOCK_OTHER_WORDS=1 the tests run on these (in-other-words.ts). A test that fails then hangs on the
// wording, and is to read TEXT; or the app itself counts on English: on spaces, on capitals, on letters from a to z.
const FIRST = 0x4e00;
const MANY = 6000;
const PUNCTUATION: Readonly<Record<string, string>> = { '.': '。', ',': '、', ':': '：', ';': '；', '?': '？', '!': '！', '(': '（', ')': '）' };

function word(w: string): string {
  let h = 2166136261;
  for (const c of w) h = Math.imul(h ^ c.charCodeAt(0), 16777619) >>> 0;
  return String.fromCharCode(FIRST + (h % MANY), FIRST + (Math.floor(h / MANY) % MANY));
}
const others = (s: string): string =>
  s
    .replace(/[A-Za-z][A-Za-z'’-]*/g, word)
    .replace(/(?<=[\u4e00-\u9fff]) (?=[\u4e00-\u9fff])/g, '')
    .replace(/([.,:;?!)]) ?(?=[\u4e00-\u9fff]|$)/g, (_, c: string) => PUNCTUATION[c]!)
    .replace(/(?<=[\u4e00-\u9fff]) ?\(/g, PUNCTUATION['(']!);

/** `s` in other words, but for what stands in braces, tags and links, and what of `given` is in it. */
export function otherWords(s: string, given: readonly string[] = []): string {
  const keep = [...new Set(given)].filter((g) => /[A-Za-z]/.test(g)).sort((a, b) => b.length - a.length).map((g) => g.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
  const parts = new RegExp(`(\\{[^{}]*\\}|<[^<>]*>|https?:\\S+|&\\w+;${keep.length ? `|${keep.join('|')}` : ''})`, 'g');
  return s.split(parts).map((p, i) => (i % 2 ? p : others(p ?? ''))).join('');
}
const stringsIn = (v: unknown): string[] => (typeof v === 'string' ? [v] : v && typeof v === 'object' ? Object.values(v).flatMap(stringsIn) : []);

/** Changes every text under `o` where it stands. */
export function toOtherWords(o: Record<string, unknown>, seen = new Set<unknown>()): void {
  if (seen.has(o)) return;
  seen.add(o);
  const other = (v: unknown, given: readonly string[]): unknown => (typeof v === 'string' ? otherWords(v, given) : Array.isArray(v) ? v.map((x) => other(x, given)) : v);
  for (const [k, v] of Object.entries(o)) {
    if (typeof v === 'string') o[k] = otherWords(v);
    else if (typeof v === 'function') o[k] = Object.defineProperty((...a: unknown[]) => other((v as (...a: unknown[]) => unknown)(...a), stringsIn(a)), 'length', { value: v.length });
    else if (v && typeof v === 'object') toOtherWords(v as Record<string, unknown>, seen);
  }
}
