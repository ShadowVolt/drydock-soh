# Feedback and bug reports

Here is what to test in Drydock 2.0 and how to file a clear, privacy-safe bug report. No programming background is needed.

To grab a build, see [Download](../README.md#download).

## Before you start

- **Back up your ships.** Always copy your `.SoH` designs before editing them.
- **Expect minor Preview differences.** Preview tracks OpenShores rules closely, though [a few things differ](guide/preview.md#differences-from-the-game). Confirm finished ships inside OpenShores before relying on them.
- **Check known limits.** Review [what Drydock does not support yet](guide/app-problems.md#unsupported).
- **Share the download link.** Point others to the latest official release on GitHub Releases when possible (Windows executables are not Authenticode-signed; releases carry Ed25519 manifest signatures). If you redistribute an archive directly, keep its license files alongside it.

## Helpful tests

1. Follow [Getting started](getting-started.md) and note any step where the guide disagrees with the app or feels confusing.
2. Open a copy of a familiar ship and inspect it across the five workspace tabs (**Model**, **Surface**, **Interior**, **Systems**, **Launch**) and the **Preview** action button at the right end of the tab bar.
3. Try [Mods and Play with Mods](guide/mods.md) using the bundled kit mods or your own Dev Mod Folder.

## What to report

- Crashes, errors, or incorrect behavior
- Differences between Drydock Preview and OpenShores (or ships Drydock accepts that OpenShores rejects)
- Lost work, even if undo or recovery restored it
- Confusing labels or missing guidance
- Slow operations (include roughly how long they took)

Check [Known problems](guide/README.md#problems) before opening a new report.

## Report contents

Open one issue per bug and include:

1. **Steps** from a clean starting state (for example: "New design. Add a box. Press Ctrl+B. Type 0.1.").
2. **Actual result**, quoting exact error messages whenever shown.
3. **Expected result.**
4. **Frequency:** always, sometimes, or once.
5. **Diagnostics:** open the affected design, choose **Help › Copy Diagnostics…**, review the text, click **Copy to Clipboard**, and paste it into the issue. See [Bug reports](guide/app-problems.md#bug-reports).
6. **Screenshot or short clip** for visual or animation issues.
7. **Minimal `.SoH` file**, if you are comfortable sharing it.

### Private data

GitHub issues are public — review attachments before posting:

- **Diagnostics** strip quoted text (`<text>`), known design, room, part, folder, and user names (`<name>`), file names (`<file>`), and file paths (`<path>`), though part counts are included. Still review the copied text before sharing, and close private designs first if needed.
- **Screenshots** may show filenames or ship names.
- **`.SoH` files** include the full design: room names, part names, mod tags, and Building Guide progress.
- **`core-failure.json`** in Drydock's settings folder contains design data — share it only when requested for a design you are comfortable sharing.
- **Usage logs** are strictly opt-in. See [Usage log](building-guide.md#excluded-data).

Drydock never uploads telemetry, logs, or ship files automatically.

## Where to report

Post issues on **[GitHub Issues](https://github.com/ShadowVolt/drydock-soh/issues)** or in the issues thread in the OpenShores Discord.
