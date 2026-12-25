// SPDX-License-Identifier: MIT
// @drydock-soh/core-rs: Drydock's core in Rust, built to one WebAssembly module, and its loader (loader.ts), wire
// format (wire.ts) and kernels (kernels.ts). README.md says what is in it and how it is built.
export { CORE_ABI, CORE_RS_HARNESS_WASM_SHA256, CORE_RS_WASM_SHA256, MATH_IDS, coreModule, coreRsWasmBytes, loadCore, loadCoreFromBytes, loadCoreSync, useCore, useCoreSync, type CoreInstance } from './loader';
export { SohError, guarded, type RefusedEdit, type Suggestion } from './errors';
export { MAX_DEPTH, encode, type WireValue } from './wire';
export { PLAN_COORD_LIMIT, planArrangement, type PlanArrangementResult, type PlanCell, type PlanOutline } from './kernels';
// What a host uses beside the api (api/index.ts) once it runs on Rust: SWITCH.md.
export { CoreLost, askedSoFar, core, drop, giveOwnFont, handleCount, instanceNow, isReady, onLost, op, ready, restart, type Asked } from './api/core';
export { SECTIONS, sectionsOf, withSent } from './api/companion';
export { CheckHost as RustCheckHost, type RustHostOptions } from './api/check-host';
export type { DesignDocument as RustDocument } from './api/document';
export { questions, type Questions } from './api/questions';
export * from './api/ops';
export { DETAIL_WRITTEN } from './api/detail-docs';
export { notesHeld } from './notes-held';
// The bundled files by folder and name, for a host that hands them on to a core that can't read them (Preview's).
export { furnitureUrl, hostFile } from './host-files';
