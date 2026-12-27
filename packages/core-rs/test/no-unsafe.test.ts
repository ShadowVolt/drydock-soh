// SPDX-License-Identifier: MIT
// No `unsafe` in the crate outside rust/src/boundary.rs (the plan's rule). The crate root denies unsafe_code and only
// boundary.rs allows it, so the compiler holds the rule too; this test reads the text, so a change to those lint lines
// is caught as well. Comments and string literals are left out of the scan.
import { describe, expect, it } from 'vitest';
import { codeOnly, rustSources } from './rust-source';

/**
 * The `unsafe` uses of each file but boundary.rs, as `file:line`: the keyword; a lint level that lets unsafe code
 * through (`allow`, `warn` or `expect` of `unsafe_code`, alone or in a list, in a `cfg_attr` too, over one line or
 * several); and the attributes the `unsafe_code` lint covers besides the keyword, `no_mangle`, `export_name` and
 * `link_section`, which would make an export outside the boundary.
 */
export function unsafeOutsideBoundary(files: readonly { path: string; text: string }[]): string[] {
  const found: string[] = [];
  for (const f of files) {
    if (f.path === 'boundary.rs') continue;
    const code = codeOnly(f.text);
    const lines = new Set<number>();
    const lineAt = (at: number): number => code.slice(0, at).split('\n').length;
    for (const m of code.matchAll(/\bunsafe\b|\b(?:no_mangle|export_name|link_section)\b/g)) lines.add(lineAt(m.index));
    // A lint level that lets unsafe code through, only inside an attribute (#[...] or #![...]), so a method call such
    // as .expect(...) with unsafe_code later on the line isn't one.
    for (const a of code.matchAll(/#\s*!?\s*\[[^\]]*\]/g)) {
      for (const m of a[0].matchAll(/\b(?:allow|warn|expect)\s*\([^)]*?\bunsafe_code\b/g)) lines.add(lineAt(a.index + m.index));
    }
    for (const l of [...lines].sort((a, b) => a - b)) found.push(`${f.path}:${l}`);
  }
  return found;
}

describe('unsafe', () => {
  const files = rustSources();

  it('no unsafe outside boundary.rs', () => {
    expect(files.some((f) => f.path === 'boundary.rs')).toBe(true);
    expect(files.length).toBeGreaterThan(5);
    expect(unsafeOutsideBoundary(files)).toEqual([]);
    // The compiler holds it too: every workspace crate root denies unsafe code, and only boundary.rs allows it.
    for (const root of ['lib.rs', 'engine.rs', 'preview_crate.rs', 'js/crate_root.rs']) {
      const src = files.find((f) => f.path === root);
      expect(src, root).toBeDefined();
      const lib = codeOnly(src!.text);
      expect(lib, root).toMatch(/#!\[deny\(unsafe_code\)\]/);
      expect(lib, root).not.toMatch(/forbid\s*\([^\]]*unsafe_code|(allow|warn|expect)\s*\([^\]]*unsafe_code/);
    }
    expect(codeOnly(files.find((f) => f.path === 'boundary.rs')!.text)).toMatch(/#!\[allow\(unsafe_code\)\]/);
  });

  it('the scan finds unsafe in code and skips it in comments and strings', () => {
    const scan = (text: string): string[] => unsafeOutsideBoundary([{ path: 'x.rs', text }]);
    expect(scan('fn f() { unsafe { g() } }')).toEqual(['x.rs:1']);
    expect(scan('fn f() {}\nunsafe fn g() {}')).toEqual(['x.rs:2']);
    expect(scan('unsafe impl Send for X {}')).toEqual(['x.rs:1']);
    expect(scan('#[allow(unsafe_code)]\nfn f() {}')).toEqual(['x.rs:1']);
    // A lint level that lets unsafe code through, alone, in a list, behind cfg_attr, or over several lines.
    expect(scan('#![allow(dead_code, unsafe_code)]')).toEqual(['x.rs:1']);
    expect(scan('#![warn(unsafe_code)]\n#![expect(unsafe_code, reason = "no")]')).toEqual(['x.rs:1', 'x.rs:2']);
    expect(scan('#[cfg_attr(feature = "harness", allow(unsafe_code))]\nmod m;')).toEqual(['x.rs:1']);
    expect(scan('fn f() {}\n#![allow(\n    dead_code,\n    unsafe_code,\n)]')).toEqual(['x.rs:2']);
    expect(scan('#![deny(unsafe_code)]\n#![allow(dead_code)]\nlet unsafe_code_count = 1;')).toEqual([]);
    // A method named expect (or allow, or warn) is no lint level, though unsafe_code follows before a ].
    expect(scan('let v = r.expect(f(a)); #![deny(unsafe_code)]')).toEqual([]);
    expect(scan('fn f() { x.expect(g(1)); let unsafe_code = v[0]; }')).toEqual([]);
    expect(scan('fn f() { y.allow(1); }\n#[deny(unsafe_code)]\nfn g() {}')).toEqual([]);
    // Outside an attribute, even a call whose argument is named unsafe_code is no lint level.
    expect(scan('fn f() { lints.allow(unsafe_code); policy.warn(unsafe_code, 2); }')).toEqual([]);
    // And one inside an attribute after such a call still is.
    expect(scan('let v = r.expect(f(a)); #[allow(unsafe_code)] fn g() {}')).toEqual(['x.rs:1']);
    // Exports and sections made outside the boundary.
    expect(scan('#[no_mangle]\npub extern "C" fn dd_mine() {}')).toEqual(['x.rs:1']);
    expect(scan('fn a() {}\n#[export_name = "dd_other"]\nfn b() {}\n#[link_section = ".data"]\nstatic S: u8 = 0;')).toEqual(['x.rs:2', 'x.rs:4']);
    expect(scan('// no_mangle in a comment\nlet s = "export_name";')).toEqual([]);
    expect(scan('// unsafe here is a word\n/* unsafe /* nested unsafe */ still */ fn f() {}\nlet s = "unsafe";\nlet r = r#"unsafe"#;')).toEqual([]);
    expect(scan("fn f<'a>(x: &'a u8) -> char { '\"' }\nunsafe fn g() {}")).toEqual(['x.rs:2']);
    expect(scan('let not_unsafe_name = 1; let unsafe_ish = 2;')).toEqual([]);
    expect(unsafeOutsideBoundary([{ path: 'boundary.rs', text: 'unsafe { x }' }])).toEqual([]);
  });
});
