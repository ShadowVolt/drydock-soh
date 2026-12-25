# Blueprint size

The game sets two limits: 120,000,000 bytes of memory and 14,000,000 bytes compressed. On the **Surface** tab, in **Materials**, **Slots and memory** shows how much of each is used.

## Pictures

Start here. In memory only pixels and colors count, not the size of the file. As shares of the limit:

| Picture | Two colors | Indexed, 256 colors | Full color |
|---|---|---|---|
| 1024 x 1024 | 0.1% | 0.9% | 3.5% |
| 2048 x 2048 | 0.4% | 3.5% | 14% |

The game's own textures cost nothing.

- **Full color to indexed:** right-click the texture, choose **Replace image…**, choose the same file and set **Depth** to **Indexed**.
- **Half the width and height:** a quarter of the memory.
- **Unused pictures:** right-click the texture and choose **Free Slot**.

## Faces

Every copy of a part counts in full.

- **Rooms:** on the **Interior** tab, **Sort by cost** over the list of rooms puts the largest first.
- **Furniture and imported parts:** **Tools › Decimate** removes triangles but straightens curved edges.
- **Landing gear:** lower **Stored steps**. Each is a full copy of the gear.

**Join Flat Faces** saves nothing.

## Texture slots

A ship has 15. Each repeating texture needs its own, and pictures laid once can share. **Pack Palette**, in **Detailing**, puts them together.

For a new texture, Drydock frees unused slots, merges equal ones and packs the rest. If that isn't enough, **Make Room for Textures** offers:

| Offer | Price |
|---|---|
| **Unpin slots** | None |
| **Stop repeating images** | More memory |
| **Copy game textures** | More memory |
| **Shrink pictures** | Detail. Only undo brings it back |

Several materials on one [trim sheet](textures.md#trim-sheets) also save slots.
