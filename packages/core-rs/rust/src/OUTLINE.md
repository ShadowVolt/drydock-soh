# The outline: read this first

Every file still to come (`planned.rs`) has its types, its functions with their signatures, and its ops. The bodies are `later!("4A-2", "pushPull")`: they refuse by name. (The last of them is filled in, and the macro is gone: 2026-12-22.) You fill them in. Your signatures are what seven others call, so don't change one; a wrong one goes to the controller at once.

What is left out, and where it went: `OUTLINE_LEFT.md`.

A file is done when it has no `later!`, no `#![allow(unused)]` and no first line `Not ported yet`, and is in the list of `planned.rs` if it brings edits (test/registers.test.ts). What only your file needs is yours to add, private.

## From TypeScript to Rust
| TypeScript | Rust |
|---|---|
| `number` | `f64`, counts too. `u32` for a face, triangle, corner, point or island number; `u8` for a slot and a part's type; `u16` for a commodity (module) and a library texture. `f32` only where the original rounds to it |
| a part's id, a state | `PartId`, `StateId` |
| `T \| null`, `x?: T` | `Option<T>`. `x?: T \| null` is `Option<Option<T>>`: None left out, `Some(None)` null |
| an options object | a struct, `Default` when every field may be left out, passed as `&T`. A function's own defaults are in its doc line |
| a set of names | an enum by `named!` (given.rs), with `name()` and `from_name()` |
| a union with a tag | an enum with fields |
| a thrown refusal | `Result<_, SohError>`. Everything that can reach a `throw` has it |
| a refusal another tool catches (Thin, SliverRefusal, ...) | `Result<_, Stop>` (build/hull/refusal.rs). `?` goes both ways; to catch, match `Stop::Caught(c)` |
| `Face[]` | `&Arc<Mesh>` in, `Arc<Mesh>` out. `Face` is `FaceOf` (mesh and number) in, `MeshFace` when held; a set or map of faces is of their numbers |
| `Vertex` | the mesh and a corner's number; its `extra` alone is the trailer's bytes |
| UVs a face, by triangle | `Vec<[Vec2; 3]>` |
| `Map`, `Set` | `JsMap`, `JsSet` (js/map.rs), walked in the order put in. `HashMap` only where nobody walks it. An object with whole numbers for keys is walked ascending: `BTreeMap`, `ByPart`, `IdMap` |
| a record of the companion | `Rec`, `IdMap` |
| a callback | `&mut dyn FnMut`. In an options struct a boxed `dyn Fn + 'a` |
| a generator | `on_step`, called where the original yields; false stops the work with `given::stopped()` |
| a constant | a constant. One that has to be worked out, or a table, is a function: keep it in a `OnceLock` |
| `colour`, `centre` | `color`, `center`. Text the user sees and names in files stay as they are |

Two types with one name in different layers come in under the layer's name (`CompanionAxis`, `TypesSketch`).

## What borrows, what owns
- `&Arc<Design>`, `&Arc<Companion>`, `&Arc<Mesh>` everywhere, so handing one on or giving the same one back costs nothing. **When nothing changes, give back the same `Arc`.** The TypeScript core tells "unchanged" by `===`, and so do undo and the memos.
- A part is `&Arc<Part>` in and `Arc<Part>` out, new ones too; what is ported already takes `&Part`, which an `&Arc<Part>` becomes by itself.
- Parts: `d.parts.iter()`, `.held(id)`, `.index().of_type(ty)`. No pass over every part for each door, room or hull. A list made from another by `after` or `with_replaced`, never `new`.
- Faces: `for f in 0..m.faces() { for [a, b, c] in pos.tris_of(m.tris(f)) { .. } }`, with `let pos = m.shape.pos.view()` taken once before the loop. New meshes only through `MeshBuilder` or `Columns`, with `finish(Some(source))`, so equal columns are shared. No `Vec` a corner, a triangle or a face.
- Hints: `copy_face` keeps a face's hint, a new face has none. Keep it only where the original calls `copyFaceHint` or `setFaceHint`, or keeps the face object.

## Memos
A `OnceLock` field (or a small keyed list) on the smallest thing the answer depends on: `ShapeMemo` for positions and faces, `MeshMemo` with normals, UVs or attributes, then `StateMemo`, `PartMemo`, `ListMemo`, `DesignMemo`; `HeaderMemo`, `PngMemo`. Add your field at the end of the struct with your unit in its comment; that is the one edit you make in a file that isn't yours. A memo never holds the `Arc` it sits on. `RecentCache` is one of these, so it has no port.

## One home for each small helper
| What | Where |
|---|---|
| vectors, boxes, clamp, areas, comparing bytes | `vec3.rs`. Another file may not define one (test/one-vector-module.test.ts). `Vec2`, `Bounds {min, max}`, `Segment {a, b}`, `Moved {from, to}` too |
| lengths and unit vectors | `length` is the square root (geometry/vec.ts, also imported as `len`), `length_hypot` is `Math.hypot`; `unit_div*` divides by the length, `unit_recip*` multiplies by 1 over it. **Look at which one your file's `unit` and `len` are**: the last bit differs. At zero length: `unit_div_over(a, l, 0.0).unwrap_or([0.0; 3])` |
| matrices | `model/mat4.rs` |
| tolerances | `FUZZ` in geometry/rasterise.rs, `SNAP_FT` in build/hull/kernel.rs, `PLANE_FT` in regions.rs, `SLIVER_ALTITUDE_FT` in checks/diagnostics_shape.rs |
| rings, regions, welding, edges | build/hull/kernel.rs (`EdgeUses`), regions.rs, quads.rs; the mesh's kept view is `welded_view` |
| `auto` or a number, an axis or a direction, one or all, a or b, `plural` | `given.rs` |
| sorting | `f64`: `js::jsstr::cmp_default_sort_f64` for a bare `sort()`; with a comparer, `sort_by` (stable, as JavaScript's). Text: `cmp_utf16` |
| number text, `Math.round`, `max`, `min` | `js/jsnum.rs`; sin to pow and `hypot` only by `js/jsmath.rs`. Never `f64::max`, `mul_add` or `powi` |
| images | `texture/image.rs` `Image`; a silhouette's bits are geometry/fill.rs `Bits` |

## An op
An op is a struct with its arguments as fields, `Op` for its code, and its maker in `register`. All 148 have theirs; `outlined` becomes `add` when you have ported the op, which is what puts it in the harness's recorded sessions. The row in `model/op_table.rs` says how each argument is checked first; its type is the field's.

```rust
pub struct Inset { pub id: PartId, pub region: FaceSelector, pub opts: InsetOptions }
makers.outlined("inset", |a, _| Ok(Arc::new(Inset { id: a.id(0)?, region: a.typed(1, "region")?, opts: a.typed(2, "opts")? })));

fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
    let d = before.design();
    // .. the work, on `d` ..
    let (design, told) = replace_geometry(d, self.id, &faces, &ReplaceGeometryOpts::default())?;
    Ok(Made::new(design, told.with_notes(notes)).moving(motions).recording(|c, d| follow(&c, d, self.id)))
}
```
- **Reading.** `a.typed` calls the type's `FromValue`, which refuses in the original's words. The original's `insetOptions(opts: unknown, what)` and `checkX` take the caller's `Value` and are for that reader; `run` has the checked struct. Checks that need the design stay in `run`.
- **An op that builds on another** calls that one's function on the design (`add_part(d, ..)`, `replace_geometry(d, ..)`), never its struct. Those there are have the op's name in snake_case beside it.
- `recording` closes over what the design half found; nothing is kept in the op. The runner drops removed parts' entries, carries overlays and UV marks and names the changed sections (model/edit.rs): don't do it again.
- An edit of the companion alone is a variant of `CompanionEdit` (companion/index.rs).

## Settled, and why
- `index.ts` files with code of their own are `index.rs` beside their folder's `mod.rs`.
- `ScreenStyle` is a trait, since there are two styles; nothing else is one.
- What a TypeScript object did by functions it carried is methods or plain data here (`OutlineFont`, `Triangulated.fixed`).
- Ops that lived in api/index.ts: `duplicateLinked` is in model/symmetry_follow.rs, `withSymmetry` and `withLinked` in build/hull/symmetry.rs, the UV marks' follow in build/hull/overlay_follow.rs.
- Structs may get private fields and `pub(crate)` helpers. A public field added at the end is fine if the struct is made only in your file.
