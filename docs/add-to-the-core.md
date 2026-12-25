# Add to the core

This page tells how to add an edit, a question or a check to the core in Rust. It gives the files to touch, in order. Each section uses one short example that is in the code now.

Before you start, read [Core](core.md) and install the Rust tools ([the versions](core.md#tools)). `packages/core-rs/rust/src/OUTLINE.md` tells how the Rust code writes numbers, options, refusals and lists. Its table "One home for each small helper" tells where the vectors, the tolerances and the number text are. Do not write a second one.

In this page, a path that starts with `rust/` or `src/` is in `packages/core-rs`.

## Common rules

- **Refusals.** A function that can refuse gives a `Result` with a `SohError`. A refusal changes nothing. Do not use `panic!`, `unwrap` or an index that can be out of range on something that a file or a caller gives: a panic ends the instance of the module.
- **Unchanged designs.** When nothing changes, give back the same `Arc`. Undo, the patches and the kept answers use this to see that nothing changed.
- **Number functions.** Use those of `rust/src/js/`. `sin`, `pow` and `hypot` come from `jsmath.rs`. Then the result is the same on each computer.
- **Cites.** For a rule of the game, write the file and the lines of the game source in the comment, in the form that the other comments have.
- **`unsafe`.** It is only for `rust/src/boundary.rs`. The compiler refuses it in all other files.
- **New Rust files.** A new file needs a `mod` line in the `mod.rs` of its folder. If it brings edits, it also needs a `register` function, with a line in the list `MODULES` (`rust/src/planned.rs`). `test/registers.test.ts` fails if that line is missing.

## Add an edit

The example is `setPartFlags`, which hides and locks parts.

### Rust

1. **Work.** Write a function on the design. It takes the design and the checked arguments. It gives the new design and what changed. In `rust/src/model/commands.rs`:

   ```rust
   pub fn set_part_flags(d: &Arc<Design>, ids: &[PartId], flags: &PartFlags) -> Result<(Arc<Design>, ChangeEvent), SohError>
   ```

   An edit that builds on a different edit calls that edit's function, not its struct.

2. **Op.** Write a struct with the arguments as fields, and `Op` for it. `label` is the name of the undo step. `run` does the work:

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

   If the edit must also change the companion file, add `.recording(..)` to `Made`. If it moves corners of the hull, add `.moving(..)`.

3. **Maker.** Add a line to `register` in the same file:

   ```rust
   makers.add("setPartFlags", |a, _| Ok(Arc::new(SetPartFlags { ids: a.ids(0)?, flags: a.object(1)? })));
   ```

4. **Row.** Add a row to `ROWS` in `rust/src/model/op_table.rs`. It gives the arguments and how each one is checked before the op sees it:

   ```rust
   edit("setPartFlags", &[arg("ids", Ids), arg("flags", Object)], PLAIN, "1B-2"),
   ```

   Use `FOLLOWS` in place of `PLAIN` if the edit can move the points of a hull. Then the overlays on that hull follow. The last text names a group of older edits. For a new edit, use `""`.

   A test in the same file holds the number of rows. Change that number.

### TypeScript

5. **Builder**, in `src/api/edits.ts`. It only makes data:

   ```ts
   export function setPartFlags(ids: readonly number[], flags: { readonly hidden?: boolean; readonly locked?: boolean }): Edit {
     return edit('setPartFlags', ids, flags);
   }
   ```

6. **Type**, in `src/api/types/api.ts`: a field in `EDITS`. `EditOp`, the type of all the edit names, comes from it.
7. **Names**, in `src/api/constants.ts`: a line in `EDIT_OPS`, and a line in `HULL_SHAPE_OPS` or in `NO_HULL_SHAPE_OPS`. Use `HULL_SHAPE_OPS` if the row in Rust has `FOLLOWS`.
8. **Words**, in `src/api/tables.ts`: the arguments in `EDIT_SIGNATURES`, and the summary with the schema of each argument in `EDIT_DOCS`. The schemas of `withSymmetry` and `withLinked` there also list the names of all edits. The type checker refuses a missing entry in the first two, but not in those lists.

Claude's tool is then there: `packages/tools/src/tools/edits.ts` makes one tool for each name in `EDIT_OPS`. A script also has the function.

### Test the edit

9. Write a Rust test in the same file, below `#[cfg(test)]`. `rust/src/model/testing.rs` makes small parts and designs for this.
10. Write a test of what a user gets, through the api, in `packages/tools/test` or `packages/app/test`.
11. Run the tests ([Test your change](#test-your-change)).

## Add a question

Add a question when TypeScript code would read many parts, faces or corners. The example is `ask.corners`, which gives the corners of a part.

1. **Op**, in `rust/src/api/ops/ask.rs`. Write a struct for what is asked, name its fields in `plain!`, and write the function:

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

   `On` is what the question is asked of: a document, a state, or a design with its companion. `plain!` makes the conversion to the wire. A field `room_id` has the name `roomId` in TypeScript.

2. **Name.** Add it to `ops!` in `register` of the same file:

   ```rust
   ops!(ops, "ask.partTable" => part_table, "ask.figures" => figures, "ask.corners" => corners);
   ```

3. **Types**, in `src/api/ops.ts`: an interface with the same fields, and a line in `Ops`:

   ```ts
   'ask.corners': { ask: CornersAsk; answer: Float64Array };
   ```

   Nothing compares the two sides for you. If a field is different, the core refuses the call, or the answer lacks the field.

4. **Function**, in `src/api/questions.ts`: a line in the interface `Questions` and a line in `questions`:

   ```ts
   corners: (on, part, faces = null) => op('ask.corners', { on, part, faces }),
   ```

The page then calls `questions.corners(..)`. Give large lists as typed arrays (`Arc<[f64]>`, `Arc<[u32]>`), because they cross as one block.

A question of the tools alone goes in `rust/src/api/ops/tools.rs` and in `packages/tools/src/questions.ts`.

Do not add a new export to `src/api/index.ts` for a host. Scripts can call each export of that file, except those in `HOST_ONLY`.

## Add a check

The example is `no-mission-status`, a note for a ship on which only the pilot sees the time to arrival.

1. **Rule.** Write a function that gives a problem or nothing. In `rust/src/checks/diagnostics_play.rs`:

   ```rust
   fn ete_note(d: &Design) -> Option<Problem> {
       // .. nothing when a display or a console is there ..
       Some(told("no-mission-status", Severity::Note, title, detail, fix, &[hull.id], points))
   }
   ```

   A problem has an id, a severity, a title, the detail, what to do, the parts that it is about, and points to show in the view.

2. **Call.** Call it from the function of its group. This one is in `play_diagnostics`, which `check_design` (`rust/src/checks/index.rs`) calls. The order of the calls is the order in which the user sees the problems. The checks of the game come first, in the order of the game.
3. **Catalog.** Add a row to `IDS` in `rust/src/checks/catalogue.rs`: the id, its source, its severity, and if it blocks Finalize. A rule of the game has its cite as the source. A rule of Drydock starts with its kind, for example `play:`. Of Drydock's own checks, only `volumes-over-hull` blocks Finalize. The others are notes and warnings.
4. **Cause.** Add the id to a family in `FAMILIES` in `rust/src/checks/causes.rs`, with what it does to the ship: `Stops`, `Breaks`, `Shows` or `Detail`. Findings of one family are one line on the Launch tab. If the check can measure how bad it is, it gives the weight itself: `told(..).weighing(Weight::Detail).by(feet)`. Then write its words in `CAUSE_WORDS` in `packages/app/src/shared/text.ts`: what is wrong, what you see in the game, and what to do.
5. **Repair**, if there is one: a line in `repair_for` of the same file, and the repair in `rust/src/build/repairs.rs`.
6. **Catalog in TypeScript.** Add the same row to `PROBLEM_IDS` in `src/api/tables.ts`. `test/api-constants.test.ts` compares the two. It reads the harness module, so build that one first:

   ```bash
   node packages/core-rs/build/local.mjs --harness
   ```

   This changes `core-rs-harness.wasm` and `src/core-rs.bytes.ts`. Commit the two files with your change.

7. **Test.** Try the check on a design that has the problem and on one that does not have it. Then run the checks on the sample designs, and look at each one on which the new problem shows.

The `check` tool, the Launch tab and `soh check` show the new problem without more changes.

## Test your change

From the root of the repository:

1. Run the tests and the lint of the crate:

   ```bash
   cargo test --manifest-path packages/core-rs/rust/Cargo.toml --offline --locked
   cargo clippy --manifest-path packages/core-rs/rust/Cargo.toml --offline --locked --all-targets -- -D warnings
   ```

2. Run `npm run typecheck`.
3. Build [a quick module](core.md#quick-module) and set `SOH_CORE_WASM`.
4. Run your TypeScript test. Then try the change in the app with `npm run app`.

**Limits of the harness.** The harness does not test new work. It compares the core with the core of the last release, which does not have your edit, question or check. Thus your own tests are the only proof of it. But if you change an edit that was in the last release, the harness finds the difference. If the difference is intended, add it to the list of changes ([Testing](testing.md#harness)).
