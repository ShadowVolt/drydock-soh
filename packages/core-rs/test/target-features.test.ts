// SPDX-License-Identifier: MIT
// The float rules the plan sets (Global Constraints, Floats): the module is built with wasm's 128-bit SIMD and never
// with relaxed SIMD (whose results may differ between engines), there is no fast-math, and no fused multiply-add
// outside src/js (where Task 3's jsmath may need it to match V8). The build flags live in one place,
// rust/.cargo/config.toml, which both the box's build (build/build.sh) and the local one (build/local.mjs) read;
// neither sets a target feature of its own.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { codeOnly, rustSources } from './rust-source';

const PKG = fileURLToPath(new URL('../', import.meta.url));
const read = (p: string): string => readFileSync(join(PKG, p), 'utf8');

/** The rustflags of `[target.wasm32-unknown-unknown]` in a cargo config's text, as one string per flag. */
export function wasmRustflags(config: string): string[] {
  const at = config.search(/^\[target\.wasm32-unknown-unknown\]\s*$/m);
  if (at < 0) return [];
  const body = config.slice(at).split(/\r?\n/).slice(1);
  const end = body.findIndex((l) => /^\s*\[/.test(l));
  const text = (end < 0 ? body : body.slice(0, end)).map((l) => l.replace(/#.*$/, '')).join('\n');
  const m = /^\s*rustflags\s*=\s*\[([^\]]*)\]/m.exec(text);
  return m ? [...m[1]!.matchAll(/"([^"]*)"/g)].map((x) => x[1]!) : [];
}

/** The section of each `rustflags` key in a cargo config's text (`build`, `target.'cfg(...)'`, ...), in order. */
export function rustflagsSections(config: string): string[] {
  const out: string[] = [];
  let section = '';
  for (const raw of config.split(/\r?\n/)) {
    const l = raw.replace(/#.*$/, '');
    const head = /^\s*\[+\s*([^\]]+?)\s*\]+\s*$/.exec(l);
    if (head) section = head[1]!;
    // A key may be dotted (`target.wasm32-unknown-unknown.rustflags = [...]` at the top, `build.rustflags`) or quoted.
    else if (/^\s*(?:[\w.'"()=\- ]*\.)?["']?rustflags["']?\s*=/.test(l)) out.push(section || l.split('=')[0]!.trim());
  }
  return out;
}

/** The target features a list of rustflags turns on and off: `-C target-feature=+a,-b` and `-Ctarget-feature=...`. */
export function targetFeatures(flags: readonly string[]): string[] {
  const out: string[] = [];
  flags.forEach((f, i) => {
    const v = f === '-C' ? flags[i + 1] : f.startsWith('-C') ? f.slice(2) : undefined;
    if (v?.startsWith('target-feature=')) out.push(...v.slice('target-feature='.length).split(','));
  });
  return out;
}

/** Uses of a fused multiply-add or a fast-math operation in Rust source outside src/js, as `file:line name`. */
export function floatRuleBreaks(files: readonly { path: string; text: string }[]): string[] {
  const out: string[] = [];
  for (const f of files) {
    const js = f.path.startsWith('js/');
    codeOnly(f.text).split('\n').forEach((l, i) => {
      for (const m of l.matchAll(/\b(mul_add|fmaf?|f(?:32|64)x\d+_relaxed_\w+|relaxed_\w+|f(?:add|sub|mul|div|rem)_fast|algebraic_\w+|fast_math)\b/g)) {
        if (js && m[1] === 'mul_add') continue;
        out.push(`${f.path}:${i + 1} ${m[1]}`);
      }
      if (/target_feature\s*\(/.test(l)) out.push(`${f.path}:${i + 1} target_feature`);
    });
  }
  return out;
}

describe('build flags and float rules', () => {
  it('the build flags hold +simd128 and no relaxed-simd, and no mul_add outside src/js', () => {
    const flags = wasmRustflags(read('rust/.cargo/config.toml'));
    const features = targetFeatures(flags);
    expect(features).toContain('+simd128');
    expect(features.filter((f) => /relaxed/.test(f) && !f.startsWith('-'))).toEqual([]);
    expect(features.every((f) => f === '+simd128'), features.join(',')).toBe(true);
    expect(flags.join(' ')).not.toMatch(/target-cpu|fast-math|-Z/);
    // That section is the config's only rustflags: cargo joins the flags of every matching `[target.'cfg(...)']`
    // section with it, so one of those could turn a feature on that the reader above never sees.
    expect(rustflagsSections(read('rust/.cargo/config.toml'))).toEqual(['target.wasm32-unknown-unknown']);
    // And the compiler refuses relaxed SIMD, and a build without simd128, whatever the flags (rust/src/lib.rs).
    // (Read with comments dropped but literals kept, since the cfg names are string literals.)
    const lib = read('rust/src/lib.rs').split('\n').filter((l) => !/^\s*\/\//.test(l)).join(' ').replace(/\s+/g, ' ');
    expect(lib).toContain('#[cfg(all(target_arch = "wasm32", target_feature = "relaxed-simd"))] compile_error!(');
    expect(lib).toContain('#[cfg(all(target_arch = "wasm32", not(target_feature = "simd128")))] compile_error!(');
    // The builds clear every environment variable that would add flags of its own.
    for (const f of ['build/build.sh', 'build/local.mjs']) {
      for (const v of ['RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'CARGO_BUILD_RUSTFLAGS', 'CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS']) {
        expect(read(f), `${f} ${v}`).toMatch(new RegExp(`\\b${v}\\b`));
      }
    }
    // One place for the flags: the builds add only path remaps, and the profile asks for no fast-math either.
    for (const f of ['build/build.sh', 'build/local.mjs']) {
      expect(read(f), f).not.toMatch(/target-feature|target-cpu|relaxed|fast-math/);
    }
    for (const f of ['build/build.sh', 'build/local.mjs']) expect(read(f), f).toMatch(/--remap-path-prefix=/);
    expect(read('rust/Cargo.toml')).not.toMatch(/relaxed|fast-math|target-feature/);
    const files = rustSources();
    expect(files.length).toBeGreaterThan(5);
    expect(floatRuleBreaks(files)).toEqual([]);
  });

  it('the readers find what they look for', () => {
    const config = '[build]\nrustflags = ["-C", "target-feature=+atomics"]\n[target.wasm32-unknown-unknown]\n# a note\nrustflags = ["-C", "target-feature=+simd128,+relaxed-simd", "-Ctarget-feature=+bulk-memory"]\n[other]\n';
    expect(wasmRustflags(config)).toEqual(['-C', 'target-feature=+simd128,+relaxed-simd', '-Ctarget-feature=+bulk-memory']);
    expect(targetFeatures(wasmRustflags(config))).toEqual(['+simd128', '+relaxed-simd', '+bulk-memory']);
    expect(wasmRustflags('[build]\n')).toEqual([]);
    expect(rustflagsSections(config)).toEqual(['build', 'target.wasm32-unknown-unknown']);
    expect(rustflagsSections(`[target.'cfg(target_arch = "wasm32")']\nrustflags = ["-C", "target-feature=+relaxed-simd"]\n`))
      .toEqual([`target.'cfg(target_arch = "wasm32")'`]);
    expect(rustflagsSections('build.rustflags = ["-Ctarget-feature=+relaxed-simd"]\n[net]\noffline = true\n# rustflags = []\n'))
      .toEqual(['build.rustflags']);
    expect(floatRuleBreaks([
      { path: 'geometry/a.rs', text: 'let y = a.mul_add(b, c);\n// mul_add in a comment\nlet z = "mul_add";' },
      { path: 'js/jsmath.rs', text: 'let y = a.mul_add(b, c);' },
      { path: 'js/jsmath.rs', text: 'let y = core::intrinsics::fadd_fast(a, b);' },
      { path: 'b.rs', text: 'let v = f32x4_relaxed_madd(a, b, c);\n#[target_feature(enable = "relaxed-simd")]\nfn f() {}\nlet q = a.algebraic_add(b);' },
    ])).toEqual(['geometry/a.rs:1 mul_add', 'js/jsmath.rs:1 fadd_fast', 'b.rs:1 f32x4_relaxed_madd', 'b.rs:2 target_feature', 'b.rs:4 algebraic_add']);
  });
});
