# OSM API 1.3 Reference (`api/osm.h`)

The complete mod API lives in a single C99/C++17 header: `api/osm.h`. The exact same source compiles to a portable `.wasm` module (runs in both the OpenShores hook and Drydock Preview) and, when needed, to a Windows `.dll` or Linux x86_64 `.so`.

- **Version macros:** `OSM_API_MAJOR = 1`, `OSM_API_MINOR = 3`, `OSM_API_VERSION = ((1 << 16) | 3)`.
- **Coordinate frame:** Ship frame is in **feet**: `+x` starboard, `+y` bow, `+z` up.
- **Strings & shares:** UTF-8, NUL-terminated, truncated on code-point boundaries. Fractional shares run `0.0` to `1.0`.
- **Colors:** `OSM_RGBA(r, g, b, a)` packs `0xRRGGBBAA` (straight / non-premultiplied alpha).
- **Handles:** `OsmShip`, `OsmDisplay`, `OsmSound`, `OsmMesh`, `OsmBuilding`, `OsmArchetype`, `OsmClip` are `uint32_t` (`0` = none). Never reused for a different object during a run; stale handles safely return `0` / no-op.
- **Capabilities:** Calls outside a mod's `uses` array in `mod.json` do nothing and return `0` (logged once). Always available: `osm_log`, `osm_aboard`, `osm_ship_aboard`, `osm_where`, `osm_viewer`, `osm_option`, `osm_pace`, and `osm_image_decode`.

---

## Setup Macros & Lifecycle

Define `#define OSM_MAIN` in **one** `.c`/`.cpp` file before `#include "osm.h"`. It defines `osm_host` and exports `osm_mod_entry(const OsmHost* host, OsmMod* mod)` (native builds).

Optional helper macros before or after the include:

| Macro | Purpose |
|---|---|
| `OSM_NO_DISPLAYS` | Stubs `osm_display_open`, `osm_display_close`, `osm_display_draw` |
| `OSM_NO_EVENTS` | Stubs `osm_event` |
| `OSM_HAS_SHIP_DRAW` | Opts in to exporting `osm_ship_draw(OsmShip, double)` (must be defined *before* `#include "osm.h"`) |
| `OSM_NO_SHIP_DRAW` | Stubs `osm_ship_draw` when `OSM_HAS_SHIP_DRAW` is set |
| `OSM_HAS_WORLD_TICK` | **API 1.3:** opts in to exporting `osm_world_tick(double)` |
| `OSM_NO_WORLD_TICK` | Stubs `osm_world_tick` when `OSM_HAS_WORLD_TICK` is set |
| `OSM_HAS_BUILDING_DRAW` | **API 1.3:** opts in to exporting `osm_building_draw(OsmBuilding, double)` |
| `OSM_NO_BUILDING_DRAW` | Stubs `osm_building_draw` when `OSM_HAS_BUILDING_DRAW` is set |

### Callbacks Exported by the Mod

All callbacks execute on a single thread, one at a time.

| Function | Description |
|---|---|
| `int osm_mod_start(void)` | Called first. Return `0` to abort loading (no other callbacks run). |
| `void osm_mod_stop(void)` | Called last after displays close. May be skipped on abrupt process exit. |
| `void osm_display_open(OsmDisplay display, const OsmDisplayInfo* info)` | A face tagged with one of this mod's displays entered view. Copy `info` if retained. |
| `void osm_display_close(OsmDisplay display)` | Display left view or ship design changed. |
| `void osm_display_draw(OsmDisplay display, double seconds)` | Called at `osm_pace` rate (never faster than once per frame) while visible. `seconds` is monotonic from mod start. |
| `void osm_event(OsmShip ship, const OsmEvent* event)` | Called for ships with an open display of this mod, or any visible ship if the mod has `displays: []`. |
| `void osm_ship_draw(OsmShip ship, double seconds)` | **API 1.1** (`OSM_HAS_SHIP_DRAW`, requires any of `effects`, `actors`, `world`, `ui`, or `storage`): called for every visible/aboard non-cloaked ship (even with zero `#osd1-` tags) at `osm_ship_pace` rate. |
| `void osm_world_tick(double seconds)` | **API 1.3** (`OSM_HAS_WORLD_TICK`): called once per world render frame even when no ship is in view. |
| `void osm_building_draw(OsmBuilding building, double seconds)` | **API 1.3** (`OSM_HAS_BUILDING_DRAW`): called for visible buildings during world/building rendering. |

In WebAssembly builds (both the OpenShores hook and Drydock Preview), `api/osm_preview.c` supplies `_initialize` (calls `__wasm_call_ctors`) and `osm_mod_scratch(uint32_t bytes)` (4096-byte 16-byte-aligned transient buffer).

### Core Utility Calls (Always Allowed)

| Signature | Notes |
|---|---|
| `void osm_log(const char* text)` | Logs one line prefixed with the mod ID. Truncated at `1024` UTF-8 bytes; newlines replaced with spaces. |
| `int osm_aboard(OsmDisplay display)` | `1` if the local player is aboard the display's ship (or inside its building). Hide crew-only info when `0`. |
| `int osm_ship_aboard(OsmShip ship)` | **API 1.2:** `1` if the local player is currently aboard `ship`. |
| `int osm_where(OsmWhere* out)` | **API 1.2:** fills `OsmWhere` (`size`, `at`: `OSM_AT_NOWHERE`/`OSM_AT_SPACE`/`OSM_AT_PLANET`/`OSM_AT_CITY`, `aboard`, `breathable`, `night`). |
| `int osm_viewer(OsmDisplay display, float eye[3])` | Viewer eye position in feet in the display's own frame; `0` if unknown (`eye` set to `0,0,0`). |
| `int osm_option(const char* id, char* out, uint32_t most)` | Reads player's choice (or default) for a `mod.json` `options[]` entry. For `"folder"` options, returns `"1"` when configured or `""` when unset (never leaks the OS path). Returns `0` if unknown. |
| `void osm_pace(OsmDisplay display, uint32_t times_a_second)` | Sets `osm_display_draw` frequency (`1`..`60` Hz, default `10`). Ship data remains at `10` Hz. |
| `void osm_ship_pace(OsmShip ship, uint32_t times_a_second)` | **API 1.1** (requires any of `uses: ["effects", "actors", "world", "ui", "storage"]`): sets `osm_ship_draw` frequency (`1`..`60` Hz, default `10`). |

---

## Ship State (`uses: ["ship"]`)

```c
int osm_ship_state(OsmShip ship, OsmShipState* out);
```

Sets `out->size = sizeof(OsmShipState)` automatically and fills the latest snapshot (at most `0.1` s old). Returns `0` if nothing is known about the ship. Check `state.has` before reading any field.

### `OsmShipState` Fields (600 bytes)

| Field | Type | `has` Bit | Description |
|---|---|---|---|
| `size` | `uint32_t` | — | Struct size filled by header/host |
| `has` | `uint32_t` | — | Bitmask of valid `OSM_HAS_*` flags |
| `alert` | `uint32_t` | `OSM_HAS_ALERT` (`1`) | `OSM_GREEN` (`0`), `OSM_YELLOW` (`1`), `OSM_RED` (`2`) |
| `on`, `fitted` | `uint32_t` | `OSM_HAS_ON` (`2`) | Bitmasks of `OSM_POWER_PLANT` (`1`), `OSM_SHIELDS` (`2`), `OSM_SENSORS` (`4`), `OSM_DRIVE` (`8`), `OSM_CLOAK` (`16`), `OSM_MOORED` (`32`, never in `fitted`), `OSM_LANDED` (`64`, never in `fitted`), `OSM_FTL` (`128`), `OSM_LIFE_SUPPORT` (`256`, API 1.2) |
| `structure` | `float` | `OSM_HAS_STRUCTURE` (`4`) | Remaining hull hit-point share (`0..1`) |
| `worst_system` | `float` | `OSM_HAS_WORST_SYSTEM` (`8`) | Lowest remaining system HP share (`0..1`) |
| `fuel` | `float` | `OSM_HAS_FUEL` (`16`) | Fuel share (`0..1`) |
| `capacitor` | `float` | `OSM_HAS_CAPACITOR` (`32`) | Capacitor share (`0..1`) |
| `shields[6]` | `float[6]` | `OSM_HAS_SHIELDS` (`64`) | Charge indexed by `side - 1`: `OSM_FRONT` (`1`), `OSM_BACK` (`2`), `OSM_LEFT` (`3`), `OSM_RIGHT` (`4`), `OSM_TOP` (`5`), `OSM_BOTTOM` (`6`) |
| `sensor_range_ft` | `float` | `OSM_HAS_SENSOR_RANGE` (`128`) | Active sensor range in feet |
| `speed_fps` | `float` | `OSM_HAS_SPEED` (`256`) | Speed relative to reference body/system (ft/s) |
| `name[64]` | `char[64]` | `OSM_HAS_NAME` (`512`) | Ship name (UTF-8) |
| `design[64]` | `char[64]` | `OSM_HAS_DESIGN` (`1024`) | Design name (UTF-8) |
| `forward[3]`, `up[3]` | `float[3]` | `OSM_HAS_ATTITUDE` (`2048`) | **API 1.1:** attitude basis vectors |
| `velocity_fps[3]` | `float[3]` | `OSM_HAS_VELOCITY` (`4096`) | **API 1.1:** 3D velocity vector (ft/s) |
| `altitude_ft`, `gravity_fps2`, `in_atmosphere` | `float`, `float`, `uint32_t` | `OSM_HAS_ALTITUDE` (`8192`) | **API 1.1:** planetary altitude, gravity (ft/s²), and atmosphere flag |
| `ftl_state`, `ftl_charge`, `ftl_power_need`, `ftl_dest[64]` | `uint32_t`, `float`, `float`, `char[64]` | `OSM_HAS_FTL` (`16384`) | **API 1.1:** `OSM_FTL_OFF` (`0`), `OSM_FTL_CHARGING` (`1`), `OSM_FTL_READY` (`2`), `OSM_FTL_ENGAGED` (`3`), `OSM_FTL_COOLING` (`4`) |
| `target_id`, `target_range_ft`, `target_shield_avg`, `target_stance` | `uint32_t`, `float`, `float`, `uint32_t` | `OSM_HAS_TARGET` (`32768`) | **API 1.1:** `target_shield_avg` is `0..1` when `OSM_TARGET_HAS_SHIELD` (`131072`) is set, else `-1.0f` |
| `bays_total`, `bays_ready`, `turrets_total`, `turrets_ready`, `incoming_missiles` | `uint32_t` × 5 | `OSM_HAS_WEAPONS` (`65536`) | **API 1.1:** ordnance and threat counts |
| `throttle` | `int32_t` | `OSM_HAS_THROTTLE` (`262144`) | **API 1.2:** throttle setting (`-10` to `10`) |
| `capacitor_units`, `capacitor_most`, `shield_units`, `shield_units_working` | `float` × 4 | `OSM_HAS_UNITS` (`524288`) | **API 1.2:** absolute capacitor and shield unit counts |
| `warp_setting` | `int32_t` | `OSM_HAS_FTL` (`16384`) | **API 1.2:** configured warp speed setting |
| `burning` | `uint32_t` | `OSM_HAS_FIRE` (`2097152`) | **API 1.2:** active fire count / flag |
| `place[64]` | `char[64]` | `OSM_HAS_PLACE` (`1048576`) | **API 1.2:** current planet or system name (scrubbed when `hide_unnamed_systems` is enabled) |
| `crew_capacity`, `empire_id`, `dominant_species[64]` | `uint32_t`, `uint32_t`, `char[64]` | `OSM_HAS_CREW_META` (`4194304`) | **API 1.3:** crew capacity, empire ID, and dominant species |
| `ship_structure` | `uint32_t` | `OSM_HAS_CREW_META` (`4194304`) | **API 1.3** (offset `520`): vessel class (`0=Hull`, `1=Starship`, `2=Spaceship`, `4=SC_Station`); distinct from `float structure` at offset `20` |
| `ship_flags` | `uint32_t` | `OSM_HAS_CREW_META` (`4194304`) | **API 1.3:** bitmask of `OSM_SHIP_IS_STATION` (`1`), `IS_PRIVATE` (`2`), `IS_PIRATE` (`4`), `HAS_BAR` (`8`), `HAS_PANTRY` (`16`), `HAS_GRAV_LS` (`32`), `DOCKED_IN_BAY` (`64`), `DIRECTLY_ABOARD` (`128`) |
| `trade_range_ft`, `park_spacecraft`, `repair_secs`, `cargo_used`, `cargo_cap`, `parent_ship`, `to_parent[12]` | `float` / `uint32_t` / `OsmShip` / `float[12]` | `OSM_HAS_CREW_META` (`4194304`) | **API 1.3:** docking, trade, cargo, repair, and parent frame metadata. `to_parent` is the ship's place in its parent, three rows of four: with `parent_ship` set, in that ship; with `parent_ship` 0 and `to_parent` not all zero, on the planet, in planet-local feet; all zero in space. |

---

## Systems, Stations & Hull Geometry

### Systems, Rooms & Repair Needs (`uses: ["ship"]`)

```c
uint32_t osm_systems(OsmShip ship, OsmSystem* out, uint32_t stride, uint32_t most);
uint32_t osm_rooms(OsmShip ship, OsmRoom* out, uint32_t stride, uint32_t most);
uint32_t osm_repair_needs(OsmShip ship, OsmNeed* out, uint32_t stride, uint32_t most);
```

Writes up to `most` `OsmSystem` entries (`96` bytes each in API 1.2, `stride` bytes apart) in stable order and returns the total count. `placed` is `1` when `at[3]` (ship frame, feet) is known—including overrides from `#osm1-x-sys-<key>` markers. API 1.2 adds trailing `on` (`uint32_t`, `1` when powered/enabled) and `name[64]` (game display name).

`OsmRoom` (`68` bytes): `name[64]`, `air` (`float`). `OsmNeed` (`68` bytes): `name[64]`, `count` (`uint32_t`).

Kinds (`OSM_SYSTEM_*`): `CONSOLE` (`1`), `FUEL` (`2`), `DRIVE` (`3`), `HOLD` (`4`), `HULL` (`5`), `VEHICLE_LAUNCH` (`6`), `LIFE_SUPPORT` (`7`), `POWER_PLANT` (`8`), `SENSORS` (`9`), `SHIELDS` (`10`), `SURGERY` (`11`), `TRANSPORTER` (`12`), `TURRET` (`13`), `WEAPON` (`14`), `FTL` (`15`), `CAPACITOR` (`16`), `VEHICLE_LANDING` (`17`).

### Stations (`uses: ["ship"]`)

```c
uint32_t osm_stations(OsmShip ship, OsmStation* out, uint32_t stride, uint32_t most);
```

Returns `OsmStation` entries (`24` bytes each): `part`, `kind`, `who`, `at[3]`.

- Kinds (`OSM_STATION_*`): `COMMAND` (`1`), `HELM` (`2`), `NAVIGATION` (`3`), `SENSORS` (`4`), `SHIELDS` (`5`), `FIRE_CONTROL` (`6`), `ENGINEER` (`7`), `POWER_RELAY` (`8`), `TRANSPORTER` (`9`), `SURGERY` (`10`), `TURRET` (`11`).
- Occupants: `OSM_NOBODY` (`0`), `OSM_CREW` (`1`), `OSM_OTHER_PLAYER` (`2`), `OSM_THIS_PLAYER` (`3`).

### Contacts (`uses: ["contacts"]`)

```c
uint32_t osm_contacts(OsmShip ship, OsmContact* out, uint32_t stride, uint32_t most);
uint32_t osm_contacts_source(OsmShip ship);
```

Nearest first (ship itself excluded; capped at `256` contacts). `osm_contacts_source` returns `0` (unavailable), `1` (sensor station list), or `2` (ships/objects within sensor range).

- `OsmContact` (`172` bytes in API 1.2): `id`, `kind`, `stance`, `flags`, `at[3]`, `name[64]`, `line[64]`, plus trailing `velocity_fps[3]` and `plane_ft` (height over the system plane).
- Kinds (`OSM_CONTACT_*`): `OTHER` (`0`), `SHIP` (`1`), `STATION` (`2`), `MISSILE` (`3`), `PERSON` (`4`), `VEHICLE` (`5`), `ANIMAL` (`6`), `BUILDING` (`7`), `PLANET` (`8`), `STAR` (`9`), `ASTEROID` (`10`).
- Stances: `OSM_UNKNOWN` (`0`), `OSM_OWN` (`1`), `OSM_FRIEND` (`2`), `OSM_NEUTRAL` (`3`), `OSM_ENEMY` (`4`).
- Flags: `OSM_HIDES` (`1`, unidentified/cloaked or powered down; restricted strictly to `source == 1`), `OSM_SHIELDS_UP` (`2`), `OSM_LOCKED_ON` (`4`), `OSM_IS_OURS` (`8`, API 1.2), `OSM_COMES_AT_US` (`16`, API 1.2 — missile approaching ship within closest-approach threshold).

### Hull Shape (`uses: ["shape"]`)

```c
uint32_t osm_ship_triangles(OsmShip ship, uint32_t first, float* xyz, uint32_t most);
```

Streams hull triangles in ship frame (9 floats per triangle, CCW outward) in stable order. The first call kicks off triangle generation and may return `0`; retry on subsequent draws and cache the result.

---

## All 28 Events (`uses: ["events"]`, UI events need only `"ui"`)

Contact events additionally require `uses: ["contacts"]`. Events are synthesized from consecutive ship snapshots (no events on the first snapshot).

`OsmEvent` (`48` bytes): `size`, `kind`, `side`, `system`, `part`, `contact`, `value`, and API 1.1 trailing fields `at[3]`, `flags` (`OSM_HIT_HAS_AT = 1`, `OSM_HIT_SHIELD = 2`), `severity` (`0..1`).

| ID | Enum | `value` Meaning | Notes |
|---|---|---|---|
| `1` | `OSM_EVENT_ALERT` | New alert (`0`/`1`/`2`) | Fired when alert state changes |
| `2` | `OSM_EVENT_HIT` | Structure share lost (`0` if shield/system only) | API 1.1 fills `at[3]` (`OSM_HIT_HAS_AT`), `OSM_HIT_SHIELD`, `severity` (`0..1`) |
| `3` | `OSM_EVENT_SIDE_LOW` | Shield side charge now | Crossed `< 0.25` and `> 0` (`OSM_FRONT`..`OSM_BOTTOM`, shields on in both copies) |
| `4` | `OSM_EVENT_SIDE_DOWN` | `0` | Side dropped from `> 0` to `0` |
| `5` | `OSM_EVENT_SYSTEM_DAMAGED` | Remaining HP share | Decreased and still `> 0` |
| `6` | `OSM_EVENT_SYSTEM_LOST` | `0` | Dropped from `> 0` to `0` |
| `7` | `OSM_EVENT_CONTACT_NEW` | Distance (ft) | Requires `contacts` + same non-zero source |
| `8` | `OSM_EVENT_CONTACT_GONE` | Last distance (ft) | Requires `contacts` + same non-zero source |
| `9` | `OSM_EVENT_LANDED` | `0` | Ship touched down |
| `10` | `OSM_EVENT_TOOK_OFF` | `0` | Ship lifted off |
| `11` | `OSM_EVENT_FTL_ON` | `0` | FTL engaged |
| `12` | `OSM_EVENT_FTL_OFF` | `0` | FTL disengaged |
| `13` | `OSM_EVENT_MISSILE_INCOMING` | Incoming missile count | **API 1.1:** `contact` is nearest enemy missile ID (preferring `OSM_COMES_AT_US`) |
| `14` | `OSM_EVENT_HULL_THRESHOLD` | `75`, `50`, `25`, or `10` | **API 1.1:** downward hull percent crossing. **Multi-threshold firing:** emits every threshold crossed in a single tick in descending order |
| `15` | `OSM_EVENT_SYSTEM_THRESHOLD` | `50`, `25`, or `0` | **API 1.1:** downward system percent crossing. **Multi-threshold firing:** emits every threshold crossed in a single tick in descending order |
| `16` | `OSM_EVENT_POWER_LOW` | Current share/level | **API 1.1:** low power warning |
| `17` | `OSM_EVENT_FUEL_LOW` | Current fuel share | **API 1.1:** low fuel warning |
| `18` | `OSM_EVENT_LIFE_SUPPORT_LOW` | Current share/level | **API 1.1:** low life support warning |
| `19` | `OSM_EVENT_WEAPONS_FIRED` | Count fired / ready drop | **API 1.2:** player aboard & seated at a station |
| `20` | `OSM_EVENT_TURRETS_FIRED` | Count fired / ready drop | **API 1.2:** player aboard & seated at a station |
| `21` | `OSM_EVENT_UNDER_FIRE` | Structure share lost (`0` if none) | **API 1.2:** player aboard; new enemy shot at ship or hit |
| `22` | `OSM_EVENT_AIR_LOST` | Air share (or `0`) | **API 1.2:** player aboard; room air dropped below `0.1` or life support turned off |
| `23` | `OSM_EVENT_POWER_LOST` | `0` | **API 1.2:** player aboard; power plant turned off |
| `24` | `OSM_EVENT_FIRE` | Active fire count | **API 1.2:** player aboard; `burning` went from `0` to `> 0` |
| `25` | `OSM_EVENT_SHIELDS_UP` | `1` | **API 1.2:** player aboard; shields enabled |
| `26` | `OSM_EVENT_SHIELDS_OFF` | `0` | **API 1.2:** player aboard; shields disabled |
| `27` | `OSM_EVENT_INTERACT` | `0` | **API 1.3:** dispatched to mods holding `ui` even without `events`; `part` or `contact` carries target actor ID |
| `28` | `OSM_EVENT_UI_CHOICE` | Choice index (`1..4`, or `0` on dismiss/Esc) | **API 1.3:** dispatched to mods holding `ui` even without `events`; `contact`/`part` carries speaker actor ID |

---

## 2D Panels (`uses: ["panels"]`)

Every display has a `1024`-px-long-side panel texture (`OsmDisplayInfo.px_w`, `px_h`). Drawing calls are valid only inside host callbacks.

```c
void osm_panel_begin(OsmDisplay display, uint32_t rgba);
void osm_panel_rect(float x, float y, float w, float h, float radius, uint32_t rgba);
void osm_panel_line(float x1, float y1, float x2, float y2, float width, uint32_t rgba);
void osm_panel_shape(const float* xy, uint32_t points, uint32_t rgba);
void osm_panel_text(float x, float y, float size, uint32_t align, uint32_t rgba, const char* text);
void osm_panel_pixels(uint32_t w, uint32_t h, const uint8_t* rgba);
void osm_panel_end(void);
```

- `align`: `OSM_AT_LEFT` (`0`), `OSM_AT_MIDDLE` (`1`), `OSM_AT_RIGHT` (`2`), OR'd with `OSM_BOLD` (`4`).
- `OsmDisplayInfo` (`172` bytes in API 1.2): `size`, `ship`, `at[3]`, `width_ft`, `height_ft`, `px_w`, `px_h`, `hologram`, `look`, `high` (`1` for `-<look>h`), `scale_100`, `kind[32]`, `options[64]` (`"up"` for rising plates), plus API 1.2 trailing fields:
  - `raise_ft` (`float`, offset `148`): from `-f<n>` of `#osd2-` / `#osm1-`; `0` if omitted.
  - `building` (`OsmBuilding`, offset `152`): owning building handle (then `ship == 0`).
  - `place[3]` (`float[3]`, offset `156`): display face center in planet-local feet (or system-local in space).
  - `holo` (`uint32_t`, offset `168`): `1` when tag carries `-holo`.
- Guard trailing reads with `info->size >= offsetof(OsmDisplayInfo, field) + sizeof(info->field)` for compatibility across host versions.

---

## 3D Holograms & Ship-Level Scenes

### Per-Display Holograms (`uses: ["holograms"]`)

For a hologram or `-up` display, the display frame is level with ship axes (`x` starboard, `y` bow, `z` up). For any other display, `x` is right, `y` is up, `z` points out of the face.

```c
void osm_scene_begin(OsmDisplay display);
void osm_scene_lines(const float* xyz, uint32_t points, float width_px, uint32_t rgba);
void osm_scene_points(const float* xyz, uint32_t points, float size_px, uint32_t rgba);
void osm_scene_mesh(const float* xyz, uint32_t points, const uint32_t* triangles, uint32_t indices, uint32_t rgba);
void osm_scene_text(float x, float y, float z, float size_ft, uint32_t align, uint32_t rgba, const char* text);
void osm_scene_panel(const float corner[3], const float right[3], const float up[3]);
void osm_scene_end(void);
```

`osm_scene_panel` places the display's 2D panel in 3D space (used for rising `-up` plates).

### Ship-Level Scenes (`uses: ["effects"]`, API 1.1)

Draws world-anchored geometry directly in the ship's frame without needing a tagged display face:

```c
void osm_ship_scene_begin(OsmShip ship);
void osm_ship_scene_lines(const float* xyz, uint32_t points, float width_px, uint32_t rgba);
void osm_ship_scene_points(const float* xyz, uint32_t points, float size_px, uint32_t rgba);
void osm_ship_scene_mesh(const float* xyz, uint32_t points, const uint32_t* triangles, uint32_t indices, uint32_t rgba);
void osm_ship_scene_text(float x, float y, float z, float size_ft, uint32_t align, uint32_t rgba, const char* text);
void osm_ship_scene_end(void);
```

---

## 3D Audio & Stock-Alert Muting (`uses: ["audio"]`, API 1.1 / 1.3)

```c
OsmSound osm_sound_load(const char* pack_id, const char* file, uint32_t channel);
uint32_t osm_sound_play(OsmSound sound, OsmShip ship, const float at[3], float gain, float pitch, uint32_t loop);
uint32_t osm_sound_play_in(OsmSound sound, uint32_t frame_kind, uint32_t frame_handle, const float at[3], float gain, float pitch, uint32_t flags); /* API 1.3 */
void osm_sound_stop(uint32_t voice);
void osm_sound_set(uint32_t voice, float gain, float pitch);
void osm_sound_free(OsmSound sound);
void osm_audio_mute_stock_alert(OsmShip ship, uint32_t mask);
int osm_sound_playing(uint32_t voice); /* API 1.2 */
```

- `channel`: `OSM_AUDIO_VOICE` (`0`), `OSM_AUDIO_KLAXON` (`1`), `OSM_AUDIO_SFX` (`2`), and API 1.3 `OSM_AUDIO_AMBIENT` (`3`), `OSM_AUDIO_CHATTER` (`4`).
- `osm_sound_play_in`: frame-unambiguous spatial playback inside `OSM_FRAME_SHIP` (`1`), `OSM_FRAME_BUILDING` (`2`), or `OSM_FRAME_WORLD` (`3`). `OSM_AUDIO_AMBIENT` and `OSM_AUDIO_CHATTER` share a **`16`-voice** spatial pool and never duck music.
- `at[3]`: frame-local position in feet for 3D attenuation (or `NULL` for non-positional listener-relative playback with `AL_SOURCE_RELATIVE = 1` at `(0, 0, 0)`).
- `osm_sound_playing`: returns `1` while `voice` is actively playing, `0` otherwise.
- `osm_audio_mute_stock_alert`: bitmask of `OSM_ALERT_RED` (`1`), `OSM_ALERT_YELLOW` (`2`), `OSM_ALERT_GREEN` (`4`). Watchdog expires after **1.0 second** unless refreshed, preventing stuck muted alerts if a mod stops.

---

## Particles (`uses: ["effects"]`, API 1.1)

```c
void osm_particles_emit(OsmShip ship, const OsmParticle* list, uint32_t count);
```

`OsmParticle` (`56` bytes): `at[3]`, `vel[3]`, `size_start`, `size_end`, `rgba_start`, `rgba_end`, `lifetime`, `drag`, `gravity`, `style`.

Styles: `OSM_PARTICLE_SPARK` (`0`), `OSM_PARTICLE_SMOKE` (`1`), `OSM_PARTICLE_FIRE` (`2`), `OSM_PARTICLE_FLASH` (`3`).

---

## Dynamic Lights & Room Ambient Scaling (`uses: ["lights"]`, API 1.1)

```c
void osm_light_set(OsmShip ship, uint32_t slot, const OsmLight* light);
void osm_light_clear(OsmShip ship, uint32_t slot);
void osm_room_light_scale(OsmShip ship, const char* room_name, float r, float g, float b);
```

`OsmLight` (`52` bytes):
- `at[3]`: ship-frame position in feet.
- `dir[3]`: normalized spotlight direction.
- `rgb[3]`: linear color, clamped to `[0, 4]`.
- `range_ft`: attenuation uses `kL = 2 / max(r, 1)` and `kQ = 12 / max(r², 1)`.
- `cos_inner`, `cos_outer`: spotlight cone cosines; set `cos_outer <= -1` for omnidirectional point lights.
- `aboard_only`: `1` restricts visibility to crew aboard.

`osm_room_light_scale` multiplies a room's ambient lighting for **1.0 second**; refresh each tick while active.

---

## Tagged Parts & Custom Meshes (`uses: ["parts"]`, API 1.1)

```c
uint32_t osm_parts_tagged(OsmShip ship, const char* prefix, OsmTaggedPart* out, uint32_t stride, uint32_t most);
void osm_part_hide(OsmShip ship, uint16_t part_id, uint32_t hidden);
OsmMesh osm_part_mesh_of(OsmShip ship, uint16_t part_id);
OsmMesh osm_mesh_create(const OsmMeshDesc* desc);
void osm_mesh_free(OsmMesh mesh);
void osm_draw_mesh(OsmShip ship, OsmMesh mesh, const float mat4[16], uint32_t tint_rgba, float emissive);
```

- `mat4[16]` is **column-major** (OpenGL layout: translation in elements `12, 13, 14`).

### `OsmTaggedPart` (164 bytes)

| Offset | Field | Type | Description |
|---|---|---|---|
| `0` | `part` | `uint32_t` | Part ID |
| `4` | `part_type` | `uint32_t` | `1` = `Part_Mesh`, `4` = `Part_Hull` |
| `8` | `is_room` | `uint32_t` | `1` if room part |
| `12` | `min[3]` | `float[3]` | AABB min (ship frame, feet) |
| `24` | `max[3]` | `float[3]` | AABB max (ship frame, feet) |
| `36` | `group[128]` | `char[128]` | Up to **127 UTF-8 bytes** + NUL (truncated cleanly on code-point boundary) |

### `OsmMeshDesc` (Custom Indexed Meshes)

Holds host-copied pointers (not mirrored in `cases/layout.json`): `positions` (3 floats/vertex), optional `normals` (3 floats/vertex), optional `uvs` (2 floats/vertex), `vertex_count`, `indices` (3 uint32/triangle), `index_count`, optional `texture_rgba` (RGBA8, top row first, as `osm_image_decode` gives it), `texture_w`, `texture_h`, `emissive` (`0..4`), `double_sided` (`0`/`1`), and optional `pack_id` for budget accounting. Triangles go counterclockwise seen from outside, and `v = 0` is the **bottom** row of the picture.

---

## Asset Pack Reading (`uses: ["packs"]`, API 1.1)

```c
uint32_t osm_pack_list(const char* pack_type, char* out, uint32_t stride, uint32_t most);
uint32_t osm_pack_file(const char* pack_id, const char* file, uint8_t* out, uint32_t most);
```

Read-only access to installed signed `"kind": "assets"` packs (`"voice"`, `"klaxon"`, `"models"`, `"displays"`, `"npc"`). `osm_pack_file` returns total byte length (pass `out = NULL` or a buffer to read up to `most` bytes; individual files capped at `4 MiB`, packs at `32 MiB`).

---

## PNG Image Decoding (Always Allowed, API 1.1)

```c
uint32_t osm_image_decode(
  const uint8_t* data,
  uint32_t len,
  uint32_t* out_w,
  uint32_t* out_h,
  uint8_t* out_rgba,
  uint32_t max_bytes
);
```

- Decodes a PNG byte buffer into tightly packed `RGBA8` pixels.
- **Hard cap:** `2048 × 2048` pixels / `16,777,216` bytes (`16 MiB`) RGBA.
- Returns `1` on success; returns `0` on invalid, corrupt, truncated, or oversized PNGs, or when `w * h * 4 > max_bytes`.
- Pass `out_rgba == NULL` to query dimensions only (still validates the PNG header/data and enforces caps).
- In WebAssembly builds, this import lives in module `"osm"`, name `"osm_image_decode"`.

---

## Live Viewscreen (`uses: ["view"]`, API 1.2)

```c
int osm_panel_view(OsmDisplay display, uint32_t px);
```

Requests an offscreen live exterior viewscreen render for a ship display (`ship != 0`). Resolution `px` is clamped to `128`–`1024`, capped at `4` active viewscreens per ship and `30` fps. Calls are rejected for building displays and inside recursive viewscreen render passes.

---

## Combat Telemetry (`uses: ["combat"]`, API 1.2)

```c
uint32_t osm_shots(OsmShip ship, OsmShot* out, uint32_t stride, uint32_t most);
uint32_t osm_weapons(OsmShip ship, OsmWeapon* out, uint32_t stride, uint32_t most);
```

- `OsmShot` (`36` bytes): `id`, `by` (`OSM_SHOT_BAY = 1`, `OSM_SHOT_TURRET = 2`, `OSM_SHOT_AT_SHIP = 3`, `OSM_SHOT_OTHER = 4`), `from[3]`, `to[3]`, `age`. Attacker origin `from[3]` is masked when the attacker is not a visible non-hiding contact.
- `OsmWeapon` (`28` bytes): `part`, `kind` (`OSM_WEAPON_BAY = 1`, `OSM_WEAPON_TURRET = 2`), `number`, `state` (`OSM_WEAPON_OFF = 0`, `OSM_WEAPON_READY = 1`, `OSM_WEAPON_FIRING = 2`, `OSM_WEAPON_BROKEN = 3`), `at[3]`.

---

## Star Map (`uses: ["starmap"]`, API 1.2)

Read-only galaxy and route access. When `hide_unnamed_systems` is enabled in `mods.json`, procedurally generated system names and coordinate tuples are scrubbed.

```c
uint32_t osm_map_version(void);
uint32_t osm_map_stars(OsmMapStar* out, uint32_t stride, uint32_t most);
uint32_t osm_map_lanes(OsmMapLane* out, uint32_t stride, uint32_t most);
uint32_t osm_map_route(OsmShip ship, uint32_t* star_ids, uint32_t most);
int osm_map_here(OsmShip ship, float at[3], uint32_t* selected_star);
int osm_map_galaxy(uint32_t* w, uint32_t* h, float* radius_pc, float* core_pc, uint8_t* rgba, uint32_t max_bytes);
```

- `OsmMapStar` (`84` bytes): `id`, `flags` (`OSM_STAR_EXPLORED = 1`, `OSM_STAR_EMPTY = 2`, `OSM_STAR_BLACK_HOLE = 4`, `OSM_STAR_CITY = 8`), `at[3]`, `name[64]`.
- `OsmMapLane` (`12` bytes): `from`, `to`, `explored`.
- Caps: `16,384` stars, `32,768` lanes, `256` route stars, `2048 × 2048` RGBA galaxy texture (`16 MB`).

---

## Sandboxed Folder Files & Music (`uses: ["files"]` / `uses: ["music"]`, API 1.2)

User-selected `"type": "folder"` options are accessed strictly through a read-only sandbox (allowlisted media extensions `.ogg`, `.wav`, `.mp3`, `.flac`, `.png`, `.jpg`, `.jpeg`, `.webp` with magic-byte verification; no symlinks/reparse points, traversal, hidden segments, or reserved device names; max depth `3`, max `1,024` entries, max `64 MB` file size, max `4 MB` per read). `osm_option` returns `"1"` if the folder is configured or `""` otherwise, never exposing the OS path.

```c
uint32_t osm_files(const char* option, char* names, uint32_t stride, uint32_t most);
uint32_t osm_file_read(const char* option, const char* name, uint32_t offset, uint8_t* out, uint32_t most);
int osm_music_play(const char* option, const char* name, float gain, float fade_s, uint32_t loop);
void osm_music_stop(float fade_s);
```

`osm_music_play` drives the single global music channel with crossfading, multi-format decoding (`ogg`, `wav`, `mp3`, `flac`), and voice-over ducking (`0.35×` when announcer voice plays).

---

## GPU-Instanced Actors & Server Actors (`uses: ["actors"]`, API 1.3)

```c
OsmArchetype osm_archetype_from_species(const OsmArchetypeDesc* desc);
uint32_t osm_archetype_ready(OsmArchetype arch);
void osm_archetype_free(OsmArchetype arch);
OsmClip osm_clip_load(const char* pack_id, const char* file);
uint32_t osm_actors_submit(uint32_t frame_kind, uint32_t frame_handle, const OsmActorInstance* list, uint32_t stride, uint32_t count);

uint32_t osm_server_actors(OsmServerActor* out, uint32_t stride, uint32_t most);
uint32_t osm_server_actor_cue(uint32_t atom_id, const OsmActorCue* cue);
uint32_t osm_server_walker_mode(uint32_t mode);
```

- `frame_kind`: `OSM_FRAME_SHIP` (`1`), `OSM_FRAME_BUILDING` (`2`), or `OSM_FRAME_WORLD` (`3`).
- `outfit_kind`: `OSM_OUTFIT_CIVILIAN` (`0`), `OSM_OUTFIT_UNIFORM` (`1`), `OSM_OUTFIT_VACSUIT` (`2`), `OSM_OUTFIT_ARMOR` (`3`), `OSM_OUTFIT_WORKWEAR` (`4`). Vacsuit and armor default to vanilla OpenShores suit textures unless overridden.
- **Custom skeletal rigs (`OsmArchetypeDesc.custom_rig_file`):** loads an `.osmm` v2 rig from `custom_pack_id` (empty = mod's own folder). When `outfit_tex_file` is also set, that `.png` (from `outfit_pack_id`, or `custom_pack_id` when empty) is used as the rig's texture; otherwise `<rig>.png` beside the `.osmm` is used. Clip handle `0` (or any handle with no bound row) evaluates the rig's rest pose.
- Canonical clip IDs (`0..13`): `OSM_CLIP_IDLE`, `WALK`, `RUN`, `SIT`, `SIT_EAT`, `WORK_CONSOLE`, `WORK_KNEEL`, `TALK_GESTURE`, `TALK_NOD`, `SALUTE`, `BRACE`, `SLEEP`, `CARRY`, `COWER`.
- `OsmActorInstance` flags: `OSM_ACTOR_TALKING` (`1`), `CAST_SHADOW` (`2`), `INTERACTABLE` (`4`), `NO_COLLIDE` (`8`), `LOD_NEAR` (`16`), `LOD_MID` (`32`), `LOD_FAR` (`64`), `OSM_ACTOR_TWO_SIDED` (`128`, disables backface culling), `OSM_ACTOR_GLOW` (`256`, adds `light[0..2]` as self-illumination on top of ambient lighting).
- `osm_server_walker_mode`: `OSM_WALKERS_OFF` (`0`), `OSM_WALKERS_TAKEOVER` (`1`), or `OSM_WALKERS_HIDE` (`2`).
- `OsmServerActor` flags: `OSM_SA_IS_PLAYER` (`1`), `IS_ALIVE` (`2`), `IN_COMBAT` (`4`), `SPEAKING` (`8`), `HAS_GEAR` (`16`), `AMBIENT_WALKER` (`32`).
- Archetype GPU VRAM budget: **`96 MiB`** (`100,663,296` bytes).

---

## Ship, City & World Navigation (`uses: ["world"]`, API 1.3)

```c
uint32_t osm_ship_walk_rooms(OsmShip ship, OsmWalkRoom* out, uint32_t stride, uint32_t most);
uint32_t osm_ship_walk_edges(OsmShip ship, OsmWalkEdge* out, uint32_t stride, uint32_t most);
uint32_t osm_ship_walk_spots(OsmShip ship, OsmWalkSpot* out, uint32_t stride, uint32_t most);
uint32_t osm_ship_floor_sample(OsmShip ship, const float at[3], const float up[3], OsmFloorSample* out);
uint32_t osm_ship_roster(OsmShip ship, OsmRosterEntry* out, uint32_t stride, uint32_t most);
uint32_t osm_empire_person_name(uint32_t empire_id, uint32_t seed, uint32_t sex, char* out, uint32_t most);

uint32_t osm_city_info(OsmCityInfo* out);
uint32_t osm_city_buildings(OsmBuildingInfo* out, uint32_t stride, uint32_t most);
uint32_t osm_world_roads(OsmRoadSegment* out, uint32_t stride, uint32_t most);
uint32_t osm_city_fences(OsmFenceSegment* out, uint32_t stride, uint32_t most);
uint32_t osm_building_walk_rooms(OsmBuilding building, OsmWalkRoom* out, uint32_t stride, uint32_t most);
uint32_t osm_building_walk_edges(OsmBuilding building, OsmWalkEdge* out, uint32_t stride, uint32_t most);
uint32_t osm_building_walk_spots(OsmBuilding building, OsmWalkSpot* out, uint32_t stride, uint32_t most);
uint32_t osm_building_parts_tagged(OsmBuilding building, const char* tag, OsmTaggedPart* out, uint32_t stride, uint32_t most);
uint32_t osm_world_surface_sample(const float at[3], float ref_alt_msl, uint32_t platform_hint, OsmSurfaceSample* out);
uint32_t osm_world_frame(OsmWorldFrame* out);
```

- `OsmCityInfo.settlement_kind`: `OSM_SETTLEMENT_CITY` (`1`), `OSM_SETTLEMENT_MILITARY_BASE` (`2`), `OSM_SETTLEMENT_OUTPOST` (`3`).
- `OsmSurfaceSample.surface_kind`: `OSM_SURFACE_TERRAIN` (`0`), `PAVEMENT` (`1`), `ROAD_NET` (`2`), `BRIDGE` (`3`), `TUNNEL` (`4`), `PLATFORM` (`5`), `SEA_FLOOR` (`6`).
- `osm_empire_person_name`: generates a deterministic person name from the empire's namelist (returns written length, or `0` if unavailable; requires `world`).

---

## Player Gaze, Speech Bubbles & Dialogue Card (`uses: ["ui"]`, API 1.3)

```c
uint32_t osm_player_view(OsmPlayerView* out);
uint32_t osm_speech_bubble(uint32_t actor_id, const char* text, float duration_s, uint32_t style);
void osm_ui_prompt(uint32_t actor_id, const char* key_label, const char* text);
uint32_t osm_ui_card_open(const OsmDialogueCard* card);
void osm_ui_card_close(void);
```

- Non-blocking, non-pausing HUD card with up to `4` choices (`1`–`4` keys or click); `Esc` closes the card cleanly under both pointer lock and free cursor and emits `OSM_EVENT_UI_CHOICE` (`28`) with value `0`.
- `osm_ui_prompt` is suppressed while the player is seated, on a ladder, or near an active stock prompt.

---

## Persistent Per-Mod Storage (`uses: ["storage"]`, API 1.3)

```c
uint32_t osm_store_get(const char* key, uint8_t* out, uint32_t most);
uint32_t osm_store_set(const char* key, const uint8_t* data, uint32_t len);
uint32_t osm_store_del(const char* key);
uint32_t osm_store_list(const char* prefix, char* out, uint32_t stride, uint32_t most);
```

- OpenShores host: `<hookDir>/storage/<mod.id>/`; Drydock Preview host: `<userData>/mod-storage/<mod.id>/`.
- Keys match `^[A-Za-z0-9_.:-]{1,96}$` (flat, no path separators or `..`).
- Limits: **`512 KiB`** per key, **`8 MiB`** total per mod, **`1,024` keys** per mod.

---

## WebAssembly Sandbox

Non-mixin code mods run as WebAssembly (`.wasm`) by default in both the OpenShores hook and Drydock Preview, using the `"wasm"` manifest field if set or `"preview"` otherwise. Mixin mods (`"mixins"` in `uses`) always run their native `.dll` or `.so` binary and never run in WebAssembly.

- **Complete API 1.3 bridge:** All `103` API 1.3 host calls are exported under import module `"osm"`. Every guest pointer, length, string, and struct (including `OsmMeshDesc`) is bounds-checked in 64-bit arithmetic against linear memory before entering the host.
- **Disallowed module features:** Imports outside module `"osm"`, WebAssembly start sections (section 8), shared linear memory, and `memory64` are rejected at load time.
- **Linear memory cap:** `256 MiB` (`4,096` pages of `64 KiB`), enforced on both initial memory and `memory.grow`.
- **Per-call timeout watchdog:** `2 s` (`2,000 ms`) across `_initialize` + `osm_mod_start`, `1 s` (`1,000 ms`) of guest WebAssembly CPU time on per-frame and event callbacks (`osm_display_*`, `osm_event`, `osm_ship_draw`, `osm_world_tick`, `osm_building_draw`; time spent inside host API calls is excluded up to `60 s` so slow terrain/world loads never kill healthy mods), and `500 ms` on `osm_mod_stop`.
- **Fail-closed:** A missing `.wasm` file, validation error, memory cap violation, trap, timeout, or `osm_mod_start()` returning `0` disables the mod and cleans up its host resources. The hook never falls back to a native binary on failure.
- **Diagnostic switch (`DRYDOCK_PREFER_NATIVE=1`):** When a non-mixin mod ships both `.wasm` and a native `.dll`/`.so`, setting `DRYDOCK_PREFER_NATIVE=1` in the OpenShores environment runs its native binary instead for A/B comparison.

---

## Limits & Budgets

| Resource | Limit |
|---|---|
| Open displays per ship | `32` (nearest to viewer first) |
| Panel draw steps per display | `4,000` |
| Panel picture long side | `1,024` px |
| `osm_panel_pixels` side | `2,048` px |
| Scene points (lines + points + meshes) | `20,000` |
| Scene triangle indices | `120,000` (`40,000` triangles) |
| Log / text line | `1,024` UTF-8 bytes |
| `OsmTaggedPart.group` | `127` UTF-8 bytes + NUL (`char group[128]`) |
| Contacts per ship | `256` (nearest first) |
| Hull triangles budget | `2,000,000` (5 ms/frame on draw thread) |
| Ship snapshot interval | `0.1` s (`10` Hz) |
| Display / ship draw pace | `1`–`60` Hz (default `10` Hz) |
| `osm_image_decode` output | `2048 × 2048` px (`16,777,216` bytes RGBA) |
| Audio voices per mod | `8` SFX, `1` voice, `1` klaxon, `16` pooled spatial (`AMBIENT` + `CHATTER`) |
| Audio clip / pack bytes | `4 MiB` / clip, `32 MiB` / pack |
| Stock-alert mute / room-light-scale timeout | `1.0` s watchdog |
| Particles active per ship | `2,048` |
| Dynamic lights per ship | `16` (GL point-light floor `24`, cap `80`) |
| Animated parts per ship | `64` (rebuild throttle `0.1` s; `runtime_hidden` markers excluded) |
| Model / asset pack budget | `50,000` tris / skeletal `.osmm` v2 rig, `200,000` tris / pack, `32 MiB` unpacked, `4 MiB` / file, `512` files, `64` rigs, `64` nodes/rig, `64` joints |
| Archetype VRAM budget | `96 MiB` (`100,663,296` bytes) |
| Persistent storage (`osm_store_*`) | `512 KiB` / key, `8 MiB` / mod, `1,024` keys / mod |
| `mod.json` size | `256 KB` |
| `osm_mod_scratch` (WebAssembly) | `4,096` bytes |
| WebAssembly linear memory (hook) | `256 MiB` (`4,096` pages) |
| WebAssembly call timeout (hook) | `2 s` start (`_initialize` + `osm_mod_start`), `1 s` callbacks, `500 ms` stop |
| `.SoH` `DRMODPK\x1a` bundled packs | `25 MB` total per ship |
| Live viewscreens per ship | `4` active, `128`–`1024` px, max `30` fps |
| Star map caps | `16,384` stars, `32,768` lanes, `256` route stars, `2048 × 2048` galaxy RGBA |
| Sandboxed folder access | depth `3`, `1,024` entries, `64 MB` file, `4 MB` per read |

## Struct Layout Summary (`cases/layout.json`)

| Struct | Bytes | Notes |
|---|---|---|
| `OsmShipState` | `600` | API 1.1 at `196`; API 1.2 at `356`; API 1.3 at `448` (`ship_structure` at `520`, `to_parent[12]` at `552`) |
| `OsmContact` | `172` | `name[64]` at `28`, `line[64]` at `92`, API 1.2 `velocity_fps`/`plane_ft` at `156` |
| `OsmSystem` | `96` | `at[3]` at `16`, API 1.2 `on` at `28`, `name[64]` at `32` |
| `OsmStation` | `24` | `at[3]` at `12` |
| `OsmEvent` | `48` | API 1.1 trailing fields start at offset `28` (`at`) |
| `OsmDisplayInfo` | `172` | `kind[32]` at `52`, `options[64]` at `84`, API 1.2 `raise_ft` at `148`, `building` at `152`, `place[3]` at `156`, `holo` at `168` |
| `OsmLight` | `52` | `aboard_only` at `48` |
| `OsmParticle` | `56` | `style` at `52` |
| `OsmTaggedPart` | `164` | `group[128]` at `36` |
| `OsmRoom` | `68` | `name[64]` at `0`, `air` at `64` |
| `OsmNeed` | `68` | `name[64]` at `0`, `count` at `64` |
| `OsmShot` | `36` | `id`, `by`, `from[3]`, `to[3]`, `age` |
| `OsmWeapon` | `28` | `part`, `kind`, `number`, `state`, `at[3]` |
| `OsmWhere` | `20` | `size`, `at`, `aboard`, `breathable`, `night` |
| `OsmMapStar` | `84` | `id`, `flags`, `at[3]`, `name[64]` |
| `OsmMapLane` | `12` | `from`, `to`, `explored` |
| `OsmArchetypeDesc` | `344` | **API 1.3:** species, outfit kind, accents, custom rig/outfit overrides |
| `OsmActorInstance` | `112` | **API 1.3:** `actor_id`, `archetype`, `xform[12]`, clip/blend, head aim, tint, light, prop, flags |
| `OsmFloorSample` | `100` | **API 1.3:** `floor_z`, `normal[3]`, `ceiling_z`, room, gravity well, `has_floor` |
| `OsmWalkRoom` | `128` | **API 1.3:** room type, access, gravity, air, light, bounds |
| `OsmWalkEdge` | `108` | **API 1.3:** door/lift/ramp edge, access, open/locked, stop metadata |
| `OsmWalkSpot` | `68` | **API 1.3:** seat/work/berth/wp spot, facing, posture, occupancy |
| `OsmRosterEntry` | `148` | **API 1.3:** berth, occupant, role, species |
| `OsmCityInfo` | `200` | **API 1.3:** `settlement_kind`, residents, morale, air, power, sun, weather, wind |
| `OsmBuildingInfo` | `340` | **API 1.3:** industry, transform, site/hull bounds, up to 16 entrances |
| `OsmRoadSegment` | `44` | **API 1.3:** road type, flags, width, MSL alt, start/end |
| `OsmFenceSegment` | `36` | **API 1.3:** platform/enclosure, height, start/end |
| `OsmSurfaceSample` | `88` | **API 1.3:** `surface_kind`, pavement, MSL alt, frame basis |
| `OsmWorldFrame` | `56` | **API 1.3:** world kind, radius, UTC, sun phase, ambient, fog |
| `OsmServerActor` | `116` | **API 1.3:** server atom, frame, pose, role, species, flags |
| `OsmActorCue` | `156` | **API 1.3:** bubble text/duration, glance vector, idle hint |
| `OsmPlayerView` | `116` | **API 1.3:** parent frame, pos, eye, look, room name |
| `OsmDialogueCard` | `656` | **API 1.3:** speaker, subtitle, body, 4 choices |
