// SPDX-License-Identifier: MIT
// The .SoH file round a design's payload, taken apart and made without the core: two bytes of type and version, a length,
// and the rest under the game's mask (AuCrypt::Crypt, OpenShoresMain@5972fc2 src/lib/util/aucrypt.cpp:20-33), which in
// version 2 is the payload's length and the payload in zlib's format.
import { createHash } from 'node:crypto';
import { inflateSync } from 'node:zlib';
import { zlibSync } from 'fflate';

const FILE_TYPE = 0x24;
function masked(data: Uint8Array, version: number): Uint8Array {
  const step = ((FILE_TYPE << 8) | version) & 0x0f, out = new Uint8Array(data.length);
  for (let i = 0, mask = FILE_TYPE & 0x0f; i < data.length; i++, mask = (mask + step) & 0xff) out[i] = data[i]! ^ mask;
  return out;
}
export const sha256 = (b: Uint8Array | string): string => createHash('sha256').update(b).digest('hex');

/** A file's two bytes of type and version, its payload unpacked, and the hash of the whole file. */
export function unpacked(file: Uint8Array): { header: Uint8Array; payload: Uint8Array; file: string } {
  const version = file[1]!;
  if (file[0] !== FILE_TYPE || (version !== 1 && version !== 2)) throw new Error(`not a design's file: it begins with ${file[0]} ${version}`);
  const body = masked(file.subarray(6), version);
  const v = new DataView(file.buffer, file.byteOffset, file.length), inside = new DataView(body.buffer);
  if (v.getUint32(2) !== body.length || inside.getUint32(0) !== body.length - 4) throw new Error('the file has other lengths than its own');
  const payload = version === 1 ? body.subarray(4) : new Uint8Array(inflateSync(body.subarray(8), { maxOutputLength: 1 << 30 }));
  if (version === 2 && inside.getUint32(4) !== payload.length) throw new Error("the file's payload has another length than the file says");
  return { header: file.slice(0, 2), payload, file: sha256(file) };
}

/** A file of version 2 as Drydock's TypeScript core wrote it, which compressed with fflate: what a pin of a whole file from then is of. */
export function asFflatePacked(file: Uint8Array): Uint8Array {
  const { payload } = unpacked(file), z = zlibSync(payload, { level: 6 });
  const inner = new Uint8Array(8 + z.length), iv = new DataView(inner.buffer);
  iv.setUint32(0, 4 + z.length);
  iv.setUint32(4, payload.length);
  inner.set(z, 8);
  const out = new Uint8Array(6 + inner.length);
  out.set([FILE_TYPE, 2]);
  new DataView(out.buffer).setUint32(2, inner.length);
  out.set(masked(inner, 2), 6);
  return out;
}
