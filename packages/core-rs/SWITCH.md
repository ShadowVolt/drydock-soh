# The rules between TypeScript and the module

What the app, the tools and the api keep to when they call the core: handles, identity, patches, the drawing arrays, a save and a crash. `docs/core.md` tells how the parts work together; this page has the exact rules.

An op is in two places, field for field: its structs in `rust/src/api/ops/*.rs`, its types in `src/api/ops.ts`. Rust's `room_id` is `roomId`, `ty` is `type`; `Option` is null, or left out where `plain!` marks it `[?]`; a bool is always sent. A converter for a core type is in `rust/src/api/bind/`: look there before you write one.

## Handles, and who frees them
Four kinds: `design`, `companion`, `state`, `doc`. All but a document never change; an op that changes one gives another. On the wire a handle is a tag of its own, so it may stand anywhere in an argument or an answer. In TypeScript it is the object that carries `[HANDLE]`.

| Handle | Made by | Freed by |
|---|---|---|
| `doc` | `doc.open` | whoever opened it: `DesignDocument.close()` |
| `state` (a trial) | `trial.make` | whoever made it, with `drop(trial)`, in a `finally`. At most 16 at once; the next is refused |
| `design`, `companion` | any answer that holds one | nobody has to: the engine's cleanup drops it (core.ts `net`). Who replaces one often does it at once with `drop(old)`: a drag after each move |

- `drop` on an object others may still hold is a fault: the object is dead, and a read that needs the module throws. So only its owner calls it, never a function that was handed one.
- The page holds the states it showed before weakly (past-states.ts), so whoever kept one can read it for as long as they have it. Past 1.5 GB live in its module it drops those shown more than 16 steps ago, and the log says so.
- The document worker lets go of the state before a step once the step is told (`letStateGo` in doc-server.ts), unless a save, the session (`Session.holds`) or a running tool may read it. Whoever keeps an older state there says so in one of the two.
- What the checks keep beside the designs (`checks/kept.rs`) goes when no document and none of the four designs asked of last has the part it is about (`handles::settle`, after each call).
- `doc.open` is told `unreadable` for a design whose companion couldn't be read, at each open of it, whatever text goes along: no save then gives a text for it, and the host puts back what was there.
- A `DesignDocument` never drops the designs it gave. The log has `handleCount()` once a minute and at each open.
- Rust: `handles::state(v)` for anything a question is asked of, `with_doc` for a document (it is out of the table meanwhile, so read the other handles before or inside, but never the same document).

## Identity (`===`)
- **A handle carries its `Rev`.** `designOf` and `companionOf` keep a `Map<rev, WeakRef>`. A handle whose `rev` has a live object gives that object, and the new handle goes to `dropLater`. So `applyEdit(d, nothing).design === d`, and undo gives the old object back.
- **Parts:** `read.parts` gives each part's `Rev`; the same `rev` is the same Part object, over all designs. A Part reads from the newest design it was met in, so it holds no old design alive.
- **Faces:** the `faces` list is one a mesh, by the mesh's `Rev`. An edit of a part's name keeps it; an edit of one face gives a new list with new faces. Do not compare single faces across an edit: ask the change record (`what`, bit `shape`).
- **Sections of a companion** keep their object while the module's `Arc` is the same (`read.companion` with `have` gives only those that differ).
- `EMPTY_COMPANION` is one object, and stands for the module's empty companion both ways.
- A copy (`{ ...d }`, `structuredClone`) is a plain value with no handle, and crosses whole: slow, never wrong. Its parts are new to the module.
- A `Rev` never leaves its thread.

**A `Mark`** labels a state: the design's `Rev` and the companion's, as `"12.34"` (`handles.rs` `Mark`). Compare it, never read it. Undo gives it back; a change in place gives new ones, and `became` pairs old with new. The worker puts its run in front, `${run}.${mark}`, so none survives a restart by chance.

## The companion's sections
The `CompanionKey`s (`stationSets` to `ignored`), and `cursor`, `other`, `unused`, which no change names. `SECTIONS` in `src/api/companion.ts` has them all. Each is the api's value for that field, `value` left out when it is gone. Between threads `surface` comes **without** `pixels` and `unsaved`: those are `Sent.pixels` (`PixelDelta`: tiles by place, null for clear, a size of 0 x 0 for a file that is gone) and `Sent.images` (base64 PNG, null for dropped). `read.companion`, in one thread, gives the surface whole. The page takes the companion `mirror.patch` answers with, and not `withSent`'s: that one has a handle, so a question about it sends no paint.

## The patch's bytes
The layout, version 1, is at the head of `rust/src/api/ops/mirror.rs`, the one file that writes and reads it; to everyone else a patch is a `Uint8Array` to hand on. An empty patch is null, not bytes. It holds only what differs from the base design, and what several parts share (a column of a mesh, an image, a part) once, so the copy shares it too.

No hints, memos or `Rev`s. `mirror.patch` refuses what doesn't fit; the copy is then lost, and its owner asks for the whole. `Answer.sent` is left out, though asked for, when memory has no room for it: the same follows.

`diffDesign` and `patchDesign` of the api give and take another form, a patch of plain values (`rust/src/api/plain_patch.rs`). Between two cores nothing else crosses but files, texts and plain values: no handle, `Rev` or bytes patch.

## The drawing arrays
`rust/src/api/ops/draw.rs` makes them: all f32 but where said, and the caller's own copy. Triangles come in groups by look, looks in the order they first appear, triangles within one in the order of the faces. A triangle (a, b, c) is given as (a, c, b); one without three finite corners is left out.
```text
a corner:    position 3 | normal 3 (length 1; the drawn side's flat one where the stored one is 0) | uv 2 | paint 4 (r, g, b, amount)
             glow 3 | shine 2 (shine, reflectivity) | effectUv 2 | effectInt 1 (0, 0 and 1 where no effect shows)
a triangle:  drawnToFace i32 | drawnToTri i32 (its place in that face)      a face of the drawn list:  triCounts u32
a group:     start, count (in corners), slot, opacity, glow, own, effect
```
Two faces share a group when slot, opacity, glow, own and effect are equal. `decal` and the own picture's key stay the page's. The drawn list is `viewFaces`', which is not the stored one. `drawnToPoint` is a call of its own, since it welds.

## Questions
Page code asks `questions` (`src/api/questions.ts`), of `{ design, companion }`, and never reads a part, face or corner. The tools have their own in `packages/tools/src/questions.ts`.

- A page calls `await ready()` before anything of the api; workers and Node need nothing. So no file of the page may ask the core for something while it is imported (a `const X = api.f()` at the top): constants may be read there, answers may not.
- What only hosts use (`op`, `ready`, `onLost`, `drop`, `questions`) comes from `@drydock-soh/core-rs`, never from the api, whose every value scripts can call.

## The module's file
`core-rs.wasm` is a file, never text in a bundle. `src/where.ts` says where it is, and the loader reads it on first use: with `node:fs` in Node, a worker and the tools, with `fetch` on a page (`ready()`).

- **Source tree:** `packages/core-rs/core-rs.wasm`. `SOH_CORE_WASM=<file>` puts another in its place, for the tools, the tests and the app's build: a module just built needs no committed file changed. Never for a release.
- **The app:** `vite-core.ts` puts another `where.ts` in each bundle, naming the copy beside it and its sha256; the loader refuses any other content, and the variable does nothing there. `dist/main/core-rs.wasm` is for the workers and main, unpacked from the asar and pinned in `worker-pins.ts` and the launcher. `dist/renderer/core-rs.wasm` is for the page and for Preview's worker. It lies inside the asar, so main's start check doesn't see it: the page's own check is the one it has.
- **What the core draws with** (textures, pictures, icons, fonts) the module asks its host for: `src/host-files.ts` reads `packages/core-rs/assets`, and in the app `dist/assets` (`vite-core.ts` again). A page has none.
- **Another way in:** `useCoreSync(bytes | module)` and, on a page, `await useCore(..)`, before the first call. `coreModule()` gives the compiled module to hand to another thread, which then neither reads nor compiles.

## The check worker
`CheckServer` keeps one design and lets each go as the next is made. A check with the exact compressed size (zstd level 19) runs in a thread of its own, on the design's saved bytes and the module compiled already (`packages/app/src/worker/exact-checks.ts`). A change ends that thread, and who waited gets the quick result, which says that it isn't exact. When the core fails in a check, that check is answered with why; the next change makes the host load the design again, into a new core.

## A save
The page asks the document worker to begin it (`saveBegin`: `save.begin`), and hands main the bytes, the texts and the save's number. Main writes the layers, the design, the pictures and the images. In the middle of that it asks the worker for the companion's text with the names and hashes the files got (`saveText`, answered by `saveTexts`: `save.text`), and writes the companion. The page then sends what main wrote (`saveDone`: `save.done`), which goes into every state of the history at once; `saveDrop` where the design wasn't written. The standalone `save_design` does the same four calls itself.

- Main edits no companion text. No text from the worker (refused, or the worker is gone): the companion on disk stays, the save says so, and the design counts as unsaved. Only a refusal over library paths is asked again without them.
- A save's number is never given twice, by a worker started again either, so an answer is about that save or is a refusal.
- A tab closes only once the write under way is over (`TabCtx.writing`), as its worker goes with it.

## A crash
A panic ends the instance: the call throws `CoreLost`, as does every call after, and `onLost` hears it once. The worker posts `coreLost` and ends. The page tells the user plainly, starts a worker, and opens the design it holds, with its companion and paint. The ship is intact; undo starts over. `askedSoFar()` is what was asked of the document since it was opened, kept outside the module (at most 2,000; the content of files up to 32 MiB, past which the oldest stay as their length and hash), and main writes it to `core-failure.json` in the settings folder. Nothing replays it.

When the **page's own** module fails, the worker still has the design and its history: the page restarts its module, asks for the 'whole' state and says so (`TEXT.document.viewRestarted`). After three failures in a minute it stays stopped and says that.

**Out of memory:** an op that would pass `boundary::MEMORY_STOP` (3.5 GiB) is refused first, in words, and nothing is lost: kind `OutOfMemory`, thrown as a `SohError`. Past that check a failed request is a crash.

## Constants
They are TypeScript (`src/api/constants.ts`, `src/api/tables.ts`), so a page can read them before the module is there. `test/api-constants.test.ts` compares them with Rust's.
