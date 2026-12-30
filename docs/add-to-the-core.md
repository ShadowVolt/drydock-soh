# Add to the Core

This guide walks through adding an edit, a question, or a check to the Rust core, listing every file you need to update in order. Each section follows a real example from the codebase.

Read [Core](core.md) first and install the required Rust toolchain ([Tools](core.md#tools)). `packages/core-rs/rust/src/OUTLINE.md` defines conventions for numbers, options, refusals, and lists—check its "One home for each small helper" table before adding any vector, tolerance, or number-formatting helper so you don't duplicate existing utilities.

Throughout this page, paths starting with `rust/` or `src/` are relative to `packages/core-rs`.

## General rules

- **Refusals.** Fallible functions return `Result<_, SohError>` and leave state unchanged on error. Never call `panic!`, `unwrap`, or unchecked indexing on file or caller input—a panic permanently traps that WASM instance.
- **Unchanged designs.** Return the original `Arc` when nothing changes. Undo history, patch generation, and caching rely on pointer equality to detect no-ops.
- **Deterministic math.** Use helpers under `rust/src/js/` (`sin`, `pow`, and `hypot` come from `jsmath.rs`) so results match identically across platforms.
- **Game citations.** When implementing a game rule, cite the game source file and line numbers in the same comment format used nearby.
- **`unsafe`.** Allowed only in `rust/src/boundary.rs`; the compiler forbids it everywhere else.
- **New Rust modules.** Declare every new file with a `mod` line in its directory's `mod.rs`. If it defines edits, add a `register` function and include it in `MODULES` (`rust/src/planned.rs`); `test/registers.test.ts` catches missing entries.

## Add an edit

Example: `setPartFlags`, which hides and locks parts.

### Rust

1. **Implementation.** Add a function on the design that accepts validated inputs and returns the updated design plus its change event. In `rust/src/model/commands.rs`:

   ```rust
   pub fn set_part_flags(d: &Arc<Design>, ids: &[PartId], flags: &PartFlags) -> Result<(Arc<Design>, ChangeEvent), SohError>
   ```

   When composing edits, call the underlying function directly rather than invoking another op struct.

2. **Op struct.** Implement `Op` with the edit's arguments as fields. `label` sets the undo-step label and `run` executes the work:

   ```rust
   pub struct SetPartFlags {
       pub ids: Vec<PartId>,
       pub flags: Map,
   }

   impl Op for SetPartFlags {
       fn label(&self) -> String { /* "Hide Parts", "Lock Parts", ... */ }

       fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
           let flags = part_flags(&self.flags, "can't change the parts' flags")?;
           let (design, told) = set_part_flags(before.design(), &self.ids, &flags)?;
           Ok(Made::new(design, told))
       }
   }
   ```

   Chain `.recording(..)` onto `Made` if the edit updates companion data, and `.moving(..)` if it moves hull vertices.

3. **Registration.** Add a factory line to `register` in the same file:

   ```rust
   makers.add("setPartFlags", |a, _| Ok(Arc::new(SetPartFlags { ids: a.ids(0)?, flags: a.object(1)? })));
   ```

4. **Op table entry.** Append a row to `ROWS` in `rust/src/model/op_table.rs` declaring the argument names and validation types:

   ```rust
   edit("setPartFlags", &[arg("ids", Ids), arg("flags", Object)], PLAIN, "1B-2"),
   ```

   Use `FOLLOWS` instead of `PLAIN` if the edit can move hull points so overlays follow it. The final string identifies a legacy edit group; pass `""` for new edits. Update the row-count assertion in the same file's test.

### TypeScript

5. **Edit builder** (`src/api/edits.ts`): return pure data describing the op:

   ```ts
   export function setPartFlags(ids: readonly number[], flags: { readonly hidden?: boolean; readonly locked?: boolean }): Edit {
     return edit('setPartFlags', ids, flags);
   }
   ```

6. **Type definition** (`src/api/types/api.ts`): add a property to `EDITS`. `EditOp` is derived automatically from it.
7. **Op lists** (`src/api/constants.ts`): add the name to `EDIT_OPS` and to either `HULL_SHAPE_OPS` (if marked `FOLLOWS` in Rust) or `NO_HULL_SHAPE_OPS`.
8. **Docs and schemas** (`src/api/tables.ts`): add the signature to `EDIT_SIGNATURES` and the summary plus argument schemas to `EDIT_DOCS`. Also add the edit name to the lists inside the `withSymmetry` and `withLinked` schemas—TypeScript catches omissions in the first two maps, not in those lists.

`packages/tools/src/tools/edits.ts` automatically generates an MCP tool for every entry in `EDIT_OPS`, and scripts gain the builder function automatically.

### Tests

9. Add Rust unit tests below `#[cfg(test)]` in the same file, using `rust/src/model/testing.rs` to construct minimal parts and designs.
10. Add end-to-end API tests in `packages/tools/test` or `packages/app/test`.
11. Run the verification steps in [Test your change](#test-your-change).

## Add a question

Add a question whenever TypeScript would otherwise iterate over many parts, faces, or vertices across the WASM boundary. Example: `ask.corners`, which returns a part's vertex coordinates.

1. **Op handler** (`rust/src/api/ops/ask.rs`): define a request struct, expose its fields with `plain!`, and write the handler:

   ```rust
   pub struct CornersAsk {
       pub on: On,
       pub part: PartId,
       pub faces: Option<Vec<u32>>,
   }
   plain! {
       CornersAsk { on, part, faces }
   }

   pub fn corners(a: CornersAsk) -> Result<Arc<[f64]>, SohError> { .. }
   ```

   `On` specifies the query target (a document, state, or design plus companion). `plain!` handles wire serialization and converts `snake_case` fields such as `room_id` to `camelCase` (`roomId`) in TypeScript.

2. **Registration.** Add the handler to `ops!` inside `register`:

   ```rust
   ops!(ops, "ask.partTable" => part_table, "ask.figures" => figures, "ask.corners" => corners);
   ```

3. **TypeScript types** (`src/api/ops.ts`): add a matching interface and an entry in `Ops`:

   ```ts
   'ask.corners': { ask: CornersAsk; answer: Float64Array };
   ```

   The compiler does not verify field parity across Rust and TypeScript—mismatched names either trigger a core refusal or yield missing fields.

4. **Wrapper** (`src/api/questions.ts`): add the method signature to `Questions` and its implementation to `questions`:

   ```ts
   corners: (on, part, faces = null) => op('ask.corners', { on, part, faces }),
   ```

Callers can then invoke `questions.corners(..)`. Return large lists as typed arrays (`Arc<[f64]>`, `Arc<[u32]>`) so they cross the boundary in a single contiguous block.

Questions used only by MCP tools go in `rust/src/api/ops/tools.rs` and `packages/tools/src/questions.ts`. Do not export host-only helpers from `src/api/index.ts`; scripts can call everything exported there except symbols listed in `HOST_ONLY`.

## Add a check

Example: `no-mission-status`, a note warning that only the pilot can see time to arrival.

1. **Check rule** (`rust/src/checks/diagnostics_play.rs`): return `Some(Problem)` when the condition holds, or `None` otherwise:

   ```rust
   fn ete_note(d: &Design) -> Option<Problem> {
       // .. return None when a display or console is present ..
       Some(told("no-mission-status", Severity::Note, title, detail, fix, &[hull.id], points))
   }
   ```

   Each `Problem` carries an ID, severity, title, detail, recommended fix, affected part IDs, and viewport highlight points.

2. **Invocation.** Call the rule from its group function—here `play_diagnostics`, invoked by `check_design` (`rust/src/checks/index.rs`). Call order defines user-facing display order, with game checks listed first in the game's original order.
3. **Catalog entry.** Add a row to `IDS` in `rust/src/checks/catalogue.rs` specifying the ID, source, severity, and whether it blocks Finalize. Game rules cite the game source; Drydock diagnostics start with a category prefix such as `play:`. Among Drydock's own checks, two block Finalize: `volumes-over-hull` and `gear-out` (landing gear with pieces or a step taken out as Mesh parts). All others are notes or warnings.
4. **Cause grouping.** Add the ID to a family in `FAMILIES` (`rust/src/checks/causes.rs`) with an impact level: `Stops`, `Breaks`, `Shows`, or `Detail`. Related findings collapse into one Launch-tab row. When severity is measurable, attach a weight via `told(..).weighing(Weight::Detail).by(feet)`. Add the user-facing problem, in-game impact, and fix text to `CAUSE_WORDS` in `packages/app/src/shared/text.ts`.
5. **Auto-repair (optional).** Add an entry in `repair_for` (`rust/src/checks/catalogue.rs`) and implement the repair in `rust/src/build/repairs.rs`.
6. **TypeScript catalog.** Mirror the exact row in `PROBLEM_IDS` (`src/api/tables.ts`). `test/api-constants.test.ts` compares TypeScript against Rust via the harness WASM module, so rebuild the harness first:

   ```bash
   node packages/core-rs/build/local.mjs --harness
   ```

   This updates `core-rs-harness.wasm` and `src/core-rs.bytes.ts`; commit both with your change.

7. **Verification.** Test the check against both positive and negative designs, then run it across your sample fleet and inspect every design where the new finding triggers.

The `check` MCP tool, Launch tab, and `soh check` pick up the new finding automatically.

## Test your change

Run these steps from the repository root:

1. Run Rust unit tests and clippy across all four workspace crates (without `--workspace`, Cargo checks only the default root member `drydock_core` and skips `drydock_js`, `drydock_engine`, and `drydock_preview`; add `--features harness` to cover harness-gated code as well):

   ```bash
   cargo test --workspace --manifest-path packages/core-rs/rust/Cargo.toml --offline --locked
   cargo test --workspace --manifest-path packages/core-rs/rust/Cargo.toml --offline --locked --features harness
   cargo clippy --workspace --manifest-path packages/core-rs/rust/Cargo.toml --offline --locked --all-targets -- -D warnings
   cargo clippy --workspace --manifest-path packages/core-rs/rust/Cargo.toml --offline --locked --all-targets --features harness -- -D warnings
   ```

2. Run `npm run typecheck`.
3. Build a [quick module](core.md#quick-module) and export `SOH_CORE_WASM`.
4. Run your TypeScript tests, then test interactively with `npm run app`.

**Harness scope.** The comparison harness validates regressions against the previous release's core, which does not contain newly added edits, questions, or checks. Your own unit and integration tests provide coverage for brand-new behavior, while the harness catches unintended changes to existing behavior.
