# Render parity check

The parity check fails when a face in the app's View shows a different color from the one core's renderer gives it from its paint and texture. Core's color is the reference: it follows the game's designer (`face_colours` in `packages/core-rs/rust/src/render/face_colours.rs`). A mismatch names the design, the part and the face, for example `lib-8 part 2 face 12: texel viewport [...], core [...]`.

It has two halves.

## State half

For each face, the View's own state is read in JavaScript and compared with core's: which texture it draws (by kind and id, a broken image's fallback included), the stored UV, the paint, opacity and glow, the texel read the way GL_LINEAR reads level 0, the color before lighting, and the texture's wrap, mipmaps and filter (a library texture's as the game loads that id, a custom image's repeating both ways) and that nothing moves its UVs (offset, repeat or rotation). It needs no GPU, so it runs on the Linux machine too.

Where WebGL started, the smoke also draws the view once and checks that each look material's compiled program is the material as it is now: unchanged since it was built, and sampling a map exactly when the material has one. A map set without `needsUpdate` leaves a program that draws the face untextured, which neither reading of the material's state would see.

- Unit tests: `packages/app/test/face-parity.test.ts` (in the fast group), on designs built to cover all 129 library ids, every hull plate, an id past the end, paint at none, half and full, probe UVs outside 0 to 1 both ways and a broken image (`packages/app/test/helpers/parity-designs.ts`).
- Smoke: the two `parity:` cases in `packages/app/test/smoke/app.smoke.test.ts`, run by every `npm run test:smoke -w @drydock-soh/app`. One opens a design built to cover the library (with an image tagged `gAMA` 1.0 and a broken image); the other opens sample ships from `SOH_SAMPLES` (default `resources/`), skipping any that is missing with a line saying so.

To run only these: `npm run build -w @drydock-soh/app && npm run test:smoke -w @drydock-soh/app -- -t "parity"`.

Faces left out, with counts printed: faces whose probe UV isn't finite, and faces whose texture the GPU holds at a reduced mip level.

So a run can't pass by leaving everything out, each design must compare at least one face, hold no face at a reduced level on Windows, and skip no more faces for their UV than its pinned count (`UV_CEILING` in the smoke: 12 on Normandy, 0 elsewhere). Any part the designer draws and the View doesn't fails the run. Faces drawn from a part's own picture (screens, stations, names, flags, icon parts in the chosen icon set) are compared like any other.

## GPU half

This half runs only when you ask for it. Set `DRYDOCK_PARITY_GPU=1` to add it to the same `parity:` cases:

`DRYDOCK_PARITY_GPU=1 npm run test:smoke -w @drydock-soh/app -- -t "parity"`

It needs WebGL, so it runs on Windows, not on the Linux machine. The closing pass of a plan and a release check turn it on; everyday smoke runs and per-task runs leave it off.

It draws a small fixed set of faces per design (48 at most): the first face of each look (texture, paint none, some or full, glow or not), then faces spread evenly through the rest. The same design gives the same set each run. Each face is drawn alone with a copy of its own material that reads the texture at level 0 at the probe UV, mixes the paint and stops before any lighting, into a small render target framed on the inner circle of its roomiest triangle, and the pixel at that circle's center is compared with core's color (within 4/255). Faces whose texel isn't fully opaque, and see-through faces, are left out (blending would move the color); the state half covers them. A face whose every triangle is truly degenerate (three corners in a line to the GPU's precision) is replaced by another face of the same look in the next round, up to four rounds; with no other face of its look, or in the last round, it is counted as degenerate. A run that compares no face, or reads fewer colors than it sent less the degenerate probes, fails; so does any probe the GPU drew nothing for.

## Run time

Measured on the main Windows machine:

| Design | State half: faces compared, time | GPU half: faces, time |
|---|---|---|
| Library cover design | 27, under 1 s | 15, 0.2 s |
| Normandy | 41,117, 1.4 to 1.6 s | 48, 0.8 s |

The two `parity:` cases take less than 14 s of a smoke run, app launches included: the samples open as tabs of one launch, and the page's answers come back as one string (passed as tens of thousands of objects, they took most of the time). That string keeps NaN and the infinities as themselves, since plain JSON would turn them into null and a comparison would read null as 0; any value that isn't a finite number fails the comparison.
