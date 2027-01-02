# Manifest, Declarative Objects & Tags

Every mod or asset pack is a folder named after its `id`, containing `mod.json` (UTF-8, max `256 KB`), an optional `mod.sig`, and its platform binaries or asset files. The normative JSON Schema is `api/manifest.schema.json`.

---

## `mod.json` Fields

```json
{
  "id": "radar",
  "tag_id": "dd",
  "name": "3D Radar",
  "description": "Shows the ship's contacts over a level face.",
  "version": "1.0.0",
  "api": [1, 3],
  "kind": "mod",
  "default_enabled": true,
  "displays": [{ "kind": "sensmap", "hologram": true }],
  "uses": ["ship", "contacts", "holograms"],
  "native": "radar.dll",
  "native_linux": "radar.so",
  "wasm": "radar.wasm",
  "preview": "radar.wasm",
  "options": [
    {
      "id": "names",
      "name": "Names",
      "type": "choice",
      "default": "on",
      "choices": [
        { "value": "on", "name": "On" },
        { "value": "off", "name": "Off" }
      ]
    },
    {
      "id": "music-dir",
      "name": "Music Folder",
      "type": "folder"
    },
    {
      "id": "voice-pack",
      "name": "Voice Pack",
      "type": "pack-ref",
      "pack_type": "voice"
    }
  ],
  "mixins": [],
  "files": {
    "radar.dll": "<sha256>",
    "radar.so": "<sha256>",
    "radar.wasm": "<sha256>"
  }
}
```

| Field | Rules |
|---|---|
| `id` | `^[a-z][a-z0-9-]{1,39}$`. For `"pack_type": "models"` and `"displays"`, **no hyphens** (`^[a-z][a-z0-9]{1,39}$`). Reserved display pack IDs forbidden: `anim`, `light`, `model`, `x`, `sys` (`"sys"` is also forbidden as a top-level `id`). |
| `tag_id` | Optional (API 1.2): short non-hyphenated display tag identifier (`^[a-z][a-z0-9]{1,15}$`, excluding `anim`, `light`, `model`, `x`, `sys`) used in `#osm1-<tag-id>-<kind>` tags. |
| `name`, `description` | Human-readable strings: `1`–`60` and `1`–`400` characters. |
| `version` | Semver `major.minor.patch`. |
| `api` | `[major, minor]` matching the `osm.h` version built against (currently `[1, 3]`). Older hosts skip the mod. |
| `kind` | Optional: `"mod"` (default) or `"assets"` (data-only pack: `native: null`, `native_linux: null`/omitted, `wasm: null`/omitted, `preview: null`, `uses: []`; `objects`/`behaviors` must be absent or empty). |
| `default_enabled` | Optional (API 1.3): boolean, defaults to `true`. When `false`, the mod or pack is **opt-in** and loads only when its `id` is listed in `mods.json`'s `on[]` and not in `off[]`. |
| `pack_type` | Optional for `"kind": "assets"`: `"voice"`, `"klaxon"`, `"models"`, `"displays"`, or `"npc"` (API 1.3). Hyphens are forbidden only for `"models"` and `"displays"`; `"npc"` allows hyphens. |
| `displays[]` | Max `32`. Code-mod display kinds: `{ "kind": "^[a-z]{1,31}$", "hologram": boolean }`. |
| `objects[]` | Optional for `"kind": "mod"`, max `64`. Freshly placeable objects for Furnish › `Mods`, Model `Add → Mod Object…`, and viewport overlays. |
| `behaviors[]` | Optional for `"kind": "mod"`, max `64`. Attachable behaviors for existing `Mesh`/`Hull` parts in the Inspector's **Mod Behaviors** section. |
| `uses[]` | Unique capability words (table below). Calls outside `uses` are no-ops. |
| `native` | Windows DLL filename, or `null` for asset packs, Linux-only mods, or portable WASM-only mods. Required (alone or alongside `native_linux`) when `"mixins"` is in `uses`. |
| `native_linux` | Optional Linux x86_64 `.so` filename, or `null` (covered by `files` and `mod.sig`). |
| `wasm` | Optional portable WebAssembly `.wasm` filename, or `null`. Runs in both the OpenShores hook and Drydock Preview for non-mixin mods; preferred over `preview` when both are set. |
| `preview` | WebAssembly `.wasm` filename, or `null` (required key in `mod.json`). Existing manifests using `preview` alone continue to work; both the hook and Drydock Preview load `wasm` if set, otherwise `preview`. |
| `options[]` | Max `32` player-selectable options: `"choice"` (default when `type` omitted; `id`, `name`, `default`, `choices[]` of `2`–`32` `{ value, name }`), `"folder"` (read-only sandboxed folder; `osm_option` returns `"1"`/`""` and never exposes the OS path), or `"pack-ref"` (`pack_type`: `"voice"`/`"klaxon"`/`"models"`/`"displays"`/`"npc"`, optional `default`). |
| `mixins[]` | Max `256` engine hooks (see [Mixins](mixins.md)). Requires `"mixins"` in `uses`. |
| `files` | Max `512` entries mapping every other file in the folder (except `mod.json` and `mod.sig`) to its lowercase 64-hex SHA-256. No subdirectories or symlinks. |

### Portable WebAssembly vs. Native Binaries

- **WASM-only non-mixin mods:** A code mod without `"mixins"` in `uses` can ship a single `.wasm` file for Windows, Linux, and Drydock Preview:
  ```json
  "native": null,
  "native_linux": null,
  "preview": null,
  "wasm": "myfx.wasm"
  ```
  (Setting `"preview": "myfx.wasm"` with `"wasm"` omitted is also valid.) Both `osm-sdk.mjs`, `kit/build.sh`, the OpenShores hook, and Drydock Mod Manager/Preview accept WASM-only manifests.
- **Native mixins stay first-class:** Any mod with `"mixins"` in `uses` must declare `native`, `native_linux`, or both. Mixin mods always load their native `.dll`/`.so` and never run in WebAssembly.
- **Runtime selection in the hook:** Non-mixin mods with `"wasm"` or `"preview"` run `.wasm` by default inside the fail-closed sandbox (`256 MiB` memory cap, `2 s` start timeout, `1 s` callback timeout) and never fall back to native on validation, trap, or startup failure. Set `DRYDOCK_PREFER_NATIVE=1` when launching OpenShores to run the native `.dll`/`.so` instead when a mod ships both.

---

## `uses` Capabilities

| Capability | Unlocks |
|---|---|
| `ship` | `osm_ship_state`, `osm_systems`, `osm_stations`, `osm_rooms`, `osm_repair_needs` |
| `shape` | `osm_ship_triangles` |
| `contacts` | `osm_contacts`, `osm_contacts_source` |
| `events` | `osm_event` callback (contact events also require `contacts`) |
| `panels` | `osm_panel_*` |
| `holograms` | `osm_scene_*` |
| `mixins` | `osm_native.h` (`osm_mixin`, `osm_patch`, `osm_ship_of`) |
| `audio` | `osm_sound_load/play/stop/set/free`, `osm_audio_mute_stock_alert`, `osm_sound_playing` |
| `effects` | `osm_ship_draw`, `osm_ship_pace`, `osm_particles_emit`, `osm_ship_scene_*` |
| `lights` | `osm_light_set`, `osm_light_clear`, `osm_room_light_scale` |
| `parts` | `osm_parts_tagged`, `osm_part_hide`, `osm_part_mesh_of`, `osm_mesh_create/free`, `osm_draw_mesh` |
| `packs` | `osm_pack_list`, `osm_pack_file` (read-only access to signed `"assets"` packs) |
| `view` | `osm_panel_view` (API 1.2) |
| `starmap` | `osm_map_version`, `osm_map_stars`, `osm_map_lanes`, `osm_map_route`, `osm_map_here`, `osm_map_galaxy` (API 1.2) |
| `combat` | `osm_shots`, `osm_weapons` (API 1.2) |
| `music` | `osm_music_play`, `osm_music_stop` (API 1.2) |
| `files` | `osm_files`, `osm_file_read` (API 1.2) |
| `actors` | `osm_archetype_*`, `osm_clip_load`, `osm_actors_submit`, `osm_server_actors`, `osm_server_actor_cue`, `osm_server_walker_mode` (API 1.3) |
| `world` | `osm_ship_walk_*`, `osm_ship_floor_sample`, `osm_ship_roster`, `osm_empire_person_name`, `osm_city_*`, `osm_world_*`, `osm_building_walk_*`, `osm_building_parts_tagged` (API 1.3) |
| `ui` | `osm_player_view`, `osm_speech_bubble`, `osm_ui_prompt`, `osm_ui_card_open`, `osm_ui_card_close`, and `OSM_EVENT_INTERACT` / `OSM_EVENT_UI_CHOICE` dispatch even without `"events"` (API 1.3) |
| `storage` | `osm_store_get`, `osm_store_set`, `osm_store_del`, `osm_store_list` (API 1.3 sandboxed persistent KV store) |

`osm_ship_draw` and `osm_ship_pace` are enabled for mods holding any of `effects`, `actors`, `world`, `ui`, or `storage`. Always available regardless of `uses`: `osm_log`, `osm_aboard`, `osm_ship_aboard`, `osm_where`, `osm_viewer`, `osm_option`, `osm_pace`, and `osm_image_decode`.

---

## Declarative `objects[]` and `behaviors[]`

A `"kind": "mod"` manifest can declare up to `64` placeable `objects[]` and `64` attachable `behaviors[]`. Drydock reads them into `ModFeatureRegistry` to generate shelf cards, placement ghosts, 3D gizmos, Outliner names/icons, and Inspector forms—no custom UI code required.

```json
{
  "id": "steam-vent",
  "name": "Steam Vent",
  "description": "Emits periodic steam jets in engineering rooms.",
  "category": "effects",
  "icon": "flame",
  "placement": "surface",
  "default_size_ft": [1.0, 1.0, 0.25],
  "fallback": "box",
  "gizmo": { "kind": "cone", "color": "aaccee", "range_param": "reach", "angle_deg": 25 },
  "tag": {
    "family": "custom",
    "prefix": "#osm1-x-myfx-steam",
    "format": "#osm1-x-myfx-steam-r{reach}-t{trigger}"
  },
  "params": [
    { "id": "reach", "name": "Jet Reach", "type": "range", "min": 1, "max": 30, "step": 1, "default": 8, "unit": "ft", "scale": 1 },
    { "id": "trigger", "name": "Trigger", "type": "trigger", "default": "pwr" },
    { "id": "code", "name": "Vent Code", "type": "text", "default": "eng_a" },
    { "id": "rig", "name": "Model Pack", "type": "pack-ref", "pack_type": "models", "default": "scifi" }
  ]
}
```

### Common Object / Behavior Fields

| Field | Required | Values / Notes |
|---|---|---|
| `id` | Yes | `^[a-z][a-z0-9-]{0,31}$`, unique across `objects` and `behaviors` in the mod |
| `name`, `description` | Yes | `1`–`60` and `1`–`240` characters |
| `category` | Yes | `"displays"`, `"motion"`, `"lights"`, `"models"`, `"audio"`, `"effects"`, `"utility"` |
| `icon` | Yes | One of the **12 icons** below |
| `placement` | `objects[]` required; `behaviors[]` optional | `"wall"`, `"floor"`, `"surface"`, `"point"` |
| `attach_filter` | `behaviors[]` optional | `"any"`, `"flat-quad"`, `"level-quad"` |
| `default_size_ft` | Optional | `[width, length, height]` in feet, each `0.1`..`100` |
| `fallback` | Optional | Vanilla `Mesh` geometry for fresh placement: `"panel"`, `"hologram"`, `"box"`, `"fixture"`, `"model-bounds"` |
| `runtime_hidden` | Optional (API 1.3, `objects[]` only) | Boolean; when `true`, hides the authoring marker box at runtime (evaluated outside the 64-part animation cap) |
| `gizmo` | Yes | One of the **9 gizmo kinds** below |
| `tag` | Yes | `{ "family", "prefix", "format" }` (rules below) |
| `params` | Optional | Max `16` entries using the **9 param types** below |

### The 12 Icons

`display`, `hologram`, `motion`, `light`, `model`, `audio`, `particle`, `flame`, `trigger`, `marker`, `zone`, `wrench`.

### The 9 Gizmo Kinds

| `kind` | Optional Fields | Viewport Visual |
|---|---|---|
| `panel` | — | Display face outline, UP arrow, eligibility color |
| `hologram` | — | Level face frame + hologram volume wireframe |
| `motion` | — | Axis line, pivot handle (`c`/`lo`/`hi`), swing/travel arc |
| `light` | — | Light bulb glyph + tinted range/cone |
| `model` | — | Live `OSMM` v1 rig preview (dashed box if pack missing) |
| `sphere` | `color` (6-hex), `range_param` | Wireframe range sphere |
| `cone` | `color` (6-hex), `range_param`, `angle_deg` (`1`..`89`) | Wireframe directional cone |
| `pin` | `color` (6-hex) | Compact point pin marker |
| `box` | `color` (6-hex), `size_param` | Wireframe box sized from `size_param` or `default_size_ft` |

### The 9 Parameter Types

Each param has `id` (`^[a-z][a-z0-9_-]{0,23}$`), `name` (`1`–`40` chars), and optional `description` (`1`–`160` chars):

| `type` | Extra Fields | Notes |
|---|---|---|
| `choice` | `choices[]` (`2`–`32` `{ value, name }`), `default` | Dropdown selector |
| `number` | `min`, `max`, `step` (`> 0`), `default`, optional `unit`, optional `scale` (`1`..`1000`) | Numeric input (`unit`: `"ft"`, `"deg"`, `"deg/s"`, `"Hz"`, `"%"`, `"s"`) |
| `range` | Same as `number` | Slider + numeric readout |
| `color` | `default` (6-hex, no `#`) | Color picker |
| `toggle` | `default` (boolean), optional `on_token` (no whitespace, max 32 chars) | Boolean switch |
| `axis` | `default` (`"x"` \| `"y"` \| `"z"`) | Axis selector |
| `trigger` | `default` (`"always"` \| `"pwr"` \| `"ftl"` \| `"alert"` \| `"gear"` \| `"seat"` \| `"dmg"`) | Trigger selector |
| `text` | `default` (`max 32 chars`, **no whitespace**) | Single-token text input (`^\S*$`) |
| `pack-ref` | `pack_type` (`"voice"` \| `"klaxon"` \| `"models"` \| `"displays"` \| `"npc"`), optional `default` | Picker populated from installed packs of that type |

### Custom Tag Prefix Requirement (`#osm1-x-<mod.id>-`)

For `tag.family: "custom"`, **both `tag.prefix` and `tag.format` must begin with `#osm1-x-<mod.id>-`**, where `<mod.id>` matches the manifest's own `id`.

- Display-pack parsers statically skip every `#osm1-x-*` token so custom tags never trip `displaySeen` or cause unknown-pack errors.
- `osm-sdk validate` and Drydock's `readManifest` reject any custom prefix that omits `-x-` or uses another mod's ID.
- Canonical families (`display`, `anim`, `light`, `model`) must use `#osd1-`, `#osd2-`, or `#osm1-` prefixes.

---

## Part Group Tags & the 127-Byte UTF-8 Budget

A part's group name can carry a human room prefix followed by whitespace-separated `#osd*` / `#osm*` tokens from independent families. Total capacity in both `PartHeader.group` and `OsmTaggedPart.group` (`char group[128]`) is **127 UTF-8 bytes** plus NUL.

- Multi-byte UTF-8 characters (for example `Brücke`) count as their UTF-8 byte length, not character count.
- Drydock's tag codec displays a live `X / 127 bytes` counter and refuses edits exceeding 127 bytes.
- The native hook always truncates on a UTF-8 code-point boundary when copying into `OsmTaggedPart.group[128]`.
- **Room-prefix preservation:** Drydock's `split_room_and_mod_tags` splits off trailing `#osd*`/`#osm*` tokens so room rename, room reassignment, and room-lighting edits update only the room prefix and leave all mod tags intact verbatim.

### Independent Tag-Family Parsing

Parsers scan whitespace-separated tokens independently per family (`display`, `anim`, `light`, `model`, `x`), trimming trailing `,`, `;`, or `)`. A malformed token in one non-display family never blocks valid tags in another family on the same part. Within `display`, API 1.0's rule still holds: the first display token wins.

### Display Tags

```text
#osd1-<kind>[-<look>[h]][-z<size>][-up]
#osd2-<kind>[-<look>[h]][-z<size>][-f<height>][-holo][-up]
#osm1-<pack-or-tag-id>-<kind>[-<look>[h]][-z<size>][-f<height>][-holo][-up]
```

- `#osd1-` is **frozen** (API 1.0/1.1): `-f<height>` and `-holo` are rejected on `#osd1-` tags.
- `<pack-or-tag-id>`: display pack ID or a code mod's `tag_id` (never `anim`, `light`, `model`, `x`, or `sys`). `kit/displays` declares `"tag_id": "dd"` and accepts `#osm1-dd-<kind>`, legacy `#osm1-displays-<kind>`, `#osd2-<kind>`, and `#osd1-<kind>`.
- `<kind>`: code-mod display kind or `displays.json` `kind` (`^[a-z][a-z0-9_]{0,31}$`).
- `<look>`: 1–2 digit theme index; optional `h` selects the high-contrast palette.
- `-z<size>`: 2–3 digits in hundredths (minimum `10`).
- `-f<height>`: **API 1.2** (`#osd2-` / `#osm1-` only): 2–3 digits in tenths of a foot (`1`..`999`, e.g. `-f45` = `4.5` ft). Populates `OsmDisplayInfo.raise_ft`.
- `-holo`: **API 1.2** (`#osd2-` / `#osm1-` only): marks display as a hologram (`OsmDisplayInfo.holo = 1`).
- `-up`: rising floor/table plate that elevates while a player occupies the nearest command station.
- **Editor name limit:** Keep game-authored display group names within **30 characters** when compatibility with the in-game part-rename field is needed.
- **Display ownership & privacy (`mods.json`):** `display_owners` maps display kinds to the owning mod ID when multiple mods register the same kind; `hide_unnamed_systems` scrubs procedurally generated star system names and coordinate tuples across contacts, ship `place`, and star-map calls.

### Animated Motion Tags (`#osm1-anim-`)

```text
#osm1-anim-<motion>[-<axis>][-s<speed>][-r<range>][-t<trigger>][-p<pivot>]
```

- `motion`: `spin`, `slide`, `hinge`, `bob`, `pulse` (required).
- `axis`: `x`, `y`, `z` (default `z`).
- `-s<speed>` and `-r<range>`: unsigned integers `0`..`9999` in **tenths** (default `s10`, `r10`):

| Motion | `-s<speed>` Unit | `-r<range>` Unit |
|---|---|---|
| `spin` | `s / 10.0` revolutions × 10 deg/s (`s90` = `90.0` deg/s; `1` tick = `1.0` deg/s) | Unused (continuous 360°) |
| `slide` | `s / 10.0` Hz (`s10` = `1.0` Hz) | `r / 10.0` feet (`r20` = `2.0` ft) |
| `hinge` | `s / 10.0` Hz | `r / 10.0` degrees (`r900` = `90.0`°) |
| `bob` | `s / 10.0` Hz | `r / 10.0` feet (`r5` = `0.5` ft) |
| `pulse` | `s / 10.0` Hz | `r / 10.0` percent (`r150` = `15.0%`) |

- `-t<trigger>`: `always`, `pwr`, `ftl`, `alert`, `gear`, `seat`, `dmg` (default `always`).
- `-p<pivot>`: `c` (bounds center, default), `lo` (min end along axis), `hi` (max end along axis).

### Dynamic Light Tags (`#osm1-light-`)

```text
#osm1-light-<hexrgb>[-r<range_ft>][-b<behavior>][-c<cone_deg>]
```

- `<hexrgb>`: 6 hex digits (required).
- `-r<range_ft>`: integer `1`..`500` feet (default `20`).
- `-b<behavior>`: `on`, `pulse`, `flicker`, `alert`, `pwr`, `ftl`, `dmg` (default `on`).
- `-c<cone_deg>`: optional spotlight half-angle `1`..`89` degrees (omit for point light).

### Custom Model Rig Tags (`#osm1-model-`)

```text
#osm1-model-<pack>-<id>[-t<trigger>]
```

- `<pack>`: no-hyphen `models` pack ID (`^[a-z][a-z0-9]{1,39}$`).
- `<id>`: no-hyphen rig ID in `models.json` (`^[a-z][a-z0-9_]{0,31}$`).
- `-t<trigger>`: `always`, `pwr`, `ftl`, `alert`, `gear`, `seat`, `dmg` (default `always`).

---

## System Markers (`#osm1-x-sys-<key>`)

In Drydock's **Systems › Volumes & Modules** workspace, clicking **Pin Location** places a tiny (`0.25 ft`) hidden (`BIT_HIDE`) `Mesh` part tagged `#osm1-x-sys-<key>` and keeps companion metadata in sync as one undo step.

Both the OpenShores hook and Drydock Preview prefer `#osm1-x-sys-<key>` parts over companion fallback coordinates for these **9 canonical keys**:

| Marker Tag | Ship System |
|---|---|
| `#osm1-x-sys-power` | Power Plant (`OSM_SYSTEM_POWER_PLANT`) |
| `#osm1-x-sys-shields` | Shields (`OSM_SYSTEM_SHIELDS`) |
| `#osm1-x-sys-capacitor` | Capacitor (`OSM_SYSTEM_CAPACITOR`) |
| `#osm1-x-sys-maneuver` | Drive / Maneuver (`OSM_SYSTEM_DRIVE`) |
| `#osm1-x-sys-sensors` | Sensors (`OSM_SYSTEM_SENSORS`) |
| `#osm1-x-sys-life_support` | Life Support (`OSM_SYSTEM_LIFE_SUPPORT`) |
| `#osm1-x-sys-fuel` | Fuel (`OSM_SYSTEM_FUEL`) |
| `#osm1-x-sys-hold` | Cargo Hold (`OSM_SYSTEM_HOLD`) |
| `#osm1-x-sys-ftl` | FTL Drive (`OSM_SYSTEM_FTL`) |

---

## Ship NPC Crew Tag (`#osm1-x-immersive-npcs-crew-n{count}`)

A ship design can set a default ambient crew count for `immersive-npcs` (`0` to `120`, where `0` disables ambient ship crew) using the custom marker tag:

```text
#osm1-x-immersive-npcs-crew-n{count}
```

- In Drydock, set **Ship Properties › NPC Crew** (`Auto` removes the tag, or enter `0`–`120`), or place the **NPC Crew Count** marker object (`runtime_hidden: true`).
- At runtime, `immersive-npcs` resolves ship crew size in order: player's saved per-ship override → `#osm1-x-immersive-npcs-crew-n{count}` design tag → **Ship Crew** mod option → automatic count.

---

## Trust & Signing

Mods and packs are classified as:

- **Signed** — valid ECDSA P-256 `mod.sig` matching `mod.json` bytes, and every file in `files` matches its SHA-256.
- **Not signed** — no `mod.sig`. Runs in Drydock Preview and on RFC1918 local servers listed in `mods.json` `servers`.
- **Broken** — invalid signature, missing file, hash mismatch, or schema failure. Never loads.

See [Packaging & Signing](packaging-and-signing.md) for the complete signing and catalog workflow.
