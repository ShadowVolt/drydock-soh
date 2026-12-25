# Game limits

| Item | Limit | Beyond it |
|---|---|---|
| Blueprint in memory | 120,000,000 bytes | Refused. See [Blueprint size](blueprint-size.md) |
| Blueprint, compressed | 14,000,000 bytes | Refused, sometimes already just below |
| Texture slots | 15 | No further texture fits |
| Texture size | 2048 pixels a side | The game scales the picture down |
| Extent | 800 m from the origin in each direction | Refused |
| Extent for building on the ground | 119 ft (36 m) from the origin in each direction | Built in space. The ship can still land |
| Stations of one kind | 10 | Refused |
| Transporters | 10, one to a room | Refused |
| Turrets | 30 | Refused |
| Warp drives | 1 | Refused |
| Wormhole drives | 1 | Refused |
| Ship name | 30 characters, none of `/ \ : !`, `%`, `<`, `>`, `&` or the vertical bar, no extra spaces | Refused |
| Players' eye height | 0.5 to 7.5 ft (0.15 to 2.29 m) | Not possible for a character |

"Refused" means that the game doesn't finalize the ship. The **Launch** tab shows it beforehand.

The origin is the middle of the grid, where the axes cross. A ship that stands off to one side reaches a limit sooner.
