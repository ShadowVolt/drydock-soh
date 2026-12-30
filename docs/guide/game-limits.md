# Game limits

| Item | Limit | Beyond it |
|---|---|---|
| Blueprint in memory | 120,000,000 bytes | Refused. See [Blueprint size](blueprint-size.md) |
| Blueprint, compressed | 14,000,000 bytes | Refused (sometimes slightly below the limit) |
| Texture slots | 15 | No additional texture fits |
| Texture size | 2048 pixels a side | OpenShores scales the image down |
| Extent | 800 m from the origin in each direction | Refused |
| Extent for building on the ground | 119 ft (36 m) from the origin in each direction | Built in space instead (ship can still land) |
| Hull volume | 104,040,000 m³ (255 × 255 × 1600) | Refused |
| Stations of one kind | 10 | Refused |
| Transporters | 10, one per room | Refused |
| Turrets | 30 | Refused |
| Warp drives | 1 | Refused |
| Wormhole drives | 1 | Refused |
| Citizen posts | 100 | Refused |
| Troop posts | 1 per troop berth | Refused |
| Livestock posts | 10 (above 2, 2 are picked randomly) | Refused |
| Lift stops | 31 per lift | Refused |
| Live mod displays | 32 per ship | Refused |
| Part group / mod tag length | 127 UTF-8 bytes | Truncated or refused |
| Bundled mod packs | 25.0 MB (25 MiB) per `.SoH` | Refused |
| Ship name | 30 characters, excluding `/ \ : !`, `%`, `<`, `>`, `&`, and the vertical bar, with no extra spaces | Refused |
| Players' eye height | 0.5 to 7.5 ft (0.15 to 2.29 m) | Outside valid character range |

"Refused" means OpenShores will not finalize the ship. The **Launch** tab flags these issues beforehand.

The origin is the center of the grid where the axes cross. Ships positioned off-center hit extent limits sooner.
