# `.osmm` Models & `.osma` Animations

How to make the two 3D formats of Drydock Mods, and how they are built inside:

- **`.osmm` (OpenShores Mod Mesh)**: a model. Version 1 is a plain model, version 2 a model with bones.
- **`.osma` (OpenShores Mod Animation)**: one animation, for the standard body every person in the game has, or for a model with bones of your own.

The first part is for people who make things. The [format reference](#format-reference) after it is for people who write tools.

---

## Before You Start

You need:

- [Blender](https://www.blender.org/) (this guide was checked with 5.3) or another program that exports glTF.
- [Node.js](https://nodejs.org/) 18 or later.
- A copy of the `drydock-mods` repository. Open a terminal in its folder: every `node tools/...` line below runs there.
- Drydock, to look at the result in Preview.

Blender and the game agree on directions, so nothing has to be turned:

| In Blender | In the game |
|---|---|
| +X | Right (starboard) |
| +Y | Forward (the bow) |
| +Z | Up |
| 1 m | 3.28 ft. The converter does this for you |

Point the front of your model along **+Y**. Blender's Front view (`Numpad 1`, or **View > Viewpoint > Front**) looks at the back of it then, and that is right.

To work in feet, set **Scene Properties > Units > Unit System** to **Imperial**. This only changes what Blender shows. Leave **Unit Scale** at 1.

---

## A Model

### 1. Model It

- Build it from as many objects as you like. They come out as one model, each in its place.
- Put the spot that should sit at the middle of the ship part at the center of the scene (0, 0, 0).
- All objects share **one** picture. With several materials, bake them into one picture first.
- Open the **UV Editing** workspace and unwrap the model onto that picture (`U` in Edit Mode).
- Limits: 4 MB for each file, 2048 x 2048 pixels for the picture, 200,000 triangles for a whole pack.

In **Shading**, the picture belongs in an **Image Texture** node that runs into **Base Color**. Only the picture's place on the model is converted, no other material setting. Save the picture as a `.png` from the Image Editor: **Image > Save As**.

### 2. Export It

**File > Export > glTF 2.0 (.glb/.gltf)**, then:

| Section | Setting |
|---|---|
| Top | **Format**: glTF Binary (.glb) |
| Include | **Selected Objects**: on, if the scene holds things that don't belong to the model |
| Transform | **+Y Up**: on (it is already) |
| Data > Mesh | **Apply Modifiers**: on. It is off at first, and then mirrors, arrays and bevels are missing |
| Data > Mesh | **UVs** and **Normals**: on (they are already) |
| Data | **Draco Compression** and **Meshopt Compression**: off (they are already) |

### 3. Put It in a Pack

```bash
node tools/osm-sdk.mjs model-pack ./lamp.glb --out ./mylamp --id mylamp --name "My Lamp"
```

This converts the `.glb`, pulls the Base Color `.png` out of it (use `--texture ./lamp.png` to supply one by hand), writes `models.json` and `mod.json` with SHA-256 hashes, validates the pack, and prints the tag and size:

```text
Pack: .../mylamp
Model: lamp, 1.20 x 1.20 x 3.00 ft (X right, Y forward, Z up), 420 triangles
Tag: #osm1-model-mylamp-lamp
```

To add a second model to the same pack, run `model-pack` again pointing `--out` at the same folder (with `--model` if you want a custom model ID). Parts that spin, slide, or swing without bones are nodes of their own in `models.json` with a `motion` block; [Asset Packs](asset-packs.md) lists every field. For a single model that stands still, `models.json` looks like this:

```json
{
  "rigs": [
    {
      "id": "lamp",
      "name": "Lamp",
      "nodes": [
        { "name": "lamp", "mesh": "part.osmm", "texture": "tex.png" }
      ]
    }
  ]
}
```

After any hand edit to `models.json` or a texture, refresh hashes and validate:

```bash
node tools/osm-sdk.mjs build ./mylamp
node tools/osm-sdk.mjs validate ./mylamp
```

### 4. See It in Preview

1. In Drydock, open **Mods Manager > Advanced**. Under **Dev Mod Folders**, add the folder that holds `mylamp`, and click **Validate & Reload All**.
2. In the Mods Manager, turn on **Part Effects**. It draws the models of all model packs (both static and animated).
3. Open a ship, go to **Interior > Furnish > Mods** and place your model.
4. Click **Preview** (or use viewport Play mode with the trigger toggles).

After a change: export from Blender, run `model-pack` again on the same `--out` folder, and click **Validate & Reload All**.

---

## A Model with Bones

### 1. Rig and Animate It

- Add an armature and name its bones. Names may have up to 31 letters, and a rig up to 64 bones and 50,000 triangles.
- Bind the model to it: select the model, then the armature, and press `Ctrl+P` > **With Automatic Weights**. Each point follows up to 4 bones. An object that is parented to one bone (`Ctrl+P` > **Bone**) works too.
- Make each animation an action of its own, in the **Action Editor**. The name of the action becomes the name of the `.osma` file: `swing` becomes `swing.osma`.
- For an animation that repeats, give the last key the same pose as the first.

### 2. Export and Pack It

Export as in [Export It](#2-export-it), and check these as well:

| Section | Setting |
|---|---|
| Data > Armature | **Use Rest Position Armature**: on (it is already) |
| Data | **Skinning**: on (it is already) |
| Animation | on, with **Animation Mode**: Actions (it is already) |

Build the whole model pack in one command (zero C/C++ code and no compiler required):

```bash
# Play the first animation on loop:
node tools/osm-sdk.mjs model-pack ./crane.glb --out ./crane --id crane --name "Crane"

# Or bind specific clips to ship triggers (looping with --clip, one-shot out-and-back with --once):
node tools/osm-sdk.mjs model-pack ./crane.glb --out ./crane --id crane --name "Crane" \
  --clip idle@pwr --once swing@gear
```

This writes `crane.osmm` (version 2), one `.osma` per action, the extracted `.png` texture, `models.json`, and `mod.json` with SHA-256 hashes, then validates the pack and prints the placement tag (`#osm1-model-crane-crane`). An object that isn't on the armature is left out, and the converter names it.

A ready-to-load animated example lives in `examples/samplerig/` (a 3-bone scanner arm with a looping `scan` clip on `pwr` and a one-shot `stow` clip on `gear`).

### 3. Playback Rules & Preview

Model packs with bones are drawn as GPU-skinned actors by **Part Effects** in the game and Preview, and play with the same rules in Drydock's 3D viewport:

- **Triggers:** Of the entries in `clips[]` whose trigger (`always`, `pwr`, `ftl`, `alert`, `gear`, `seat`, `dmg`) is active, the **last** one in the list plays. When none is active, the model holds the first frame of the first clip. Omitting `clips` plays the first clip embedded in each `.osmm` continuously; `"clips": []` holds the rest pose.
- **One-shot (`--once` / `"loop": false`):** Plays forward to its end and holds there while its trigger is on, then runs backward to its start when its trigger turns off. If its trigger is already on when the ship enters view, it starts already at its end.
- **Crossfades:** Transitions between clips blend smoothly over `0.25` s; a fade finishes or reverses cleanly before the next starts.

To see it move, add the pack folder under **Mods Manager > Advanced > Dev Mod Folders**, click **Validate & Reload All**, enable **Part Effects**, place the model from **Interior > Furnish > Mods**, and click **Preview**. (If you need custom animation logic in a C/C++ code mod or an NPC expansion pack instead, use `convert-glb --out ./crane.osmm --anims .` directly.)

---

## A Clip for the Standard Body

People in the game share one set of bones. A clip for it plays on all of them, tall and short.

### 1. Get the Body

```bash
node tools/osm-sdk.mjs standard-body --out ./standard-body.glb
```

In Blender, start from an empty scene and use **File > Import > glTF 2.0 (.glb/.gltf)** with its settings as they are. You get an armature with 17 named bones and a plain figure on it, 6 ft tall, standing with its arms down. It looks along **+Y**; its face and its **right** hand are orange.

Don't rename, move or add bones, and leave the figure as it stands in Edit Mode: standing like this is the pose every clip starts from.

### 2. Pose It

Select the armature, switch to **Pose Mode**, and key your poses with `I` > **Location & Rotation** (**Location** matters for `torso_waist` only).

| Bone | Moves |
|---|---|
| `torso_waist` | The whole body, from the hips. The only bone to move, for sitting or crouching |
| `torso_1`, `torso_2` | The back, then the chest with arms and head |
| `neck_0_0`, `head_0` | Neck and head |
| `arm_p0_left_upper`, `_fore`, `_hand` | Left arm. The same with `right` |
| `leg_p0_left_thigh`, `_calf`, `_foot` | Left leg. The same with `right` |

Name the action after the clip it replaces, for example `idle`. The names are in [Standard Clips](#standard-canonical-clips-013).

### 3. Export and Convert It

Export with the settings of [Export and Convert It](#2-export-and-convert-it), then:

```bash
node tools/osm-sdk.mjs convert-glb ./my-idle.glb --canonical --anims ./myclips
```

- A walk or a run also needs the distance it covers in one round, so that the feet don't slide: `--stride-ft 4.2`.
- A clip that plays once and then holds its last pose needs `--no-loop`.

### 4. See It in Preview

Make a folder `myclips` with the `.osma` file and these two files. `npc-pack.json` says which clip yours replaces:

```json
{ "id": "myclips", "name": "My Clips", "version": "1.0.0", "clips": { "idle": "idle.osma" } }
```

`mod.json`:

```json
{
  "id": "myclips",
  "name": "My Clips",
  "description": "My own idle animation.",
  "version": "1.0.0",
  "api": [1, 3],
  "kind": "assets",
  "pack_type": "npc",
  "displays": [],
  "uses": [],
  "native": null,
  "preview": null,
  "options": [],
  "mixins": [],
  "files": {}
}
```

Run `build` and `validate` on the folder, add it under **Dev Mod Folders**, turn on **Immersive NPCs** in the Mods Manager, open a ship with rooms and click **Preview**. Everybody who stands about now plays your clip. `idle` is the easiest one to check.

---

## A Clip Written by Hand

A short clip can be typed. Save this as `wave.json`:

```json
{
  "fps": 24,
  "loop": true,
  "keys": [
    { "at": 0, "pose": {} },
    { "at": 0.5, "pose": { "arm_p0_right_upper": [0, -120, 0], "arm_p0_right_fore": [0, -30, 0] } },
    { "at": 0.8, "pose": { "arm_p0_right_upper": [0, -120, 0], "arm_p0_right_fore": [0, 20, 0] } },
    { "at": 1.1, "pose": { "arm_p0_right_upper": [0, -120, 0], "arm_p0_right_fore": [0, -30, 0] } },
    { "at": 1.6, "pose": {} }
  ]
}
```

```bash
node tools/osm-sdk.mjs compile-anim ./wave.json --out ./myclips/wave.osma
```

- `at` is the time in seconds. The first key is at 0, and the poses between two keys are filled in.
- A pose lists the bones that differ from standing, each with three angles in degrees: about X, then Y, then Z. A bone you leave out stands.
- To move the hips: `"torso_waist": { "rotDeg": [-20, 0, 0], "pos": [0, 0, -0.5] }`, in feet.

| Angle | Positive turns |
|---|---|
| X (right) | An arm or a leg that hangs down swings forward. The head and the back lean back |
| Y (forward) | An arm or a leg that hangs down swings to the left. The head and the back lean to the right |
| Z (up) | The front turns to the left |

An arm raised straight ahead is `"arm_p0_right_upper": [90, 0, 0]`.

---

## Files and Mods Made Before 2.1.3

| What you have | What changes | What to do |
|---|---|---|
| An `.osmm` with bones from `convert-glb` | It was made lying on its face (the file's Y up was kept), 3.28 times too small, with its picture upside down by today's rule | Convert the `.glb` again, without options |
| An `.osmm` from a `.glb` through an earlier Drydock import | The same, and its objects may sit in the wrong places | Convert the `.glb` again |
| An `.osmm` from ship parts through an earlier Drydock | Its faces look inward | Make it again |
| An `.osmm` with its picture's bottom at `v = 0`, such as those of the kit | Nothing. The picture was upside down in the game and is right now | - |
| A script that runs `convert-glb` on a file already in feet and Z up | The numbers are converted now | Add `--up z --scale 1` |
| A code mod that paints its own pixels for `osm_mesh_create` | `v = 0` is the **bottom** row now. The pixels still start with the top row | Use `1 - v` if you counted from the top |
| `.osma` files | Nothing | - |

Exporting from Blender with **+Y Up** off gives a file that breaks glTF's rule. `--up z` reads it. `--scale` takes the number of feet in one unit of the file: `1` for a file in feet, `0.0833333` for inches.

An `.obj` file says neither its units nor which way is up, and nothing is converted when Drydock reads one. Prefer `.glb`.

---

# Format Reference

All multi-byte integer and floating-point fields in both formats are **little-endian**. Reference encoder/decoder/validator implementations live in `tools/osmm.mjs` and `tools/osma.mjs`, and CLI conversion/compilation commands live in `tools/osm-sdk.mjs`.

---

## Coordinate System, Units & Conventions

- **Units:** feet (`ft`) in local/ship space.
- **Axes:** right-handed Z-up (`+X` right, `+Y` forward, `+Z` up).
- **Winding:** counter-clockwise (`CCW`) front faces.
- **UVs:** `(u, v)` per vertex. **`v = 0` is the bottom of the picture** and `v = 1` its top, as in Blender and in the game itself. glTF counts the other way; the converter turns it. Pictures are separate flat `.png` files (up to `2048 x 2048` / `16 MiB` RGBA). `osm_image_decode` gives their rows top first, `osm_mesh_create` takes them so, and the hosts turn them on upload.
- **Matrices:** all `inv_bind` (`.osmm` v2) and pose (`.osma`) transforms are **row-major 3×4 affine matrices** (`12` `float32` values):
  ```text
  [ m00, m01, m02, tx,
    m10, m11, m12, ty,
    m20, m21, m22, tz ]
  ```
  representing a 4×4 matrix whose bottom row is `[0, 0, 0, 1]`. Every float must be finite (`!NaN`, `!Infinity`).
- **Quaternions:** `rest_rot` in `.osmm` v2 is `[x, y, z, w]` (unit quaternion, identity `[0, 0, 0, 1]`).
- **Flat folder rule:** `.osmm` and `.osma` files inside a mod or asset pack must sit at the pack root with no subdirectories and be listed with their SHA-256 in `mod.json`'s `files` map.

---

## Hard Budgets & Validation Limits

Enforced identically by `tools/osm-sdk.mjs validate`, the OpenShores hook, and Drydock Preview:

| Limit | Value | Scope |
|---|---:|---|
| Max `.osmm` file size | `4 MiB` (`4,194,304` bytes) | Per file |
| Max `.osma` file size | `4 MiB` (`4,194,304` bytes) | Per file |
| Max unpacked pack size | `32 MiB` (`33,554,432` bytes) | Per mod / asset pack |
| Max files per pack | `512` | Per mod / asset pack |
| Max triangles per skeletal `.osmm` v2 rig | `50,000` | Per `.osmm` v2 file |
| Max triangles per pack | `200,000` | Sum across all `.osmm` files in a pack |
| Max joints per `.osmm` v2 rig | `64` (`1..64`) | Per `.osmm` v2 file |
| Max joints per `.osma` clip | `64` (`1..64`) | Per `.osma` file |
| Max clip names embedded in `.osmm` v2 | `64` (`0..64`) | Per `.osmm` v2 file |
| Max frames per `.osma` clip | `65,535` (`1..65535`) | Per `.osma` file |
| Fixed joint name width | `32` bytes (`1..31` UTF-8 bytes + NUL pad) | `.osmm` v2 & `.osma` `joint_mode = 1` |
| Max clip name length | `127` UTF-8 bytes (+ NUL) | `.osmm` v2 `clip_names` |

Trailing bytes, truncated files, non-finite floats, out-of-range indices, or invalid UTF-8 strings are rejected outright.

---

## 1. `.osmm` Binary Mesh Format

Vertex attributes are stored **Structure-of-Arrays (SoA / planar)** rather than interleaved: all positions, then all normals, then all UVs, then triangle indices.

### `.osmm` v1 — Static Mesh

Used for static props (e.g., `prop_datapad.osmm`, `prop_mug.osmm`), rigid `models.json` nodes, and custom meshes passed to `osm_mesh_create`.

| Offset | Size (bytes) | Type | Field | Constraints |
|---:|---:|---|---|---|
| `0` | `4` | `char[4]` | `magic` | Exact ASCII `"OSMM"` (`4F 53 4D 4D`) |
| `4` | `4` | `uint32` | `version` | `1` |
| `8` | `4` | `uint32` | `vertex_count` (`V`) | `>= 1` |
| `12` | `4` | `uint32` | `index_count` (`I`) | `>= 3`, `I % 3 == 0`, `I / 3 <= 200,000` |
| `16` | `V * 12` | `float32[V * 3]` | `positions` | Finite `(x, y, z)` in feet |
| `16 + V * 12` | `V * 12` | `float32[V * 3]` | `normals` | Finite `(nx, ny, nz)` |
| `16 + V * 24` | `V * 8` | `float32[V * 2]` | `uvs` | Finite `(u, v)` |
| `16 + V * 32` | `I * 4` | `uint32[I]` | `indices` | Each `< V`; 3 indices per triangle |

Exact total file size:

```text
size_v1 = 16 + V * 32 + I * 4
```

### `.osmm` v2 — Skeletal Rig (API 1.3)

Used for custom GPU-skinned characters and articulated rigs (e.g., `rig_service_droid.osmm`, or the `custom_rig_file` of `osm_archetype_from_species`).

#### Header (24 bytes)

| Offset | Size (bytes) | Type | Field | Constraints |
|---:|---:|---|---|---|
| `0` | `4` | `char[4]` | `magic` | Exact ASCII `"OSMM"` (`4F 53 4D 4D`) |
| `4` | `4` | `uint32` | `version` | `2` |
| `8` | `4` | `uint32` | `vertex_count` (`V`) | `>= 1` |
| `12` | `4` | `uint32` | `index_count` (`I`) | `>= 3`, `I % 3 == 0`, `I / 3 <= 50,000` |
| `16` | `4` | `uint32` | `joint_count` (`J`) | `1..64` |
| `20` | `4` | `uint32` | `clip_count` (`C`) | `0..64` |

#### Body (immediately after byte 24)

| Section | Size (bytes) | Layout | Constraints |
|---|---:|---|---|
| `positions` | `V * 12` | `float32[V * 3]` | Finite `(x, y, z)` |
| `normals` | `V * 12` | `float32[V * 3]` | Finite `(nx, ny, nz)` |
| `uvs` | `V * 8` | `float32[V * 2]` | Finite `(u, v)` |
| `indices` | `I * 4` | `uint32[I]` | Each `< V` |
| `bone_idx` | `V * 4` | `uint8[V * 4]` | Up to 4 joint indices per vertex; every index `< J` |
| `bone_wt` | `V * 4` | `uint8[V * 4]` | 4 quantized weights per vertex; **must sum strictly to `255`** for every vertex |
| `joints` | `J * 124` | `Joint[J]` | Fixed 124-byte joint records (table below) |
| `clip_names` | variable | `C` NUL-terminated UTF-8 strings | Each `1..127` bytes (excluding NUL); matching `.osma` stem names |

#### Joint Record (`124` bytes per joint)

| Rel. Offset | Size | Type | Field | Constraints |
|---:|---:|---|---|---|
| `0` | `32` | `char[32]` | `name` | Non-empty UTF-8 (`1..31` bytes), NUL-terminated, all remaining pad bytes must be `0x00` |
| `32` | `2` | `int16` | `parent_index` | `-1` for a root joint, otherwise `0 <= parent_index < j` (**topologically ordered**, no cycles) |
| `34` | `2` | `int16` | `reserved` | Must be `0` |
| `36` | `48` | `float32[12]` | `inv_bind` | Finite row-major 3×4 inverse bind matrix |
| `84` | `12` | `float32[3]` | `rest_pos` | Finite local rest translation `[x, y, z]` |
| `96` | `16` | `float32[4]` | `rest_rot` | Finite local rest quaternion `[x, y, z, w]` |
| `112` | `12` | `float32[3]` | `rest_scale` | Finite local rest scale `[sx, sy, sz]` |

#### Hierarchical Skinning Formula

Because joints are guaranteed to be topologically sorted (`parent_index < j`), both runtimes evaluate the skeleton in a single forward pass:

```text
for j in 0 .. J-1:
  local[j] = pose_from_clip(j) if animated else TRS(rest_pos[j], rest_rot[j], rest_scale[j])
  world[j] = local[j]                           if parent_index[j] == -1
           = world[parent_index[j]] * local[j]  otherwise
  skin[j]  = world[j] * inv_bind[j]
```

Each vertex is skinned by blending up to 4 matrices using `w_k = bone_wt[v * 4 + k] / 255.0`:

```text
p_skinned = sum_{k=0..3} w_k * (skin[bone_idx[v*4+k]] * vec4(p, 1))
n_skinned = normalize(sum_{k=0..3} w_k * (mat3(skin[bone_idx[v*4+k]]) * n))
```

---

## 2. `.osma` Binary Animation Format

Keyframed skeletal animation clip (`v1`, API 1.3). Also summarized in `api/osma.md`.

### Header (24 bytes)

| Offset | Size | Type | Field | Constraints |
|---:|---:|---|---|---|
| `0` | `4` | `char[4]` | `magic` | Exact ASCII `"OSMA"` (`4F 53 4D 41`) |
| `4` | `2` | `uint16` | `version` | Must be `1` |
| `6` | `2` | `uint16` | `flags` | Must be `0` in v1 |
| `8` | `4` | `float32` | `fps` | Finite playback rate `> 0` |
| `12` | `2` | `uint16` | `frames` (`F`) | `1..65535` |
| `14` | `1` | `uint8` | `loop` | `1` = continuous wrap-around loop, `0` = one-shot (clamps at last frame) |
| `15` | `1` | `uint8` | `joint_mode` | `0` = canonical `DpBody` bone slots; `1` = named `.osmm` v2 rig joints |
| `16` | `4` | `float32` | `stride_ft` | Finite `>= 0`; ground travel distance in feet per loop (`0` for in-place clips) |
| `20` | `2` | `uint16` | `joint_count` (`J`) | `1..64` |
| `22` | `2` | `uint16` | `reserved` | Must be `0` |

### Joint Table (offset `24`)

- **`joint_mode == 0` (Canonical `DpBody`):** `J` bytes (`uint8[J]`), each holding a canonical bone slot index (`0..60`, see table below). Used for procedural DNA3 species figures across all archetypes.
- **`joint_mode == 1` (Named Rig Joints):** `J * 32` bytes (`char[32][J]`), each a non-empty UTF-8 joint name (`1..31` bytes) NUL-terminated and strictly zero-padded to 32 bytes. Matched by exact name against the target `.osmm` v2 rig's `joints[].name`. Joints not present in the clip keep their `.osmm` v2 rest pose.

### Frame Pose Stream

Immediately after the joint table, stored **frame-major, then joint-major**:

```text
float32 poses[F][J][12]   // F * J * 48 bytes
```

Each entry is a finite row-major 3x4 affine matrix. What it means depends on the mode:

- **`joint_mode == 1`:** the joint in its parent joint (`local[j]` in the skinning formula above), its whole place, not a change from rest.
- **`joint_mode == 0`:** the **change from the standing pose**, in the axes of the body (X right, Y forward, Z up). Identity means standing. The rotation turns about the slot's own joint, and everything that hangs on it follows. See [Canonical Slots](#3-canonical-dpbody-bone-slots-joint_mode--0).

Preview splits neighboring frames into position, rotation and scale and blends those (rotations by slerp). The hook bakes up to 256 poses per clip for custom rigs (16 for canonical character clips) and blends matrices between them.

Exact total file size:

- `joint_mode == 0`: `24 + J + F * J * 48`
- `joint_mode == 1`: `24 + J * 32 + F * J * 48`

### Playback Phase & Looping

- For `loop == 1`, normalized phase `p` wraps modulo `1.0`, interpolating cleanly from frame `F - 1` back to frame `0`.
- For `loop == 0`, normalized phase `p` clamps to `[0, 1]`, mapping `0.0` → frame `0` and `1.0` → frame `F - 1`.
- Setting `stride_ft > 0` on locomotion clips (`walk`, `run`, `carry`) lets mods synchronize animation playback speed to actor ground velocity (`cycles_per_sec = speed_ft_s / stride_ft`) to prevent foot sliding.

---

## 3. Canonical `DpBody` Bone Slots (`joint_mode = 0`)

Vanilla DNA3 figures expose **61** canonical bone slots (`0..60`), documented in `kit/immersive-npcs/assets/retarget.json`:

| Slot Range | Bone Names | Notes |
|---:|---|---|
| `0..6` | `torso_waist`, `torso_1` .. `torso_6` | Spine chain (`0` = waist/root) |
| `7` | `head_0` | Primary head (receives additive head aim) |
| `8..11` | `neck_0_0` .. `neck_0_3` | Primary neck (`8` receives 25% pitch share of head aim) |
| `12` | `head_1` | Secondary head (multi-headed species) |
| `13..16` | `neck_1_0` .. `neck_1_3` | Secondary neck |
| `17..22` | `tail_0` .. `tail_5` | Tail chain |
| `23..25` | `arm_p0_left_hand`, `arm_p0_left_fore`, `arm_p0_left_upper` | Primary left arm |
| `26..28` | `arm_p0_right_hand`, `arm_p0_right_fore`, `arm_p0_right_upper` | Primary right arm (`26` = dominant hand prop socket) |
| `29..34` | `arm_p1_left_{hand,fore,upper}`, `arm_p1_right_{hand,fore,upper}` | Secondary arm pair / wings |
| `35..40` | `arm_p2_left_{hand,fore,upper}`, `arm_p2_right_{hand,fore,upper}` | Tertiary arm pair |
| `41..46` | `leg_p0_left_{foot,calf,thigh}`, `leg_p0_right_{foot,calf,thigh}` | Primary legs (bipeds; front legs on quadrupeds/hexapods) |
| `47..52` | `leg_p1_left_{foot,calf,thigh}`, `leg_p1_right_{foot,calf,thigh}` | Secondary legs (rear legs on quadrupeds/hexapods) |
| `53..58` | `leg_p2_left_{foot,calf,thigh}`, `leg_p2_right_{foot,calf,thigh}` | Tertiary legs (middle legs on hexapods) |
| `59..60` | `jaw_0`, `jaw_1` | Primary & secondary jaws |

### Slots the Players Read

Both players read 18 slots and work out the rest of a figure from them. A slot that isn't listed can be in a file, but does nothing.

| Slot | Turns about | Follows |
|---|---|---|
| `0` | The hips. Moves the whole figure (despite its name, not the waist) | - |
| `1`, then `2` | The hips, then the middle between hips and head | `0`, `1` |
| `9`, then `8` | The base of the neck, both | `2`, `9` |
| `7` | The head | `8` |
| `25`, `24`, `23` / `28`, `27`, `26` | Shoulder, elbow, wrist | `2`, then each other |
| `43`, `42`, `41` / `46`, `45`, `44` | Hip joint, knee, ankle | `0`, then each other |

With `T` for a move and `p` for the slot's joint in the standing figure: `world[slot] = world[followed] * T(p) * pose[slot] * T(-p)`.

- **Travel of slot `0`** is in feet for a figure whose hips are **2.86 ft** up. Players multiply it by `hip height / 2.86` (held between 0.15 and 2.5) and stop it before the figure sinks into the floor. `convert-glb --canonical` measures the hips of your armature and stores the travel to fit.
- **Travel of slots `1` and `2`** is ignored. That of the other slots is applied as it is, in feet; a normal clip has none.
- **Scale** isn't meant to be used. Most slots drop it.
- **Other bodies:** the back turns less on figures that don't stand upright. Second and third arm pairs follow the first at 55%, wings stay folded, and with four or more legs only the swing of slot `43` counts.

### Standard Canonical Clips (`0..13`)

`immersive-npcs` and `"npc"` expansion packs recognize 14 standard clip names (all `joint_mode = 0` for DNA3 species):

`idle`, `walk`, `run`, `sit`, `sit_eat`, `work_console`, `work_kneel`, `talk_gesture`, `talk_nod`, `salute`, `brace`, `sleep`, `carry`, `cower`.

---

## 4. Command Line

### `model-pack`

```bash
node tools/osm-sdk.mjs model-pack <in.glb|.gltf> [--out <dir>] [--id <pack>] [--name <title>] [--model <rig_id>]
  [--clip <name[@trigger]> ...] [--once <name[@trigger]> ...] [--texture <file.png>] [--fps <n>] [--up y|z] [--scale <ft>]
```

Builds a complete, validated `models` asset pack (or adds/updates a model in an existing pack folder): converts the `.glb` to `.osmm` v1 or v2 plus `.osma` clips, extracts the embedded `.png` texture (unless `--texture` is given), writes `models.json` and `mod.json` with SHA-256 hashes, runs `validate`, and prints the placement tag. Adding a second model whose action name collides with an existing clip prefixes it automatically (`<rig_id>_<clip>`).

### `convert-glb`

```bash
node tools/osm-sdk.mjs convert-glb <in.glb|.gltf> --out <out.osmm> [--anims <dir>] [--static]
node tools/osm-sdk.mjs convert-glb <in.glb|.gltf> --canonical [--anims <dir>]
```

| Option | Meaning | Without it |
|---|---|---|
| `--out` | The `.osmm` to write: version 2 for a model with a skin, otherwise version 1 | Needed, except with `--canonical` |
| `--anims` | Folder for the `.osma` files | Beside `--out`, or beside the `.glb` |
| `--static` | Version 1 even with a skin: the model as it rests | - |
| `--canonical` | Only clips, for the standard body (`joint_mode = 0`). Bones are found by name | - |
| `--fps` | Poses a second | `30` |
| `--no-loop` | The clip plays once and holds its last pose | Loops |
| `--stride-ft` | Ground covered in one round, in feet | `0` |
| `--up` | The axis of the file that points up, `y` or `z` | `y`, glTF's rule |
| `--scale` | Feet in one unit of the file | `3.28084`, glTF's meter |

- Places become feet with X right, Y forward and Z up; `v` is turned to count from the bottom.
- Every object of the scene is taken with its place, turn and size. Mirrored objects keep their faces outward. Missing normals are made, one for each face.
- The UV map is the one the material's Base Color picture uses.
- An armature that is itself moved, turned or scaled is worked into its root bones.
- Clips start at the first key. A looping clip that ends on its first pose loses that last pose, so the loop has no hitch.
- With `--canonical`, each bone's change from its rest pose is computed in the axes of the body. How the bones lie at rest doesn't matter; that they stand as the standard body stands does. Bones that never move aren't stored.

### `standard-body`

`node tools/osm-sdk.mjs standard-body --out <out.glb>` writes the armature and figure of [A Clip for the Standard Body](#a-clip-for-the-standard-body).

### `compile-anim`

`node tools/osm-sdk.mjs compile-anim <in.json> --out <out.osma>`

| Field | Meaning |
|---|---|
| `fps` | Poses a second, more than 0 |
| `loop` | `true` unless given |
| `strideFt` | `0` unless given |
| `jointMode` | `0` (standard body) unless given, or `1` |
| `keys` | `[{ "at": seconds, "pose": { "<bone>": <pose> } }]`. The poses between keys are filled in, slow at both ends |
| `joints`, `poses` | Instead of `keys`: the bones by name or slot, and `poses[frame][bone]`, every frame written out |

A `<pose>` is `[x, y, z]` in degrees, or an object of `rotDeg` or `rotQuat` (`[x, y, z, w]`), `pos` in feet and `scale`. In `poses` it can also be the 12 numbers of the matrix. The turns are made about X, then Y, then Z, each about an axis that stays put. With `jointMode` 1 every pose needs `pos`, the joint's place in its parent.

### Programmatic JavaScript API (`tools/osmm.mjs` & `tools/osma.mjs`)

For build scripts and generators, import the codecs directly:

```js
import { encodeOsmmV1, encodeOsmmV2, decodeOsmm, validateOsmm, normalizeWeights4 } from './tools/osmm.mjs';
import { encodeOsma, decodeOsma, validateOsma } from './tools/osma.mjs';
```

### Validating a Pack

Run both after every change to an `.osmm` or `.osma` file. `build` refreshes the SHA-256 hashes in `mod.json`:

```bash
node tools/osm-sdk.mjs build ./my-pack
node tools/osm-sdk.mjs validate ./my-pack
```

---

## 5. Where the Files Go

- **Model packs (`models.json`):** `.osmm` **version 1** (static, moved by node `motion`) or **version 2** (with bones, animated by `.osma` clips listed in `clips[]` or the first clip embedded in the `.osmm`), plus `.png` textures (`"texture": "turret.png"`, or `<mesh>.png` by default for version 2). Place them on ships with `#osm1-model-<pack>-<id>[-t<trigger>]`. Played by **Part Effects** and Drydock's viewport. See [Asset Packs](asset-packs.md).
- **NPC Expansion Packs (`npc-pack.json`):** Supply custom `.osma` overrides under `clips`, custom `.osmm` v2 character/droid rigs under `rigs[]`, and static `.osmm` v1 handheld props under `props[]`. See [Asset Packs](asset-packs.md) and `api/npc.schema.json`.
- **C/C++ Code Mods (`api/osm.h`):**
  - Static meshes & handheld props: load `.osmm` v1 vertex/index streams into `osm_mesh_create(...)`, draw with `osm_draw_mesh(...)` or attach to an actor's dominant hand via `OsmActorInstance.prop_mesh`.
  - Models with bones: name the `.osmm` version 2 in `custom_rig_file` (and its pack in `custom_pack_id`, empty for the mod's own files) of the `OsmArchetypeDesc` given to `osm_archetype_from_species(...)`. Its texture is `outfit_tex_file` (from `outfit_pack_id`, or `custom_pack_id` when empty), or the `<rig>.png` of the same name when `outfit_tex_file` is empty.
  - Animation clips: `osm_clip_load(pack_id, file)`, with the handle it returns in `OsmActorInstance.clip_a` / `clip_b` (`0` = rest pose). See [OSM API 1.3 Reference](osm-api.md).
