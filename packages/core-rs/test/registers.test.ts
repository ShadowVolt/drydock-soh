// SPDX-License-Identifier: MIT
// Every file of the crate that brings edits is asked for them: rust/src/planned.rs lists the files' `register`, and an edit
// whose file isn't there would be refused as one that doesn't exist.
import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { codeOnly, rustSources } from './rust-source';

it('every register of edits is in the list of planned.rs, once', () => {
  const planned = readFileSync(new URL('../rust/src/planned.rs', import.meta.url), 'utf8');
  const listed = [...codeOnly(planned).matchAll(/^ {4}crate::([\w:]+)::register,$/gm)].map((m) => m[1]!);
  expect(listed.filter((m, i) => listed.indexOf(m) !== i)).toEqual([]);
  const brings = rustSources().filter((s) => /\bpub fn register\(\w+: &mut (?:\w+::)*Makers\)/.test(codeOnly(s.text))).map((s) => s.path.replace(/(\/mod)?\.rs$/, '').replace(/\//g, '::'));
  expect(brings.length).toBeGreaterThan(100);
  expect(brings.filter((m) => !listed.includes(m))).toEqual([]);
});
