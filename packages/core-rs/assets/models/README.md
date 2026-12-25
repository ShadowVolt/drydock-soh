# The game's design models

These 13 files are the 3D models the game places around some parts of a ship or building design, the textures they name, and the textures of what ships fire. The first 7 are bundled for the in-game look (`packages/core-rs/rust/src/render/game_models.rs` places them); Drydock's own view follows the game's designer, which draws none of them (its draw loop has no model, and it leaves consoles out: `OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:4316-4323`).

| File | What it is | Folder at ae5f268 (under resources/) |
|---|---|---|
| mGameChair.3dsN | Chair placed around a game table in game (`src/lib/atom/entities/vehicles/davessel.cpp:17830-17870`, `src/lib/atom/entities/structures/dabd.cpp:4488-4528`) | models/shards/03/data |
| mGameTable.3dsN | The game table model, placed in game (same lines) | models/shards/03/data |
| mConsoleSeat.3dsN | Seat of the old-style console (`src/lib/atom/parts/dpconsole.cpp:148-181`) | models/shards/02/data |
| mConsoleScreen.3dsN | Screen of the old-style console (same lines) | models/shards/02/data |
| BoltCube.3dsX | The stand-in the game draws when a model is missing (`davessel.cpp:17832`) | models/shards/07/data |
| mGameTableTex.png | The game table's texture | models/shards/03/data |
| metal008.bmp | BoltCube's texture | atoms/bundle/data |
| mHeavyArmsAmmo.png, mRocketSm.png, mRocketLg.png, mMissileSm.png, mMissileLg.png, mBomb.bmp | The textures of shells, rockets, missiles and bombs in Preview (105,975 bytes). | models/shards/01/data (at 063e763) |

**mGameTableTex.png.** The official tree holds two copies, in `models/shards/02/data` and `models/shards/03/data`. They differ in 14 bytes and not in a pixel (a test decodes both and compares them). The copy here is the one from `shards/03`, beside the models.

**ConsoleTex.tga.** `mConsoleSeat.3dsN` names this texture, which the official tree doesn't hold. It is never needed: before drawing the seat and the screen the game sets `mConsoleTex.png` as their texture (`OpenShoresMain@ae5f268 src/lib/atom/parts/dpconsole.cpp:63, 87, 103`), and a model loads its own texture only when none is set (`OpenShoresMain@ae5f268 src/lib/data/designs/au3dsglsl.cpp:4236, 4334`). So the seat is drawn with `mConsoleTex.png`, which is in the pictures folder.

**Where they come from.** They are copied from the official Shores of Hazeron repository at `OpenShoresMain@ae5f268`, from the `data` folders named in the last column.

**Unchanged.** Each file is a byte-for-byte copy. Nothing has been resized, recompressed or edited. `packages/core-rs/test/api/assets.test.ts` checks this against pinned hashes.

**Terms.** They are licensed for use in Shores of Hazeron ships. `LICENSE` here is the official repository's license file, copied unchanged, and its notice goes with every copy of these files. That license asks for its copyright and permission notice to be kept in all copies, and for a royalty of 5% of the price to Hazeron Freehold LLC only if a fee is charged. Drydock is free, so none is due while that holds.

Together they take about 0.4 MB.
