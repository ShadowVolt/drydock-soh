# Feedback and bug reports

This page explains what to check when testing Drydock 2.0 and how to file a clear, privacy-safe bug report. Anyone can report an issue — no programming background needed.

To download Drydock, see [Download](../README.md#download).

## Before you start

- **Keep backups.** Back up your `.SoH` designs before editing them.
- **Differences from the game.** Preview follows OpenShores rules closely, though [a few things differ](guide/preview.md#differences-from-the-game). Verify finished ships in OpenShores before relying on them.
- **Limits.** See [what Drydock does not support yet](guide/app-problems.md#unsupported).
- **Sharing.** Share the download link when possible so people get the latest signed release. If you pass along an archive directly, keep its license files with it.

## Helpful tests

1. Walk through [Getting started](getting-started.md) and note any step where the guide and app disagree or feel unclear.
2. Open a copy of a familiar ship and inspect it across **Model**, **Surface**, **Interior**, **Systems**, **Preview**, and **Launch**.
3. Try [Mods and Play with Mods](guide/mods.md) with the bundled kit mods or your own Dev Mod Folder.

## What to report

- **Crashes, errors, or wrong behavior**
- **Differences between Drydock Preview and OpenShores** (or ships Drydock accepts that the game refuses)
- **Lost work**, even if undo or recovery brought it back
- **Confusing labels or missing guidance**
- **Slow operations**, with roughly how long they took

Check [Known problems](guide/README.md#problems) first.

## Report contents

File one issue per problem and include:

1. **Steps** starting from a clean point (for example: "New design. Add a box. Press Ctrl+B. Type 0.1.").
2. **Actual result**, copying exact error text when shown.
3. **Expected result.**
4. **Frequency:** always, sometimes, or once.
5. **Diagnostics:** open the affected design, choose **Help › Copy Diagnostics…**, review the text, click **Copy to Clipboard**, and paste it into the issue. See [Bug reports](guide/app-problems.md#bug-reports).
6. **Screenshot or short clip** when visual or motion-related.
7. **Minimal `.SoH` file** if you are comfortable sharing it.

### Private data

GitHub issues are public. Check everything before posting:

- **Diagnostics** omit design, file, and folder names, though error messages may mention text from the ship and part counts are included. Close private designs first if needed.
- **Screenshots** can reveal filenames or ship names.
- **`.SoH` files** contain the entire design, including room names, part names, mod tags, and Building Guide progress.
- **`core-failure.json`** in the settings folder contains design data — share it only if requested for a design you can share.
- **Usage logs** are strictly opt-in. See [Usage log](building-guide.md#excluded-data).

Drydock never sends telemetry, logs, or ship files automatically.

## Where to report

File issues on **[GitHub Issues](https://github.com/ShadowVolt/drydock-soh/issues)** or in the issues thread in the OpenShores Discord.
