# Finalize

On the **Launch** tab, click **Finalize**. Drydock checks the ship and writes a copy for the game, `Name.final.SoH`, beside your design.

1. If something blocks it, you get a list. **Show** takes you to each problem.
2. Drydock works on a copy. It moves the ship by less than a meter if that gains hull volume, and gives the gain to **Framework**.
3. Look at **Checks on the copy**, then click **Write Name.final.SoH**.

Always go on working in the design, never in the final copy. After a change, finalize again.

## Into the game

The game has a Finalize of its own. The ship is done when that one has passed.

**By hand:** open the final copy in the game's designer and finalize it there.

**With Play with Mods (Windows and Linux):**

1. Enable the bundled `drydock-client` mod in the **Mod Manager** (**Tools › Mods…**).
2. Click **Play with Mods** to start OpenShores with the bundled mod loader.
3. Click **Save to library** in **Launch**.
4. **Reframe** sets the picture. Under **Save from**, choose **Anywhere** or **Designer**.
5. Watch the game. The server's answer appears there.

## Bundled mod packs

Under **Launch › Ship Mods & Bundled Packs**, you can embed up to 25 MB of signed asset packs (`voice`, `klaxon`, `models`, or `displays`) inside the `.SoH` file's `DRMODPK` chunk. See [Mods and Play with Mods](mods.md).

## Refusals

**By Drydock:** everything in the list has to be fixed. If the figures under **Systems** look fine and a system is still refused, look at **Minimum quality**. Drydock and the game check the ship at that one, not at the quality you chose for the figures. Give the system more volume, or raise the minimum.

**By the game, although Drydock let it pass:** the game measures the blueprint a little differently, so near the size limit it can refuse what Drydock accepts. See [Blueprint size](blueprint-size.md).

**By `drydock-client` / the mod loader:**

| Message | Remedy |
|---|---|
| The game isn't running with the loader | Launch the game using **Play with Mods** |
| The mod doesn't know this client build | The game was updated. Check for a Drydock / mods update, or finalize by hand |
| The loader is too old | Update Drydock or the mod loader in the **Mod Manager** |
| Works in a design studio or at a designer terminal | Go there in the game, or choose **Anywhere** |
| The game's Finalize didn't pass | Read the report in the game |
