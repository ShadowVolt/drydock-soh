# Blueprint size

OpenShores enforces two blueprint budgets: **120,000,000 bytes** in memory and **14,000,000 bytes** compressed. On the **Surface** tab, check **Slots and memory** inside **Materials** to see where you stand.

## Pictures

Start with textures. In memory, only pixel dimensions and color depth matter—not compressed file size on disk. The table below shows each texture's share of the memory limit:

| Picture | Two colors | Indexed, 256 colors | Full color |
|---|---|---|---|
| 1024 x 1024 | 0.1% | 0.9% | 3.5% |
| 2048 x 2048 | 0.4% | 3.5% | 14% |

Built-in OpenShores textures use zero blueprint memory.

- **Convert full color to indexed:** Right-click the texture, click **Replace image…**, select the same file, and set **Depth** to **Indexed (256 colors)**.
- **Halve width and height:** Cuts memory usage to one quarter.
- **Remove unused images:** Right-click the texture and select **Free Slot**.

## Faces

Every copy of a part counts in full against the budget.

- **Rooms:** On the **Interior** tab, enable **Sort by cost** above the room list to surface the heaviest rooms first.
- **Furniture and imported parts:** In **Object mode** (exit Edit mode first if you do not see it), run **Tools › Decimate** to trim triangles (this also straightens curved edges).
- **Landing gear:** Reduce **Stored steps**. Each saved step stores a full copy of the gear mesh.

**Join Flat Faces** does not reduce blueprint size.

## Texture slots

A ship gets **15** texture slots. Every repeating texture requires a dedicated slot, while non-repeating images can share space. Run **Pack Palette** under **Detailing** to pack shared images together.

When you add a new texture, Drydock automatically frees unused slots, merges duplicates, and packs what remains. If space is still full, **Make Room for Textures** offers four options:

| Option | Trade-off |
|---|---|
| **Unpin slots** | None |
| **Stop repeating images** | Higher memory use |
| **Copy game textures** | Higher memory use |
| **Shrink pictures** | Less detail (only Undo restores it) |

Combining multiple materials onto a single [trim sheet](textures.md#trim-sheets) also saves slots.
