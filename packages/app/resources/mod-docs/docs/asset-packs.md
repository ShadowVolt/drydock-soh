# Asset Packs

Data-only asset packs let creators customize ship computer voices, bridge klaxons, rigged 3D models, and interactive displays **with zero C/C++ code**.

Every asset pack uses this `mod.json` baseline:

```json
{
  "kind": "assets",
  "pack_type": "voice | klaxon | models | displays",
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

Maps canonical ship computer events to arrays of `1`–`16` `.ogg` or `.wav` clip filenames (randomized variants per event). Hard limits: **`2 MB` per clip**, **`16 MB` per pack**.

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

Maps bridge alarm and SFX events to arrays of `1`–`16` `.ogg` or `.wav` filenames. Hard limits: **`2 MB` per clip**, **`16 MB` per pack**.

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
- **Hard budgets:** max **`64` rigs**, max **`64` nodes per rig**, max **`100,000` triangles** per pack, max **`16 MB` unpacked** per pack, max **`2 MB` per file**.

Each rig node supports:

| Field | Description |
|---|---|
| `name`, `parent` | Node identifier (`^[A-Za-z0-9_-]{1,32}$`) and optional parent node name |
| `mesh` | Optional `OSMM` v1 binary mesh filename |
| `texture` | Optional `.png` texture filename (decoded via `osm_image_decode`, max `1024 × 1024` / `4 MB` RGBA; falls back to untextured if invalid) |
| `emissive` | Optional self-illumination (`0`..`4`) |
| `double_sided` | Optional boolean |
| `offset` | Optional `[x, y, z]` local offset in feet |
| `pivot` | Per-node motion pivot: `"c"` (AABB center), `"lo"` (AABB min along axis), or `"hi"` (AABB max along axis) |
| `motion` | Optional `{ kind, axis, speed, range, trigger }` (`none` \| `spin` \| `slide` \| `hinge` \| `bob` \| `pulse`) |
| `light` | Optional `{ color, range_ft, behavior, cone_deg }` attached to the transformed node |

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
| `16 + V * 24` | `V * 8` | Planar UVs (`float32` `u, v` per vertex) |
| `16 + V * 32` | `I * 4` | Triangle indices (`uint32`, 3 per triangle) |

Total file size must be at least `16 + V * 32 + I * 4` bytes.

Reference a rig on a ship part with `#osm1-model-<pack>-<id>[-t<trigger>]`.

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
| `image` | `file` (`.png`, decoded via `osm_image_decode`, max `1024 × 1024`) | `opacity` (`0`..`1`), `fit` (`contain`\|`cover`\|`stretch`) |

Color fields (`fill`, `border`, `color`) accept either a palette key (`bg`, `primary`, `accent`, `warn`, `crit`, `text`) or a literal 6-hex color.

### Telemetry Placeholders

`label` widgets expand these live tokens:

`{hull_pct}`, `{shield_pct}`, `{alert}`, `{ftl}`, `{power}`, `{fuel}`, `{capacitor}`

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
| `voice-pack` | `voice` | `mod.json`, `voice.json` (19 events grouped across alerts, combat/shields, hull/systems, resources, FTL), `.ogg`/`.wav` variants (`1`–`16`), `2 MB` clip / `16 MB` pack limits |
| `klaxon-pack` | `klaxon` | `mod.json`, `klaxon.json` (7 events), `.ogg`/`.wav` variants, loop flags |
| `model-pack` | `models` | `mod.json`, `models.json`, `OSMM` v1 meshes, `.png` textures, rig tree (`offset`, `pivot`, `emissive`, `double_sided`, `motion`, `light`), `100,000` tri / `16 MB` pack limits |
| `display-pack` | `displays` | `mod.json`, `displays.json`, multi-look palettes (with high-contrast `h` variant), hologram `projection` settings, and all 7 widgets |

```bash
node tools/osm-sdk.mjs init display-pack ./my-displays --id mydisplays --name "My Displays"
node tools/osm-sdk.mjs validate ./my-displays
node tools/osm-sdk.mjs pack ./my-displays --out ./dist/mydisplays-1.0.0.zip
```

Add the unpacked folder under **Mods Manager › Advanced › Dev Mod Folders** and click **Validate & Reload All** to test live in Drydock, or bundle **signed** packs inside a ship via **Launch › Ship Mods & Bundled Packs**.
