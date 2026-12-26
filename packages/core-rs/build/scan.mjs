// SPDX-License-Identifier: MIT
// Fails a built module in which one of the allocator's methods was inlined into a caller. In that shape LLVM may take the
// size the allocator keeps before a block for a value nobody wrote, and the block's free then traps, or is lost
// (rust/src/boundary.rs says how, at `impl GlobalAlloc for Steps`). `#[inline(never)]` on the four methods keeps it out; this
// looks at what the compiler made of that, in the module that ships, whatever the profile. local.mjs and
// build.sh run it on every module they give out. It takes well under a second.
//
// How it tells. The four methods (alloc, alloc_zeroed, dealloc, realloc) are the only code that writes the count of live
// bytes, `LIVE`, and each does. The export dd_live only reads it, which gives its address, names or no names. So the module
// is right when exactly four functions write there. A copy of a method inlined elsewhere is a fifth, also when its check of
// the size was folded away and no call to the allocator's own free is left to look for: `dealloc` and `realloc` write the
// count before that check (boundary.rs says that they must).
//   node packages/core-rs/build/scan.mjs <module.wasm>...      exit 1 when a module fails
// The names of the functions are given when the module has them: build it with --config profile.release.strip=false.
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const METHODS = 4;

/** Reads a module's bytes from `at` on. */
class Reader {
  constructor(bytes, at = 0) { this.b = bytes; this.at = at; }
  /** An unsigned LEB128 number (up to 64 bits; those past 2^53 are never compared). */
  u() {
    let v = 0, m = 1, x;
    do { x = this.b[this.at++]; v += (x & 0x7f) * m; m *= 128; } while (x & 0x80);
    return v;
  }
  /** A signed one of 32 bits, as its unsigned value. */
  s32() {
    let v = 0, shift = 0, x;
    do { x = this.b[this.at++]; v |= (x & 0x7f) << shift; shift += 7; } while (x & 0x80);
    return (shift < 32 && x & 0x40 ? v | (-1 << shift) : v) >>> 0;
  }
  skip() { while (this.b[this.at++] & 0x80); }
  text() { const n = this.u(); this.at += n; return new TextDecoder().decode(this.b.subarray(this.at - n, this.at)); }
}

/** Goes over the instructions from r.at to `end`, and tells `see` of each load and store ('load' | 'store', its offset), i32.const ('const', its value), call ('call', the function), and any other op ('other', 0). */
function walk(r, end, see) {
  const memory = (what) => { const align = r.u(); if (align & 0x40) r.skip(); see(what, r.u()); };
  while (r.at < end) {
    const at = r.at;
    const op = r.b[r.at++];
    if (op === 0x41) see('const', r.s32());
    else if (op === 0x10) see('call', r.u());
    else if (op >= 0x28 && op <= 0x35) memory('load');
    else if (op >= 0x36 && op <= 0x3e) memory('store');
    else if ((op >= 0x45 && op <= 0xc4) || op <= 0x01 || op === 0x05 || op === 0x0b || op === 0x0f || op === 0x1a || op === 0x1b || op === 0xd1) see('other', 0);
    else if ((op >= 0x20 && op <= 0x26) || (op >= 0x02 && op <= 0x04) || op === 0x0c || op === 0x0d || op === 0x12 || op === 0x3f || op === 0x40 || op === 0x42 || op === 0xd0 || op === 0xd2) { r.skip(); see('other', 0); }
    else if (op === 0x11 || op === 0x13) { r.skip(); r.skip(); see('other', 0); }
    else if (op === 0x0e) { for (let n = r.u() + 1; n > 0; n--) r.skip(); see('other', 0); }
    else if (op === 0x1c) { for (let n = r.u(); n > 0; n--) r.skip(); see('other', 0); }
    else if (op === 0x43) { r.at += 4; see('other', 0); }
    else if (op === 0x44) { r.at += 8; see('other', 0); }
    else if (op === 0xfc) {
      const sub = r.u();
      if (sub > 17) throw new Error(`scan.mjs: an instruction it doesn't know, 0xfc ${sub}, at ${at}`);
      for (let n = sub < 8 ? 0 : [8, 10, 12, 14].includes(sub) ? 2 : 1; n > 0; n--) r.skip();
      see('other', 0);
    } else if (op === 0xfd) {
      const sub = r.u();
      // The relaxed ones begin at 256: the module never has any (rust/.cargo/config.toml).
      if (sub > 255) throw new Error(`scan.mjs: an instruction it doesn't know, 0xfd ${sub}, at ${at}`);
      if (sub <= 10 || sub === 92 || sub === 93) memory('load');
      else if (sub === 11) memory('store');
      else if (sub === 12 || sub === 13) { r.at += 16; see('other', 0); }
      else if (sub >= 21 && sub <= 34) { r.at++; see('other', 0); }
      else if (sub >= 84 && sub <= 91) { memory(sub < 88 ? 'load' : 'store'); r.at++; }
      else see('other', 0);
    } else throw new Error(`scan.mjs: an instruction it doesn't know, 0x${op.toString(16)}, at ${at}`);
  }
  if (r.at !== end) throw new Error(`scan.mjs: a function's code ends at ${end}, and reading it ended at ${r.at}`);
}

/** The functions that write the count of live bytes, by index with their names where the module has them. */
export function writers(bytes) {
  const r = new Reader(bytes, 8);
  const bodies = [], names = new Map();
  let imported = 0, live = null;
  while (r.at < bytes.length) {
    const id = bytes[r.at++];
    const end = r.u() + r.at;
    if (id === 2) {
      for (let n = r.u(); n > 0; n--) {
        r.text(); r.text();
        const kind = bytes[r.at++];
        if (kind === 0) { imported++; r.skip(); }
        else throw new Error(`scan.mjs: an import that is no function (kind ${kind})`);
      }
    } else if (id === 7) {
      for (let n = r.u(); n > 0; n--) { const name = r.text(); const kind = bytes[r.at++]; const i = r.u(); if (kind === 0 && name === 'dd_live') live = i; }
    } else if (id === 10) {
      for (let n = r.u(); n > 0; n--) { const size = r.u(); bodies.push([r.at, r.at + size]); r.at += size; }
    } else if (id === 0 && r.text() === 'name') {
      while (r.at < end) {
        const sub = bytes[r.at++], to = r.u() + r.at;
        if (sub === 1) for (let n = r.u(); n > 0; n--) { const i = r.u(); names.set(i, r.text()); }
        r.at = to;
      }
    }
    r.at = end;
  }
  const code = (i, see) => {
    const [from, end] = bodies[i];
    const at = new Reader(bytes, from);
    for (let n = at.u(); n > 0; n--) { at.skip(); at.skip(); }
    walk(at, end, see);
  };
  if (live === null) throw new Error('scan.mjs: the module has no export dd_live');
  let seen = [];
  // The read may be in a function of another codegen unit, which dd_live only calls: a few such steps are followed.
  for (let step = 0; step < 4; step++) {
    seen = [];
    code(live - imported, (what, v) => { if (what !== 'other') seen.push([what, v]); });
    if (seen.length !== 1 || seen[0][0] !== 'call' || seen[0][1] < imported) break;
    live = seen[0][1];
  }
  // i32.const 0, i32.load offset=<LIVE> (or Binaryen's folded form: i32.const <LIVE>, i32.load offset=0).
  if (seen.length !== 2 || seen[0][0] !== 'const' || seen[1][0] !== 'load') throw new Error('scan.mjs: dd_live is no longer one plain read, so the count of live bytes is not found: teach this script its new shape');
  const place = seen[0][1] + seen[1][1];
  const out = [];
  const indices = [];
  for (let i = 0; i < bodies.length; i++) {
    const ops = [];
    code(i, (what, v) => ops.push([what, v]));
    let writes = false;
    for (let k = 0; k < ops.length; k++) {
      const [what, v] = ops[k];
      if (v !== place || what === 'load' || what === 'other') continue;
      // Binaryen folds `i32.const 0; i32.load offset=<place>` into `i32.const <place>; i32.load offset=0`; that is a read.
      if (what === 'const' && k + 1 < ops.length && ops[k + 1][0] === 'load' && ops[k + 1][1] === 0) continue;
      writes = true;
      break;
    }
    if (writes) {
      out.push(names.get(i + imported) ?? `function ${i + imported}`);
      indices.push(i);
    }
  }
  return { functions: bodies.length, imported, writers: out, indices };
}

/** Throws when a method of the allocator was inlined somewhere in the module; else says what was looked at. */
export function scan(bytes, name) {
  const t0 = performance.now();
  const found = writers(bytes);
  if (found.writers.length !== METHODS) {
    throw new Error(`${name}: ${found.writers.length} functions change the count of live bytes, and only the allocator's ${METHODS} methods may: one was inlined, which can make a free trap (rust/src/boundary.rs, at \`impl GlobalAlloc for Steps\`). Don't use this module.\n  ${found.writers.slice(0, 8).join('\n  ')}${found.writers.length > 8 ? '\n  ...' : ''}`);
  }
  return `${name}: no method of the allocator is inlined in its ${found.functions} functions (${Math.round(performance.now() - t0)} ms)`;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  for (const f of process.argv.slice(2)) {
    try { console.log(scan(readFileSync(f), f)); } catch (e) { console.error(e.message); process.exitCode = 1; }
  }
}
