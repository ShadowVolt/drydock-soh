# Render Parity Check

The render parity check fails whenever a face in the app's viewport resolves to a different color than the core renderer computes from its paint and texture. The core renderer (`face_colours` in `packages/core-rs/rust/src/render/face_colours.rs`) is the source of truth matching the game designer. Mismatches name the design, part, and face—for example, `lib-8 part 2 face 12: texel viewport [...], core [...]`.

The check is split into two halves.

## State half

For every face, the test inspects the viewport's live material state in JavaScript and compares it against the core:

- Resolved texture (kind and ID, including broken-image fallbacks)
- Stored UV, paint, opacity, and corner glow
- Level-0 texel sampled with `GL_LINEAR` semantics and resulting pre-lighting color
- Texture wrapping, mipmaps, and filtering (library textures matching how the game loads each ID; custom images repeating on both axes)
- Identity UV transform (no unexpected offset, repeat, or rotation)

When WebGL initializes, the smoke test also renders once and verifies that each look material's compiled shader program matches its current configuration—unchanged since compilation and sampling a map if and only if the material has one. Assigning a map without `needsUpdate` leaves a stale program that renders untextured, which state inspection alone would miss.

- **Unit tests:** `packages/app/test/face-parity.test.ts` runs in the fast unit suite over synthetic designs covering all 129 library texture IDs, every hull plate, an out-of-range ID, paint at none/half/full, probe UVs outside `[0, 1]` on both axes, and a broken image (`packages/app/test/helpers/parity-designs.ts`).
- **Smoke tests:** Four `parity:` cases in `packages/app/test/smoke/app.smoke.test.ts` run with every `npm run test:smoke -w @drydock-soh/app`: library coverage (including a `gAMA` 1.0 PNG and a broken image), designer edit lighting (fixed suns and eye ambient), sample ship (`Normandy.SoH` from `SOH_SAMPLES`, default `resources/` — required, failing the test if missing), and **As in Game** room lighting (Bright, Dim, Dark, sunlit, and round surfaces).

To run only the parity smoke cases:

```bash
npm run build -w @drydock-soh/app && npm run test:smoke -w @drydock-soh/app -- parity
```

Because the state half requires no GPU, it runs on Linux as well as Windows.

Faces with non-finite probe UVs or textures held at a reduced mip level on the GPU are excluded and counted in the output. To prevent silent skips from masking regressions, every design must compare at least one face, keep zero faces at reduced mip levels on Windows, and stay at or below its pinned UV-skip ceiling (`UV_CEILING` in the smoke test: `12` on Normandy, `0` everywhere else). Any part drawn by the designer but missing from the viewport fails the test. Faces displaying part-owned pictures (screens, stations, names, flags, and icon parts under the active icon set) are verified like all other faces.

## GPU half

Enable the GPU half explicitly by setting `DRYDOCK_PARITY_GPU=1`:

```bash
DRYDOCK_PARITY_GPU=1 npm run test:smoke -w @drydock-soh/app -- parity
```

It requires WebGL and runs on Windows only. Leave it off for routine smoke checks; turn it on before releases or when modifying viewport shaders, materials, or texture upload logic.

For each design, the GPU half runs two passes:

1. **Pre-lighting pass:** samples a deterministic subset of up to 48 faces—the first face of each distinct look (texture, paint level none/partial/full, glow on/off), followed by faces spread evenly across the remainder. Each face is rendered alone using a copy of its material that samples level 0 at the probe UV, blends paint, and exits before lighting into a small render target centered on the incircle of its largest triangle. The center pixel must match the core's color within `4/255`.
2. **Lit pass:** renders up to `GPU_LIT_PROBES` (`300`) faces at a fixed light factor of `GPU_LIGHT` (`0.25`) to verify lighting combined with self-illumination and glow against the core's lit face color.

Non-opaque texels and translucent faces are excluded (blending shifts the pixel value) and remain covered by the state half. Degenerate faces whose triangles are collinear at GPU precision are replaced with another face of the same look across up to four rounds; any remaining degenerate face is counted. The run fails if zero faces are compared, if fewer pixels return than dispatched (minus degenerate probes), or if the GPU draws nothing for any probe.

## Run time

Measured on Windows:

| Design | State half (faces, time) | GPU half (faces, time) |
|---|---|---|
| Library coverage design | 27, under 1 s | 15, 0.2 s |
| Normandy | 41,117, 1.4–1.6 s | 48, 0.8 s |

The first two `parity:` smoke cases (library coverage and Normandy) add under 14 seconds including app startup: sample ships open as tabs inside one launch, and renderer answers return as a single serialized string (avoiding tens of thousands of IPC objects). That serialization preserves `NaN` and `±Infinity` explicitly—standard JSON turns them into `null`, which comparisons would misread as `0`—and any non-finite value fails verification.
