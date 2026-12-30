# App problems

## No 3D view

The graphics driver doesn't give Drydock what it needs. Install the newest driver from the maker of your graphics card. Until then, files still open and save.

## Slow window

- Close tabs you don't need. Each takes about as much memory as a window of its own.
- Turn off **As in Game** while you model.

## Slow Preview

Under **Preferences › View**, set the clouds in Preview to **Old** and the planets to **Medium** or **Simple**. You can change both during Preview too.

## Dead keys

- **Text field:** it takes the keys as long as the cursor is in it. Click the view.
- **Open tool or running move:** press **Esc**.
- **Wrong mode:** many keys work only in edit mode or only outside it. **Tab** switches.
- **Changed key:** search for the command under **Preferences › Input** and click **Reset**.

For a trackpad, turn on **Emulate 3-button mouse** there. **Alt**-drag then turns the view.

## Failed update

Try **Help › Check for Updates…** again later. If it still fails, install the new version from the download page over the old one. The zip and tar.gz versions can't update themselves.

## Linux start

- **AppImage:** install FUSE 2 (`libfuse2`, on Ubuntu 24.04 `libfuse2t64`), or start it with `--appimage-extract-and-run`.
- **tar.gz on Ubuntu 24.04:** use the AppImage, or start `./drydock --no-sandbox`.

## Mods and Play with Mods

- **OpenShores not found:** Open **Tools › Mods…** and click **Browse…** next to **Play with Mods** to select your OpenShores executable if it isn't in a default install folder.
- **Public server blocked with unsigned mods:** Unsigned mods and **Dev Mod Folders** are local-only (Preview and allowlisted RFC1918 private IPv4 servers). Disable unsigned mods and remove dev folders before joining a public multiplayer server.
- **Mod marked broken:** Check the error message on its row in **Tools › Mods…** (usually a missing file, SHA-256 mismatch, or invalid `mod.json`). For dev folders, rebuild and click **Validate & Reload All**.

See [Mods and Play with Mods](mods.md) for more detail.

## Bug reports

Open the ship that shows the problem and choose **Help › Copy Diagnostics…**. Read the text, copy it and add what you did, what happened and what you expected. [Try a build](../try-a-build.md) has the details. Drydock sends nothing by itself.

## Unsupported

- Buildings: Drydock is for spacecraft only.
- macOS: there is a version for Windows and one for Linux.
- Finalizing without the game: the last step is always done there.
