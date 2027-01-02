# Asset Packs

Data-only asset packs let creators customize ship computer voices, bridge klaxons, rigged 3D models, and interactive displays **with zero C/C++ code**.

Every asset pack uses this `mod.json` baseline:

```json
{
  "kind": "assets",
  "pack_type": "voice | klaxon | models | displays | npc",
  "default_enabled": true,
  "displays": [],
  "uses": [],
  "native": null,
  "preview": null,
  "options": [],
  "mixins": [],
  "files": { "...": "<sha256>" }
}
```

Asset packs cannot declare `objects[]` or `behaviors[]`. Drydock's `ModFeatureRegistry` automatically exposes installed `models` rigs and `displays` kinds inside Furnish › `Mods`, Model `Add → Mod Object…`, Surface tools, and the Inspector.

---

## 1. Voice Packs (`voice.json`)

Schema: `api/voice.schema.json`.

Maps canonical ship computer events to arrays of `1`–`16` `.ogg` or `.wav` clip filenames (randomized variants per event). Hard limits: **`4 MiB` per clip**, **`32 MiB` per pack**, **`512` files max**.

All **19** supported voice events:

| Group | Event Keys |
|---|---|
| Alerts | `alert_red`, `alert_yellow`, `alert_green` |
| Combat & Shields | `missile_incoming`, `shields_half`, `shields_low`, `shields_down` |
| Hull & Systems | `hull_75`, `hull_50`, `hull_25`, `hull_10`, `system_damaged`, `system_lost` |
| Resources | `power_low`, `fuel_low`, `life_support_low` |
| FTL | `ftl_charging`, `ftl_ready`, `ftl_engaged` |

Example `voice.json`:

```json
{
  "alert_red": ["red_1.ogg", "red_2.ogg"],
  "shields_down": ["shields_down.ogg"],
  "ftl_engaged": ["jump.ogg"]
}
```

---

## 2. Klaxon Packs (`klaxon.json`)

Schema: `api/klaxon.schema.json`.

Maps bridge alarm and SFX events to arrays of `1`–`16` `.ogg` or `.wav` filenames. Hard limits: **`4 MiB` per clip**, **`32 MiB` per pack**, **`512` files max**.

All **7** supported klaxon events:

- `klaxon_red` — red alert horn (looped while alert holds)
- `klaxon_yellow` — yellow alert pulse
- `klaxon_chime` — restrained yellow alert chime
- `alert_green` — all-clear chime
- `missile_incoming` — incoming ordnance warning
- `explosion` — impact/console explosion bang
- `plasma_crackle` — damaged conduit electrical crackle (loopable)

To generate clean-room procedural default `.wav` clips for testing, run:

```bash
node tools/synth-audio.mjs build/audio
```

---

## 3. 3D Model Rig Packs (`models.json`)

Schema: `api/models.schema.json`.

- **Pack ID:** no hyphens (`^[a-z][a-z0-9]{1,39}$`).
- **Rig ID (`rigs[].id`):** no hyphens (`^[a-z][a-z0-9_]{0,31}$`).
- **Hard budgets:** max **`64` rigs**, max **`64` nodes per rig**, max **`64` joints** and **`50,000` triangles** per skeletal `.osmm` v2 rig, max **`200,000` triangles** per pack, max **`32 MiB` unpacked** per pack, max **`4 MiB` per file**, max **`512` files**.

Each rig supports an optional `clips` array (max `64` entries) for skeletal `.osmm` v2 nodes. Each entry is either a clip stem string (`"scan"`) or an object `{ name, trigger, speed, loop }`:

- `name`: `.osma` stem without extension (`^[a-z0-9][a-z0-9_.-]{0,63}$`)
- `trigger`: optional `"always"` (default), `"pwr"`, `"ftl"`, `"alert"`, `"gear"`, `"seat"`, or `"dmg"`
- `speed`: optional playback speed multiplier (`> 0`..`100`, default `1`)
- `loop`: optional boolean (`false` plays once, holds its end, and runs backward when its trigger goes off; omitted uses the `.osma` file's loop flag)

**Playback rules (Part Effects, Preview, and Drydock viewport):** Of the clips whose trigger is active, the **last** in `clips[]` plays; when none is active, the rig holds frame 0 of the first clip. Omitting `clips` plays the first embedded clip of each `.osmm` continuously; `"clips": []` holds the rest pose. A one-shot clip whose trigger is already active at first sight starts at its end. Clip transitions crossfade smoothly over `0.25` s.

Each rig node supports:

| Field | Description |
|---|---|
| `name`, `parent` | Node identifier (`^[A-Za-z0-9_-]{1,32}$`) and optional parent node name |
| `mesh` | Optional `.osmm` v1 (static) or `.osmm` v2 (skeletal) mesh filename |
| `texture` | Optional `.png` texture filename (decoded via `osm_image_decode`, max `2048 × 2048` / `16 MiB` RGBA; for v2 rigs, defaults to `<mesh>.png` when omitted; falls back to untextured if invalid) |
| `emissive` | Optional self-illumination (`0`..`4`) |
| `double_sided` | Optional boolean |
| `offset` | Optional `[x, y, z]` local offset in feet |
| `pivot` | Per-node motion pivot: `"c"` (AABB center), `"lo"` (AABB min along axis), or `"hi"` (AABB max along axis) |
| `motion` | Optional `{ kind, axis, speed, range, trigger }` (`none` \| `spin` \| `slide` \| `hinge` \| `bob` \| `pulse`). For `spin`, `speed` is **10 degrees/second per 1** (`9` = 90 deg/s); for other motions, `speed` is cycles/second. `slide` and `hinge` with a non-`"always"` trigger deploy smoothly out and retract back when the trigger turns off. Combined with the rig tag's `-t<trigger>` |
| `light` | Optional `{ color, range_ft, behavior, cone_deg }` attached to the transformed node |

### `.osmm` Mesh & `.osma` Animation Formats

How to make both in Blender, step by step, and the complete reference: **[`.osmm` Models & `.osma` Animations](osmm-and-osma.md)**.

### `OSMM` v1 Binary Mesh Format

All integers and floats are little-endian:

| Byte Offset | Size | Content |
|---|---|---|
| `0` | `4` | Magic bytes `"OSMM"` |
| `4` | `4` | Version (`uint32` = `1`) |
| `8` | `4` | `vertex_count` (`V`, `uint32` > 0) |
| `12` | `4` | `index_count` (`I`, `uint32` > 0, multiple of `3`) |
| `16` | `V * 12` | Planar positions (`float32` `x, y, z` per vertex, ship/local feet) |
| `16 + V * 12` | `V * 12` | Planar normals (`float32` `nx, ny, nz` per vertex) |
| `16 + V * 24` | `V * 8` | Planar UVs (`float32` `u, v` per vertex; `v = 0` is the bottom of the picture) |
| `16 + V * 32` | `I * 4` | Triangle indices (`uint32`, 3 per triangle) |

Total file size must be at least `16 + V * 32 + I * 4` bytes.

### `.osmm` v2 Skeletal Rig Format (API 1.3)

Backward-compatible extension of `.osmm` v1 for GPU-skinned actors and articulated rigs (all fields little-endian, SoA vertex streams matching v1):

| Offset | Size | Content |
|---|---|---|
| `0` | `4` | Magic bytes `"OSMM"` |
| `4` | `4` | Version (`uint32` = `2`) |
| `8` | `4` | `vertex_count` (`V`, `uint32` >= 1) |
| `12` | `4` | `index_count` (`I`, `uint32` >= 3, multiple of `3`) |
| `16` | `4` | `joint_count` (`J`, `uint32` `1..64`) |
| `20` | `4` | `clip_count` (`C`, `uint32`) |
| `24` | `V * 32 + I * 4` | Planar `positions`, `normals`, `uvs`, and triangle `indices` (same layout as v1) |
| — | `V * 4` | `bone_idx`: `uint8[4]` per vertex (`< J`) |
| — | `V * 4` | `bone_wt`: `uint8[4]` per vertex (normalized strictly to sum `255`) |
| — | `J * 124` | Joint records: `char name[32]`, `int16 parent_index` (`-1` root), `int16 reserved`, `float32 inv_bind[12]` (row-major 3×4), `float32 rest_pos[3]`, `float32 rest_rot[4]`, `float32 rest_scale[3]` |
| — | variable | `C` NUL-terminated UTF-8 clip names matching `.osma` animations |

Caps: `<= 64` joints, `<= 50,000` triangles per skeletal rig, `<= 200,000` triangles per pack, `<= 4 MiB` per file, `<= 32 MiB` per pack.

### `.osma` Keyframed Animation Format (API 1.3)

See `api/osma.md`. Header is 24 bytes (`"OSMA"`, `uint16 version = 1`, `uint16 flags = 0`, `float32 fps > 0`, `uint16 frames >= 1`, `uint8 loop`, `uint8 joint_mode`, `float32 stride_ft`, `uint16 joint_count` `1..64`, `uint16 reserved = 0`), followed by the joint table (`uint8[J]` canonical `DpBody` slots for `joint_mode == 0`, or `char[32][J]` named joints for `joint_mode == 1`) and frame-major `float32 poses[frames][J][12]` row-major 3×4 affine matrices.

### Converting glTF/GLB & Building a Model Pack

```bash
# One-command pack from Blender .glb (static or skeletal .osmm v2 + .osma clips + .png + models.json + mod.json)
node tools/osm-sdk.mjs model-pack ./crane.glb --out ./crane --id crane --name "Crane" --clip idle@pwr --once swing@gear

# Low-level conversion for custom code mods or NPC expansion packs
node tools/osm-sdk.mjs convert-glb ./character.glb --out ./rig_custom.osmm --anims ./anims

# Animations of the standard body
node tools/osm-sdk.mjs convert-glb ./idle.glb --canonical --anims ./anims

# Compile a JSON clip specification into a validated binary .osma file
node tools/osm-sdk.mjs compile-anim ./idle.json --out ./anim_idle.osma
```

A ready-to-load animated sample pack lives in `examples/samplerig/`. Reference a rig on a ship part with `#osm1-model-<pack>-<id>[-t<trigger>]`.

---

## 4. Display Packs (`displays.json`)

Schema: `api/displays.schema.json`.

Declarative screens and 3D holograms render identically in the OpenShores hook and Drydock Preview.

- **Pack ID:** no hyphens (`^[a-z][a-z0-9]{1,39}$`), and cannot be `anim`, `light`, `model`, `x`, or `sys`.
- **Display `kind`:** no hyphens (`^[a-z][a-z0-9_]{0,31}$`).
- **Count:** `1`–`32` displays per pack, `1`–`16` `looks[]` per display, `1`–`64` `widgets[]` per display.
- **Tag format:** `#osm1-<pack>-<kind>[-<look>[h]][-z<size>][-up]`.

### Themes (`looks[]`) & High-Contrast Variant (`h`)

Each look has `id` (`0`..`99`), `name`, and 6-hex colors `bg`, `primary`, `accent`, `warn`, `crit`, `text`. Add an optional nested `h` object with the same six keys to define the high-contrast palette selected by the tag's `h` suffix (for example `#osm1-scifi-ops_holo-0h`).

### Hologram Projection (`projection`)

For `"hologram": true`, an optional `projection` object configures 3D display rendering:

- `height_ft`: `0.1`..`50`
- `spin_dps`: `-360`..`360`
- `opacity`: `0.05`..`1`
- `tilt_deg`: `-89`..`89`

### All 7 Widgets (Normalized `0..1` Coordinates)

| `type` | Required Extras | Optional Fields |
|---|---|---|
| `rect` | — | `fill`, `border`, `radius` (`0`..`0.5`) |
| `label` | `text` (`1`–`120` chars) | `color`, `size` (`0.01`..`1`), `align` (`left`\|`center`\|`right`), `bold` |
| `bar` | `metric` (`hull`\|`shield`\|`fuel`\|`capacitor`\|`power`\|`ftl`\|`worst_system`) | `label`, `orientation` (`horizontal`\|`vertical`), `color` |
| `alert_banner` | — | `text_green`, `text_yellow`, `text_red` |
| `system_list` | — | `max_rows` (`1`..`16`), `compact` |
| `shield_ring` | — | `show_labels`, `color` |
| `image` | `file` (`.png`, decoded via `osm_image_decode`, max `2048 × 2048` / `16 MiB` RGBA) | `opacity` (`0`..`1`), `fit` (`contain`\|`cover`\|`stretch`) |

Color fields (`fill`, `border`, `color`) accept either a palette key (`bg`, `primary`, `accent`, `warn`, `crit`, `text`) or a literal 6-hex color.

### Telemetry Placeholders

`label` widgets expand these live tokens:

`{hull_pct}`, `{shield_pct}`, `{alert}`, `{ftl}`, `{power}`, `{fuel}`, `{capacitor}`

---

## 5. NPC Expansion Packs (`npc-pack.json`, API 1.3)

Schema: `api/npc.schema.json`.

- **Pack ID:** lowercase letters, digits, and hyphens allowed (`^[a-z][a-z0-9-]{1,39}$`).
- **Flat folder layout:** zero subdirectories; all referenced files must live at the pack root (`<= 4 MiB`/file, `<= 32 MiB`/pack, `<= 512` files).
- **Merge behavior:** optional `priority` (`-1000..1000`) and `merge_mode` (`"append"` or `"override"`).
- **Supported entries:** `species[]`, `cultures[]`, `dialogue_files[]`, `name_pools[]`, `outfits` (`civilian`, `uniform`, `vacsuit`, `armor`, `workwear`), `clips{}` (named `.osma` animations), `rigs[]` (`.osmm` v2), `props[]`, and `audio[]`.

### Vanilla Vacsuit & Armor Defaults + 39 Flat Starter Assets

The `vacsuit` and `armor` outfit slots default directly to vanilla OpenShores suit textures (`VacSuit.png` + `Vac<0..7>Helmet.png` and `PAMetal.png` + `PA<0..7>Helmet0.png`). Third-party `"npc"` packs may override those slots via `outfits.vacsuit` / `outfits.armor`, while the built-in `kit/immersive-npcs` ships **39 flat starter assets** (zero subdirectories):

- **Outfits & accent masks (6):** `outfit_civilian.png`, `outfit_civilian_mask.png`, `outfit_uniform.png`, `outfit_uniform_mask.png`, `outfit_workwear.png`, `outfit_workwear_mask.png`
- **Canonical `.osma` clips (14):** `anim_idle.osma`, `anim_walk.osma`, `anim_run.osma`, `anim_sit.osma`, `anim_sit_eat.osma`, `anim_work_console.osma`, `anim_work_kneel.osma`, `anim_talk_gesture.osma`, `anim_talk_nod.osma`, `anim_salute.osma`, `anim_brace.osma`, `anim_sleep.osma`, `anim_carry.osma`, `anim_cower.osma`
- **Props & service droid (10):** `prop_datapad.{osmm,png}`, `prop_mug.{osmm,png}`, `prop_wrench.{osmm,png}`, `prop_crate.{osmm,png}`, `rig_service_droid.{osmm,png}`
- **Ambient audio & footsteps (8):** `audio_murmur_ship.wav`, `audio_murmur_cantina.wav`, `audio_murmur_plaza.wav`, `audio_chatter_a.wav`, `audio_chatter_b.wav`, `audio_chatter_c.wav`, `audio_step_metal.wav`, `audio_step_stone.wav`
- **Retargeting metadata (1):** `retarget.json`

---

## `.SoH` Bundled Pack Chunk (`DRMODPK\x1a`)

Drydock can optionally bundle **signed** asset packs directly inside a `.SoH` ship file so sharers can distribute a ship and its visual/audio packs together:

- Lightweight `{ id, version, sha256, url }` metadata references live in `companion.modPacks` inside the existing `DRYDOCK\x1a` v1 block (unchanged for compatibility).
- Compressed pack archives live in a separate trailing binary chunk immediately after the v1 companion block's CRC-32: magic `DRMODPK\x1a`, version `1`, flags, length, entry table, archive bytes, and CRC-32.
- **Hard cap:** **`25 MB` total per ship**.
- Older Drydock builds ignore trailing bytes safely.
- **Save preservation:** Opening a `.SoH` containing a bundled pack that is *not* installed locally and saving it preserves that `DRMODPK\x1a` entry byte-for-byte unless explicitly unchecked in Launch's **Ship Mods & Bundled Packs** panel.
- **Security:** Drydock never auto-installs or auto-executes bundled packs on Open; explicit user confirmation and signature verification are required.

---

## Scaffolding & Validating Packs with `osm-sdk.mjs`

Scaffold any of the four data-only pack types from `templates/`:

| Template | Pack Type | Key Contents |
|---|---|---|
| `voice-pack` | `voice` | `mod.json`, `voice.json` (19 events grouped across alerts, combat/shields, hull/systems, resources, FTL), `.ogg`/`.wav` variants (`1`–`16`), `4 MiB` clip / `32 MiB` pack limits |
| `klaxon-pack` | `klaxon` | `mod.json`, `klaxon.json` (7 events), `.ogg`/`.wav` variants, loop flags |
| `model-pack` | `models` | `mod.json`, `models.json`, `.osmm` v1 or v2 meshes, `.osma` clips, `.png` textures, rig tree (`clips`, `offset`, `pivot`, `emissive`, `double_sided`, `motion`, `light`), `50,000` tris/skeletal rig, `200,000` tris / `32 MiB` pack limits (see also `examples/samplerig/`) |
| `display-pack` | `displays` | `mod.json`, `displays.json`, multi-look palettes (with high-contrast `h` variant), hologram `projection` settings, and all 7 widgets |

```bash
node tools/osm-sdk.mjs init display-pack ./my-displays --id mydisplays --name "My Displays"
node tools/osm-sdk.mjs validate ./my-displays
node tools/osm-sdk.mjs pack ./my-displays --out ./dist/mydisplays-1.0.0.zip
```

Add the unpacked folder under **Mods Manager › Advanced › Dev Mod Folders** and click **Validate & Reload All** to test live in Drydock, or bundle **signed** packs inside a ship via **Launch › Ship Mods & Bundled Packs**.
