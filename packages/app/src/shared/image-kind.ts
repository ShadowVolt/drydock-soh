// SPDX-License-Identifier: MIT
// What a picture is by its first bytes: a pure check the page and main both run (main on a download, before the page
// decodes it), so neither trusts a file's name or a server's Content-Type.

/** What a picked file is, by its first bytes, not its name: PNG, JPEG or WebP, or null for anything else. */
export function imageKind(bytes: Uint8Array): 'png' | 'jpeg' | 'webp' | null {
  const at = (i: number): number => bytes[i] ?? -1;
  if ([137, 80, 78, 71, 13, 10, 26, 10].every((b, i) => at(i) === b)) return 'png';
  if (at(0) === 0xff && at(1) === 0xd8 && at(2) === 0xff) return 'jpeg';
  const text = (from: number, to: number): string => String.fromCharCode(...bytes.subarray(from, to));
  if (bytes.length >= 12 && text(0, 4) === 'RIFF' && text(8, 12) === 'WEBP') return 'webp';
  return null;
}
