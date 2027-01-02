# Finalize

On the **Launch** tab, click **Finalize…** to validate your ship and export a game-ready copy named `Name.final.SoH` beside your design file.

1. If any blocking checks fail, Drydock lists them; click **Show** to jump straight to each issue.
2. Drydock prepares a separate copy, shifting it by less than 1 meter if that captures additional hull volume and assigning the gain to **Framework**.
3. Review **Checks on the copy**, then click **Write Name.final.SoH** (or **Save to library** on Windows when sending straight to OpenShores).

Keep editing your original design file, never the final copy, and re-run **Finalize…** after any change.

## Into the game

The game runs its own built-in Finalize check. Your ship is complete once that check passes inside OpenShores.

**Manually:** open the final copy inside the game's ship designer and finalize it there.

**With Save to Library… (Windows):**

**Save to Library…** — along with the **Game library** panel (**Save to library…**) and **Save to media** — is Windows-only today. It communicates through the local Windows library hook folder configured under **Edit › Preferences… › Library** (defaulting to `%LOCALAPPDATA%\Drydock\library-hook`).

1. Enable the bundled `drydock-client` mod in **Tools › Mods…**.
2. Click **Play with Mods** to launch OpenShores with your active mods. On Windows, **Play with Mods** passes your library hook folder via `DRYDOCK_LIBRARY_HOOK_DIR`, so `drydock-client` runs the library bridge inside the game automatically. A standalone library hook works through the same folder.
3. On the **Launch** tab, click **Save to Library…** (or **Save to library** in Finalize Stage 3, or **Save to library…** in the **Game library** panel).
4. Use **Reframe** to adjust the preview image, and choose **Anywhere** or **Designer** under **Save from**.
5. Check the game window for the server's confirmation message.

**On Linux:** `drydock-client` runs its client fixes and quality-of-life features via **Play with Mods**, but **Save to Library…** is not yet wired for Linux — finalize to `Name.final.SoH` and load the file directly in OpenShores.

## Bundled mod packs

Under **Launch › Ship Mods & Bundled Packs**, you can embed up to 25.0 MB (25 MiB) of signed asset packs (`voice`, `klaxon`, `models`, `displays`, or `npc`) inside the `.SoH` file's `DRMODPK` chunk. See [Mods and Play with Mods](mods.md).

## Refusals

**Refused by Drydock:** resolve every blocking item listed. If the stats under **Systems** look healthy yet a system still fails, check **Minimum quality** — both Drydock and the game validate against Minimum quality rather than Chosen quality. Increase that system's volume or raise Minimum quality.

**Refused by the game after passing Drydock:** the game calculates blueprint size slightly differently, so designs right up against the limit can pass Drydock and still fail in OpenShores. See [Blueprint size](blueprint-size.md).

**Refused by the library hook:**

| Message | Remedy |
|---|---|
| "The game isn't running with the library hook, so nothing was sent." | Launch OpenShores using **Play with Mods** (with `drydock-client` enabled) or start your standalone library hook |
| "The library hook doesn't know this client build (`<build>`), so it does nothing until it is ported to it. Nothing was sent." | The game updated; check for a Drydock or mods update, or finalize manually |
| "This library hook is too old for Drydock. Build it again from its repository." | Update Drydock or rebuild the library hook from its repository |
| "This works in a design studio or at a ship's designer terminal. Go there in the game first." | Visit one in the game, or switch **Save from** to **Anywhere** |
| "The game's Finalize didn't pass, so nothing was saved. Its report says why." | Check the error report inside the game |
