// SPDX-License-Identifier: MIT
export function fingerprint(o: { crate: string; scripts: readonly string[]; said: readonly string[] }): string;
export function take(dir: string, print: string): Buffer | null;
export function keep(dir: string, print: string, bytes: Uint8Array, most?: number): void;
export function outerConfigs(crate: string, cargoHome: string): string[];
