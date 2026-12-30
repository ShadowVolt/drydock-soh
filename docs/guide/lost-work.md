# Lost work

## Crash or power cut

Reopen the design and Drydock offers to restore your unsaved work. Click **Restore**, check the ship, and save. Recovery snapshots run every 90 seconds, so at most the last moments are missing.

Unsaved designs that never had a file appear on the start page under **Recovered designs**.

You can also open the recovery file directly: `Name.recovery.SoH`, located beside your design. If the design's folder is not writable or another tab already holds a recovery copy there, Drydock stores it in Drydock's app-data `recovery` folder instead.

## Failed save

Leave the tab open and save to another folder with **File › Save As…**, then track down the cause:

- **Read-only file:** Clear the read-only flag in the file's properties.
- **Folder protection:** Windows Security Controlled Folder Access can block writes to Documents. Add an exception for Drydock or pick another folder.
- **File in use:** OpenShores, antivirus scanning, or OneDrive may be holding the file open. Wait briefly and save again.

## Missing names and layers

Drydock embeds room names, part names, paint layers, and designer notes inside the ship file. Saving the ship in the OpenShores in-game designer strips that metadata while leaving the ship geometry intact.

Reopen the ship in Drydock and click **Restore Notes**. Later, **File › Restore Notes…** lists every local backup stored on this PC. Backups do not transfer to other PCs, so keep a copy from before you saved in-game.

## Moved design

The `textures` and `references` folders beside a design hold source images, paint layers, and reference pictures. Always move the design file together with those folders. **File › Save As…** copies both folders and rebases prop library references automatically.

## File changed outside

If another program modifies the open file on disk, Drydock presents two choices: **Reload** loads the updated file, while **Keep Open Version** keeps what is currently open. To preserve both, click **Keep Open Version** and save under a new name.

## Unwanted changes

Open **Edit › Undo History…** to view every recorded step and click any entry to revert. The undo list clears once you close the tab.
