# Mixins (`api/osm_native.h`)

Most mods should stay on `api/osm.h`, which survives game updates without recompilation. When a native client mod genuinely must intercept or patch an internal OpenShores function, opt in to **mixins** via `api/osm_native.h` and `"mixins"` in `mod.json`'s `uses` array.

---

## Key Properties

- **Explicit opt-in:** Requires `"mixins"` in `uses` and declares every hooked function in `mod.json`'s `mixins[]`.
- **Native-only & first-class:** Mixin mods always run natively (`native` and/or `native_linux` required in `mod.json`) and never run inside the hook's WebAssembly sandbox.
- **Verified builds only:** A mixin is bound to specific function byte fingerprints. On any unverified client build, the hook refuses that mixin and logs why; the rest of the mod keeps running.
- **Preview safe:** In Drydock Preview WebAssembly builds, `osm_mixin`, `osm_patch`, and `osm_ship_of` compile to stubs returning `0`. The rest of your mod runs normally.
- **Native export:** Including `api/osm_native.h` alongside `#define OSM_MAIN` automatically exports `osm_mod_native(const OsmNative* native)`, which the hook calls after `osm_mod_entry` and before `osm_mod_start`.

---

## C/C++ API

All `osm_mixin` calls belong inside `osm_mod_start`. Hooks become active once all mods finish starting.

| Function | Description |
|---|---|
| `int osm_mixin(const char* function, void* mine, void** next)` | Replaces `function` with `mine` (matching ABI/calling convention). Writes the next link in the chain (next mod's mixin or the original function) to `*next`. Always read `*next` at call time—it may change until startup completes. Returns `0` if refused. |
| `int osm_patch(uintptr_t at, const uint8_t* expect, const uint8_t* bytes, uint32_t size)` | Writes `size` bytes at `at` only if current memory matches `expect`. Cannot target a function with a mixin or bytes patched by another mod. May also be called after `osm_mod_start`. |
| `OsmShip osm_ship_of(const void* ship)` | Converts a game `DaSc*` ship pointer received inside a mixin into an `OsmShip` handle usable with `osm_ship_state` and other `osm.h` calls. Thread-safe; returns `0` for non-ships. |

### C++17 Helpers

```cpp
// Member functions take `this` as their first argument.
OSM_BEFORE(function, Return(Args...), myBeforeFn);
OSM_AFTER(function,  Return(Args...), myAfterFn);   // receives (result, args...) if non-void
OSM_AROUND(function, Return(Args...), myAroundFn);  // receives (next, args...)
```

- `OSM_BEFORE`: runs `mine(args...)`, then calls `next(args...)`.
- `OSM_AFTER`: calls `next(args...)`, then runs `mine(args...)` (or `mine(result, args...)`). The original return value stands.
- `OSM_AROUND`: runs `mine(next, args...)`; its return value stands and it chooses whether to call `next`.
- Each `mine` function may be attached to **one** target function (its trampoline `next` pointer is per specialization).

Minimal example (see `examples/mixin/mixin.cpp`):

```cpp
#define OSM_MAIN
#include "osm.h"
#include "osm_native.h"

#include <stdio.h>

static const char* const kSetAlert = "_ZN4DaSc17SetAlertConditionEN5AuDef15ALERT_CONDITIONE";

static void alertIsSet(void* ship, int alert) {
  static const char* const kAlerts[] = {"green", "yellow", "red"};
  OsmShipState state;
  const bool known = osm_ship_state(osm_ship_of(ship), &state) && (state.has & OSM_HAS_NAME);
  char line[128];
  snprintf(line, sizeof line, "%s: alert %s",
           known ? state.name : "A ship",
           (alert >= 0 && alert < 3) ? kAlerts[alert] : "?");
  osm_log(line);
}

int osm_mod_start(void) {
  if (!OSM_BEFORE(kSetAlert, void(void*, int), alertIsSet)) osm_log("The mixin is off.");
  return 1;
}
void osm_mod_stop(void) {}

OSM_NO_DISPLAYS
OSM_NO_EVENTS
```

---

## Declaring `mixins[]` in `mod.json`

```json
{
  "uses": ["ship", "mixins"],
  "mixins": [
    {
      "function": "_ZN4DaSc17SetAlertConditionEN5AuDef15ALERT_CONDITIONE",
      "fingerprints": [
        "5214773ea3927bc8a2727595400f1b6d95ae4bea0e372ceaaf10159ff7fc2cd2"
      ],
      "order": 100,
      "alone": false
    }
  ]
}
```

| Field | Description |
|---|---|
| `function` | Exact symbol name in the game executable's symbol table (`^[A-Za-z_][A-Za-z0-9_.$]*$`, max 1000 chars). |
| `fingerprints` | Array of unique lowercase 64-hex SHA-256 code fingerprints, one per verified game build. |
| `order` | Integer `0`..`1000`. **Lowest runs first**; ties break alphabetically by mod `id`. |
| `alone` | If `true`, this mod refuses to share the function with any other mod's mixin. |

---

## Fingerprinting a Symbol (`tools/fingerprint.mjs`)

Compute the exact fingerprint used by the hook offline from an executable (read-only):

```bash
node tools/fingerprint.mjs <OpenShores.exe> <function>
```

For example:

```bash
node tools/fingerprint.mjs OpenShores.exe _ZN4DaSc17SetAlertConditionEN5AuDef15ALERT_CONDITIONE
```

How fingerprinting works (`tools/fingerprint.mjs` + `tools/hde64.mjs`):

1. Reads the symbol's x86-64 machine code up to the next symbol (max `0x10000` bytes).
2. Disassembles instruction-by-instruction. If an instruction cannot be decoded, the function cannot be hooked.
3. Zeroes out RIP-relative displacements (`mod == 0 && rm == 5`) and relative immediates pointing outside the function so relocation differences across link layouts do not invalidate the hash.
4. Trims trailing alignment padding (`0xCC`, `0x90`, multi-byte `0x0F 0x1F` NOPs).
5. Hashes the normalized bytes with SHA-256.

---

## Ordering, Exclusivity & Multi-Build Compatibility

- **Chaining order:** When multiple mods hook the same function, the hook orders them by ascending `order`, then ascending mod `id`. Lower `order` wraps outer (runs first on entry for `OSM_BEFORE`/`OSM_AROUND`).
- **Exclusivity (`alone`):** If any mod sets `"alone": true` on a function, no other mod may install a mixin on that symbol.
- **Multi-build support:** Add one fingerprint per verified client build to `fingerprints[]`. When shipping via the curated catalog (`api/index.schema.json`), declare supported builds per platform:
  - `supported_builds.win32`: PE COFF `TimeDateStamp` values (`0xXXXXXXXX`).
  - `supported_builds.linux`: ELF `NT_GNU_BUILD_ID` lowercase hex strings (`16`–`64` hex chars).
- **Thread safety:** The game may call hooked functions from any worker thread. Guard shared state in your mod accordingly.
