# The game's bodies

These 2051 files are the pieces the game puts a player's body together from, and the pictures it covers them with. They are for the older kind of body (`DhDNA` and `DpBody`, generation 3), the one every player has. They are bundled so that Preview can show people (`packages/core-rs/rust/src/figure/skin3.rs` puts the pieces together).

| Files | What they are | Folder at 063e763 (under resources/) |
|---|---|---|
| `0*.3dsN` to `7*.3dsN` (1976) | The pieces of the eight kinds of skin: torso, crests, skull, eyes, ears, noses, mouths, horns, necks, arms, hands, legs, feet and tails. The first digit is the skin: 0 ant, 1 lizard, 2 human, 3 bird, 4 fur, 5 crab, 6 fish, 7 frog | bodies/shards/00/data to 07/data |
| `WingLeft2.3dsN` to `WingRight7.3dsN` (12) | The six kinds of wings | bodies/shards/00/data |
| `PA*.3dsN` (45) | The pieces of the environment suit, and its helmet for each kind of skin (`PA0Skull` to `PA7Skull`) | bodies/power-armor/data |
| `Exo.png`, `Scales.png`, `Skin.png`, `FurFeathers.png` | The skins: 0 and 5, 1 and 6, 2 and 7, 3 and 4 | textures/runtime |
| `ExoClothes.png`, `ScalesClothes.png`, `SkinClothes.png`, `FurFeathersClothes.png` | What is worn over each | textures/runtime |
| `Wings.png` | The wings | textures/runtime |
| `VacSuit.png`, `Vac0Helmet.png` to `Vac7Helmet.png` | The environment suit, and its helmet by kind of skin | textures/runtime |

The files are from the official Shores of Hazeron repository, `OpenShoresMain@063e763`. Its `LICENSE` is the 2052nd file here.

**Left out.** Four feet of the suit that no code names (`PAFootLeft`, `PAFootLeft2`, `PAFootRight`, `PAFootRight2`), the power armor's pictures, and the bodies of the drone and the seraph, which no player has.

**Unchanged.** Each file is a byte-for-byte copy. Nothing has been resized, recompressed or edited. `packages/core-rs/test/api/assets.test.ts` checks this against a pinned hash of them all.

**Terms.** They are licensed for use in Shores of Hazeron ships. `LICENSE` here is the official repository's license file, copied unchanged, and its notice goes with every copy of these files. That license asks for its copyright and permission notice to be kept in all copies, and for a royalty of 5% of the price to Hazeron Freehold LLC only if a fee is charged. Drydock is free, so none is due while that holds.

Together they take about 74 MB, and some 54 MB in a packed download.
