# Packaging, Signing & Distribution

This guide covers testing in Drydock Preview and OpenShores, producing deterministic `.zip` archives, signing with ECDSA P-256, submitting to the curated catalog, and configuring the RFC1918 local server allowlist.

---

## Portable WebAssembly Mods & Drydock Preview

Non-mixin code mods can ship a single portable `.wasm` binary that runs in both the OpenShores hook (Windows and Linux) and Drydock Preview.

- **Manifest fields:** Set `"wasm": "<id>.wasm"` (preferred when both `"wasm"` and `"preview"` are set) or `"preview": "<id>.wasm"` (existing manifests keep working unchanged). Both the hook and Drydock Preview load `wasm ?? preview`. For a WASM-only non-mixin mod, set `"native": null`, `"native_linux": null`, `"preview": null`, and `"wasm": "<id>.wasm"`.
- **Allowed imports:** Functions from module `"osm"` only (all `103` API 1.3 calls, including `osm_image_decode`). Zero WASI filesystem or network imports.
- **Disallowed sections:** WebAssembly start sections (section 8), shared linear memory, and `memory64` are rejected at load time.
- **Required exports:** `memory`, `_initialize`, `osm_mod_scratch`, `osm_mod_start`, `osm_mod_stop`, `osm_display_open`, `osm_display_close`, `osm_display_draw`, `osm_event` (plus `osm_ship_draw` if `#define OSM_HAS_SHIP_DRAW`, `osm_world_tick` if `#define OSM_HAS_WORLD_TICK`, and `osm_building_draw` if `#define OSM_HAS_BUILDING_DRAW`).
- **Scratch buffer:** `api/osm_preview.c` provides a `4,096`-byte 16-byte-aligned scratch buffer used by both the hook and Preview.
- **Hook sandbox limits:** Every guest pointer and length is bounds-checked in 64-bit arithmetic, linear memory is capped at `256 MiB`, and a watchdog enforces per-call timeouts (`2 s` on `_initialize` + `osm_mod_start`, `1 s` on per-frame/event callbacks, `500 ms` on `osm_mod_stop`). Failures are **fail-closed**: a missing file, validation error, memory violation, trap, timeout, or `osm_mod_start() == 0` disables the mod and cleans up its resources without falling back to a native binary.
- **Verify automatically:** Both `node tools/osm-sdk.mjs validate <mod-dir>` and `kit/check-build.mjs` enforce these import/export rules (plus `kernel32.dll`/`msvcrt.dll`-only DLL imports and `osm_mod_entry`/`osm_mod_native` exports for native Windows builds).

In Drydock, register your mod folder under **Mods Manager › Advanced › Dev Mod Folders** and click **Validate & Reload All** to test unsigned builds live in Editor, Overlays, and Preview.

---

## Testing in OpenShores

- **Runtime selection:** Non-mixin mods with `"wasm"` or `"preview"` run `.wasm` by default in the hook. Mixin mods (`"uses": ["mixins"]`) stay native-only and first-class (`native` and/or `native_linux` required; never run in WebAssembly).
- **Native A/B switch (`DRYDOCK_PREFER_NATIVE=1`):** When a non-mixin mod ships both `.wasm` and `.dll`/`.so`, set `DRYDOCK_PREFER_NATIVE=1` in the OpenShores environment to run its native binary instead for diagnostic comparison.
- **Folder install:** Place the mod folder (named after its `id`) in the hook's `mods/` directory.
- **Dev iteration:** Launch OpenShores from Drydock via **Play with Mods**, which passes your GUI Dev Mod Folders via `DRYDOCK_DEV_MODS_DIRS` (path-separator delimited). The hook loads dev-folder mods strictly as **unsigned / local-only**.
- **Linux `.so` build & exports:** Must export `osm_mod_entry` (and `osm_mod_native` if `"mixins"` is in `uses`). Build with `-fPIC -fvisibility=hidden -Wl,--no-undefined` so missing symbols fail at build time.
- **Hook mutual exclusion (Linux & Windows):** To prevent double-hooking when standalone OpenShores hooks are installed, `libdrydockmods.so` / `drydockmods.dll` automatically stays idle if it detects:
  - the legacy Drydock library hook (`libdrydocklibraryhook.so` / `drydocklibraryhook.dll`),
  - `QT_PLUGIN_PATH` referencing `openshoreshooks` (or `OPENSHORES_HOOKS` deployments),
  - `LD_PRELOAD` or loaded shared libraries containing any standalone hook marker: `live-displays`, `hull-volume`, `civilian-traffic`, `ingame-settings`, or `openshores-hook`,
  - Windows DLL `openshoreshooks.dll`.
- **Deterministic math:** Always compile with `-ffp-contract=off -fno-fast-math` so `.dll`, `.so`, and `.wasm` match bit-for-bit across platforms (verified by `tests/same-draws`).

---

## Deterministic `.zip` Layout

Use `osm-sdk` to validate and package your mod or asset pack:

```bash
node tools/osm-sdk.mjs pack ./myfx --out ./dist/myfx-1.0.0.zip
```

`pack` performs:

1. Full `validate` (checks `manifest.schema.json` incl. `wasm`, WASM-only non-mixin manifests, native-required mixin manifests, `default_enabled`, `runtime_hidden`, `objects[]`/`behaviors[]`, and `#osm1-x-<mod.id>-`; sub-schemas `voice.json`/`klaxon.json`/`models.json`/`displays.json`/`npc-pack.json`; `.osmm` v1/v2 and `.osma` binaries; SHA-256 hashes; caps; and WASM imports/exports).
2. Writes a deterministic `.zip` archive containing the `<id>/` folder with `mod.json`, optional `mod.sig`, and every declared file (no subdirectories, symlinks, or stray files).
3. Prints the archive's lowercase SHA-256 digest, byte size, and a ready-to-submit `index.json` catalog snippet.

Archive and manifest hard limits:

- `mod.json`: `<= 256 KB`
- `files` entries: `<= 512`
- Catalog entry `.zip` `size`: `<= 26,214,400` bytes (`25 MB`)
- Asset packs: `<= 4 MiB` per file, `<= 32 MiB` unpacked per pack (`<= 50,000` tris per skeletal `.osmm` v2 rig, `<= 200,000` tris per `models` pack)
- Persistent mod storage (`osm_store_*`): `<hookDir>/storage/<mod.id>/` (OpenShores) or `<userData>/mod-storage/<mod.id>/` (Drydock Preview); `512 KiB`/key, `8 MiB`/mod, `1,024` keys/mod

---

## Canonical `mod.json` & P-256 Signing (`tools/sign.mjs`)

`tools/sign.mjs` signs mods using Node's built-in `crypto` (ECDSA on NIST curve P-256, IEEE-P1363 raw `r || s` encoding).

### `mod.sig` Format

A single line containing the base64 encoding of a 64-byte ECDSA P-256 signature (`r` then `s`, 32 bytes each, big-endian) computed over the SHA-256 digest of `mod.json`'s canonical bytes (`oneForm` in `tools/manifest.mjs`: schema property order, `files` sorted alphabetically, 2-space indent, LF endings, trailing newline).

### Commands

```bash
# Generate an encrypted PKCS#8 PEM private key (keep outside any repository!)
node tools/sign.mjs make-key ./my-signing-key.pem

# Compute `files` SHA-256 hashes, canonicalize mod.json, and write mod.sig
node tools/sign.mjs sign ./myfx --key ./my-signing-key.pem

# Verify one or more mod folders against a 128-hex public key
node tools/sign.mjs check ./myfx --public <128-hex-public-key>
```

Security rules enforced by `sign.mjs`:

- Refuses to store a key inside the repository.
- Always encrypts the key with `aes-256-cbc` and a passphrase (min 12 chars) prompted interactively on a TTY—never from CLI arguments or environment variables.
- Exit codes for `check`: `0` = signed, `1` = not signed, `2` = broken, `3` = usage/error.

### Trust States & Multi-Key Collaborator Verification

The hook trusts a list of ECDSA P-256 public keys (`kTrustedKeys` in `hook/src/mods/signature.cpp`):

- **`drydock-official`** — primary Drydock mods signing key.
- **`crazykristi drydock mods`** — trusted collaborator signing key for compatible hook/mod packages ([crazykristi/openshores-hooks-linux](https://github.com/crazykristi/openshores-hooks-linux)).

`checkModTrusted` checks `mod.sig` against each trusted key in order; the first matching key verifies every SHA-256 entry in `files` and records the matched signer label.

| State | Meaning | Allowed Contexts |
|---|---|---|
| **Signed** | Valid `mod.sig` matching a trusted P-256 key (`drydock-official` or `crazykristi drydock mods`) and every file matches `files` SHA-256 | Preview, multiplayer, `.SoH` `DRMODPK\x1a` bundling |
| **Not signed** | No `mod.sig` present | Preview and RFC1918 allowlisted local servers only |
| **Broken** | Invalid signature, missing file, hash mismatch, or schema error | **Never loads** |

---

## Catalog Submission (`api/index.schema.json`)

The curated catalog (`index.json`, verified with P-256 `index.sig`) conforms to `api/index.schema.json`:

- `hooks.win32`: hook version, SHA-256, byte size, `https://` URL, and `supported_builds` (PE `TimeDateStamp` values like `0x65A1B2C3`).
- `hooks.linux`: hook version, SHA-256, byte size, `https://` URL, and `supported_builds` (ELF `NT_GNU_BUILD_ID` hex strings).
- `entries[]` (max `256`):

```json
{
  "id": "myfx",
  "name": "My Effects",
  "description": "Custom ship steam vents and bridge lighting.",
  "kind": "mod",
  "category": "immersion",
  "version": "1.0.0",
  "api": [1, 3],
  "sha256": "<64-hex-archive-sha256>",
  "size": 124560,
  "url": "https://example.invalid/releases/myfx-1.0.0.zip",
  "uses": ["effects", "parts"],
  "preview": true
}
```

Use `node tools/osm-sdk.mjs pack` to compute `sha256`, `size`, and print a validated snippet. Optional fields on entries include `pack_type` (`voice`/`klaxon`/`models`/`displays`/`npc`), `icon_url` (`https://`), and `supported_builds` (for mixin mods).

---

## RFC1918 Local Server Allowlist (`mods.json`)

When **any** unsigned mod, unsigned asset pack, or Dev Mod Folder is loaded, the OpenShores hook intercepts `QAbstractSocket::connectToHost` and blocks all outbound connections except explicitly allowlisted **private IPv4 (RFC1918)** addresses:

- `10.0.0.0/8` (`10.x.x.x`)
- `172.16.0.0/12` (`172.16.x.x` – `172.31.x.x`)
- `192.168.0.0/16` (`192.168.x.x`)

Configure the allowlist in the hook's `mods.json`:

```json
{
  "on": [],
  "off": [],
  "servers": ["192.168.1.42", "10.0.0.5"],
  "options": {
    "displays": { "radar-names": "on" }
  },
  "display_owners": {
    "sensmap": "displays"
  },
  "hide_unnamed_systems": false
}
```

Mods with `"default_enabled": false` load only when listed in `"on"` and absent from `"off"`.

Rules enforced by the hook:

- Entries must be strict dotted-quad IPv4 addresses without leading zeros (hostnames, IPv6, and public IPs are rejected).
- When a blocked connection is attempted, the hook logs the refused host and notifies the user that unsigned mods are only permitted on allowlisted local servers.
- To play on public multiplayer servers, disable all unsigned mods/packs and remove dev folders (or sign and install them from the verified catalog).
