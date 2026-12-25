// SPDX-License-Identifier: MIT
// Types for inputs.mjs (the seeded inputs of the JavaScript rules' checks).
export function rng(seed: number): () => number;
export function bitsDouble(next: () => number): number;
export function fromWords(hi: number, lo: number): number;
export function pow2(e: number): number;
export function pow10(e: number): number;
export function ulps(x: number, k: number): number;
export function unit(next: () => number): number;
export const NUMBER_EDGES: readonly number[];
export function doubles(n: number, seed: number): Float64Array;
export function digitCounts(n: number, seed: number, lo: number, hi: number, common: number): Uint32Array;
export const MATH_EDGES: readonly number[];
export function mathInputs(fn: string, n: number, seed: number): { xs: Float64Array; ys: Float64Array };
export function hypotInputs(count: number, n: number, seed: number): Float64Array;
export function strings(n: number, seed: number): string[];
export function numberTexts(n: number, seed: number): string[];
export function intTexts(n: number, seed: number): { texts: string[]; radices: number[] };
export function jsonValue(next: () => number, xs: Float64Array, depth?: number): unknown;
export function jsonValues(n: number, seed: number): unknown[];
export const INDENTS: readonly (string | undefined)[];
