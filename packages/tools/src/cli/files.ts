// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// The .SoH files the command line reads and writes, through the api, and the few figures of the game its words name.
import { readFileSync } from 'node:fs';
import { inflateSync } from 'node:zlib';
import { core, type WireValue } from '@drydock-soh/core-rs';
import { loadDesign, newDesign, saveDesign, type Design } from '@drydock-soh/core/api';

export const FEET_PER_METER = 3.28083989501312;
/** The game's limit on a design's memory. */
export const MAX_MEMORY_BYTES = 120_000_000;
/** The first figure Finalize refuses: it counts whole percents and errors past 100 (OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:389-397). */
export const OVER_LIMIT_BYTES = 121_200_000;

export const bytes = (p: string): Uint8Array => new Uint8Array(readFileSync(p));

/** Whether the core refused something, in words for the user, rather than failed. */
export const refused = (e: unknown): e is Error => e instanceof Error && e.name === 'SohError';

/** What `e` says, without the api's function names in front ("applyEdit: placeKit: ..."): a command names itself. */
export function said(e: unknown, ...functions: readonly string[]): string {
  let text = e instanceof Error ? e.message : String(e);
  for (let had = ''; had !== text;) {
    had = text;
    for (const f of functions) if (text.startsWith(`${f}: `)) text = text.slice(f.length + 2);
  }
  return text;
}

/** `f()`, a refusal said without the names of the api's functions. */
export function plainly<T>(functions: readonly string[], f: () => T): T {
  try {
    return f();
  } catch (e) {
    if (!refused(e)) throw e;
    const plain = new Error(said(e, ...functions));
    plain.name = e.name;
    throw plain;
  }
}

/**
 * The design in a .SoH file, for a command that works on it. A building is refused: this tool doesn't support buildings
 * yet (B27; they come after v1). Only `roundtrip`, the format layer's own byte check, still reads them.
 */
export function loadShip(file: string, blob: Uint8Array = bytes(file)): Design {
  try {
    return plainly(['loadDesign'], () => loadDesign(blob));
  } catch (e) {
    if (refused(e) && e.message === "this tool doesn't support buildings yet") throw new Error(`${file} is a building design: ${e.message}`);
    throw e;
  }
}

/** Packs a design and reloads it; throws unless the reload is written the same. */
export function packChecked(d: Design): Uint8Array {
  const blob = saveDesign(d);
  const back = loadDesign(blob);
  if (Buffer.compare(blob, saveDesign(back)) !== 0) throw new Error('reload mismatch');
  if (back.name !== d.name || back.parts.length !== d.parts.length) throw new Error('reload mismatch');
  return blob;
}

/**
 * The packed design in a .SoH file the core has read already: a type and a version byte, a counted block under
 * AuCrypt::Crypt (OpenShoresMain@5972fc2 src/lib/util/aucrypt.cpp:20-33: each byte XORed with a running one, from bits
 * 8-11 of the key, growing by its low four), in it another counted block, which version 2 compresses (its length, then
 * zlib). The counts are 32 bits, big-endian.
 */
function payloadOf(blob: Uint8Array): Uint8Array {
  const version = blob[1]!, step = version & 0x0f;
  const block = Buffer.from(blob.subarray(6, 6 + new DataView(blob.buffer, blob.byteOffset).getUint32(2)));
  for (let i = 0, mask = blob[0]! & 0x0f; i < block.length; i++, mask = (mask + step) & 0xff) block[i]! ^= mask;
  const packed = block.subarray(4, 4 + block.readUInt32BE(0));
  return version === 2 ? inflateSync(packed.subarray(4)) : packed;
}

/**
 * A file's packed design, and the same as the core writes it after reading it. Buildings too, which the api refuses: so
 * this is the one place that calls the format layer's own ops.
 */
export function rewritten(blob: Uint8Array): { was: Uint8Array; is: Uint8Array } {
  const rs = core();
  const design = rs.call('format.load', { bytes: blob } as WireValue);
  try {
    return { was: payloadOf(blob), is: payloadOf(rs.call('format.save', { design, version: 1 } as WireValue) as Uint8Array) };
  } finally {
    rs.call('format.close', design);
  }
}

/** The name as the game's Properties dialog stores it, or a refusal of one its Ok button wouldn't take. */
export const designName = (name: string): string => plainly(['newDesign'], () => newDesign('spacecraft', name).name ?? '');

/** The most characters a design's name has in the game. */
const MAX_NAME = 30;

/**
 * A name the game takes, made from other text such as a model's file name: each of / \ : ! | % < > & becomes a space,
 * unprintable characters are dropped, white space is made single spaces, and it is cut to 30 characters. It can come
 * out empty. Which characters are which is asked of the core, one at a time between two letters.
 */
export function designNameFrom(text: string): string {
  let s = '';
  for (let i = 0; i < text.length; i++) {
    const unit = text[i]!;
    try {
      designName(`a${unit}a`);
      s += unit;
    } catch (e) {
      if (!refused(e)) throw e;
      if (!e.message.includes('unprintable')) s += ' ';
    }
  }
  return s.replace(/ +/g, ' ').trim().slice(0, MAX_NAME).trim();
}
